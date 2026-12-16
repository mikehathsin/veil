use crate::config::{Config, FitMode, MonitorMode, PausePolicy};
use crate::desktop::MonitorInfo;
use crate::error::{Result, VeilError};
use crate::i18n::{LanguageSetting, Strings};
use crate::log_warn;
use std::path::PathBuf;
use windows::core::{w, HSTRING, PCWSTR, PWSTR};
use windows::ApplicationModel::{StartupTask, StartupTaskState};
use windows::Win32::Foundation::{
    ERROR_INSUFFICIENT_BUFFER, HINSTANCE, HWND, LPARAM, POINT, WPARAM,
};
use windows::Win32::Storage::Packaging::Appx::GetCurrentPackageFullName;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_SZ,
};
use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};
use windows::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIIF_INFO, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD,
    NIM_DELETE, NIM_MODIFY, NIM_SETVERSION, NOTIFYICONDATAW, NOTIFYICON_VERSION_4,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos, GetSystemMetrics,
    LoadIconW, LoadImageW, PostMessageW, SetForegroundWindow, TrackPopupMenuEx, HICON,
    IDI_APPLICATION, IMAGE_ICON, LR_DEFAULTCOLOR, MF_CHECKED, MF_GRAYED, MF_POPUP, MF_SEPARATOR,
    MF_STRING, MF_UNCHECKED, SM_CXSMICON, SM_CYSMICON, TPM_BOTTOMALIGN, TPM_LEFTALIGN,
    TPM_RIGHTBUTTON, WM_APP, WM_NULL,
};

pub const WM_VEIL_TRAY: u32 = WM_APP + 3;

pub const IDM_PAUSE_TOGGLE: u32 = 1001;
pub const IDM_OPEN_VIDEO: u32 = 1002;
pub const IDM_FIT_COVER: u32 = 1010;
pub const IDM_FIT_CONTAIN: u32 = 1011;
pub const IDM_FIT_FILL: u32 = 1012;
pub const IDM_PAUSE_MAXIMIZED: u32 = 1020;
pub const IDM_PAUSE_FULLSCREEN: u32 = 1021;
pub const IDM_PAUSE_NEVER: u32 = 1022;
pub const IDM_PAUSE_BATTERY: u32 = 1030;
pub const IDM_AUTOSTART: u32 = 1040;
pub const IDM_QUIT: u32 = 1099;
pub const IDM_MONITOR_BASE: u32 = 1100;
pub const IDM_MONITOR_MAX: u32 = 1115;
pub const IDM_LANG_AUTO: u32 = 1120;
pub const IDM_LANG_EN: u32 = 1121;
pub const IDM_LANG_ES: u32 = 1122;
pub const IDM_LANG_PT: u32 = 1123;
pub const IDM_LANG_FR: u32 = 1124;
pub const IDM_LANG_DE: u32 = 1125;
pub const IDM_LANG_JA: u32 = 1126;
pub const IDM_LANG_ZH_HANS: u32 = 1127;
pub const IDM_MON_MODE_SINGLE: u32 = 1130;
pub const IDM_MON_MODE_DUPLICATE: u32 = 1131;
pub const IDM_MON_MODE_SPAN: u32 = 1132;
pub const IDM_MON_MODE_PER_MONITOR: u32 = 1133;
pub const IDM_PER_MON_OPEN_BASE: u32 = 1200;
pub const IDM_PER_MON_OPEN_MAX: u32 = 1215;
pub const IDM_PER_MON_FIT_COVER_BASE: u32 = 1220;
pub const IDM_PER_MON_FIT_COVER_MAX: u32 = 1235;
pub const IDM_PER_MON_FIT_CONTAIN_BASE: u32 = 1240;
pub const IDM_PER_MON_FIT_CONTAIN_MAX: u32 = 1255;
pub const IDM_PER_MON_FIT_FILL_BASE: u32 = 1260;
pub const IDM_PER_MON_FIT_FILL_MAX: u32 = 1275;

const RUN_SUBKEY: PCWSTR = w!("Software\\Microsoft\\CurrentVersion\\Run");
const RUN_VALUE: PCWSTR = w!("Veil");
pub const STARTUP_TASK_ID: &str = "VeilStartup";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutostartOutcome {
    Enabled,
    Disabled,
    DisabledByUser,
    DisabledByPolicy,
}

