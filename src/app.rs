use crate::config::{apply_cli_overrides, CliOptions, Config, FitMode, MonitorMode, PausePolicy};
use crate::desktop::workerw::{DesktopMode, WallpaperWindow};
use crate::desktop::{enumerate_monitors, virtual_screen_monitor, MonitorInfo};
use crate::error::{Result, VeilError};
use crate::graphics::compositor::DCompCompositor;
use crate::graphics::device::GpuDevice;
use crate::i18n::{self, LanguageSetting};
use crate::media::reader_engine::{ReaderVideoEngine, RenderTargetSpec, WM_VEIL_MEDIA_EVENT};
use crate::power::monitor::{
    is_monitor_occluded, is_on_battery, SessionPowerWatcher, WinEventWatcher,
    WM_VEIL_OCCLUSION_EVENT,
};
use crate::power::{PauseCoordinator, PauseReasons};
use crate::tray::{
    is_autostart_enabled, is_packaged, open_video_dialog, set_autostart_enabled, AutostartOutcome,
    TrayIcon, IDM_AUTOSTART, IDM_FIT_CONTAIN, IDM_FIT_COVER, IDM_FIT_FILL, IDM_LANG_AUTO,
    IDM_LANG_DE, IDM_LANG_EN, IDM_LANG_ES, IDM_LANG_FR, IDM_LANG_JA, IDM_LANG_PT,
    IDM_LANG_ZH_HANS, IDM_MONITOR_BASE, IDM_MONITOR_MAX, IDM_MON_MODE_DUPLICATE,
    IDM_MON_MODE_PER_MONITOR, IDM_MON_MODE_SINGLE, IDM_MON_MODE_SPAN, IDM_OPEN_VIDEO,
    IDM_PAUSE_BATTERY, IDM_PAUSE_FULLSCREEN, IDM_PAUSE_MAXIMIZED, IDM_PAUSE_NEVER,
    IDM_PAUSE_TOGGLE, IDM_PER_MON_FIT_CONTAIN_BASE, IDM_PER_MON_FIT_CONTAIN_MAX,
    IDM_PER_MON_FIT_COVER_BASE, IDM_PER_MON_FIT_COVER_MAX, IDM_PER_MON_FIT_FILL_BASE,
    IDM_PER_MON_FIT_FILL_MAX, IDM_PER_MON_OPEN_BASE, IDM_PER_MON_OPEN_MAX, IDM_QUIT, WM_VEIL_TRAY,
};
use crate::{log_error, log_info, log_warn};
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, ERROR_CLASS_ALREADY_EXISTS, HANDLE, HWND,
    LPARAM, LRESULT, WPARAM,
};
use windows::Win32::Media::MediaFoundation::{MFShutdown, MFStartup, MF_VERSION};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::POWERBROADCAST_SETTING;
use windows::Win32::System::SystemServices::GUID_CONSOLE_DISPLAY_STATE;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Shell::NIN_SELECT;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, FindWindowW, GetMessageW,
    GetWindowLongPtrW, KillTimer, PostQuitMessage, RegisterClassExW, RegisterWindowMessageW,
    SendMessageW, SetTimer, SetWindowLongPtrW, TranslateMessage, GWLP_USERDATA, MSG,
    PBT_APMPOWERSTATUSCHANGE, PBT_POWERSETTINGCHANGE, WM_COMMAND, WM_CONTEXTMENU, WM_COPYDATA,
    WM_DESTROY, WM_DISPLAYCHANGE, WM_LBUTTONUP, WM_POWERBROADCAST, WM_RBUTTONUP, WM_TIMER,
    WM_WTSSESSION_CHANGE, WNDCLASSEXW, WS_EX_TOOLWINDOW, WS_OVERLAPPED, WTS_SESSION_LOCK,
    WTS_SESSION_UNLOCK,
};

const HOST_CLASS_NAME: PCWSTR = w!("VeilHostWindowClass");
const MUTEX_NAME: PCWSTR = w!("Local\\VeilLiveWallpaperSingleton");

const TIMER_OCCLUSION_DEBOUNCE: usize = 1;
const TIMER_STATUS_TICK: usize = 2;

const COPYDATA_LOAD_VIDEO: usize = 0x5645_494C; // "VEIL"

#[derive(Serialize)]
struct StatusSnapshot {
    state: &'static str,
    paused: bool,
    pause_reasons: Vec<&'static str>,
    video_path: Option<String>,
    video_width: u32,
    video_height: u32,
    current_time: f64,
    duration: f64,
    ready: bool,
    hibernated: bool,
    frame_count: u64,
    desktop_mode: DesktopMode,
    gpu_adapter: String,
    monitor_mode: MonitorMode,
    active_monitors: usize,
    monitor_width: i32,
    monitor_height: i32,
    startup_ms: Option<u128>,
    last_error: Option<String>,
}

struct SingleInstanceGuard(HANDLE);

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

struct ComGuard;
impl Drop for ComGuard {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

struct MfGuard;
impl Drop for MfGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = MFShutdown();
        }
    }
}

