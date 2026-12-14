# Code Signing Policy

This project (**Xtranslate / x-live-Translator**) provides signed Windows installers and executables to protect users from tampering and Windows SmartScreen warnings.

Free code signing provided by [SignPath.io](https://signpath.io/), certificate by [SignPath Foundation](https://signpath.org/).

## Team & Roles

| Role | GitHub Account / Scope |
| --- | --- |
| Authors & Maintainers | [@er-sunny-me](https://github.com/er-sunny-me) and repository contributors |
| Reviewers | Repository maintainers (`@er-sunny-me`) |
| Approvers | Project owner (`@er-sunny-me`) |

## Build & Signing Guarantees

1. **Automated Reproducible CI Builds:** Release binaries (`xtranslate.exe`) and Windows installers (`Xtranslate-<version>-x64.msi`) are built cleanly on GitHub-hosted Windows runners (`windows-latest`) from committed source via [`.github/workflows/release-sign.yml`](.github/workflows/release-sign.yml) with `--locked` dependencies.
2. **Two-Stage Authenticode Signing:**
   - First, the compiled `xtranslate.exe` executable is submitted to SignPath (`unsigned-exe` -> signed `xtranslate.exe`).
   - Next, the WiX Windows Installer (`Xtranslate-<version>-x64.msi`) packages that signed `xtranslate.exe`, and the `.msi` itself is submitted to SignPath (`unsigned-msi` -> signed `.msi`).
   - Only binaries built from this repository's open-source Rust code are signed; third-party drivers or external installers (such as VB-CABLE) are never included or signed.
3. **Microsoft Store (MSIX) Packages:** Microsoft Store `.msix` packages (`Build-StorePackage.ps1`) are uploaded unsigned to Microsoft Partner Center, where Microsoft applies its own Store signature upon certification.
4. **Privacy Policy:** User data handling is documented in [PRIVACY.md](PRIVACY.md). The application sends only live audio/text directly to the user's configured Google Gemini Live API endpoint and stores no telemetry on developer servers.
5. **License:** Source code is licensed under the OSI-approved [MIT License](LICENSE).