/// Loads the embedded PE icon resource (`ID = 1`, generated from `assets/veil.ico`)
/// at the system small-icon dimensions, falling back to the default application icon
/// if the current binary lacks the resource (e.g., unit-test binaries).
fn build_tray_icon() -> Result<HICON> {
    unsafe {
        let hinstance: HINSTANCE = GetModuleHandleW(None)
            .map_err(|e| VeilError::Win32("GetModuleHandleW", e))?
            .into();
        let cx = GetSystemMetrics(SM_CXSMICON).max(16);
        let cy = GetSystemMetrics(SM_CYSMICON).max(16);

        if let Ok(handle) = LoadImageW(
            hinstance,
            PCWSTR(std::ptr::with_exposed_provenance(1)),
            IMAGE_ICON,
            cx,
            cy,
            LR_DEFAULTCOLOR,
        ) {
            return Ok(HICON(handle.0));
        }

        LoadIconW(None, IDI_APPLICATION).map_err(|e| VeilError::Win32("LoadIconW", e))
    }
}

struct MtaGuard;

impl Drop for MtaGuard {
    fn drop(&mut self) {
        unsafe { RoUninitialize() };
    }
}

/// Runs a WinRT operation on a dedicated MTA worker thread so calling `get()` from
/// the Win32 STA UI thread cannot deadlock waiting on async completions.
fn with_mta_winrt<T, F>(f: F) -> Result<T>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T> + Send + 'static,
{
    std::thread::spawn(move || {
        unsafe {
            RoInitialize(RO_INIT_MULTITHREADED)
                .map_err(|e| VeilError::Win32("RoInitialize", e))?;
        }
        let _guard = MtaGuard;
        f()
    })
    .join()
    .map_err(|_| VeilError::Config("WinRT helper thread panicked".into()))?
}

/// Returns true when running inside an MSIX / Store package identity.
pub fn is_packaged() -> bool {
    let mut len: u32 = 0;
    let err = unsafe { GetCurrentPackageFullName(&mut len, PWSTR::null()) };
    err == ERROR_INSUFFICIENT_BUFFER
}

pub fn is_autostart_enabled() -> bool {
    if is_packaged() {
        return with_mta_winrt(|| {
            let task = StartupTask::GetAsync(&HSTRING::from(STARTUP_TASK_ID))
                .map_err(|e| VeilError::Win32("StartupTask::GetAsync", e))?
                .get()
                .map_err(|e| VeilError::Win32("StartupTask::GetAsync::get", e))?;
            let state = task
                .State()
                .map_err(|e| VeilError::Win32("StartupTask::State", e))?;
            Ok(matches!(
                state,
                StartupTaskState::Enabled | StartupTaskState::EnabledByPolicy
            ))
        })
        .unwrap_or(false);
    }

    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, RUN_SUBKEY, 0, KEY_READ, &mut hkey).is_err() {
            return false;
        }
        let exists = RegQueryValueExW(hkey, RUN_VALUE, None, None, None, None).is_ok();
        let _ = RegCloseKey(hkey);
        exists
    }
}

pub fn set_autostart_enabled(enable: bool) -> Result<AutostartOutcome> {
    if is_packaged() {
        return with_mta_winrt(move || {
            let task = StartupTask::GetAsync(&HSTRING::from(STARTUP_TASK_ID))
                .map_err(|e| VeilError::Win32("StartupTask::GetAsync", e))?
                .get()
                .map_err(|e| VeilError::Win32("StartupTask::GetAsync::get", e))?;

            if enable {
                let state = task
                    .RequestEnableAsync()
                    .map_err(|e| VeilError::Win32("StartupTask::RequestEnableAsync", e))?
                    .get()
                    .map_err(|e| VeilError::Win32("StartupTask::RequestEnableAsync::get", e))?;
                Ok(match state {
                    StartupTaskState::Enabled | StartupTaskState::EnabledByPolicy => {
                        AutostartOutcome::Enabled
                    }
                    StartupTaskState::DisabledByUser => AutostartOutcome::DisabledByUser,
                    StartupTaskState::DisabledByPolicy => AutostartOutcome::DisabledByPolicy,
                    _ => AutostartOutcome::Disabled,
                })
            } else {
                task.Disable()
                    .map_err(|e| VeilError::Win32("StartupTask::Disable", e))?;
                Ok(AutostartOutcome::Disabled)
            }
        });
    }

    unsafe {
        let mut hkey = HKEY::default();
        RegOpenKeyExW(HKEY_CURRENT_USER, RUN_SUBKEY, 0, KEY_SET_VALUE, &mut hkey)
            .ok()
            .map_err(|e| VeilError::Win32("RegOpenKeyExW(Run)", e))?;

        let res = if enable {
            let exe = std::env::current_exe()?;
            let quoted = format!("\"{}\"", exe.display());
            let mut wide: Vec<u16> = quoted.encode_utf16().collect();
            wide.push(0);
            let bytes = std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
            RegSetValueExW(hkey, RUN_VALUE, 0, REG_SZ, Some(bytes))
        } else {
            RegDeleteValueW(hkey, RUN_VALUE)
        };
        let _ = RegCloseKey(hkey);
        res.ok()
            .map_err(|e| VeilError::Win32("RegSet/DeleteValueW(Run)", e))?;
        Ok(if enable {
            AutostartOutcome::Enabled
        } else {
            AutostartOutcome::Disabled
        })
    }
}

