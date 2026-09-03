# Rust Live Voice Translator

A **high-performance, real-time voice translator** built in pure Rust using the **Gemini 3.1 Flash Live API**. Designed as the foundation for a future cross-platform Tauri desktop application with **custom Windows virtual audio driver**.

## 🎯 Features

### Current (v0.2.0)

- ✅ **Test Mode**: One-way translation (Microphone → English → Speakers)
- ✅ **Full Mode**: Two-way system-wide translation architecture
  - Incoming: System audio → Hindi (configurable)
  - Outgoing: Microphone → Target language (configurable)
- ✅ **Transcript Mode**: Voice → Text only (no audio playback)
- ✅ **Dual Gemini Sessions**: Independent incoming/outgoing translation streams
- ✅ **Auto Language Detection**: Automatically detects spoken language
- ✅ **Real-time Streaming**: Low-latency audio pipeline
- ✅ **Auto-Reconnection**: Handles network interruptions gracefully
- ✅ **Device Discovery**: List and select audio devices
- ✅ **Driver Status Detection**: Check custom virtual microphone driver
- ✅ **VB-CABLE Support**: Virtual audio routing (temporary, will be replaced)

### 🚧 In Development

- 🔄 **Custom Virtual Audio Driver**: Windows kernel-mode driver to replace VB-CABLE
  - Based on Microsoft SYSVAD sample
  - Device name: "Translator Virtual Microphone"
  - No third-party dependencies
  - See: `driver/README.md`
- 🔄 Full WASAPI loopback implementation
- 🔄 Per-application audio capture
- 🔄 Tauri GUI with visual feedback
- 🔄 Feedback loop detection and prevention
- 🔄 Translation history and metrics

---

## 📋 Requirements

