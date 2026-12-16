# Veil — Native Rust Windows Live Wallpaper Engine

Ultra-lightweight, zero-copy live wallpaper engine for Windows 11 (24H2/25H2 Raised Desktop) and Windows 10, built in Rust directly on Win32, Media Foundation, Direct3D 11 Video Processor, and DirectComposition.

**Microsoft Store:** [Veil Live Wallpaper](https://apps.microsoft.com/detail/9PPDXZKHJGNN) · **Website:** https://veil.miguelpadrino.com

## Architecture

```
Video File (.mp4/.mkv/.mov/.wmv)
  │
  ▼  IMFSourceReader (NVDEC HW Decode, Video-Only, NV12 GPU Texture)
IMFDXGIBuffer -> ID3D11Texture2D (zero CPU pixel readback)
  │
  ▼  ID3D11VideoProcessor (BT.709->RGB Full Range, Aspect Crop/Scale)
IDXGISwapChain1 (2-Buffer FLIP_DISCARD, BGRA8)
  │
  ▼  IDCompositionDevice + IDCompositionVisual
WallpaperWindow (WS_CHILD | WS_EX_LAYERED)
  └── Parented inside Raised Progman (between SHELLDLL_DefView & WorkerW)
```

### Key Architectural Pillars
- **Windows 11 24H2/25H2 Raised Desktop Support:** Embeds the Windows 10/11 `<compatibility>` manifest (`veil.exe.manifest`) and inserts `VeilWallpaperClass` directly inside `Progman` between `SHELLDLL_DefView` (desktop icons) and `WorkerW`, with automatic fallback to classic `WorkerW` on older builds.
- **Zero-Copy Hardware Decode + Blit:** `IMFSourceReader` decodes directly into GPU `NV12` textures (`MF_SOURCE_READER_D3D_MANAGER`), blitted via `ID3D11VideoProcessor` into a 2-buffer `DXGI_SWAP_EFFECT_FLIP_DISCARD` DirectComposition swapchain. Audio streams are disabled at the reader level.
- **Event-Driven Auto-Pause (Zero Idle Polling):** Uses `SetWinEventHook` (`EVENT_SYSTEM_FOREGROUND`, `EVENT_SYSTEM_MINIMIZESTART/END`, `EVENT_OBJECT_LOCATIONCHANGE` filtered to `OBJID_WINDOW`), `WTSRegisterSessionNotification` (lock screen), and `GUID_CONSOLE_DISPLAY_STATE` / `PBT_APMPOWERSTATUSCHANGE` (display off / battery).
- **3-Second Paused Hibernation:** After 3 seconds paused, Veil snapshots its timestamp, releases `IMFSourceReader` + `ID3D11VideoProcessor`, calls `IDXGIDevice3::Trim()`, and trims working-set pages (`SetProcessWorkingSetSize`), keeping the last frame visible on the desktop at ~4.3 MB RAM and 0.00% CPU/GPU.
- **Self-Contained Binary:** `606.5 KB` (`0.592 MB`) single `.exe` with statically linked MSVC CRT (`+crt-static` — zero external DLLs or VC++ Redistributable required), zero telemetry, programmatic tray icon + context menu (`Pause/Resume`, `Open Video`, `Fit Mode`, `Auto-Pause`, `Monitor`, `Pause on Battery`, `Start with Windows`).

## Quick Start

### Option 1: Microsoft Store (Recommended)

Install **[Veil Live Wallpaper](https://apps.microsoft.com/detail/9PPDXZKHJGNN)** from the Microsoft Store — Microsoft-signed with zero SmartScreen warnings and automatic updates.

### Option 2: Portable Binary (GitHub Releases)

1. Download `veil.exe` from [GitHub Releases](https://github.com/mikehathsin/veil/releases).
2. *(Optional)* Verify SHA-256 against `SHA256SUMS.txt`:
   ```powershell
   (Get-FileHash .\veil.exe -Algorithm SHA256).Hash.ToLowerInvariant()
   ```
3. Double-click `veil.exe` and select any local `.mp4` / `.mkv` / `.mov` / `.wmv` file (or pass the path via CLI).
   > **SmartScreen note:** Direct `veil.exe` downloads from GitHub Releases are compiled cleanly on GitHub Actions from this repository, but are not Authenticode-signed, so Windows SmartScreen may ask you to click **More info → Run anyway** on first launch. The Microsoft Store release installs with zero SmartScreen prompts.

## Project Structure

- `src/main.rs` / `src/app.rs` — Single-instance mutex, `WM_COPYDATA` handoff, hidden top-level `HostWindow` message loop, deterministic COM/MF teardown.
- `src/desktop/mod.rs` & `workerw.rs` — Multi-monitor DPI-aware enumeration, integer pixel crop/letterbox math, `RaisedProgman` / `ClassicWorkerW` attachment.
- `src/graphics/device.rs` & `compositor.rs` — D3D11 multithreaded video device, DXGI adapter selection, DirectComposition + 2-buffer `FLIP_DISCARD` swapchain.
- `src/media/reader_engine.rs` — Dedicated `veil-player` MTA thread, `IMFSourceReader` NV12 pipeline, `ID3D11VideoProcessor` blit, PTS pacing, gapless loop, paused hibernation.
- `src/power/mod.rs` & `monitor.rs` — Bitflag `PauseCoordinator` state machine, `WinEventHook` occlusion detector (`DWMWA_EXTENDED_FRAME_BOUNDS` + `DWMWA_CLOAKED`), battery/session/display watchers.
- `src/tray/mod.rs` — Programmatic 32x32 RGBA `HICON`, `NOTIFYICON_VERSION_4`, native `GetOpenFileNameW`, opt-in `HKCU\...\Run` autostart.

## Build & Run

```powershell
cargo test
cargo clippy --all-targets -- -D warnings
cargo build --release
.\target\release\veil.exe "C:\path\to\wallpaper.mp4"
```

### CLI Options

```
veil [OPTIONS] [VIDEO_PATH]
  --fit <cover|contain|fill>                         Video scaling mode (default: cover)
  --pause-mode <maximized|fullscreen|never>          Auto-pause policy (default: maximized)
  --pause-on-battery <true|false>                    Pause when on battery (default: true)
  --gpu <default|low-power|high-perf>                DXGI adapter preference (default: default)
  --monitor <index>                                  Target monitor index (default: 0 primary)
  --monitor-mode <single|duplicate|span|per-monitor> Multi-monitor layout mode (default: single)
  --monitor-video <index>=<path>                     Per-monitor video override (repeatable)
  --monitor-fit <index>=<cover|contain|fill>         Per-monitor fit override (repeatable)
  --lang <auto|en|es|pt|fr|de|ja|zh-hans>            UI language (default: auto)
  --console                                          Mirror logs to stderr
  --status-file <path>                               Write JSON telemetry snapshot
```

## Measured Benchmarks (4K 3840x2160 @ 24fps H.264 on 2560x1440 @ 179Hz, RTX 5070)

Measured via `scripts/benchmark.ps1` across Windows performance counters (`\GPU Engine(*)`, `\GPU Process Memory(*)`, `TotalProcessorTime` across 12 logical cores). Raw JSON reports live in `benchmarks/`.

### Test Environment
- **CPU:** AMD Ryzen 5 9600X (6 cores / 12 threads)
- **GPU:** NVIDIA GeForce RTX 5070 (driver `32.0.16.2147`)
- **RAM:** 32 GB
- **Display:** `2560x1440` @ `179 Hz` (125% DPI scaling)
- **OS:** Windows 11 Pro Build `26300` (Raised Desktop)
- **Workload:** MP4 H.264 `3840x2160` @ `24 fps`, `22 s`, `127.44 MB` (~`46 Mbps`)
- **Software:** Lively Wallpaper `2.7.1.0` (`mpv` + `vo=gpu-next`, `hwdec=d3d11va`) vs Veil `0.1.0` (Rust `1.100.1`)

### Actively Playing

| Metric | Lively Wallpaper (`Lively` + `Watchdog` + `mpv`) | Veil (`veil.exe`) | Improvement |
| --- | --- | --- | --- |
| Processes | 3 | 1 | **3x fewer** |
| Working Set RAM | 398.60 MB | 162.72 MB | **2.45x less** |
| Private Commit RAM | 487.62 MB | 341.99 MB | **1.43x less** |
| Dedicated VRAM | 545.98 MB | 217.51 MB | **2.51x less** |
| CPU Usage (12-core) | 0.188% | 0.151% | **1.25x less** |
| GPU 3D Engine | 1.323% | 0.706% | **1.87x less** |
| GPU Video Decode | 5.548% | 6.416% | HW NVDEC active |
| Threads / Handles | 70 / 1,717 | 25 / 643 | **2.8x / 2.67x fewer** |
| Disk Footprint | 619.39 MB | 0.348 MB (356 KB) | **1,780x smaller** |

### Paused (Maximized App Covering Desktop)

| Metric | Lively Wallpaper | Veil (Hibernated after 3s) | Improvement |
| --- | --- | --- | --- |
| Working Set RAM | 409.50 MB | 4.27 MB | **95.9x less** |
| Private Commit RAM | 528.56 MB | 83.48 MB | **6.33x less** |
| Dedicated VRAM | 575.98 MB | 61.84 MB | **9.31x less** |
| Shared GPU Memory | 33.85 MB | 4.47 MB | **7.57x less** |
| CPU / GPU Usage | 0.00% / 0.00% | 0.00% / 0.00% | Tied |
| Threads / Handles | 67 / 1,714 | 19 / 584 | **3.5x / 2.9x fewer** |

## Trade-offs: What We Gained vs What We Traded Off

### What We Gained
- **Dramatic idle footprint drop:** 4.27 MB Working Set and 61.8 MB VRAM when working in maximized apps (vs 409.5 MB RAM and 576 MB VRAM pinned by Lively + mpv).
- **Single ~455 KB static binary:** Zero installer, zero .NET/WinUI runtime, zero `VCRUNTIME140.dll`, zero `mpv.exe` or watchdog sidecars, cold start to first GPU frame in ~240 ms.
- **2-buffer DirectComposition path:** Uses `ID3D11VideoProcessor` + `FLIP_DISCARD` instead of `mpv --vo=gpu-next` (`libplacebo` 3D shaders), cutting GPU 3D engine utilization nearly in half while playing.
- **Zero idle polling:** Event-driven occlusion (`SetWinEventHook`) instead of 500 ms timer polling.

### What We Traded Off / Lost
- **No WebGL / HTML / Shader / Interactive Wallpapers:** Veil is strictly a local hardware-decoded video engine (MP4/MOV/WMV/MKV depending on installed Media Foundation codecs). Lively supports WebView2 interactive sites, Unity apps, GLSL shaders, and YouTube streams.
- **No GUI Library Browser or Audio Playback:** Veil intentionally mutes audio (`SetStreamSelection` disables audio streams) and uses a minimalist tray menu + CLI rather than a full gallery/store UI.
- **Codec Support Tied to Windows Media Foundation:** H.264/HEVC/VP9/AV1 work via OS/GPU codecs, whereas `mpv`/FFmpeg ships bundled software decoders for exotic formats.
- **Resume Latency from Hibernation:** Un-hibernating after a 3+ second pause re-opens `IMFSourceReader` and seeks (~150–250 ms) instead of instantaneous single-frame resume.

## Distribution & Code Signing

- **Portable Binary (GitHub Releases):** Compiled cleanly on GitHub Actions (`+crt-static`, embedded PE `VS_VERSION_INFO` and icon, zero external DLLs) with SHA-256 checksums (`SHA256SUMS.txt`) and SLSA build provenance (`gh attestation verify veil.exe -R mikehathsin/veil`).
- **Microsoft Store (`MSIX`):** **Live on Microsoft Store (`9PPDXZKHJGNN`)** — [Install Veil Live Wallpaper](https://apps.microsoft.com/detail/9PPDXZKHJGNN). Packaged via [scripts/build-msix.ps1](scripts/build-msix.ps1) with `runFullTrust` + `windows.startupTask` support; signed by Microsoft on Store ingestion so end users install with zero SmartScreen prompts. See [docs/STORE_SUBMISSION.md](docs/STORE_SUBMISSION.md).
- **Code Signing Policy:** All official binaries are built reproducibly on GitHub Actions from public MIT-licensed source in `mikehathsin/veil`. Veil makes zero network connections, bundles no telemetry or third-party updaters, and publishes only maintainer-tagged releases.

## License

MIT — see [LICENSE](LICENSE).