struct SurfaceSlot {
    monitor: MonitorInfo,
    compositor: DCompCompositor,
    wallpaper: WallpaperWindow,
    shown: bool,
}

struct PlaybackGroup {
    media: ReaderVideoEngine,
    surfaces: Vec<SurfaceSlot>,
    pause_coord: PauseCoordinator,
    owner_monitor: Option<usize>,
}

impl Drop for PlaybackGroup {
    fn drop(&mut self) {
        self.media.shutdown();
    }
}

struct AppState {
    host_hwnd: HWND,
    config: Config,
    gpu: GpuDevice,
    physical_monitors: Vec<MonitorInfo>,
    groups: Vec<PlaybackGroup>,
    manual_paused: bool,
    session_locked: bool,
    display_off: bool,
    tray: TrayIcon,
    taskbar_created_msg: u32,
    status_file: Option<PathBuf>,
    start_instant: Instant,
}

struct GlobalFlags {
    manual_paused: bool,
    session_locked: bool,
    display_off: bool,
    on_battery: bool,
}

struct GroupSpec<'a> {
    surface_monitors: &'a [MonitorInfo],
    occlusion_monitors: &'a [MonitorInfo],
    fit_modes: &'a [FitMode],
    owner_monitor: Option<usize>,
    video_path: Option<&'a PathBuf>,
}

fn create_group_from_monitors(
    gpu: &GpuDevice,
    host_hwnd: HWND,
    config: &Config,
    spec: GroupSpec<'_>,
    flags: &GlobalFlags,
    start_instant: Instant,
) -> Result<PlaybackGroup> {
    let mut surfaces = Vec::with_capacity(spec.surface_monitors.len());
    let mut targets = Vec::with_capacity(spec.surface_monitors.len());

    let mut per_surface_occluded = Vec::with_capacity(spec.surface_monitors.len());
    for (i, mon) in spec.surface_monitors.iter().enumerate() {
        let wallpaper = WallpaperWindow::create(mon)?;
        let compositor = DCompCompositor::new(
            gpu,
            wallpaper.hwnd(),
            mon.width() as u32,
            mon.height() as u32,
        )?;
        let fit = spec.fit_modes.get(i).copied().unwrap_or(config.fit_mode);
        let occ = if spec.surface_monitors.len() == spec.occlusion_monitors.len() {
            is_monitor_occluded(mon, config.pause_policy)
        } else {
            spec.occlusion_monitors
                .iter()
                .all(|m| is_monitor_occluded(m, config.pause_policy))
        };
        per_surface_occluded.push(occ);
        targets.push(RenderTargetSpec {
            swap_chain: compositor.swap_chain(),
            width: mon.width(),
            height: mon.height(),
            fit_mode: fit,
            occluded: occ,
        });
        surfaces.push(SurfaceSlot {
            monitor: *mon,
            compositor,
            wallpaper,
            shown: false,
        });
    }

    let all_occluded = !per_surface_occluded.is_empty() && per_surface_occluded.iter().all(|&o| o);
    let mut pause_coord = PauseCoordinator::new(config.pause_policy, config.pause_on_battery);
    pause_coord.set_reason(PauseReasons::MANUAL, flags.manual_paused);
    pause_coord.set_reason(PauseReasons::SESSION_LOCKED, flags.session_locked);
    pause_coord.set_reason(PauseReasons::DISPLAY_OFF, flags.display_off);
    pause_coord.set_reason(PauseReasons::BATTERY, flags.on_battery);
    pause_coord.set_reason(PauseReasons::OCCLUDED, all_occluded);

    let mut media = ReaderVideoEngine::new(
        gpu,
        targets,
        host_hwnd,
        pause_coord.is_paused(),
        start_instant,
    )?;

    if let Some(path) = spec.video_path.filter(|p| p.is_file()) {
        if let Err(e) = media.load_file(path) {
            log_error!("Initial load_file failed: {}", e);
        }
    }

    Ok(PlaybackGroup {
        media,
        surfaces,
        pause_coord,
        owner_monitor: spec.owner_monitor,
    })
}

