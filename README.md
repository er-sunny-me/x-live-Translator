# Xtranslate (`x-live-Translator`)

A **lightweight, real-time voice & live-caption translator** for Windows built in Rust and powered by the **Gemini Live API**.

Incoming translation, local playback and captions work with standard Windows audio devices. VB-CABLE is optional for sending translated speech to another app.

## Xprovider early access and support

**Xprovider is in testing.** It's Xtranslate’s official service for translation without a personal API key. Select **Register on Discord** on the home screen or in **Settings → API**. Join the [Xtranslate Discord server](https://discord.gg/XGafFDsdKb) and ask the team for early access. Registration happens on Discord. The **Start translation** button in this build still uses Gemini Live and requires your own Gemini key.

For real-time voice support, join the same Discord server. You can also [email support](mailto:er.sunnny.me@gmail.com). **Settings → More** includes both addresses and copy buttons. Email support opens a draft in your mail app. Leave API keys, sign-in codes and private conversations out of support requests.

---

## Welcome and sign-in

Choose **Continue as guest** to open the translator directly. Clear **Remember me on this PC** for a session that ends on exit. The **Guest** or **Account** menu lets you sign in later, leave guest mode, or sign out. Stop translation before changing accounts. **Settings → More → Quick tour** is available anytime.

Google, GitHub and Microsoft sign-in are optional. A provider marked **Set up** has no client ID in this installation. Select it for setup help and use **Check again** after updating the local configuration. Sign-in identifies a local profile. All profiles on the current Windows account share translation settings and the Gemini key. Live translation needs a separate Gemini key, even if you used Google sign-in.

### Configuring providers for development and distribution

Copy the blank `.env.example` template to `%APPDATA%\x-live-Translator\.env` for local testing. A Cargo checkout also reads the project `.env`. Environment variables override files. Keep credentials out of the repository and the Store package. The default callback is `http://127.0.0.1:54321/callback`. Configure the same callback in the provider registration when required.

