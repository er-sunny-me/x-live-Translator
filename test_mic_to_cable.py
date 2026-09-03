import sounddevice as sd
import numpy as np
import argparse
import sys
import math
import time
import os
import queue

def list_devices():
    print("=" * 40)
    print(" VB-CABLE MIC ROUTING TEST")
    print("=" * 40)
    print("\nAvailable input devices:")
    try:
        devices = sd.query_devices()
        for i, dev in enumerate(devices):
            if dev['max_input_channels'] > 0:
                print(f"[{i}] {dev['name']}")

        print("\nAvailable output devices:")
        for i, dev in enumerate(devices):
            if dev['max_output_channels'] > 0:
                print(f"[{i}] {dev['name']}")
    except Exception as e:
        print(f"[ERROR] Failed to list devices: {e}")
    print("=" * 40)

def get_level_bar(rms):
    if rms <= 0 or math.isnan(rms):
        return "░" * 15
    db = 20 * math.log10(rms + 1e-9)
    # Map -60dB to 0, 0dB to 15
    normalized = (db + 60) / 60
    normalized = max(0.0, min(1.0, normalized))
    filled = int(normalized * 15)
    return "█" * filled + "░" * (15 - filled)

def select_device(prompt, candidates):
    if len(candidates) == 0:
        return None
    if len(candidates) == 1:
        dev = candidates[0][1]
        idx = candidates[0][0]
        print(f"Detected:\n{dev['name']}")
        ans = input("Use this device? [Y/n] ").strip().lower()
        if ans in ['', 'y', 'yes']:
            return idx
        return None
            
    print(prompt)
    for i, (orig_idx, dev) in enumerate(candidates):
        print(f"{i + 1}. {dev['name']}")
    
    while True:
        choice = input("Select device [1]: ").strip()
        if choice == '':
            return candidates[0][0]
        try:
            choice_idx = int(choice) - 1
            if 0 <= choice_idx < len(candidates):
                return candidates[choice_idx][0]
            print("Invalid selection.")
        except ValueError:
            print("Please enter a number.")

def auto_select_devices():
    try:
        devices = sd.query_devices()
    except Exception as e:
        print(f"[ERROR] Cannot query audio devices: {e}")
        return None, None

    mics = []
    cables = []
    
    for i, dev in enumerate(devices):
        name = dev['name']
        if dev['max_input_channels'] > 0 and "CABLE" not in name and "Stereo Mix" not in name:
            mics.append((i, dev))
        if dev['max_output_channels'] > 0 and ("CABLE In" in name or "VB-Audio" in name):
            cables.append((i, dev))
            
    print("=" * 40)
    mic_idx = select_device("Multiple microphones found:", mics)
    if mic_idx is None:
        print("[ERROR] No physical microphone selected.")
    else:
        print("-" * 40)
        
    cable_idx = select_device("Multiple VB-CABLE inputs found:", cables)
    if cable_idx is None:
        print("[ERROR] No VB-CABLE selected.")
        
    print("=" * 40)
    if mic_idx is not None:
        print(f"Detected physical microphone:\n{devices[mic_idx]['name']}")
    if cable_idx is not None:
        print(f"\nDetected VB-CABLE output:\n{devices[cable_idx]['name']}")
    print("=" * 40)
    
    return mic_idx, cable_idx

def test_mic(mic_idx):
    if mic_idx is None:
        print("[ERROR] Physical microphone was not found or selected.")
        return
        
    try:
        name = sd.query_devices(mic_idx)['name']
    except Exception as e:
        print(f"[ERROR] Invalid device index: {e}")
        return
        
    print(f"Opening microphone: {name}")
    
    try:
        # Read from microphone and display levels
        stream = sd.InputStream(device=mic_idx, channels=1, samplerate=48000)
        with stream:
            print("Streaming started. Press Ctrl+C to stop.")
            while True:
                data, overflowed = stream.read(stream.read_available)
                if len(data) > 0:
                    rms = np.sqrt(np.mean(np.square(data)))
                    bar = get_level_bar(rms)
                    sys.stdout.write(f"\rInput Level: {bar}  ")
                    sys.stdout.flush()
                time.sleep(0.05)
    except Exception as e:
        print(f"\n[ERROR] Stream failure: {e}")
    except KeyboardInterrupt:
        print("\nStopped.")

def test_cable(cable_idx):
    if cable_idx is None:
        print("[ERROR] VB-CABLE CABLE Input was not found.")
        return
        
    try:
        name = sd.query_devices(cable_idx)['name']
    except Exception as e:
        print(f"[ERROR] Invalid device index: {e}")
        return
        
    print(f"Opening CABLE: {name}")
    
    samplerate = 48000
    frequency = 440.0
    start_idx = 0
    
    def callback(outdata, frames, time_info, status):
        nonlocal start_idx
        t = (start_idx + np.arange(frames)) / samplerate
        # Generate 440 Hz sine wave
        outdata[:, 0] = 0.5 * np.sin(2 * np.pi * frequency * t)
        start_idx += frames
        
    try:
        with sd.OutputStream(device=cable_idx, channels=1, samplerate=samplerate, callback=callback):
            print("\n========================================")
            print("TEST TONE")
            print("Frequency: 440 Hz")
            print("Output: CABLE Input")
            print("Status: PLAYING")
            print("========================================\n")
            print("Check Windows/Discord input meters for 'CABLE Output'.")
            print("Press Ctrl+C to stop.")
            while True:
                time.sleep(1)
    except Exception as e:
        print(f"\n[ERROR] Stream failure: {e}")
    except KeyboardInterrupt:
        print("\nStopped.")