- **Rust**: `stable` toolchain ([Install via rustup.rs](https://rustup.rs/))
- **Windows**: Currently Windows-only (Linux/macOS support planned)
- **Gemini API Key**: [Get from Google AI Studio](https://aistudio.google.com/)

### Optional (Temporary)

- **VB-CABLE**: (For full mode until custom driver is ready) [Download from vb-audio.com](https://vb-audio.com/Cable/)

### For Driver Development

- **Visual Studio 2022** with C++ workload
- **Windows SDK** (latest)
- **Windows Driver Kit (WDK)** (latest)
- **~5-10 GB** disk space for WDK

See `driver/docs/DEVELOPMENT_GUIDE.md` for complete driver setup instructions.

### System Requirements

- Windows 10/11
- Microphone and speakers/headphones
- Internet connection for Gemini API

---

## 🚀 Quick Start

### 1. Clone and Setup

```powershell
cd "c:\Users\alone\OneDrive\Desktop\live trans"
```

### 2. Configure Environment

```powershell
# Copy example config
Copy-Item .env.example .env

# Edit .env with your editor
notepad .env
```

Add your Gemini API key:

```env
GEMINI_API_KEY=your_api_key_here
GEMINI_MODEL=models/gemini-3.1-flash-live-preview

# Language Configuration
MY_LANGUAGE=hi        # Your language (Hindi)
TARGET_LANGUAGE=en    # Target language for outgoing (English)

# Mode: test or full
MODE=test

# Device Configuration (optional)
MIC_DEVICE=
SYSTEM_AUDIO_DEVICE=
OUTPUT_DEVICE=
VIRTUAL_DEVICE=CABLE Input
```

### 3. Build

```powershell
cargo build --release
```

### 4. Run

**Test Mode** (One-way: Mic → English):
```powershell
cargo run --release
```

**Transcript Mode** (Voice → Text only):
```powershell
cargo run --release -- --mode transcript
```

**Full Mode** (Two-way system-wide):
```powershell
cargo run --release -- --mode full
```

**List Audio Devices**:
```powershell
cargo run --release -- --list-devices
```

**Check Driver Status**:
```powershell
cargo run --release -- --driver-status
```

---

## 🎛️ Modes

### Test Mode (Default)

Simple one-way translation for testing:

```
Microphone → Gemini Live API → English Translation → Speakers
```

**Use Case**: Testing setup, voice input practice, simple translation needs

### Transcript Mode

Voice to text only (no audio playback):

```
Microphone → Gemini Live API → Text Translation → Terminal
```

**Use Case**: Testing without audio output, text-only applications

### Full Mode

System-wide two-way translation:

```
[INCOMING PATH]
System Audio (Discord/Game) → Gemini Session A → Hindi → Headphones

[OUTGOING PATH]
Microphone → Gemini Session B → English → Virtual Mic → Voice App
```

**Use Case**: Gaming, Discord calls, international meetings, live conversations

---

## 🔧 Configuration Guide

### Language Codes

| Code | Language   | Code | Language   |
|------|-----------|------|-----------|
| `hi` | Hindi     | `en` | English   |
| `es` | Spanish   | `fr` | French    |
| `de` | German    | `ja` | Japanese  |
| `zh` | Chinese   | `ko` | Korean    |
| `ar` | Arabic    | `ru` | Russian   |

### Device Selection

Run `--list-devices` to see available audio devices, then set in `.env`:

```env
MIC_DEVICE=Microphone (Realtek HD Audio)
SYSTEM_AUDIO_DEVICE=Speakers (Realtek HD Audio)
OUTPUT_DEVICE=Headphones
VIRTUAL_DEVICE=CABLE Input
```

---

## 🎮 Full Mode Setup (Discord/Gaming)

### Step 1: Install VB-CABLE

1. Download from https://vb-audio.com/Cable/
2. Run installer **as Administrator**
3. Reboot Windows
4. Verify devices appear in Sound Settings

### Step 2: Windows Audio Settings

1. **Right-click speaker icon** → **Sound Settings**
2. **Output**: Your physical headphones/speakers
3. **Input**: Your physical microphone

### Step 3: Discord/Voice App Settings

1. Open Discord → **User Settings** → **Voice & Video**
2. **Input Device**: Select **"CABLE Output (VB-Audio Virtual Cable)"**
3. **Output Device**: Your physical headphones/speakers
4. Test microphone in Discord

### Step 4: Run Translator

```powershell
cargo run --release -- --mode full
```

### Step 5: Audio Flow

```
[YOU SPEAK]
Physical Mic → Rust App → Gemini Session B → English Translation
                                          ↓
                                     VB-CABLE Input
                                          ↓
                                     CABLE Output (Discord hears this)

[THEY SPEAK]
Discord/Game Audio → Windows → (WASAPI Loopback*) → Gemini Session A → Hindi Translation
                                                                              ↓
                                                                   Your Headphones
```

\* *Note: WASAPI loopback is currently a placeholder. See Implementation Notes below.*

---

## 🏗️ Architecture

### Module Structure

```
src/
├── main.rs              # Entry point, mode orchestration
├── config.rs            # Configuration management
├── terminal.rs          # Terminal UI utilities
├── audio/
│   ├── mod.rs
│   ├── input.rs         # Microphone capture (cpal)
│   ├── output.rs        # Speaker playback (cpal)
│   ├── devices.rs       # Device enumeration
│   ├── virtual_output.rs # VB-CABLE output
│   └── wasapi_loopback.rs # System audio capture (stub)
└── gemini/
    ├── mod.rs
    ├── protocol.rs      # Gemini API message types
    ├── session.rs       # Session abstraction layer
    └── live.rs          # Original test mode implementation
```

### Data Flow

```
┌─────────────────────────────────────────────────┐
│          INCOMING TRANSLATION PATH              │
├─────────────────────────────────────────────────┤
│ System Audio → WASAPI Loopback* → 16kHz PCM    │
│     ↓                                           │
│ broadcast::channel                              │
│     ↓                                           │
│ Gemini Session A (WebSocket)                    │
│     ↓                                           │
│ Hindi Audio (24kHz PCM)                         │
│     ↓                                           │
│ mpsc::channel → Resample → Physical Speakers    │
└─────────────────────────────────────────────────┘

┌─────────────────────────────────────────────────┐
│          OUTGOING TRANSLATION PATH              │
├─────────────────────────────────────────────────┤
│ Physical Microphone → cpal → 16kHz PCM          │
│     ↓                                           │
│ broadcast::channel                              │
│     ↓                                           │
│ Gemini Session B (WebSocket)                    │
│     ↓                                           │
│ English Audio (24kHz PCM)                       │
│     ↓                                           │
│ mpsc::channel → Resample → VB-CABLE             │
│     ↓                                           │
│ Discord/Game (CABLE Output as mic)              │
└─────────────────────────────────────────────────┘
```

---

## ⚠️ Implementation Notes

### WASAPI Loopback (Incoming Audio)

**Current Status**: Stub/placeholder implementation

The `wasapi_loopback.rs` module is a simplified placeholder. Full Windows WASAPI loopback requires:

1. Direct Windows API COM interop via `windows-rs` crate
2. `AUDCLNT_STREAMFLAGS_LOOPBACK` flag
3. Proper audio endpoint enumeration
4. Session-level audio capture for per-app isolation

**Why not implemented?**

- Complex Windows COM initialization
- Requires extensive `windows-rs` feature flags
- Property key extraction from `IPropertyStore` is non-trivial
- Project prioritized end-to-end architecture over platform-specific implementation

**To implement**:

Refer to Windows documentation:
- [WASAPI Overview](https://learn.microsoft.com/en-us/windows/win32/coreaudio/wasapi)
- [Loopback Recording](https://learn.microsoft.com/en-us/windows/win32/coreaudio/loopback-recording)

Example libraries:
- [cpal](https://github.com/RustAudio/cpal) (cross-platform but doesn't expose loopback directly)
- [windows-rs](https://github.com/microsoft/windows-rs) (direct API bindings)

### Resampling

Audio resampling uses a naive nearest-neighbor approach suitable for voice but not music. For production:

- Consider [rubato](https://crates.io/crates/rubato) for high-quality resampling
- Or [samplerate](https://crates.io/crates/samplerate) (libsamplerate bindings)

### Feedback Loop Prevention

**Risk**: If incoming translated audio gets captured by system audio loopback, it creates a feedback loop.

**Current Approach**:
- Documentation recommends using separate physical devices
- User should use headphones (not speakers) for translated audio

**Future Improvements**:
- Audio session exclusion via WASAPI
- Echo detection algorithm
- Configurable audio routing

---

## 🐛 Troubleshooting

### "GEMINI_API_KEY is missing"

```powershell
# Ensure .env file exists
Copy-Item .env.example .env

# Add your API key
notepad .env
```

### "No input device found"

```powershell
# Check Windows privacy settings
# Settings → Privacy → Microphone → Allow apps to access

# List devices to verify
cargo run --release -- --list-devices
```

### "VB-CABLE not found"

1. Install VB-CABLE from https://vb-audio.com/Cable/
2. **Reboot Windows** (important!)
3. Verify in Sound Settings:
   - "CABLE Input" appears in Playback devices
   - "CABLE Output" appears in Recording devices

### "WebSocket connection failed"

- Check internet connection
- Verify API key is correct
- Ensure Gemini API is accessible from your region

### Audio quality issues

- Ensure correct sample rates in audio device properties
- Windows Sound Settings → Device Properties → Advanced → Default Format
- Recommended: 48000 Hz (DVD Quality) or 44100 Hz (CD Quality)

---

## 📚 API References

- [Gemini 3.1 Flash Live Model](https://ai.google.dev/gemini-api/docs/models/gemini-3.1-flash-live-preview)
- [Gemini Live API](https://ai.google.dev/gemini-api/docs/live-api)
- [Live API Capabilities](https://ai.google.dev/gemini-api/docs/live-api/capabilities)
- [Windows WASAPI](https://learn.microsoft.com/en-us/windows/win32/coreaudio/wasapi)
- [VB-CABLE Documentation](https://vb-audio.com/Cable/)

---

## 🔮 Future Roadmap

### v0.2.0
- Full WASAPI loopback implementation
- Per-application audio capture
- Feedback loop detection

### v0.3.0
- Tauri desktop GUI
- Visual translation feedback
- Settings panel

### v0.4.0
- Linux support (PipeWire)
- macOS support
- Cross-platform audio routing

### v1.0.0
- Translation history
- Latency optimization
- Voice selection
- Custom glossaries

---

## 📄 License

See LICENSE file in repository.

---

## 🙏 Acknowledgments

- Google Gemini AI Team
- Rust Audio Community (cpal)
- VB-Audio Software
- Contributors and testers

---

## 💬 Support

For issues, questions, or contributions:
- Open an issue on GitHub
- Check existing documentation
- Review troubleshooting section

---

**Note**: This is a proof-of-concept implementation. Production use requires additional security, error handling, and platform-specific optimizations.


---

## 🚗 Custom Virtual Audio Driver

**Status:** 🔧 In Development (Foundation Complete)

This project includes a custom Windows kernel-mode virtual audio driver to **replace VB-CABLE** with a native solution.

### Why Custom Driver?

**Problems with VB-CABLE:**
- Third-party dependency
- Manual installation required
- Not integrated with application
- Generic virtual cable, not purpose-built

**Our Solution:**
- Custom "Translator Virtual Microphone" device
- Integrated with application installer
- Purpose-built for translation use case
- No separate installation needed (eventually)

### Driver Architecture

```
┌─────────────────────────────────────────────────────────────┐
│                        USER MODE                            │
├─────────────────────────────────────────────────────────────┤
│  Rust Translator Application                                │
│    ├── Gemini Live API                                      │
│    ├── Audio Processing                                     │
│    └── Translated PCM Audio                                 │
│                  │                                          │
│                  ▼                                          │
│         Audio Bridge                                        │
└──────────────────┼──────────────────────────────────────────┘
                   │
┌──────────────────┼──────────────────────────────────────────┐
│                  │         KERNEL MODE                      │
├──────────────────┼──────────────────────────────────────────┤
│                  ▼                                          │
│    Translator Virtual Microphone Driver                     │
│         (Based on Microsoft SYSVAD)                         │
│                  │                                          │
│                  ▼                                          │
│         Windows Audio Engine                                │
│                  │                                          │
└──────────────────┼──────────────────────────────────────────┘
                   │
                   ▼
         Discord / Games / Apps

```

### Driver Development

**Documentation:**
- `driver/README.md` - Overview and getting started
- `driver/docs/SYSVAD_ARCHITECTURE.md` - Technical architecture
- `driver/docs/DEVELOPMENT_GUIDE.md` - Step-by-step build guide
- `driver/docs/AUDIO_BRIDGE.md` - User-mode ↔ driver communication

**Scripts:**
- `driver/scripts/check-environment.ps1` - Verify development setup
- `driver/scripts/build-driver.ps1` - Build the driver
- `driver/scripts/install-driver.ps1` - Install for testing
- `driver/scripts/uninstall-driver.ps1` - Clean uninstall

**Quick Start (Driver Development):**

```powershell
# 1. Check prerequisites
cd driver
.\scripts\check-environment.ps1

# 2. Build driver (requires WDK)
.\scripts\build-driver.ps1

# 3. Enable test signing (admin PowerShell, then reboot)
bcdedit /set TESTSIGNING ON
Restart-Computer

# 4. Install driver (after reboot)
.\scripts\install-driver.ps1

# 5. Verify installation
cd ..
cargo run --release -- --driver-status
```

**Requirements for Driver Development:**
- Visual Studio 2022 with C++ workload
- Windows SDK (latest)
- Windows Driver Kit (WDK) (latest, ~5-10 GB)
- Test signing enabled (development only)
- Administrator privileges

**Current Status:**
- [x] Project structure created
- [x] SYSVAD architecture documented
- [x] Development guide written
- [x] Build/install scripts ready
- [x] Driver detection in Rust app
- [ ] SYSVAD customization (in progress)
- [ ] User-mode audio bridge
- [ ] Rust FFI integration
- [ ] Testing with Discord
- [ ] Production installer

**Timeline:**
- Foundation: ✅ Complete
- Driver implementation: 🔄 2-3 weeks
- Testing and integration: 🔄 1 week
- Production release: 🔄 TBD

See `driver/README.md` for complete documentation.

---

## 🛠️ Development

### Project Structure

```
live trans/
├── src/
│   ├── main.rs              # Entry point
│   ├── config.rs            # Configuration management
│   ├── terminal.rs          # Terminal UI utilities
│   ├── audio/
│   │   ├── input.rs         # Microphone capture (cpal)
│   │   ├── output.rs        # Speaker playback (cpal)
│   │   ├── devices.rs       # Device discovery
│   │   ├── driver_detect.rs # Custom driver detection
│   │   ├── virtual_output.rs # VB-CABLE integration (temporary)
│   │   └── wasapi_loopback.rs # System audio capture (stub)
│   └── gemini/
│       ├── live.rs          # Gemini Live API client
│       ├── session.rs       # Session abstraction
│       ├── protocol.rs      # Protocol messages
│       └── transcript_only.rs # Transcript mode
│
├── driver/                  # Custom Windows audio driver
│   ├── README.md            # Driver documentation
│   ├── docs/                # Technical documentation
│   │   ├── SYSVAD_ARCHITECTURE.md
│   │   ├── DEVELOPMENT_GUIDE.md
│   │   ├── AUDIO_BRIDGE.md
│   │   └── TROUBLESHOOTING.md
│   ├── scripts/             # Build/install automation
│   │   ├── check-environment.ps1
│   │   ├── build-driver.ps1
│   │   ├── install-driver.ps1
│   │   └── uninstall-driver.ps1
│   └── TranslatorVirtualMic/ # Driver source (to be created)
│       ├── Driver/          # Kernel-mode code
│       └── UserModeBridge/  # User-mode library
│
├── Cargo.toml               # Rust dependencies
├── .env                     # Configuration (git-ignored)
├── .env.example             # Example configuration
└── README.md                # This file
```

### Building from Source

```powershell
# Clone repository
git clone <repo-url>
cd "live trans"

# Copy and configure .env
cp .env.example .env
# Edit .env with your API key

# Build
cargo build --release

# Run
cargo run --release
```

### Testing

```powershell
# Test mode (simple one-way translation)
cargo run --release

# Transcript mode (text only)
cargo run --release -- --mode transcript

# List available audio devices
cargo run --release -- --list-devices

# Check driver status
cargo run --release -- --driver-status
```

---

## 📝 License

**Rust Application:** [Your License Here]

**Custom Driver:** Based on Microsoft SYSVAD sample
- Original Copyright (c) Microsoft Corporation
- Licensed under Microsoft Sample Code License
- See `driver/LICENSE.md` for details

---

## 🙏 Acknowledgments

- **Google Gemini Team** - For the amazing Gemini Live API
- **Microsoft** - For SYSVAD virtual audio driver sample
- **Rust Community** - For excellent audio libraries (cpal, tokio, etc.)

---

## 📚 Additional Resources

- [Gemini Live API Documentation](https://ai.google.dev/api/multimodal-live)
- [Microsoft SYSVAD Sample](https://github.com/microsoft/Windows-driver-samples/tree/main/audio/sysvad)
- [Windows Driver Kit (WDK)](https://learn.microsoft.com/en-us/windows-hardware/drivers/download-the-wdk)
- [WASAPI Documentation](https://learn.microsoft.com/en-us/windows/win32/coreaudio/wasapi)

---

**Made with ❤️ using Rust and Gemini Live API**