| Provider | Runtime client ID | Publisher build variable for the public client ID | Application flow |
| --- | --- | --- | --- |
| [Google](https://developers.google.com/identity/protocols/oauth2/native-app) | GOOGLE_CLIENT_ID | XTRANSLATE_GOOGLE_CLIENT_ID | Desktop browser with PKCE |
| [GitHub](https://docs.github.com/en/apps/oauth-apps/building-oauth-apps/authorizing-oauth-apps) | GITHUB_CLIENT_ID | XTRANSLATE_GITHUB_CLIENT_ID | Enable device flow. Copy the displayed code and select Open GitHub. |
| [Microsoft](https://learn.microsoft.com/en-us/entra/identity-platform/reply-url) | MICROSOFT_CLIENT_ID | XTRANSLATE_MICROSOFT_CLIENT_ID | Desktop public client with PKCE and Microsoft Graph User.Read |

Set the public build variables before building a distribution and test each provider with the registered client. Optional local secret fields are for development only. Never distribute a confidential client secret. Provider registration, access policies and consent are separate from Microsoft Store packaging.

## Using Xtranslate

- Choose **Listen**, **Two-way** or **Speak**. Filter live captions with **All**, **Incoming** or **Outgoing**. Click text to copy a caption. **Clear** removes the visible and filtered history in both windows.
- Select **Try offline demo** to see sample captions before entering a key. On narrow windows the captions appear below the controls.

- Open **Pop-up** to see the same live captions over another app. Drag the title to move it. Use **Pin**, **Mini**, **Box**, the opacity slider and **All / IN / OUT** to control the overlay. Closing the overlay leaves translation running. Stop from either window.
- **Settings → More → Demo preview** shows a fixed, offline English and Hindi conversation. It never opens a mic or sends audio. Starting a live session removes demo captions.
- Choose one of 83 language and locale entries, swap directions, or enter a custom language code. The selected Gemini model determines actual voice and translation support. Both panels use Windows fonts and advanced text shaping for complex scripts. Some Windows installations need supplemental fonts for particular languages.
- Save settings to keep language, routing and pop-up preferences. If reading the settings fails, retry or choose **Back up and recover settings**. Recovery copies the existing file before replacing it. Protect the backup as you would the original.
- Incoming speech uses WASAPI loopback. A disconnected system capture shows **Waiting for system audio** until recording starts. The microphone and speakers prefer physical devices. Stop before changing devices.
- Settings and diagnostic logs live in `%APPDATA%\x-live-Translator`. Read [PRIVACY.md](PRIVACY.md) before using live translation.

## Requirements

- **Windows 10 / 11** (64-bit)
- **Rust** (`stable` toolchain via [rustup.rs](https://rustup.rs/)) to build from source
- **Gemini API Key** from [Google AI Studio](https://aistudio.google.com/) for Gemini Live. The offline demo and Xprovider registration work without one.

---

## Quick Start

1. **Build and run:**
   ```powershell
   cargo build --release
   cargo run --release
   ```
2. Enter your Gemini API key in **Settings → API**, click **Save settings**, then set **My Language** and **Target Language** (for example, `hi` and `en`).
3. Choose a direction and click **START TRANSLATION**. Wait for **Ready**. Stop before changing direction.

| Direction | Input | Translation |
| --- | --- | --- |
| Listen, Target → User (default) | Windows system audio only | My language, speakers and captions |
| Speak, User → Target | Microphone only | Target language, captions and selected audio output |
| Two-way | Both inputs | Both translations |

**Hear my translation on speakers / headphones** is on by default. When you enable call audio, only VB-CABLE receives your translated voice. Turn off both options for outgoing captions only.

**Echo protection** is enabled by default. With call audio enabled, the app pauses microphone input during outgoing playback and for 650 ms afterwards. Local speaker playback pauses the mic for its duration plus 320 ms. Wait for **Ready** before speaking again. Speech during a pause is lost. You can disable this protection when using isolated devices.

With echo protection and call audio enabled, each short outgoing translation is buffered before playback. Long replies normally start after 1.5 seconds of generated audio. The app checks for a returned phrase or identical input and translation within six seconds of the previous reply or repeat. An intentional repeat may also be skipped. Incoming playback in this mode buffers up to 900 ms and can start earlier when the reply is complete and the app tries to subtract the rendered voice from the system mix so overlapping call audio survives. Other modes use a 160 ms buffer. Distortion, packet loss and overlapping speech can still cause repeats or missing words.

Under **Settings → Audio**, adjust **Mic noise threshold** if room noise triggers captions or quiet speech is missed. Zero disables the local noise threshold. The default filter keeps up to 240 ms around speech onset and 800 ms after speech.

---

## Voices and models

Stop translation before opening **Settings**. In **Voices**, select a preset separately for **Target to User** (the translation you hear) and **User to Target** (your translated microphone). The **Change** shortcut opens the same page. **Model default** leaves voice selection to Gemini. Swapping languages keeps each voice with its direction.

Selecting any of the 30 named voices plays a short Google reference sample on the local playback device. Use **Stop** or **Preview** to stop or replay it. Clear **Play a sample when I select a voice** for manual previews. The first play of each preset needs internet access. Samples stay in memory until the app closes. Preview uses no Gemini key, microphone or VB-CABLE. Model default and automatic speaker matching have no fixed sample. Actual translated speech varies by language and model.

Under **Settings → API**, choose a shared Gemini Live audio model. **Target to User** and **User to Target** can each inherit that choice or select a different model. **Custom ID** accepts a Live audio ID with or without the `models/` prefix. **Save settings** persists changes. **Back** keeps edits in memory and **Start** also saves them.

**Refresh models** asks Google's [model list](https://ai.google.dev/api/models) for candidates with bidirectional audio support using your key. It sends no audio, preserves your selections and keeps the list in memory. A listed model can still have quota, access or language restrictions. If the request fails, existing choices stay available. The app never switches to a different model automatically.

| Model family | Behaviour |
| --- | --- |
| 3.1 Flash Live Preview | Existing default for translation with custom prompts and presets |
| 4 Live, 3.8 Live, 3.8 Live Extended Thinking | General Live audio. Extended Thinking uses the low setting to limit latency |
| 2.5 Flash Native Audio | Latest, December 2025 and September 2025 variants |
| 4 Live Translate | Continuous speech translation, optional preset voice, or speaker matching by default |
| 3.5 Live Translate Preview | Continuous translation with automatic voice matching. Preset voice and custom prompt preferences are retained for other models |

[Live Translate](https://ai.google.dev/gemini-api/docs/live-api/live-translate) models suppress speech already in the target language. The app briefly streams silence after speech to finish the last words. Live audio can incur charges. Check the target language before starting. Use a general [Live model](https://ai.google.dev/gemini-api/docs/live-api/capabilities) for prompt-based language selection.

**Audio** contains call routing, echo protection and device selection. **Captions** controls the floating panel. **More** contains the demo, tour, translation prompts and diagnostic paths.

## Sending translated speech to Discord

1. Choose **User → Target** or **Two-way**. In **Settings → Audio**, enable **Send my translated voice to the call via VB-CABLE**. This setting is off by default.
2. Xtranslate finds the playback endpoint automatically, preferring **CABLE Input** or **Speakers (VB-Audio Virtual Cable)** over the 16-channel endpoint. Keep your physical mic and headphones selected in Xtranslate.
3. In Discord, choose **CABLE Output (VB-Audio Virtual Cable)** for input and your headphones for output. Turn off mic monitoring to prevent feedback. Windows defaults can stay unchanged.
4. If either cable endpoint is missing or playback fails to open, outgoing captions remain available. Stop translation, check [VB-CABLE](https://vb-audio.com/Cable/) and use **Refresh audio** before restarting. The app does not install drivers or change Discord settings.

Target → User leaves the call route off even if you enabled it in another mode. For incoming audio, choose **Default** under system audio to use process capture. Selecting a specific playback device overrides the process selection.

## Building and testing

Run `cargo test --locked`, `cargo fmt --check` and `cargo clippy --locked --all-targets -- -D warnings`. With all calls disconnected and VB-CABLE installed, run `cargo test --release --locked check_vbcable_signal -- --ignored --nocapture` for a four-second noise probe. It checks the local cable for gaps and repeated or missing audio.

For Store screenshots run `cargo run --locked --features store-capture -- --store-capture`. The read-only fixture renders five PNGs under `target/Store-1.0.1.0/Screenshots`. It uses sample settings, an offline conversation, and a placeholder for the configured button state. The normal release build excludes this feature.

The main binary contains the live overlay. The original separate pop-up project is an offline prototype.

## Windows packaging

For a 64-bit MSI, use the x64 MSVC Rust toolchain and [WiX 3.14.1 binaries](https://github.com/wixtoolset/wix3/releases/tag/wix3141rtm). Extract the tools to `target\wix-3.14.1` or pass the folder to `.\Build-Msi.ps1 -WixBin <folder>`. Run `.\Build-Msi.ps1` to build the release EXE, validated MSI and SHA-256 checksum under `target\msi`. Use `-SkipCargoBuild -BinDir <dir>` to package a prebuilt or signed executable. The machine-wide installer adds a Start menu shortcut. Adding the bin folder to PATH is optional. The MSI contains no drivers, credentials or voice samples.

Run `.\Build-StorePackage.ps1 -LayoutTest` with the Windows SDK to validate the package layout. This produces a local unsigned test package. For a Microsoft Store build, supply your own Partner Center identity, publisher and publisher display name using `-IdentityName`, `-Publisher` and `-PublisherDisplayName`. Also pass `-DisplayName` and `-Version` when different from `Cargo.toml`. Microsoft Store `.msix` packages are uploaded unsigned to Partner Center, where Microsoft applies its Store signature. Review the app name, privacy policy, full-trust capability and certification requirements before submitting. This script does not submit anything.

## Code signing

Free code signing for official Windows release executables and MSI installers is provided by [SignPath.io](https://signpath.io/), certificate by [SignPath Foundation](https://signpath.org/), via [`.github/workflows/release-sign.yml`](.github/workflows/release-sign.yml). See [CODE_SIGNING.md](CODE_SIGNING.md) for the code signing policy and CI setup variables.

## Privacy

See [PRIVACY.md](PRIVACY.md). Audio and text are streamed directly to Google's Gemini Live API using your own API key and are never collected or stored by the developer.

## License

Licensed under the [MIT License](LICENSE).
