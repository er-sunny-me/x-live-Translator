# Xtranslate x64 driver signing

The app and virtual audio driver have separate releases. Publishing the MSIX does not sign the driver. A successful Authenticode check alone does not establish that Windows will load a kernel driver.

## Current build

The repository contains a developer test package for XLiveTranslatorVAD 20.3.39.94. Windows reported Code 52 after reboot on the development PC. Keep Windows signing enforcement enabled. Local captions and playback are available without a virtual microphone.

## Hardware submission

1. Run `.\driver\New-SubmissionCab.ps1` at the project root. The script copies the INF, SYS, matching release PDB and catalog under one XLiveVAD directory, builds an unsigned container, extracts it and checks the four hashes. Supply `-Pdb` for another build location. Use only a PDB from the exact driver build.
2. Treat `target\driver-submission\XLiveVAD-x64.cab` as private developer material. Symbols can contain build paths and internal names. Do not distribute the CAB with the application.
3. For a test submission, follow [Microsoft's attestation signing guide](https://learn.microsoft.com/en-us/windows-hardware/drivers/dashboard/code-signing-attestation). Enroll in the Windows Hardware Developer Program and sign the submission with your registered certificate as required by the dashboard. The prepared CAB is unsigned. No submission has been made.
4. For production certification and retail Windows Update distribution, use [WHCP and HLK](https://learn.microsoft.com/en-us/windows-hardware/drivers/dashboard/driver-signing-offerings). The test CAB alone cannot replace hardware testing or an HLK submission.
5. Extract Microsoft's returned package separately. From the project root run `.\driver\install_test_driver.ps1 -DriverDir "D:\path-to-returned-package" -VerifyOnly` using Windows SDK SignTool. Supply `-SignTool` if needed. Despite its historical name the script now rejects the local test catalog. It does not change certificate stores or boot settings.
6. After verification use the same command without `-VerifyOnly` in an elevated PowerShell window. Follow any Windows restart prompt. Confirm Device Manager shows the new driver running after restart. Refresh audio in Xtranslate and verify both endpoints.
7. With calls disconnected, select Xtranslate virtual output, save settings and run `cargo test --release --locked check_virtual_mic_signal -- --ignored --nocapture`. This plays a brief local noise signal into the virtual device. Verify Discord separately before releasing the driver.