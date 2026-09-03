# Quick Test Guide - Rust Translator with VB-CABLE

**Status:** ✅ VB-CABLE Detected  
**Date:** September 2, 2026

---

## 🎯 Your Current Setup

### Audio Devices Found:

**Input (Microphones):**
- ✅ Headset (Noise Earbuds) - DEFAULT
- ✅ CABLE Output (VB-Audio) - for Discord input
- ✅ Microphone Array (Realtek) - physical mic

**Output (Speakers):**
- ✅ Speakers (Realtek)
- ✅ Speakers (VB-Audio Virtual Cable)
- ✅ Headphones (Noise Earbuds) - DEFAULT
- ✅ CABLE In 16 Ch (VB-Audio) - virtual output

### Configuration (.env):
```
MIC_DEVICE=Microphone Array (Realtek)
VIRTUAL_DEVICE=CABLE In 16 Ch
MY_LANGUAGE=hi
TARGET_LANGUAGE=en
MODE=test
```

---

## 🚀 Test 1: Simple Translation (No Discord)

**Purpose:** Test translator works end-to-end

### Steps:

```powershell
# Run in test mode
cargo run --release
```

### What Happens:
1. You speak **Hindi** into physical microphone
2. App translates to **English**
3. English audio plays in **Headphones**

### Expected Output:
```
✓ Microphone initialized
✓ Speaker initialized
Gemini Live: Connected
Translator: READY
🎤 Listening... Speak into your microphone
```

### Test Phrases:
- "नमस्ते, मेरा नाम अकेला है" → "Hello, my name is Akela"
- "आज मौसम कैसा है?" → "How is the weather today?"
- "मुझे खेलना पसंद है" → "I like to play"

---

## 🎮 Test 2: Discord Integration (Full Mode)

**Purpose:** Use translated voice in Discord

### Step 1: Configure Discord

**Open Discord → User Settings → Voice & Video**

Set:
- **Input Device:** `CABLE Output (VB-Audio Virtual Cable)`
- **Output Device:** `Headphones (Noise Earbuds)` or `Speakers (Realtek)`
- **Input Sensitivity:** Automatic (or adjust manually)

**IMPORTANT:** Set Input to **CABLE Output**, not physical mic!

### Step 2: Run Translator in Full Mode

```powershell
# Full mode: Two-way translation
cargo run --release -- --mode full
```

### What Happens:

**Outgoing (Your Voice):**
```
Physical Mic → Rust App → Hindi Translation → English 
→ CABLE In 16 Ch → CABLE Output → Discord → Remote User
```

**Incoming (Remote Voice):**
```
Discord → Remote English → Rust App (TODO: WASAPI loopback) 
→ Hindi Translation → Your Headphones
```

**Note:** Incoming translation needs WASAPI loopback (currently stub).

### Step 3: Test in Discord

1. Join a voice channel
2. Check Discord input meter moves when you speak Hindi
3. Remote user should hear English translation

---

## 🐛 Troubleshooting

### Issue: "Discord isn't detecting any input from your mic"

**Cause:** Discord input not set to CABLE Output

**Fix:**
1. Discord → Voice Settings
2. Input Device → **CABLE Output (VB-Audio)**
3. Test Microphone → Speak Hindi → Should see bars

---

### Issue: "VB-CABLE not found"

**Check Device Names:**
```powershell
cargo run --release -- --list-devices
```

**If CABLE devices don't appear:**
1. VB-CABLE might not be installed
2. Download: https://vb-audio.com/Cable/
3. Run installer as Admin
4. Reboot

**Update .env if device names are different:**
```
# Example for different VB-CABLE version
VIRTUAL_DEVICE=Speakers (VB-Audio Virtual Cable)
```

---

### Issue: "Hearing my own voice in loop"

**Cause:** Feedback loop (mic picks up speakers)

**Fix:**
1. Use headphones (not speakers)
2. Lower speaker volume
3. Or add feedback detection (future feature)

---

### Issue: "Translation is slow/laggy"

**Check:**
1. Internet connection speed
2. Gemini API latency
3. Audio buffer underruns:
   ```rust
   // Check stats (if displayed in future)
   Underruns: 0 (good), >10 (problem)
   Queue size: 2000-5000 (normal)
   ```

