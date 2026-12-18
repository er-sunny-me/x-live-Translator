# Updates — how to push a new version

Backup / recovery mail (noted 18 Dec 2026, at the owner's request):
**er.sunnny.me@gmail.com** — backup contact for the GitHub and Microsoft
Partner Center accounts. Never put passwords or tokens in this repo.

## Two update channels

1. **Microsoft Store users** — the Store auto-updates the MSIX. GitHub cannot
   push an update into the Store listing; a new Store version still needs a
   new submission in Partner Center (product `9P984XHWN4FH`).
2. **Direct-download users (GitHub)** — the app checks GitHub Releases on
   start (`src/updater.rs`, notify-first: it shows an "Update available"
   banner and opens the release page; it never silently replaces the exe).

## Push a new direct-download release (the easy way)

```powershell
# 1. Bump the version in Cargo.toml (e.g. 0.1.1 -> 0.1.2).
#    Keep AppxManifest.xml Identity Version in sync for Store builds
#    (0.1.2 -> 0.1.2.0).
# 2. Commit, then tag and push:
git tag v0.1.2
git push origin x-live-Translator --tags
```

GitHub Actions (`.github/workflows/release.yml`) then builds
`xtranslate.exe` on Windows and publishes a GitHub Release with
`xtranslate-v0.1.2.exe` plus its `.sha256` checksum. Installed direct copies
see the update banner on their next start.

## Push a new Store version

Build the MSIX (`.github/workflows/msix.yml` or locally), then Partner
Center -> Xtranslate -> new submission -> upload the new MSIX. That manual
submission step remains; GitHub Actions does not submit to the Store.