fn build_groups_for_mode(
    gpu: &GpuDevice,
    host_hwnd: HWND,
    config: &Config,
    manual_paused: bool,
    session_locked: bool,
    display_off: bool,
    start_instant: Instant,
) -> Result<(Vec<MonitorInfo>, Vec<PlaybackGroup>)> {
    let physical_monitors = enumerate_monitors();
    if physical_monitors.is_empty() {
        return Err(VeilError::DesktopLayerNotFound);
    }

    let flags = GlobalFlags {
        manual_paused,
        session_locked,
        display_off,
        on_battery: is_on_battery(),
    };
    let mut groups = Vec::new();

    match config.monitor_mode {
        MonitorMode::Single => {
            let mon = physical_monitors
                .get(config.monitor_index)
                .or_else(|| physical_monitors.first())
                .copied()
                .ok_or(VeilError::DesktopLayerNotFound)?;
            log_info!(
                "MonitorMode::Single -> monitor #{}: {}x{} at ({},{})",
                mon.index,
                mon.width(),
                mon.height(),
                mon.rect.left,
                mon.rect.top
            );
            groups.push(create_group_from_monitors(
                gpu,
                host_hwnd,
                config,
                GroupSpec {
                    surface_monitors: &[mon],
                    occlusion_monitors: &[mon],
                    fit_modes: &[config.fit_mode],
                    owner_monitor: Some(mon.index),
                    video_path: config.video_path.as_ref(),
                },
                &flags,
                start_instant,
            )?);
        }
        MonitorMode::Span => {
            let vmon = virtual_screen_monitor(&physical_monitors)
                .ok_or(VeilError::DesktopLayerNotFound)?;
            log_info!(
                "MonitorMode::Span -> virtual {}x{} at ({},{}) across {} monitors",
                vmon.width(),
                vmon.height(),
                vmon.rect.left,
                vmon.rect.top,
                physical_monitors.len()
            );
            groups.push(create_group_from_monitors(
                gpu,
                host_hwnd,
                config,
                GroupSpec {
                    surface_monitors: &[vmon],
                    occlusion_monitors: &physical_monitors,
                    fit_modes: &[config.fit_mode],
                    owner_monitor: None,
                    video_path: config.video_path.as_ref(),
                },
                &flags,
                start_instant,
            )?);
        }
        MonitorMode::Duplicate => {
            let fits = vec![config.fit_mode; physical_monitors.len()];
            log_info!(
                "MonitorMode::Duplicate -> {} shared outputs",
                physical_monitors.len()
            );
            groups.push(create_group_from_monitors(
                gpu,
                host_hwnd,
                config,
                GroupSpec {
                    surface_monitors: &physical_monitors,
                    occlusion_monitors: &physical_monitors,
                    fit_modes: &fits,
                    owner_monitor: None,
                    video_path: config.video_path.as_ref(),
                },
                &flags,
                start_instant,
            )?);
        }
        MonitorMode::PerMonitor => {
            log_info!(
                "MonitorMode::PerMonitor -> {} independent outputs",
                physical_monitors.len()
            );
            for mon in &physical_monitors {
                let fit = config.monitor_fit(mon.index);
                let video = config.monitor_video(mon.index);
                groups.push(create_group_from_monitors(
                    gpu,
                    host_hwnd,
                    config,
                    GroupSpec {
                        surface_monitors: &[*mon],
                        occlusion_monitors: &[*mon],
                        fit_modes: &[fit],
                        owner_monitor: Some(mon.index),
                        video_path: video,
                    },
                    &flags,
                    start_instant,
                )?);
            }
        }
    }

    Ok((physical_monitors, groups))
}