def test_mic_to_cable(mic_idx, cable_idx):
    if mic_idx is None:
        print("[ERROR] Physical microphone was not found.")
        return
    if cable_idx is None:
        print("[ERROR] VB-CABLE CABLE Input was not found.")
        return
        
    try:
        devices = sd.query_devices()
        mic_name = devices[mic_idx]['name']
        cable_name = devices[cable_idx]['name']
    except Exception as e:
        print(f"[ERROR] Invalid device index: {e}")
        return
    
    stats = {
        "in_samples": 0,
        "out_samples": 0,
        "underruns": 0,
        "overruns": 0,
        "in_rms": 0.0,
        "out_rms": 0.0
    }
    
    try:
        samplerate = 48000
        blocksize = 2048
        
        audio_queue = queue.Queue()
        
        # Pre-fill queue to act as a jitter buffer (prevents voice cutting out)
        for _ in range(2):
            audio_queue.put(np.zeros((blocksize, 1), dtype=np.float32))
        
        def in_callback(indata, frames, time_info, status):
            if status.input_overflow:
                stats["overruns"] += 1
            audio_queue.put(indata.copy())
            stats["in_samples"] += frames
            if frames > 0:
                stats["in_rms"] = np.sqrt(np.mean(np.square(indata)))
                
        def out_callback(outdata, frames, time_info, status):
            if status.output_underflow:
                stats["underruns"] += 1
            
            try:
                data = audio_queue.get_nowait()
            except queue.Empty:
                outdata.fill(0)
                return
                
            if len(data) == len(outdata):
                outdata[:] = data
                stats["out_samples"] += len(outdata)
                if len(outdata) > 0:
                    stats["out_rms"] = np.sqrt(np.mean(np.square(outdata)))
            elif len(data) < len(outdata):
                outdata[:len(data)] = data
                outdata[len(data):].fill(0)
                stats["out_samples"] += len(data)
            else:
                outdata[:] = data[:len(outdata)]
                stats["out_samples"] += len(outdata)
        
        instream = sd.InputStream(device=mic_idx, channels=1, samplerate=samplerate, blocksize=blocksize, callback=in_callback)
        outstream = sd.OutputStream(device=cable_idx, channels=1, samplerate=samplerate, blocksize=blocksize, callback=out_callback)
                           
        with instream, outstream:
            os.system('') # Enable ANSI escapes on Windows
            
            while True:
                sys.stdout.write("\033[2J\033[H")
                print("========================================")
                print("Status")
                print("========================================")
                print(f"Microphone: CONNECTED ({mic_name})")
                print(f"VB-CABLE:   CONNECTED ({cable_name})")
                print("Streaming:  YES (Queue Mode)\n")
                
                print(f"Input samples:  {stats['in_samples']}")
                print(f"Output samples: {stats['out_samples']}\n")
                
                print(f"Input level:  {get_level_bar(stats['in_rms'])}")
                print(f"Output level: {get_level_bar(stats['out_rms'])}\n")
                
                print(f"Underruns: {stats['underruns']}")
                print(f"Overruns:  {stats['overruns']}\n")
                print(f"Queue size: {audio_queue.qsize()}\n")
                
                print("Speak into your microphone...")
                print("Press Ctrl+C to stop.")
                
                time.sleep(0.1)
                
    except Exception as e:
        sys.stdout.write("\033[2J\033[H")
        print(f"\n[ERROR] Audio stream failure: {e}")
        print("Please check if the devices support the requested format (48kHz/Mono).")
    except KeyboardInterrupt:
        sys.stdout.write("\033[2J\033[H")
        print("Stopped test.")

def main():
    parser = argparse.ArgumentParser(description="VB-CABLE Mic Routing Diagnostic Test")
    parser.add_argument("--list-devices", action="store_true", help="List all audio devices and exit")
    parser.add_argument("--test-mic", action="store_true", help="Test physical microphone input only")
    parser.add_argument("--test-cable", action="store_true", help="Test VB-CABLE output with a test tone")
    parser.add_argument("--test-mic-to-cable", action="store_true", help="Route physical mic to VB-CABLE")
    
    args = parser.parse_args()
    
    if args.list_devices:
        list_devices()
        return
        
    if args.test_mic:
        mic_idx, _ = auto_select_devices()
        test_mic(mic_idx)
        return
        
    if args.test_cable:
        _, cable_idx = auto_select_devices()
        test_cable(cable_idx)
        return
        
    # Default is mic-to-cable, same as --test-mic-to-cable
    mic_idx, cable_idx = auto_select_devices()
    test_mic_to_cable(mic_idx, cable_idx)

if __name__ == "__main__":
    main()
