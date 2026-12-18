# Privacy Policy — Xtranslate (`x-live-Translator`)

**Effective Date:** December 2026

Xtranslate is an open-source, client-side Windows desktop voice translator powered by the Google Gemini Live API.

## 1. Data Collection by the Developer
- **Zero Developer Telemetry:** The developer of Xtranslate does **not** collect, store, sell, or have access to your voice recordings, system audio, translated transcripts, API keys, or personal data.
- **No Developer Backend:** Xtranslate has no developer-operated servers or cloud storage.

## 2. Audio & Text Processing (Third-Party API)
- **Direct Connection to Google Gemini Live API:** When you start translation, captured microphone audio and/or Windows system audio (WASAPI loopback) is streamed directly from your device over TLS (`wss://generativelanguage.googleapis.com`) to Google's Gemini Live API using **your own configured Gemini API key**.
- **Usage Terms:** Data sent to the Gemini Live API is governed by Google's Gemini API Terms of Service and Privacy Policy.

Voice previews fetch the selected preset's public WAV sample from Google's www.gstatic.com host. Google receives the preset name and standard network request information such as your IP address. Preview requests use no Gemini API key or captured audio. The app caches the samples in memory. Turn off **Play a sample when I select a voice** in Settings → Voices to request samples only when pressing **Preview**.

Choosing **Refresh models** sends your key to the Google Gemini model listing endpoint without opening any audio stream. The resulting list stays in memory. During translation, dedicated Live Translate models may reproduce the speaker’s vocal characteristics. Choose a preset with 4 Live Translate or use a general Live model for a fixed voice.

### Optional account sign-in

Guest mode opens the translator without contacting an identity provider. If you choose Google, GitHub or Microsoft, the app uses your browser and the selected provider's APIs to request profile information. The provider receives the sign-in request and standard connection information. GitHub device sign-in shows a short code that you can copy to the clipboard. Browser sign-in may use a temporary local callback on 127.0.0.1.

When **Remember me on this PC** is selected, the app stores your profile in `auth_session.json` in its app data folder. The profile can contain an identifier, display name, email, avatar URL and expiry time. Windows DPAPI protects saved provider tokens for your Windows user. Unchecking this option keeps the next session in memory only. Sign-out removes the saved local profile and clears the caption history. It leaves your provider's browser session, Gemini key and translation settings in place. Guest and signed-in profiles share the same translation settings under one Windows user.

## 3. Microphone & System Audio Permissions
- **Microphone Access:** Active only in Speak (User to Target) and Two-way modes. The local noise filter can pass background sounds along with speech. Setting the threshold to zero bypasses noise filtering. With echo protection on, short audio references (up to three seconds of downsampled audio per source) are kept in memory for local echo comparison during a session. They are not written to app logs. The app also discards microphone frames during local translation playback and for 320 ms afterwards, and during VB-CABLE playback and for 650 ms afterwards. Protected call audio compares recent caption text in memory to suppress repeated replies.
- **System Audio Loopback:** Used solely to capture incoming audio in Listen (Target to User) and Two-way modes. Capture can use a selected process, system audio excluding Xtranslate, or a specific playback device.
- **Optional call audio** sends translated microphone speech to VB-CABLE in Speak (User to Target) and Two-way modes when enabled. Apps using CABLE Output as a microphone can receive that speech.
- **No Background Recording:** Audio capture only runs while you explicitly click **START TRANSLATION** and stops immediately when you click **STOP TRANSLATION** or close the application.

## 4. Local Storage
- Your settings (language preferences, selected audio devices, prompts, and your Gemini API key) and diagnostic logs are stored locally on your machine under `%APPDATA%\x-live-Translator`.
- Windows protects the API key with DPAPI for the current user when you save or start translation. Older plaintext keys migrate on the next save. Captions appear in the main UI, optional floating panel and attached interactive terminal, and are excluded from app log files. Earlier versions may have left transcripts in AppData and in the working directory under `logs`.
- The optional floating panel can be visible over other windows and in screen shares. Clicking caption text copies it to the Windows clipboard. Demo Preview uses local samples. Recovery creates a backup of unreadable settings in the same directory. A legacy backup may contain a plaintext key.
- You may delete this folder at any time to remove all locally saved configuration and logs.

## 5. Contact
For support or privacy questions, email [er.sunnny.me@gmail.com](mailto:er.sunnny.me@gmail.com). The email link opens a draft with a subject only. You decide what to include and when to send it.

The [Xtranslate Discord server](https://discord.gg/XGafFDsdKb) offers voice support and Xprovider early-access registration. Following either Discord link opens the same invite. You choose whether to join and what to share on Discord. Xtranslate does not attach your audio, captions, credentials or diagnostic logs to these links. Please keep keys and private conversations out of support requests.
