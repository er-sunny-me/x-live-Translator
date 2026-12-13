# Privacy Policy — Xtranslate (`x-live-Translator`)

**Effective Date:** December 2026

Xtranslate is an open-source, client-side Windows desktop voice translator powered by the Google Gemini Live API.

## 1. Data Collection by the Developer
- **Zero Developer Telemetry:** The developer of Xtranslate does **not** collect, store, sell, or have access to your voice recordings, system audio, translated transcripts, API keys, or personal data.
- **No Developer Backend:** Xtranslate has no developer-operated servers or cloud storage.

## 2. Audio & Text Processing (Third-Party API)
- **Direct Connection to Google Gemini Live API:** When you start translation, captured microphone audio and/or Windows system audio (WASAPI loopback) is streamed directly from your device over TLS (`wss://generativelanguage.googleapis.com`) to Google's Gemini Live API using **your own configured Gemini API key**.
- **Usage Terms:** Data sent to the Gemini Live API is governed by Google's Gemini API Terms of Service and Privacy Policy.

## 3. Microphone & System Audio Permissions
- **Microphone Access:** Active only in User to Target and Two-way modes. The local noise filter can pass background sounds along with speech. Setting the threshold to zero bypasses noise filtering. With echo protection on, short audio references (up to three seconds of downsampled audio per source) are kept in memory for local echo comparison during a session. They are not written to app logs. The app also discards microphone frames during local translation playback and for 320 ms afterwards, and during virtual mic playback and for 650 ms afterwards. Protected virtual output compares recent caption text in memory to suppress repeated replies.
- **System Audio Loopback:** Used solely to capture incoming audio from the selected Windows playback device in Target to User and Two-way modes.
- **No Background Recording:** Audio capture only runs while you explicitly click **START TRANSLATION** and stops immediately when you click **STOP TRANSLATION** or close the application.

## 4. Local Storage
- Your settings (language preferences, selected audio devices, prompts, and your Gemini API key) and diagnostic logs are stored locally on your machine under `%APPDATA%\x-live-Translator`.
- Windows protects the API key with DPAPI for the current user when you save or start translation. Older plaintext keys migrate on the next save. Captions appear in the UI and attached interactive terminal, and are excluded from app log files. Earlier versions may have left transcripts in AppData and in the working directory under `logs`.
- You may delete this folder at any time to remove all locally saved configuration and logs.

## 5. Contact
For questions or privacy concerns, please open an issue on the project repository.