pub fn open_video_dialog(owner: HWND, s: &Strings) -> Option<PathBuf> {
    let mut file_buf = [0u16; 1024];
    let filter_str = format!(
        "{}\0*.mp4;*.mkv;*.mov;*.webm;*.wmv\0{}\0*.*\0\0",
        s.dialog_filter_video, s.dialog_filter_all
    );
    let filter: Vec<u16> = filter_str.encode_utf16().collect();
    let title: Vec<u16> = format!("{}\0", s.dialog_title).encode_utf16().collect();

    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: windows::core::PWSTR(file_buf.as_mut_ptr()),
        nMaxFile: file_buf.len() as u32,
        lpstrTitle: PCWSTR(title.as_ptr()),
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        ..Default::default()
    };

    if unsafe { GetOpenFileNameW(&mut ofn) }.as_bool() {
        let len = file_buf.iter().position(|&c| c == 0).unwrap_or(file_buf.len());
        Some(PathBuf::from(String::from_utf16_lossy(&file_buf[..len])))
    } else {
        None
    }
}

pub struct TrayIcon {
    host_hwnd: HWND,
    icon: HICON,
    added: bool,
}

impl TrayIcon {
    pub fn new(host_hwnd: HWND, tooltip: &str) -> Result<Self> {
        let icon = build_tray_icon()?;
        let mut tray = Self {
            host_hwnd,
            icon,
            added: false,
        };
        tray.register(tooltip);
        Ok(tray)
    }

    pub fn register(&mut self, tooltip: &str) {
        let mut nid = self.base_nid();
        nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
        nid.uCallbackMessage = WM_VEIL_TRAY;
        nid.hIcon = self.icon;
        nid.szTip = encode_wide(tooltip);

        unsafe {
            if Shell_NotifyIconW(NIM_ADD, &nid).as_bool() {
                nid.Anonymous.uVersion = NOTIFYICON_VERSION_4;
                let _ = Shell_NotifyIconW(NIM_SETVERSION, &nid);
                self.added = true;
            } else {
                log_warn!("Shell_NotifyIconW(NIM_ADD) failed");
            }
        }
    }

