use crate::config::{Config, FitMode, PausePolicy};
use crate::desktop::MonitorInfo;
use crate::error::{Result, VeilError};
use crate::log_warn;
use std::path::PathBuf;
use windows::core::{w, HSTRING, PCWSTR, PWSTR};
use windows::ApplicationModel::{StartupTask, StartupTaskState};
use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject, HBITMAP};
use windows::Win32::Storage::Packaging::Appx::GetCurrentPackageFullName;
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
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos,
    SetForegroundWindow, TrackPopupMenuEx, HICON, ICONINFO, MF_CHECKED, MF_GRAYED, MF_POPUP,
    MF_SEPARATOR, MF_STRING, MF_UNCHECKED, PostMessageW, TPM_BOTTOMALIGN, TPM_LEFTALIGN,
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

fn build_tray_icon() -> Result<HICON> {
    const SIZE: i32 = 32;
    let mut pixels = vec![0u8; (SIZE * SIZE * 4) as usize];
    let center = (SIZE as f32 - 1.0) * 0.5;

    for y in 0..SIZE {
        for x in 0..SIZE {
            let dx = x as f32 - center;
            let dy = y as f32 - center;
            let dist = (dx * dx + dy * dy).sqrt();
            let idx = ((y * SIZE + x) * 4) as usize;

            // BGRA premultiplied-compatible 32-bit DIB
            if dist <= 14.5 {
                if dist >= 10.2 {
                    // Emerald ring (#34D399 -> B=153, G=211, R=52)
                    let alpha = if dist > 13.5 {
                        ((14.5 - dist).clamp(0.0, 1.0) * 255.0) as u8
                    } else {
                        255
                    };
                    pixels[idx] = 153;
                    pixels[idx + 1] = 211;
                    pixels[idx + 2] = 52;
                    pixels[idx + 3] = alpha;
                } else {
                    // Deep slate center (#0F172A -> B=42, G=23, R=15)
                    pixels[idx] = 42;
                    pixels[idx + 1] = 23;
                    pixels[idx + 2] = 15;
                    pixels[idx + 3] = 240;
                }
            }
        }
    }

    let mask_bytes = vec![0u8; ((SIZE / 8) * SIZE) as usize];
    unsafe {
        let color_bmp: HBITMAP = CreateBitmap(SIZE, SIZE, 1, 32, Some(pixels.as_ptr() as *const _));
        let mask_bmp: HBITMAP =
            CreateBitmap(SIZE, SIZE, 1, 1, Some(mask_bytes.as_ptr() as *const _));

        let info = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask_bmp,
            hbmColor: color_bmp,
        };
        let icon = CreateIconIndirect(&info)
            .map_err(|e| VeilError::Win32("CreateIconIndirect", e));

        let _ = DeleteObject(color_bmp);
        let _ = DeleteObject(mask_bmp);
        icon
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

pub fn open_video_dialog(owner: HWND) -> Option<PathBuf> {
    let mut file_buf = [0u16; 1024];
    let filter: Vec<u16> =
        "Video Files (*.mp4;*.mkv;*.mov;*.webm;*.wmv)\0*.mp4;*.mkv;*.mov;*.webm;*.wmv\0All Files (*.*)\0*.*\0\0"
            .encode_utf16()
            .collect();
    let title: Vec<u16> = "Select Live Wallpaper Video\0".encode_utf16().collect();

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
        write_wide(&mut nid.szTip, tooltip);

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
        write_wide(&mut nid.szTip, tooltip);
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
        write_wide(&mut nid.szInfoTitle, title);
        write_wide(&mut nid.szInfo, body);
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

            let header = if let Some((w, h)) = video_res {
                format!("Veil — {status_label} ({w}x{h})")
            } else {
                format!("Veil — {status_label}")
            };
            let header_w = HSTRING::from(header);
            let _ = AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, &header_w);
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);

            let pause_text = if is_paused { w!("Resume") } else { w!("Pause") };
            let _ = AppendMenuW(menu, MF_STRING, IDM_PAUSE_TOGGLE as usize, pause_text);
            let _ = AppendMenuW(menu, MF_STRING, IDM_OPEN_VIDEO as usize, w!("Open Video..."));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);

            let check = |cond: bool| if cond { MF_STRING | MF_CHECKED } else { MF_STRING | MF_UNCHECKED };

            let _ = AppendMenuW(
                fit_menu,
                check(cfg.fit_mode == FitMode::Cover),
                IDM_FIT_COVER as usize,
                w!("Cover (Crop to Fill)"),
            );
            let _ = AppendMenuW(
                fit_menu,
                check(cfg.fit_mode == FitMode::Contain),
                IDM_FIT_CONTAIN as usize,
                w!("Contain (Letterbox)"),
            );
            let _ = AppendMenuW(
                fit_menu,
                check(cfg.fit_mode == FitMode::Fill),
                IDM_FIT_FILL as usize,
                w!("Fill (Stretch)"),
            );
            let _ = AppendMenuW(menu, MF_POPUP, fit_menu.0 as usize, w!("Fit Mode"));

            let _ = AppendMenuW(
                pause_menu,
                check(cfg.pause_policy == PausePolicy::Maximized),
                IDM_PAUSE_MAXIMIZED as usize,
                w!("Maximized & Fullscreen"),
            );
            let _ = AppendMenuW(
                pause_menu,
                check(cfg.pause_policy == PausePolicy::Fullscreen),
                IDM_PAUSE_FULLSCREEN as usize,
                w!("Fullscreen Only"),
            );
            let _ = AppendMenuW(
                pause_menu,
                check(cfg.pause_policy == PausePolicy::Never),
                IDM_PAUSE_NEVER as usize,
                w!("Never"),
            );
            let _ = AppendMenuW(menu, MF_POPUP, pause_menu.0 as usize, w!("Auto-Pause"));

            if !monitors.is_empty() {
                for mon in monitors.iter().take((IDM_MONITOR_MAX - IDM_MONITOR_BASE + 1) as usize) {
                    let tag = if mon.is_primary { " [Primary]" } else { "" };
                    let label = format!(
                        "Monitor {} ({}x{}){}",
                        mon.index + 1,
                        mon.width(),
                        mon.height(),
                        tag
                    );
                    let label_w = HSTRING::from(label);
                    let _ = AppendMenuW(
                        mon_menu,
                        check(cfg.monitor_index == mon.index),
                        (IDM_MONITOR_BASE + mon.index as u32) as usize,
                        &label_w,
                    );
                }
                let _ = AppendMenuW(menu, MF_POPUP, mon_menu.0 as usize, w!("Monitor"));
            } else {
                let _ = DestroyMenu(mon_menu);
            }

            let _ = AppendMenuW(
                menu,
                check(cfg.pause_on_battery),
                IDM_PAUSE_BATTERY as usize,
                w!("Pause on Battery"),
            );
            let _ = AppendMenuW(
                menu,
                check(is_autostart_enabled()),
                IDM_AUTOSTART as usize,
                w!("Start with Windows"),
            );
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            let _ = AppendMenuW(menu, MF_STRING, IDM_QUIT as usize, w!("Quit"));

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

fn write_wide<const N: usize>(buf: &mut [u16; N], text: &str) {
    buf.fill(0);
    for (dst, src) in buf.iter_mut().take(N.saturating_sub(1)).zip(text.encode_utf16()) {
        *dst = src;
    }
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
