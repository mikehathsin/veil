use crate::config::{apply_cli_overrides, CliOptions, Config, FitMode, PausePolicy};
use crate::desktop::workerw::{DesktopMode, WallpaperWindow};
use crate::desktop::{enumerate_monitors, MonitorInfo};
use crate::error::{Result, VeilError};
use crate::graphics::compositor::DCompCompositor;
use crate::graphics::device::GpuDevice;
use crate::i18n::{self, LanguageSetting};
use crate::media::reader_engine::{ReaderVideoEngine, WM_VEIL_MEDIA_EVENT};
use crate::power::monitor::{
    is_monitor_occluded, is_on_battery, SessionPowerWatcher, WinEventWatcher,
    WM_VEIL_OCCLUSION_EVENT,
};
use crate::power::{PauseCoordinator, PauseReasons};
use crate::tray::{
    is_autostart_enabled, is_packaged, open_video_dialog, set_autostart_enabled, AutostartOutcome,
    TrayIcon, IDM_AUTOSTART, IDM_FIT_CONTAIN, IDM_FIT_COVER, IDM_FIT_FILL, IDM_LANG_AUTO,
    IDM_LANG_DE, IDM_LANG_EN, IDM_LANG_ES, IDM_LANG_FR, IDM_LANG_JA, IDM_LANG_PT,
    IDM_LANG_ZH_HANS, IDM_MONITOR_BASE, IDM_MONITOR_MAX, IDM_OPEN_VIDEO, IDM_PAUSE_BATTERY,
    IDM_PAUSE_FULLSCREEN, IDM_PAUSE_MAXIMIZED, IDM_PAUSE_NEVER, IDM_PAUSE_TOGGLE, IDM_QUIT,
    WM_VEIL_TRAY,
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

struct AppState {
    host_hwnd: HWND,
    config: Config,
    monitor: MonitorInfo,
    wallpaper: WallpaperWindow,
    gpu: GpuDevice,
    compositor: DCompCompositor,
    media: ReaderVideoEngine,
    pause_coord: PauseCoordinator,
    tray: TrayIcon,
    taskbar_created_msg: u32,
    status_file: Option<PathBuf>,
    wallpaper_shown: bool,
}

impl AppState {
    fn strings(&self) -> &'static i18n::Strings {
        i18n::strings(self.config.language.resolve())
    }

    fn active_monitor(&mut self) {
        let monitors = enumerate_monitors();
        if let Some(m) = monitors
            .get(self.config.monitor_index)
            .or_else(|| monitors.first())
            .copied()
        {
            self.monitor = m;
        }
    }

    fn apply_pause_transition(&mut self, should_pause: bool) {
        self.media.set_paused(should_pause);
        self.refresh_tray_tooltip();
        self.write_status_snapshot();
    }

    fn sync_pause_reason(&mut self, flag: PauseReasons, active: bool) {
        if let Some(should_pause) = self.pause_coord.set_reason(flag, active) {
            log_info!(
                "Pause state -> {} ({})",
                self.pause_coord.summary_label(),
                if should_pause { "paused" } else { "playing" }
            );
            self.apply_pause_transition(should_pause);
        }
    }

    fn evaluate_occlusion(&mut self) {
        let occluded = is_monitor_occluded(&self.monitor, self.config.pause_policy);
        self.sync_pause_reason(PauseReasons::OCCLUDED, occluded);
    }

    fn load_video(&mut self, path: &Path) {
        match self.media.load_file(path) {
            Ok(()) => {
                self.config.video_path = Some(path.to_path_buf());
                if let Err(e) = self.config.save() {
                    log_warn!("Failed saving config: {}", e);
                }
                self.refresh_tray_tooltip();
                self.write_status_snapshot();
            }
            Err(e) => {
                log_error!("load_video failed: {}", e);
                self.refresh_tray_tooltip();
                self.write_status_snapshot();
            }
        }
    }

    fn refresh_tray_tooltip(&self) {
        let s = self.strings();
        let tel = self.media.telemetry();
        let mut tip = format!("Veil — {}", self.pause_coord.localized_label(s));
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
        let tel = self.media.telemetry();
        let snap = StatusSnapshot {
            state: if self.pause_coord.is_paused() {
                "paused"
            } else {
                "playing"
            },
            paused: self.pause_coord.is_paused(),
            pause_reasons: self.pause_coord.reason_names(),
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
            desktop_mode: self.wallpaper.mode(),
            gpu_adapter: self.gpu.adapter_name.clone(),
            monitor_width: self.monitor.width(),
            monitor_height: self.monitor.height(),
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
        if self.wallpaper.is_alive() {
            return;
        }
        log_warn!("Desktop layer or wallpaper HWND became invalid (Explorer restart?); reattaching...");
        self.active_monitor();
        if let Err(e) = self.wallpaper.reattach(&self.monitor, self.wallpaper_shown) {
            log_warn!("Failed reattaching WallpaperWindow: {}", e);
            return;
        }
        if let Err(e) = self.compositor.rebind_hwnd(self.wallpaper.hwnd()) {
            log_warn!("Failed rebinding DirectComposition target: {}", e);
        }
        self.media
            .set_target_size(self.monitor.width(), self.monitor.height());
    }

    fn handle_command(&mut self, id: u32) {
        match id {
            IDM_PAUSE_TOGGLE => {
                let (_, transition) = self.pause_coord.toggle_manual();
                if let Some(should_pause) = transition {
                    self.apply_pause_transition(should_pause);
                } else {
                    self.refresh_tray_tooltip();
                    self.write_status_snapshot();
                }
            }
            IDM_OPEN_VIDEO => {
                if let Some(path) = open_video_dialog(self.host_hwnd, self.strings()) {
                    self.load_video(&path);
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
                self.media.set_fit_mode(fit);
            }
            IDM_PAUSE_MAXIMIZED | IDM_PAUSE_FULLSCREEN | IDM_PAUSE_NEVER => {
                let policy = match id {
                    IDM_PAUSE_FULLSCREEN => PausePolicy::Fullscreen,
                    IDM_PAUSE_NEVER => PausePolicy::Never,
                    _ => PausePolicy::Maximized,
                };
                self.config.pause_policy = policy;
                let _ = self.config.save();
                if let Some(should_pause) = self.pause_coord.set_policy(policy) {
                    self.apply_pause_transition(should_pause);
                }
                self.evaluate_occlusion();
            }
            IDM_PAUSE_BATTERY => {
                let next = !self.config.pause_on_battery;
                self.config.pause_on_battery = next;
                let _ = self.config.save();
                if let Some(should_pause) = self.pause_coord.set_pause_on_battery(next) {
                    self.apply_pause_transition(should_pause);
                }
                self.sync_pause_reason(PauseReasons::BATTERY, is_on_battery());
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
            id if (IDM_MONITOR_BASE..=IDM_MONITOR_MAX).contains(&id) => {
                let idx = (id - IDM_MONITOR_BASE) as usize;
                self.config.monitor_index = idx;
                let _ = self.config.save();
                self.active_monitor();
                if let Err(e) = self.wallpaper.reposition(&self.monitor) {
                    log_warn!("reposition failed on monitor switch: {}", e);
                }
                self.media
                    .set_target_size(self.monitor.width(), self.monitor.height());
                self.evaluate_occlusion();
                self.write_status_snapshot();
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
            if !state.wallpaper_shown && state.media.telemetry().frame_count >= 1 {
                state.wallpaper.set_visible(true);
                state.wallpaper_shown = true;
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
                let tel = state.media.telemetry();
                let res = if tel.video_width > 0 && tel.video_height > 0 {
                    Some((tel.video_width, tel.video_height))
                } else {
                    None
                };
                let monitors = enumerate_monitors();
                let s = state.strings();
                state.tray.show_context_menu(
                    state.pause_coord.localized_label(s),
                    state.pause_coord.is_paused(),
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
            state.active_monitor();
            if let Err(e) = state.wallpaper.reposition(&state.monitor) {
                log_warn!("reposition failed: {}", e);
            }
            state
                .media
                .set_target_size(state.monitor.width(), state.monitor.height());
            state.write_status_snapshot();
            LRESULT(0)
        }
        WM_POWERBROADCAST => {
            if wparam.0 as u32 == PBT_APMPOWERSTATUSCHANGE {
                state.sync_pause_reason(PauseReasons::BATTERY, is_on_battery());
            } else if wparam.0 as u32 == PBT_POWERSETTINGCHANGE && lparam.0 != 0 {
                let setting = &*(lparam.0 as *const POWERBROADCAST_SETTING);
                if setting.PowerSetting == GUID_CONSOLE_DISPLAY_STATE && setting.DataLength >= 1 {
                    let display_state = setting.Data[0];
                    state.sync_pause_reason(PauseReasons::DISPLAY_OFF, display_state == 0);
                }
            }
            LRESULT(1)
        }
        WM_WTSSESSION_CHANGE => {
            match wparam.0 as u32 {
                WTS_SESSION_LOCK => state.sync_pause_reason(PauseReasons::SESSION_LOCKED, true),
                WTS_SESSION_UNLOCK => state.sync_pause_reason(PauseReasons::SESSION_LOCKED, false),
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
                        state.load_video(Path::new(path_str));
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

    let monitors = enumerate_monitors();
    let monitor = monitors
        .get(config.monitor_index)
        .or_else(|| monitors.first())
        .copied()
        .ok_or(VeilError::DesktopLayerNotFound)?;

    log_info!(
        "Runtime packaging: {}",
        if is_packaged() { "packaged (MSIX)" } else { "portable" }
    );
    log_info!(
        "Target monitor #{}: {}x{} at ({},{})",
        monitor.index,
        monitor.width(),
        monitor.height(),
        monitor.rect.left,
        monitor.rect.top
    );

    let host_hwnd = create_host_window()?;
    let taskbar_created_msg = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };

    let wallpaper = WallpaperWindow::create(&monitor)?;
    let gpu = GpuDevice::new(config.gpu_preference)?;
    let compositor = DCompCompositor::new(
        &gpu,
        wallpaper.hwnd(),
        monitor.width() as u32,
        monitor.height() as u32,
    )?;

    let mut pause_coord = PauseCoordinator::new(config.pause_policy, config.pause_on_battery);
    if is_on_battery() {
        pause_coord.set_reason(PauseReasons::BATTERY, true);
    }
    if is_monitor_occluded(&monitor, config.pause_policy) {
        pause_coord.set_reason(PauseReasons::OCCLUDED, true);
    }

    let media = ReaderVideoEngine::new(
        &gpu,
        compositor.swap_chain(),
        host_hwnd,
        (monitor.width(), monitor.height()),
        config.fit_mode,
        pause_coord.is_paused(),
        start_instant,
    )?;

    let s = i18n::strings(config.language.resolve());
    let tray = TrayIcon::new(host_hwnd, s.starting)?;

    let mut state = Box::new(AppState {
        host_hwnd,
        config,
        monitor,
        wallpaper,
        gpu,
        compositor,
        media,
        pause_coord,
        tray,
        taskbar_created_msg,
        status_file: opts.status_file,
        wallpaper_shown: false,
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

    let initial_path = state
        .config
        .video_path
        .clone()
        .filter(|p| p.is_file())
        .or_else(|| open_video_dialog(host_hwnd, s));

    if let Some(path) = initial_path {
        state.load_video(&path);
    } else {
        state.tray.set_tooltip(s.no_video_tooltip);
        state.tray.show_balloon("Veil", s.tray_running_balloon);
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
    state.media.shutdown();
    drop(state);
    unsafe {
        let _ = DestroyWindow(host_hwnd);
    }
    Ok(())
}
