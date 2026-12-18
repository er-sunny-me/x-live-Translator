# Xtranslate (`x-live-Translator`)

**🌐 Website: [nexusbot.in](https://nexusbot.in/)**

A **lightweight, real-time voice & live-caption translator** for Windows built in Rust and powered by the **Gemini Live API**.

Works **out of the box in Zero-Driver Mode**—no Voicemeeter, VB-CABLE, or external audio mixers required.

---

## Features

- **Zero-Driver Default Mode (Ready on First Launch)**:
  - **System Audio Capture (Native WASAPI Loopback)**: Automatically captures your active Windows playback device and recovers gracefully if your default output device changes.
  - **Default Microphone Capture**: Captures your Windows default microphone with zero manual audio routing.
  - **Live Captions + Non-Blocking Speaker Playback**: Displays real-time `[IN]` and `[OUT]` translations in the UI while playing incoming translated speech to your speakers/headphones (with automatic barge-in queue flushing and temporary loopback suppression during playback).
- **Optional Virtual Mic Mode (For Discord / Meet / Games)**:
  - Disabled by default in Settings.
  - Includes a modular `virtual_driver_manager` that detects an installed virtual microphone driver (e.g., a signed SysVAD driver) and provides a one-click UAC-elevated **Install Virtual Mic Driver** button (`pnputil /add-driver ... /install`) when a signed `.inf`/`.sys` bundle is placed in `driver/`.
- **Microsoft Store (MSIX) Ready**:
  - Stores settings and logs exclusively in `%APPDATA%\x-live-Translator` (never writes to the read-only installation folder).
  - Includes [AppxManifest.xml](AppxManifest.xml) and [PRIVACY.md](PRIVACY.md).

---

## Requirements

- **Windows 10 / 11** (64-bit)
- **Rust** (`stable` toolchain via [rustup.rs](https://rustup.rs/)) to build from source
- **Gemini API Key** from [Google AI Studio](https://aistudio.google.com/)

---

## Quick Start

1. **Build and run:**
   ```powershell
   cargo build --release
   cargo run --release
   ```
2. Enter your Gemini API key and set **My Language** and **Target Language** (for example, `hi` and `en`).
3. Choose a direction and click **START TRANSLATION**. Wait for **Ready**. Stop before changing direction.

| Direction | Input | Translation |
| --- | --- | --- |
| Target → User | Windows system audio only | My language, speakers and captions |
| User → Target | Microphone only | Target language, captions and selected audio output |
| Two-way (default) | Both inputs | Both translations |

**Hear my translation on speakers / headphones** is on by default. Virtual Mic routing sends your translated voice to the virtual device instead of local speakers.

**Echo protection** is enabled by default. With a virtual mic, the app pauses microphone input during outgoing playback and for 650 ms afterwards. Local speaker playback pauses the mic for its duration plus 320 ms. Wait for **Ready** before speaking again. Speech during a pause is lost. You can disable this protection when using isolated devices.

In protected Virtual Mic mode, each short outgoing translation is buffered before playback. Long replies normally start after 1.5 seconds of generated audio. The app checks for a returned phrase or identical input and translation within six seconds of the previous reply or repeat. An intentional repeat may also be skipped. Incoming playback buffers up to 360 ms and the app tries to subtract the rendered voice from the system mix so overlapping call audio survives. Other modes use a 160 ms buffer. Distortion, packet loss and overlapping speech can still cause repeats or missing words.

Under **Settings & Audio Routing**, adjust **Mic noise threshold** if room noise triggers captions or quiet speech is missed. Zero disables the local noise threshold. The default filter keeps up to 240 ms around speech onset and 800 ms after speech.

---

## Optional: Virtual Mic Mode (Discord / Meet / Games)

If you want to send your translated voice into another app's microphone input:

1. Place your signed virtual microphone driver files (`.inf` and `.sys`) in a `driver\` folder next to `xtranslate.exe`.
2. Open **Settings & Audio Routing** in Xtranslate and click **Install Virtual Mic Driver** (triggers standard Windows UAC prompt).
3. Enable **Send my translation to a virtual mic instead of speakers** and select the virtual mic output (or leave on `Auto`).
4. In Discord / Google Meet / game settings, select the installed virtual microphone as your Input Device. Choose physical headphones for output. End any mic test or input monitoring before starting Two-way mode so the returned test audio does not become new input.

---

## Packaging for Microsoft Store (MSIX)

1. Build the release binary:
   ```powershell
   cargo build --release
   ```
2. Create a staging folder containing:
   - `target\release\xtranslate.exe`
   - `AppxManifest.xml` (updated with your Partner Center `Identity` `Name` and `Publisher`)
   - `Assets\` (`StoreLogo.png`, `Square44x44Logo.png`, `Square150x150Logo.png`, `Wide310x150Logo.png`)
   - Optional `driver\` folder (if bundling a signed virtual mic driver)
3. Package and sign with Windows SDK tools (`makeappx.exe` and `signtool.exe`).

---

## Privacy

See [PRIVACY.md](PRIVACY.md). Audio and text are streamed directly to Google's Gemini Live API using your own API key and are never collected or stored by the developer.
