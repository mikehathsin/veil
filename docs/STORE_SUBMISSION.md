# Microsoft Store Submission Guide (MSIX)

Veil packages as a pure **MSIX (`runFullTrust`)** desktop application. Once your Microsoft Partner Center submission passes certification, Microsoft re-signs the `.msix` with a Microsoft-trusted Store certificate so users get **0 SmartScreen warnings**, automatic Store updates, and **Miguel Padrino** as the verified Publisher Display Name at **\$0 cost** for Individual accounts.

## 1. Create a Free Individual Partner Center Account

1. Sign up at [Microsoft Partner Center](https://partner.microsoft.com/dashboard) using an **Individual** developer account (zero registration fee; verified via government photo ID + mobile selfie).
2. Set your **Publisher Display Name** to your personal name (e.g., `Miguel Padrino`) during registration.
3. Reserve the app name **Veil** under **Apps and games -> New product -> MSIX or PWA app**.

## 2. Copy Your Package Identity Values

In Partner Center under **Product Management -> Product identity**, copy:

- **Package/Identity/Name** (e.g., `12345MiguelPadrino.Veil`)
- **Package/Identity/Publisher** (looks like `CN=XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX`)
- **Package/Properties/PublisherDisplayName** (e.g., `Miguel Padrino`)

## 3. Build the Store-Ready `.msix`

### Option A — Automated via GitHub Actions (`release.yml`)

In your GitHub repository **Settings -> Secrets and variables -> Actions -> Variables**, add:

- `MSIX_IDENTITY_NAME` = `<Package/Identity/Name>`
- `MSIX_PUBLISHER` = `<Package/Identity/Publisher>`
- `MSIX_PUBLISHER_DISPLAY_NAME` = `Miguel Padrino`

Every tagged release (`v*`) will then output an unsigned `.msix` workflow artifact named `veil-store-msix` (ready to upload directly to Partner Center) alongside the portable `veil.exe` and SLSA attestation on the GitHub Release.

### Option B — Local Build (PowerShell)

```powershell
cargo build --locked --release
pwsh -NoProfile -File .\scripts\build-msix.ps1 `
  -IdentityName "<Package/Identity/Name>" `
  -Publisher "<Package/Identity/Publisher>" `
  -PublisherDisplayName "Miguel Padrino"
```

This creates `dist\veil-<version>-x64.msix`. Do **not** upload a `-SelfSign` build to Partner Center; Partner Center signs MSIX uploads automatically with Microsoft's Store certificate. To test sideloading locally before submission, pass `-SelfSign` and install the generated test certificate into `LocalMachine\TrustedPeople`.

## 4. Partner Center Submission Answers

### `runFullTrust` Capability Justification

Paste this when Partner Center asks why Veil declares `runFullTrust`:

> Veil is a lightweight native Win32 live wallpaper engine. It requires `runFullTrust` strictly to: (1) attach a borderless hardware-decoded DirectComposition swapchain window behind desktop icons inside Windows `Progman` / `WorkerW` via `FindWindowExW` and `SetParent`, (2) listen for maximized/fullscreen foreground window events (`SetWinEventHook`) so playback pauses and releases the video decoder when obscured, and (3) allow users to select local video files via the standard Windows file picker. Veil performs zero network requests, collects no telemetry, and runs no elevated/admin operations.

### Privacy & Capabilities Notes

- **Network / Telemetry:** None. Veil operates 100% offline on local video files (`%APPDATA%\veil\config.json`).
- **Start with Windows (`StartupTask`):** Packaged MSIX builds automatically switch the system tray **Start with Windows** toggle from `HKCU\...\Run` to `Windows.ApplicationModel.StartupTask` (`TaskId="VeilStartup"`), compliant with Store Policy 10.1.