**Fix:**
- Close bandwidth-heavy apps
- Try different Gemini model
- Check system CPU usage

---

### Issue: "No audio output"

**Check Device Config:**
```powershell
# List all devices
cargo run --release -- --list-devices

# Check which are selected
# Physical mic should be "Microphone Array"
# Virtual output should be "CABLE In 16 Ch"
```

**Verify in .env:**
```
MIC_DEVICE=Microphone Array (Realtek)
VIRTUAL_DEVICE=CABLE In 16 Ch
```

---

## 📊 Monitoring Audio Quality

### Check Stats (Future Feature)

When monitoring is added to UI, you'll see:

```
Input samples:  156789
Output samples: 155234

Queue size: 2048 (optimal: 1000-5000)
Underruns: 0 (good!)
Overruns: 0 (good!)
```

**What They Mean:**

- **Underruns:** Output buffer ran dry (causes crackling)
  - 0-5: Normal
  - 5-20: Minor issues
  - >20: Check CPU/latency

- **Overruns:** Input buffer overflow (causes drop-outs)
  - 0-5: Normal
  - >10: Buffer too small or CPU overload

- **Queue Size:**
  - <500: May underrun soon
  - 1000-5000: Optimal
  - >10000: High latency

---

## 🎯 Test Scenarios

### Scenario 1: Gaming with International Players

```
Your Hindi → English → Discord → Remote Player
Remote English → (loopback) → Hindi → You

Test: Play game, communicate via Discord
```

### Scenario 2: International Meeting

```
Your Hindi → English → Teams/Zoom → Colleagues
Colleague English → Hindi → You

Test: Join meeting, speak Hindi, verify others hear English
```

### Scenario 3: Language Practice

```
Your Hindi → English → Check translation accuracy
Practice pronunciation, get instant feedback

Test: Speak phrases, listen to translation quality
```

---

## ✅ Success Criteria

Your setup is working if:

- ✅ App starts without errors
- ✅ Green checkmarks for mic/speaker initialization
- ✅ "Gemini Live: Connected" appears
- ✅ Speak Hindi → Hear English in headphones (test mode)
- ✅ Discord input meter moves when speaking Hindi (full mode)
- ✅ Remote Discord user hears English translation

---

## 🔄 Switching Modes

### Test Mode (One-way, no Discord):
```powershell
cargo run --release
# OR
cargo run --release -- --mode test
```

### Full Mode (Two-way, with Discord):
```powershell
cargo run --release -- --mode full
```

### Transcript Mode (Text only, no audio):
```powershell
cargo run --release -- --mode transcript
```

---

## 📝 Configuration Examples

### Example 1: Use Noise Earbuds as Mic
```env
MIC_DEVICE=Headset (Noise Earbuds)
VIRTUAL_DEVICE=CABLE In 16 Ch
```

### Example 2: Use Realtek Mic
```env
MIC_DEVICE=Microphone Array (Realtek)
VIRTUAL_DEVICE=CABLE In 16 Ch
```

### Example 3: Change Translation Direction
```env
MY_LANGUAGE=en
TARGET_LANGUAGE=es
# Now: English → Spanish
```

---

## 🎉 Quick Start Checklist

- [ ] VB-CABLE installed and visible in device list
- [ ] `.env` file configured with correct device names
- [ ] Discord input set to "CABLE Output"
- [ ] Discord output set to headphones/speakers
- [ ] Rust app runs without errors
- [ ] "Gemini Live: Connected" appears
- [ ] Test phrase spoken → Translation heard
- [ ] Discord remote user can hear translated audio

---

## 🚀 Next Steps

Once basic testing works:

1. **Test translation quality**
   - Try different phrases
   - Check accuracy
   - Note any issues

2. **Test Discord integration**
   - Join voice channel
   - Verify remote user hears English
   - Check for feedback loops

3. **Test stability**
   - Long conversations (30+ min)
   - Check for memory leaks
   - Monitor audio quality

4. **Report issues**
   - Note any errors
   - Check terminal output
   - Monitor system resources

---

**Ready to test!** 🎤🔊

Start with **Test 1** (simple translation) first, then move to **Test 2** (Discord) once that works!
