# Xtranslate (Live Voice Translator)

A **high-performance, real-time two-way voice translator** built in pure Rust using the **Gemini 3.1 Flash Live API**. It captures your microphone and system audio, translates it in real-time, and routes it to your communication apps (like Discord) using virtual audio cables.

> [!WARNING]
> **Testing Phase**  
> This entire application is currently in the **Testing Phase**. It is a proof-of-concept for real-time AI voice translation. You may encounter occasional audio routing glitches or unexpected behavior. The previous CLI version was more stable, but this newer GUI architecture is actively being stabilized.

---

## 🎯 Features

- ✅ **Native GUI**: Easy-to-use interface for selecting input/output audio devices.
- ✅ **Two-way System-wide Translation**:
  - **Incoming**: Translates your friend's voice (Discord/Game) to your language.
  - **Outgoing**: Translates your voice (Microphone) to their language.
- ✅ **Live Audio Routing**: Uses VB-CABLE to route your translated voice seamlessly into any game or app.
- ✅ **Auto-Breaker**: Automatically detects continuous speech and forces translation in segments so no audio is lost.
- ✅ **Persistent Settings**: Remembers your device selections and API keys securely in your AppData folder.

---

## 📋 Requirements

- **Rust**: `stable` toolchain ([Install via rustup.rs](https://rustup.rs/))
- **Windows**: Currently Windows-only (uses WASAPI loopback)
- **Gemini API Key**: [Get from Google AI Studio](https://aistudio.google.com/)
- **VB-CABLE Virtual Audio Device**: Required to route the translated audio to Discord/Games. [Download from vb-audio.com](https://vb-audio.com/Cable/)

---

## 🚀 Quick Start

### 1. Install VB-CABLE
Download and install [VB-CABLE](https://vb-audio.com/Cable/). **Reboot your PC** after installation.

### 2. Clone and Setup
```powershell
git clone https://github.com/er-sunny-me/x-live-Translator
cd x-live-Translator
```

### 3. Add API Key
Copy the example config and add your Gemini API Key:
```powershell
Copy-Item .env.example .env
notepad .env
```
Add your key inside the `.env` file: `GEMINI_API_KEY=your_api_key_here`

### 4. Run the Application
```powershell
cargo run --release
```
The GUI will open automatically.

---

## 🎮 How to Setup for Discord / Gaming

1. **In Xtranslate GUI**:
   - **My Microphone**: Select your physical headset mic.
   - **System Audio (Target's Voice)**: Select your physical headphones (where you hear your friends).
   - **My Speakers (Translation Playback)**: Select `Default` or your physical headphones.
   - Click **START TRANSLATION**.

2. **In Discord / Game Voice Settings**:
   - **Input Device (Microphone)**: Select **"CABLE Output (VB-Audio Virtual Cable)"**.
   - **Output Device (Headphones)**: Select your physical headphones.

### How the Audio Flows:
```text
[YOU SPEAK]
Your Mic → Xtranslate → English Translation → VB-CABLE → Discord hears your English voice

[THEY SPEAK]
Discord Audio → Xtranslate (WASAPI Loopback) → Hindi Translation → Your Headphones
```

---

## 🏗️ Architecture

- Built natively in Rust.
- **`eframe` / `egui`**: For the lightweight graphical user interface.
- **`cpal`**: For low-level, low-latency audio capture and playback.
- **`tokio`**: For asynchronous background processing and WebSocket communication.
- **`tungstenite`**: For real-time connection with the Gemini Live API.

---

## 📄 License
GPLv3 — use it, change it, share it, but keep your version open source under the same license. See [LICENSE](LICENSE).