impl AppState {
    fn strings(&self) -> &'static i18n::Strings {
        i18n::strings(self.config.language.resolve())
    }

    fn effective_status_group(&self) -> Option<&PlaybackGroup> {
        self.groups
            .iter()
            .find(|g| g.media.telemetry().last_error.is_some())
            .or_else(|| self.groups.iter().find(|g| !g.pause_coord.is_paused()))
            .or_else(|| self.groups.first())
    }

    fn rebuild_playback_groups(&mut self) {
        let mut old = std::mem::take(&mut self.groups);
        for g in &mut old {
            g.media.shutdown();
        }
        drop(old);

        match build_groups_for_mode(
            &self.gpu,
            self.host_hwnd,
            &self.config,
            self.manual_paused,
            self.session_locked,
            self.display_off,
            self.start_instant,
        ) {
            Ok((mons, groups)) => {
                self.physical_monitors = mons;
                self.groups = groups;
            }
            Err(e) => {
                log_error!("rebuild_playback_groups failed: {}", e);
            }
        }
        self.refresh_tray_tooltip();
        self.write_status_snapshot();
    }

    fn sync_global_pause_reason(&mut self, flag: PauseReasons, active: bool) {
        for g in &mut self.groups {
            if let Some(should_pause) = g.pause_coord.set_reason(flag, active) {
                log_info!(
                    "Pause state -> {} ({})",
                    g.pause_coord.summary_label(),
                    if should_pause { "paused" } else { "playing" }
                );
                g.media.set_paused(should_pause);
            }
        }
        self.refresh_tray_tooltip();
        self.write_status_snapshot();
    }

    fn evaluate_occlusion(&mut self) {
        let policy = self.config.pause_policy;
        match self.config.monitor_mode {
            MonitorMode::Single | MonitorMode::PerMonitor => {
                for g in &mut self.groups {
                    let Some(slot) = g.surfaces.first() else {
                        continue;
                    };
                    let occ = is_monitor_occluded(&slot.monitor, policy);
                    g.media.set_output_occluded(0, occ);
                    if let Some(should_pause) = g.pause_coord.set_reason(PauseReasons::OCCLUDED, occ)
                    {
                        g.media.set_paused(should_pause);
                    }
                }
            }
            MonitorMode::Span => {
                let all_occ = self
                    .physical_monitors
                    .iter()
                    .all(|m| is_monitor_occluded(m, policy));
                for g in &mut self.groups {
                    g.media.set_output_occluded(0, all_occ);
                    if let Some(should_pause) =
                        g.pause_coord.set_reason(PauseReasons::OCCLUDED, all_occ)
                    {
                        g.media.set_paused(should_pause);
                    }
                }
            }
            MonitorMode::Duplicate => {
                for g in &mut self.groups {
                    let mut all_occ = !g.surfaces.is_empty();
                    for (i, slot) in g.surfaces.iter().enumerate() {
                        let occ = is_monitor_occluded(&slot.monitor, policy);
                        g.media.set_output_occluded(i, occ);
                        all_occ &= occ;
                    }
                    if let Some(should_pause) =
                        g.pause_coord.set_reason(PauseReasons::OCCLUDED, all_occ)
                    {
                        g.media.set_paused(should_pause);
                    }
                }
            }
        }
        self.refresh_tray_tooltip();
        self.write_status_snapshot();
    }

    fn load_default_video(&mut self, path: &Path) {
        let mut any_ok = false;
        let is_per_mon = self.config.monitor_mode == MonitorMode::PerMonitor;

        for g in &mut self.groups {
            if is_per_mon {
                if let Some(idx) = g.owner_monitor {
                    let has_override = self
                        .config
                        .per_monitor
                        .get(&idx.to_string())
                        .and_then(|m| m.video_path.as_ref())
                        .is_some();
                    if has_override {
                        continue;
                    }
                }
            }
            match g.media.load_file(path) {
                Ok(()) => any_ok = true,
                Err(e) => log_error!("load_video failed: {}", e),
            }
        }

        if any_ok || self.groups.is_empty() {
            self.config.video_path = Some(path.to_path_buf());
            if let Err(e) = self.config.save() {
                log_warn!("Failed saving config: {}", e);
            }
        }
        self.refresh_tray_tooltip();
        self.write_status_snapshot();
    }

    fn load_monitor_video(&mut self, monitor_idx: usize, path: &Path) {
        self.config.set_monitor_video(monitor_idx, path.to_path_buf());
        if let Err(e) = self.config.save() {
            log_warn!("Failed saving config: {}", e);
        }
        if let Some(g) = self
            .groups
            .iter_mut()
            .find(|g| g.owner_monitor == Some(monitor_idx))
        {
            if let Err(e) = g.media.load_file(path) {
                log_error!("load_monitor_video failed: {}", e);
            }
        }
        self.refresh_tray_tooltip();
        self.write_status_snapshot();
    }

    fn refresh_tray_tooltip(&self) {
        let s = self.strings();
        let Some(group) = self.effective_status_group() else {
            self.tray.set_tooltip(s.no_video_tooltip);
            return;
        };
        let tel = group.media.telemetry();
        let mut tip = format!("Veil — {}", group.pause_coord.localized_label(s));
        if tel.video_width > 0 && tel.video_height > 0 {
            tip.push_str(&format!(" ({}x{})", tel.video_width, tel.video_height));
        }
        if let Some(ref err) = tel.last_error {
            tip = format!("Veil — {}: {err}", s.error_prefix);
        }
        self.tray.set_tooltip(&tip);
    }

    fn write_status_snapshot(&self) {
        let Some(ref path) = self.status_file else {
            return;
        };
        let Some(group) = self.effective_status_group() else {
            return;
        };
        let tel = group.media.telemetry();
        let all_paused = self.groups.iter().all(|g| g.pause_coord.is_paused());
        let first_slot = group.surfaces.first();
        let active_monitors: usize = self.groups.iter().map(|g| g.surfaces.len()).sum();
        let snap = StatusSnapshot {
            state: if all_paused { "paused" } else { "playing" },
            paused: all_paused,
            pause_reasons: group.pause_coord.reason_names(),
            video_path: self
                .config
                .video_path
                .as_ref()
                .map(|p| p.display().to_string()),
            video_width: tel.video_width,
            video_height: tel.video_height,
            current_time: tel.current_time,
            duration: tel.duration,
            ready: tel.ready,
            hibernated: tel.hibernated,
            frame_count: tel.frame_count,
            desktop_mode: first_slot
                .map(|s| s.wallpaper.mode())
                .unwrap_or(DesktopMode::RaisedProgman),
            gpu_adapter: self.gpu.adapter_name.clone(),
            monitor_mode: self.config.monitor_mode,
            active_monitors,
            monitor_width: first_slot.map(|s| s.monitor.width()).unwrap_or(0),
            monitor_height: first_slot.map(|s| s.monitor.height()).unwrap_or(0),
            startup_ms: tel.startup_ms,
            last_error: tel.last_error,
        };
        if let Ok(json) = serde_json::to_string_pretty(&snap) {
            if let Some(parent) = path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let _ = fs::write(path, json);
        }
    }

    fn check_explorer_recovery(&mut self) {
        let need_any = self
            .groups
            .iter()
            .any(|g| g.surfaces.iter().any(|s| !s.wallpaper.is_alive()));
        if !need_any {
            return;
        }
        log_warn!(
            "Desktop layer or wallpaper HWND became invalid (Explorer restart?); reattaching..."
        );
        self.physical_monitors = enumerate_monitors();
        for g in &mut self.groups {
            for (slot_idx, slot) in g.surfaces.iter_mut().enumerate() {
                if slot.wallpaper.is_alive() {
                    continue;
                }
                if let Err(e) = slot.wallpaper.reattach(&slot.monitor, slot.shown) {
                    log_warn!("Failed reattaching WallpaperWindow: {}", e);
                    continue;
                }
                if let Err(e) = slot.compositor.rebind_hwnd(slot.wallpaper.hwnd()) {
                    log_warn!("Failed rebinding DirectComposition target: {}", e);
                }
                g.media
                    .set_target_size(slot_idx, slot.monitor.width(), slot.monitor.height());
            }
        }
    }

    fn handle_display_change(&mut self) {
        let new_mons = enumerate_monitors();
        if new_mons.is_empty() {
            return;
        }

        let topology_changed = new_mons.len() != self.physical_monitors.len();
        if topology_changed {
            self.rebuild_playback_groups();
            return;
        }

        self.physical_monitors = new_mons;
        match self.config.monitor_mode {
            MonitorMode::Single => {
                if let (Some(g), Some(m)) = (
                    self.groups.first_mut(),
                    self.physical_monitors
                        .get(self.config.monitor_index)
                        .or_else(|| self.physical_monitors.first())
                        .copied(),
                ) {
                    if let Some(slot) = g.surfaces.first_mut() {
                        slot.monitor = m;
                        if let Err(e) = slot.wallpaper.reposition(&m) {
                            log_warn!("reposition failed: {}", e);
                        }
                        g.media.set_target_size(0, m.width(), m.height());
                    }
                }
            }
            MonitorMode::Span => {
                if let (Some(g), Some(vmon)) = (
                    self.groups.first_mut(),
                    virtual_screen_monitor(&self.physical_monitors),
                ) {
                    if let Some(slot) = g.surfaces.first_mut() {
                        slot.monitor = vmon;
                        if let Err(e) = slot.wallpaper.reposition(&vmon) {
                            log_warn!("reposition failed: {}", e);
                        }
                        g.media.set_target_size(0, vmon.width(), vmon.height());
                    }
                }
            }
            MonitorMode::Duplicate => {
                if let Some(g) = self.groups.first_mut() {
                    for (i, (slot, &m)) in g
                        .surfaces
                        .iter_mut()
                        .zip(self.physical_monitors.iter())
                        .enumerate()
                    {
                        slot.monitor = m;
                        if let Err(e) = slot.wallpaper.reposition(&m) {
                            log_warn!("reposition failed on duplicate slot {}: {}", i, e);
                        }
                        g.media.set_target_size(i, m.width(), m.height());
                    }
                }
            }
            MonitorMode::PerMonitor => {
                for (g, &m) in self.groups.iter_mut().zip(self.physical_monitors.iter()) {
                    if let Some(slot) = g.surfaces.first_mut() {
                        slot.monitor = m;
                        if let Err(e) = slot.wallpaper.reposition(&m) {
                            log_warn!("reposition failed on monitor {}: {}", m.index, e);
                        }
                        g.media.set_target_size(0, m.width(), m.height());
                    }
                }
            }
        }
        self.evaluate_occlusion();
    }

    fn handle_command(&mut self, id: u32) {
        match id {
            IDM_PAUSE_TOGGLE => {
                self.manual_paused = !self.manual_paused;
                let active = self.manual_paused;
                self.sync_global_pause_reason(PauseReasons::MANUAL, active);
            }
            IDM_OPEN_VIDEO => {
                if let Some(path) = open_video_dialog(self.host_hwnd, self.strings()) {
                    self.load_default_video(&path);
                }
            }
            IDM_FIT_COVER | IDM_FIT_CONTAIN | IDM_FIT_FILL => {
                let fit = match id {
                    IDM_FIT_CONTAIN => FitMode::Contain,
                    IDM_FIT_FILL => FitMode::Fill,
                    _ => FitMode::Cover,
                };
                self.config.fit_mode = fit;
                let _ = self.config.save();
                let is_per_mon = self.config.monitor_mode == MonitorMode::PerMonitor;
                for g in &self.groups {
                    if is_per_mon {
                        if let Some(idx) = g.owner_monitor {
                            let has_override = self
                                .config
                                .per_monitor
                                .get(&idx.to_string())
                                .and_then(|m| m.fit_mode)
                                .is_some();
                            if has_override {
                                continue;
                            }
                        }
                    }
                    g.media.set_fit_mode(fit);
                }
            }
            IDM_PAUSE_MAXIMIZED | IDM_PAUSE_FULLSCREEN | IDM_PAUSE_NEVER => {
                let policy = match id {
                    IDM_PAUSE_FULLSCREEN => PausePolicy::Fullscreen,
                    IDM_PAUSE_NEVER => PausePolicy::Never,
                    _ => PausePolicy::Maximized,
                };
                self.config.pause_policy = policy;
                let _ = self.config.save();
                for g in &mut self.groups {
                    if let Some(should_pause) = g.pause_coord.set_policy(policy) {
                        g.media.set_paused(should_pause);
                    }
                }
                self.evaluate_occlusion();
            }
            IDM_PAUSE_BATTERY => {
                let next = !self.config.pause_on_battery;
                self.config.pause_on_battery = next;
                let _ = self.config.save();
                for g in &mut self.groups {
                    if let Some(should_pause) = g.pause_coord.set_pause_on_battery(next) {
                        g.media.set_paused(should_pause);
                    }
                }
                self.sync_global_pause_reason(PauseReasons::BATTERY, is_on_battery());
            }
            IDM_AUTOSTART => {
                let next = !is_autostart_enabled();
                let s = self.strings();
                match set_autostart_enabled(next) {
                    Ok(AutostartOutcome::DisabledByUser) => {
                        self.tray.show_balloon("Veil", s.startup_disabled_by_user);
                    }
                    Ok(AutostartOutcome::DisabledByPolicy) => {
                        self.tray
                            .show_balloon("Veil", s.startup_disabled_by_policy);
                    }
                    Ok(_) => {}
                    Err(e) => log_warn!("Failed toggling autostart: {}", e),
                }
            }
            IDM_LANG_AUTO..=IDM_LANG_ZH_HANS => {
                self.config.language = match id {
                    IDM_LANG_EN => LanguageSetting::En,
                    IDM_LANG_ES => LanguageSetting::Es,
                    IDM_LANG_PT => LanguageSetting::Pt,
                    IDM_LANG_FR => LanguageSetting::Fr,
                    IDM_LANG_DE => LanguageSetting::De,
                    IDM_LANG_JA => LanguageSetting::Ja,
                    IDM_LANG_ZH_HANS => LanguageSetting::ZhHans,
                    _ => LanguageSetting::Auto,
                };
                if let Err(e) = self.config.save() {
                    log_warn!("Failed saving language setting: {}", e);
                }
                self.refresh_tray_tooltip();
            }
            IDM_MON_MODE_SINGLE
            | IDM_MON_MODE_DUPLICATE
            | IDM_MON_MODE_SPAN
            | IDM_MON_MODE_PER_MONITOR => {
                let mode = match id {
                    IDM_MON_MODE_DUPLICATE => MonitorMode::Duplicate,
                    IDM_MON_MODE_SPAN => MonitorMode::Span,
                    IDM_MON_MODE_PER_MONITOR => MonitorMode::PerMonitor,
                    _ => MonitorMode::Single,
                };
                if self.config.monitor_mode != mode {
                    self.config.monitor_mode = mode;
                    let _ = self.config.save();
                    self.rebuild_playback_groups();
                }
            }
            id if (IDM_MONITOR_BASE..=IDM_MONITOR_MAX).contains(&id) => {
                let idx = (id - IDM_MONITOR_BASE) as usize;
                self.config.monitor_mode = MonitorMode::Single;
                self.config.monitor_index = idx;
                let _ = self.config.save();
                self.rebuild_playback_groups();
            }
            id if (IDM_PER_MON_OPEN_BASE..=IDM_PER_MON_OPEN_MAX).contains(&id) => {
                let idx = (id - IDM_PER_MON_OPEN_BASE) as usize;
                if let Some(path) = open_video_dialog(self.host_hwnd, self.strings()) {
                    self.load_monitor_video(idx, &path);
                }
            }
            id if (IDM_PER_MON_FIT_COVER_BASE..=IDM_PER_MON_FIT_FILL_MAX).contains(&id) => {
                let (idx, fit) = if (IDM_PER_MON_FIT_COVER_BASE..=IDM_PER_MON_FIT_COVER_MAX)
                    .contains(&id)
                {
                    ((id - IDM_PER_MON_FIT_COVER_BASE) as usize, FitMode::Cover)
                } else if (IDM_PER_MON_FIT_CONTAIN_BASE..=IDM_PER_MON_FIT_CONTAIN_MAX)
                    .contains(&id)
                {
                    ((id - IDM_PER_MON_FIT_CONTAIN_BASE) as usize, FitMode::Contain)
                } else {
                    ((id - IDM_PER_MON_FIT_FILL_BASE) as usize, FitMode::Fill)
                };
                self.config.set_monitor_fit(idx, fit);
                let _ = self.config.save();
                if let Some(g) = self
                    .groups
                    .iter()
                    .find(|g| g.owner_monitor == Some(idx))
                {
                    g.media.set_fit_mode(fit);
                }
            }
            IDM_QUIT => unsafe {
                PostQuitMessage(0);
            },
            _ => {}
        }
    }
}