    pub fn set_tooltip(&self, tooltip: &str) {
        if !self.added {
            return;
        }
        let mut nid = self.base_nid();
        nid.uFlags = NIF_TIP | NIF_SHOWTIP;
        nid.szTip = encode_wide(tooltip);
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
        }
    }

    pub fn show_balloon(&self, title: &str, body: &str) {
        if !self.added {
            return;
        }
        let mut nid = self.base_nid();
        nid.uFlags = NIF_INFO;
        nid.dwInfoFlags = NIIF_INFO;
        nid.szInfoTitle = encode_wide(title);
        nid.szInfo = encode_wide(body);
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
        }
    }

    pub fn show_context_menu(
        &self,
        status_label: &str,
        is_paused: bool,
        cfg: &Config,
        video_res: Option<(u32, u32)>,
        monitors: &[MonitorInfo],
        s: &Strings,
    ) {
        unsafe {
            let Ok(menu) = CreatePopupMenu() else {
                return;
            };
            let Ok(fit_menu) = CreatePopupMenu() else {
                let _ = DestroyMenu(menu);
                return;
            };
            let Ok(pause_menu) = CreatePopupMenu() else {
                let _ = DestroyMenu(fit_menu);
                let _ = DestroyMenu(menu);
                return;
            };
            let Ok(mon_menu) = CreatePopupMenu() else {
                let _ = DestroyMenu(pause_menu);
                let _ = DestroyMenu(fit_menu);
                let _ = DestroyMenu(menu);
                return;
            };
            let Ok(lang_menu) = CreatePopupMenu() else {
                let _ = DestroyMenu(mon_menu);
                let _ = DestroyMenu(pause_menu);
                let _ = DestroyMenu(fit_menu);
                let _ = DestroyMenu(menu);
                return;
            };

            let header = if let Some((w, h)) = video_res {
                format!("Veil — {status_label} ({w}x{h})")
            } else {
                format!("Veil — {status_label}")
            };
            let header_w = HSTRING::from(header);
            let _ = AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, &header_w);
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);

            let pause_text = HSTRING::from(if is_paused { s.resume } else { s.pause });
            let _ = AppendMenuW(menu, MF_STRING, IDM_PAUSE_TOGGLE as usize, &pause_text);
            let open_text = HSTRING::from(s.open_video);
            let _ = AppendMenuW(menu, MF_STRING, IDM_OPEN_VIDEO as usize, &open_text);
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);

            let check = |cond: bool| if cond { MF_STRING | MF_CHECKED } else { MF_STRING | MF_UNCHECKED };

            let _ = AppendMenuW(
                fit_menu,
                check(cfg.fit_mode == FitMode::Cover),
                IDM_FIT_COVER as usize,
                &HSTRING::from(s.fit_cover),
            );
            let _ = AppendMenuW(
                fit_menu,
                check(cfg.fit_mode == FitMode::Contain),
                IDM_FIT_CONTAIN as usize,
                &HSTRING::from(s.fit_contain),
            );
            let _ = AppendMenuW(
                fit_menu,
                check(cfg.fit_mode == FitMode::Fill),
                IDM_FIT_FILL as usize,
                &HSTRING::from(s.fit_fill),
            );
            let _ = AppendMenuW(menu, MF_POPUP, fit_menu.0 as usize, &HSTRING::from(s.fit_mode));

            let _ = AppendMenuW(
                pause_menu,
                check(cfg.pause_policy == PausePolicy::Maximized),
                IDM_PAUSE_MAXIMIZED as usize,
                &HSTRING::from(s.pause_maximized),
            );
            let _ = AppendMenuW(
                pause_menu,
                check(cfg.pause_policy == PausePolicy::Fullscreen),
                IDM_PAUSE_FULLSCREEN as usize,
                &HSTRING::from(s.pause_fullscreen),
            );
            let _ = AppendMenuW(
                pause_menu,
                check(cfg.pause_policy == PausePolicy::Never),
                IDM_PAUSE_NEVER as usize,
                &HSTRING::from(s.pause_never),
            );
            let _ = AppendMenuW(menu, MF_POPUP, pause_menu.0 as usize, &HSTRING::from(s.auto_pause));

            let _ = AppendMenuW(
                mon_menu,
                check(cfg.monitor_mode == MonitorMode::Single),
                IDM_MON_MODE_SINGLE as usize,
                &HSTRING::from(s.monitor_mode_single),
            );
            let _ = AppendMenuW(
                mon_menu,
                check(cfg.monitor_mode == MonitorMode::Duplicate),
                IDM_MON_MODE_DUPLICATE as usize,
                &HSTRING::from(s.monitor_mode_duplicate),
            );
            let _ = AppendMenuW(
                mon_menu,
                check(cfg.monitor_mode == MonitorMode::Span),
                IDM_MON_MODE_SPAN as usize,
                &HSTRING::from(s.monitor_mode_span),
            );
            let _ = AppendMenuW(
                mon_menu,
                check(cfg.monitor_mode == MonitorMode::PerMonitor),
                IDM_MON_MODE_PER_MONITOR as usize,
                &HSTRING::from(s.monitor_mode_per_monitor),
            );

            if !monitors.is_empty() {
                let _ = AppendMenuW(mon_menu, MF_SEPARATOR, 0, None);
                for mon in monitors.iter().take((IDM_MONITOR_MAX - IDM_MONITOR_BASE + 1) as usize) {
                    let tag = if mon.is_primary { s.primary_tag } else { "" };
                    let label = format!(
                        "{} {} ({}x{}){}",
                        s.monitor_fmt_prefix,
                        mon.index + 1,
                        mon.width(),
                        mon.height(),
                        tag
                    );
                    let label_w = HSTRING::from(label);
                    let idx = mon.index as u32;
                    if cfg.monitor_mode == MonitorMode::PerMonitor {
                        if let Ok(sub) = CreatePopupMenu() {
                            let _ = AppendMenuW(
                                sub,
                                MF_STRING,
                                (IDM_PER_MON_OPEN_BASE + idx) as usize,
                                &HSTRING::from(s.open_video),
                            );
                            let _ = AppendMenuW(sub, MF_SEPARATOR, 0, None);
                            let fit = cfg.monitor_fit(mon.index);
                            let _ = AppendMenuW(
                                sub,
                                check(fit == FitMode::Cover),
                                (IDM_PER_MON_FIT_COVER_BASE + idx) as usize,
                                &HSTRING::from(s.fit_cover),
                            );
                            let _ = AppendMenuW(
                                sub,
                                check(fit == FitMode::Contain),
                                (IDM_PER_MON_FIT_CONTAIN_BASE + idx) as usize,
                                &HSTRING::from(s.fit_contain),
                            );
                            let _ = AppendMenuW(
                                sub,
                                check(fit == FitMode::Fill),
                                (IDM_PER_MON_FIT_FILL_BASE + idx) as usize,
                                &HSTRING::from(s.fit_fill),
                            );
                            let _ = AppendMenuW(mon_menu, MF_POPUP, sub.0 as usize, &label_w);
                        }
                    } else {
                        let _ = AppendMenuW(
                            mon_menu,
                            check(
                                cfg.monitor_mode == MonitorMode::Single
                                    && cfg.monitor_index == mon.index,
                            ),
                            (IDM_MONITOR_BASE + idx) as usize,
                            &label_w,
                        );
                    }
                }
            }
            let _ = AppendMenuW(menu, MF_POPUP, mon_menu.0 as usize, &HSTRING::from(s.monitor));

            let _ = AppendMenuW(
                menu,
                check(cfg.pause_on_battery),
                IDM_PAUSE_BATTERY as usize,
                &HSTRING::from(s.pause_on_battery),
            );
            let _ = AppendMenuW(
                menu,
                check(is_autostart_enabled()),
                IDM_AUTOSTART as usize,
                &HSTRING::from(s.start_with_windows),
            );

            let lang_choices = [
                (IDM_LANG_AUTO, LanguageSetting::Auto, s.language_auto),
                (IDM_LANG_EN, LanguageSetting::En, "English"),
                (IDM_LANG_ES, LanguageSetting::Es, "Español"),
                (IDM_LANG_PT, LanguageSetting::Pt, "Português"),
                (IDM_LANG_FR, LanguageSetting::Fr, "Français"),
                (IDM_LANG_DE, LanguageSetting::De, "Deutsch"),
                (IDM_LANG_JA, LanguageSetting::Ja, "日本語"),
                (IDM_LANG_ZH_HANS, LanguageSetting::ZhHans, "简体中文"),
            ];
            for (cmd_id, variant, label) in lang_choices {
                let _ = AppendMenuW(
                    lang_menu,
                    check(cfg.language == variant),
                    cmd_id as usize,
                    &HSTRING::from(label),
                );
            }
            let _ = AppendMenuW(menu, MF_POPUP, lang_menu.0 as usize, &HSTRING::from(s.language));

            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            let _ = AppendMenuW(menu, MF_STRING, IDM_QUIT as usize, &HSTRING::from(s.quit));

            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(self.host_hwnd);
            let _ = TrackPopupMenuEx(
                menu,
                (TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON).0,
                pt.x,
                pt.y,
                self.host_hwnd,
                None,
            );
            let _ = PostMessageW(self.host_hwnd, WM_NULL, WPARAM(0), LPARAM(0));
            let _ = DestroyMenu(menu);
        }
    }

    fn base_nid(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.host_hwnd,
            uID: 1,
            ..Default::default()
        }
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        unsafe {
            if self.added {
                let nid = self.base_nid();
                let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
                self.added = false;
            }
            if !self.icon.is_invalid() {
                let _ = DestroyIcon(self.icon);
            }
        }
    }
}

fn encode_wide<const N: usize>(text: &str) -> [u16; N] {
    let mut buf = [0u16; N];
    for (dst, src) in buf.iter_mut().take(N.saturating_sub(1)).zip(text.encode_utf16()) {
        *dst = src;
    }
    buf
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unpackaged_test_runner_reports_false() {
        assert!(!is_packaged());
    }

    #[test]
    fn startup_task_id_matches_manifest() {
        assert_eq!(STARTUP_TASK_ID, "VeilStartup");
    }
}
