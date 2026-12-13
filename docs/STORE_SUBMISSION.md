# Microsoft Store Submission Guide (MSIX)

**Reserved Product Name:** `Veil Live Wallpaper`  
**Store ID:** `9PPDXZKHJGNN`  
**Live Store URL:** https://apps.microsoft.com/detail/9PPDXZKHJGNN  
**Package/Identity/Name:** `MiguelPadrino.VeilLiveWallpaper`  
**Package/Identity/Publisher:** `CN=CCE6967C-F9D4-4823-9D40-F3AA51C09A1D`  
**Publisher Display Name:** `Miguel Padrino`  
**Package Family Name (PFN):** `MiguelPadrino.VeilLiveWallpaper_wq9278293spd4`

Veil packages as a pure **MSIX (`runFullTrust`)** desktop application. Microsoft re-signs the `.msix` upon Store ingestion with a Microsoft-trusted certificate so users install with **0 SmartScreen warnings** and automatic Store updates.

## Build the Store-Ready `.msix`

### Local Build (PowerShell)

The verified Partner Center identity values are configured as defaults in [scripts/build-msix.ps1](../scripts/build-msix.ps1):

```powershell
cargo build --locked --release
pwsh -NoProfile -File .\scripts\build-msix.ps1
```

Output: `dist\veil-<version>-x64.msix` (unsigned — **required** for Partner Center; do not pass `-SelfSign` for Store uploads).

### Automated via GitHub Actions

Every tagged release (`v*`) in `.github/workflows/release.yml` automatically builds the Store-ready `.msix` artifact (`veil-store-msix`) alongside the portable `veil.exe` and SLSA build provenance attestation.

## Partner Center Submission Answers

### Store Listing Copy

- **Short description:**
  > Ultra-lightweight native Windows 11/10 live wallpaper engine (4.27 MB hibernated).

- **Description:**
  > Veil Live Wallpaper plays hardware-decoded 4K video wallpapers on Windows 10 and Windows 11 directly behind desktop icons without browsers, Unity runtimes, or heavy background overhead.
  >
  > Built in native Rust on Win32, Windows Media Foundation (NV12), Direct3D 11 Video Processor, and DirectComposition, Veil keeps video frames in GPU memory from decode to presentation and pauses automatically after 3 seconds whenever a maximized or fullscreen window covers the monitor—releasing the video decoder and trimming memory down to ~4.3 MB Working Set and 0% GPU.
  >
  > Right-click the emerald ring tray icon to pick any local video (.mp4, .mkv, .mov, .wmv), switch scaling modes (Cover, Contain, Fill), choose target monitor, pause on battery, or toggle Start with Windows.

- **Product features:**
  - Zero-copy hardware NVDEC / DXVA video pipeline (`IMFSourceReader` -> `ID3D11VideoProcessor` -> `DirectComposition`)
  - Auto-hibernation after 3s behind maximized or fullscreen windows (~4.27 MB RAM, 0% GPU)
  - Event-driven desktop occlusion detection (`SetWinEventHook`) with zero idle polling
  - Windows 11 Raised Desktop (`Progman`) and classic `WorkerW` support with Explorer restart recovery
  - Per-monitor DPI aware tray app with Cover, Contain, and Fill scaling modes

- **Search terms:** `live wallpaper`, `video wallpaper`, `4k wallpaper`, `lightweight wallpaper`, `animated wallpaper`, `rust`, `desktop background`

- **Support URL:** `https://veil.miguelpadrino.com`
- **Privacy Policy URL:** `https://veil.miguelpadrino.com/privacy`

### `runFullTrust` Capability Justification

Paste this when Partner Center asks why Veil declares `runFullTrust`:

> Veil is a lightweight native Win32 live wallpaper engine. It requires `runFullTrust` strictly to: (1) attach a borderless hardware-decoded DirectComposition swapchain window behind desktop icons inside Windows `Progman` / `WorkerW` via `FindWindowExW` and `SetParent`, (2) listen for maximized/fullscreen foreground window events (`SetWinEventHook`) so playback pauses and releases the video decoder when obscured, and (3) allow users to select local video files via the standard Windows file picker. Veil performs zero network requests, collects no telemetry, and runs no elevated/admin operations.

### Privacy & Capabilities Notes

- **Network / Telemetry:** None. Veil operates 100% offline on local video files (`%APPDATA%\veil\config.json`).
- **Start with Windows (`StartupTask`):** Packaged MSIX builds automatically use `Windows.ApplicationModel.StartupTask` (`TaskId="VeilStartup"`) for the tray **Start with Windows** toggle, compliant with Store Policy 10.1.