unsafe extern "system" fn host_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let state = &mut *ptr;

    if msg == state.taskbar_created_msg && state.taskbar_created_msg != 0 {
        log_info!("TaskbarCreated received; re-registering tray icon and checking desktop");
        state.tray.register("Veil");
        state.refresh_tray_tooltip();
        state.check_explorer_recovery();
        return LRESULT(0);
    }

    match msg {
        WM_VEIL_MEDIA_EVENT => {
            for g in &mut state.groups {
                if g.media.telemetry().frame_count >= 1 {
                    for slot in &mut g.surfaces {
                        if !slot.shown {
                            slot.wallpaper.set_visible(true);
                            slot.shown = true;
                        }
                    }
                }
            }
            state.refresh_tray_tooltip();
            state.write_status_snapshot();
            LRESULT(0)
        }
        WM_VEIL_OCCLUSION_EVENT => {
            let _ = SetTimer(hwnd, TIMER_OCCLUSION_DEBOUNCE, 100, None);
            LRESULT(0)
        }
        WM_TIMER => {
            match wparam.0 {
                TIMER_OCCLUSION_DEBOUNCE => {
                    let _ = KillTimer(hwnd, TIMER_OCCLUSION_DEBOUNCE);
                    state.evaluate_occlusion();
                }
                TIMER_STATUS_TICK => {
                    state.write_status_snapshot();
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_VEIL_TRAY => {
            let ev = (lparam.0 as u32) & 0xFFFF;
            if ev == WM_LBUTTONUP || ev == NIN_SELECT {
                state.handle_command(IDM_PAUSE_TOGGLE);
            } else if ev == WM_RBUTTONUP || ev == WM_CONTEXTMENU {
                let (res, status_label, is_paused) = if let Some(group) = state.effective_status_group() {
                    let tel = group.media.telemetry();
                    let res = if tel.video_width > 0 && tel.video_height > 0 {
                        Some((tel.video_width, tel.video_height))
                    } else {
                        None
                    };
                    (
                        res,
                        group.pause_coord.localized_label(state.strings()),
                        state.manual_paused || state.groups.iter().all(|g| g.pause_coord.is_paused()),
                    )
                } else {
                    (None, state.strings().playing, false)
                };
                let monitors = enumerate_monitors();
                let s = state.strings();
                state.tray.show_context_menu(
                    status_label,
                    is_paused,
                    &state.config,
                    res,
                    &monitors,
                    s,
                );
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let cmd = (wparam.0 as u32) & 0xFFFF;
            state.handle_command(cmd);
            LRESULT(0)
        }
        WM_DISPLAYCHANGE => {
            log_info!("WM_DISPLAYCHANGE received; updating wallpaper bounds");
            state.handle_display_change();
            LRESULT(0)
        }
        WM_POWERBROADCAST => {
            if wparam.0 as u32 == PBT_APMPOWERSTATUSCHANGE {
                state.sync_global_pause_reason(PauseReasons::BATTERY, is_on_battery());
            } else if wparam.0 as u32 == PBT_POWERSETTINGCHANGE && lparam.0 != 0 {
                let setting = &*(lparam.0 as *const POWERBROADCAST_SETTING);
                if setting.PowerSetting == GUID_CONSOLE_DISPLAY_STATE && setting.DataLength >= 1 {
                    let display_state = setting.Data[0];
                    let off = display_state == 0;
                    state.display_off = off;
                    state.sync_global_pause_reason(PauseReasons::DISPLAY_OFF, off);
                }
            }
            LRESULT(1)
        }
        WM_WTSSESSION_CHANGE => {
            match wparam.0 as u32 {
                WTS_SESSION_LOCK => {
                    state.session_locked = true;
                    state.sync_global_pause_reason(PauseReasons::SESSION_LOCKED, true);
                }
                WTS_SESSION_UNLOCK => {
                    state.session_locked = false;
                    state.sync_global_pause_reason(PauseReasons::SESSION_LOCKED, false);
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_COPYDATA => {
            if lparam.0 != 0 {
                let cds = &*(lparam.0 as *const COPYDATASTRUCT);
                if cds.dwData == COPYDATA_LOAD_VIDEO && !cds.lpData.is_null() && cds.cbData > 0 {
                    let bytes =
                        std::slice::from_raw_parts(cds.lpData as *const u8, cds.cbData as usize);
                    if let Ok(path_str) = std::str::from_utf8(bytes) {
                        log_info!("Received video path from secondary launch: {}", path_str);
                        state.load_default_video(Path::new(path_str));
                    }
                }
            }
            LRESULT(1)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn try_forward_to_existing_instance(video_path: Option<&Path>) {
    let Some(path) = video_path else {
        log_info!("Veil is already running; exiting duplicate instance");
        return;
    };
    let existing = unsafe { FindWindowW(HOST_CLASS_NAME, None) };
    if let Ok(hwnd) = existing {
        if !hwnd.is_invalid() {
            let utf8 = path.to_string_lossy();
            let bytes = utf8.as_bytes();
            let cds = COPYDATASTRUCT {
                dwData: COPYDATA_LOAD_VIDEO,
                cbData: bytes.len() as u32,
                lpData: bytes.as_ptr() as *mut _,
            };
            unsafe {
                let _ = SendMessageW(
                    hwnd,
                    WM_COPYDATA,
                    WPARAM(0),
                    LPARAM(&cds as *const COPYDATASTRUCT as isize),
                );
            }
            log_info!("Forwarded video path to existing Veil instance");
        }
    }
}

fn create_host_window() -> Result<HWND> {
    let hinstance =
        unsafe { GetModuleHandleW(None) }.map_err(|e| VeilError::Win32("GetModuleHandleW", e))?;
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(host_wndproc),
        hInstance: hinstance.into(),
        lpszClassName: HOST_CLASS_NAME,
        ..Default::default()
    };

    let atom = unsafe { RegisterClassExW(&wc) };
    if atom == 0 {
        let err = windows::core::Error::from_win32();
        if err.code() != ERROR_CLASS_ALREADY_EXISTS.to_hresult() {
            return Err(VeilError::Win32("RegisterClassExW(Host)", err));
        }
    }

    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            HOST_CLASS_NAME,
            w!("Veil Host"),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            hinstance,
            None,
        )
    }
    .map_err(|e| VeilError::Win32("CreateWindowExW(Host)", e))?;

    Ok(hwnd)
}

pub fn run(opts: CliOptions) -> Result<()> {
    let start_instant = Instant::now();

    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    let mut config = Config::load();
    apply_cli_overrides(&mut config, &opts);

    // Single-instance check
    let mutex = unsafe { CreateMutexW(None, true, MUTEX_NAME) }
        .map_err(|e| VeilError::Win32("CreateMutexW", e))?;
    let _mutex_guard = SingleInstanceGuard(mutex);
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        try_forward_to_existing_instance(opts.video_path.as_deref());
        return Ok(());
    }

    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED)
            .ok()
            .map_err(|e| VeilError::Win32("CoInitializeEx", e))?;
    }
    let _com_guard = ComGuard;

    unsafe {
        MFStartup(MF_VERSION, 0).map_err(|e| VeilError::MediaFoundation("MFStartup", e))?;
    }
    let _mf_guard = MfGuard;

    log_info!(
        "Runtime packaging: {}",
        if is_packaged() { "packaged (MSIX)" } else { "portable" }
    );

    let host_hwnd = create_host_window()?;
    let taskbar_created_msg = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };

    let gpu = GpuDevice::new(config.gpu_preference)?;
    let (physical_monitors, groups) = build_groups_for_mode(
        &gpu,
        host_hwnd,
        &config,
        false,
        false,
        false,
        start_instant,
    )?;

    let s = i18n::strings(config.language.resolve());
    let tray = TrayIcon::new(host_hwnd, s.starting)?;

    let mut state = Box::new(AppState {
        host_hwnd,
        config,
        gpu,
        physical_monitors,
        groups,
        manual_paused: false,
        session_locked: false,
        display_off: false,
        tray,
        taskbar_created_msg,
        status_file: opts.status_file,
        start_instant,
    });

    unsafe {
        SetWindowLongPtrW(
            host_hwnd,
            GWLP_USERDATA,
            (&mut *state as *mut AppState) as _,
        );
    }

    // Event-driven occlusion, session lock, and display power watchers (zero idle polling)
    let win_events = WinEventWatcher::start(host_hwnd);
    let session_power = SessionPowerWatcher::start(host_hwnd);

    let has_any_video = state
        .config
        .video_path
        .as_ref()
        .is_some_and(|p| p.is_file())
        || (state.config.monitor_mode == MonitorMode::PerMonitor
            && state
                .physical_monitors
                .iter()
                .any(|m| state.config.monitor_video(m.index).is_some_and(|p| p.is_file())));

    if !has_any_video {
        if let Some(path) = open_video_dialog(host_hwnd, s) {
            state.load_default_video(&path);
        } else {
            state.tray.set_tooltip(s.no_video_tooltip);
            state.tray.show_balloon("Veil", s.tray_running_balloon);
            state.write_status_snapshot();
        }
    } else {
        state.refresh_tray_tooltip();
        state.write_status_snapshot();
    }

    unsafe {
        if state.status_file.is_some() {
            let _ = SetTimer(host_hwnd, TIMER_STATUS_TICK, 1000, None);
        }

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        let _ = KillTimer(host_hwnd, TIMER_OCCLUSION_DEBOUNCE);
        let _ = KillTimer(host_hwnd, TIMER_STATUS_TICK);
        SetWindowLongPtrW(host_hwnd, GWLP_USERDATA, 0);
    }

    // Strict deterministic teardown order:
    drop(win_events);
    drop(session_power);
    for g in &mut state.groups {
        g.media.shutdown();
    }
    drop(state);
    unsafe {
        let _ = DestroyWindow(host_hwnd);
    }
    Ok(())
}
