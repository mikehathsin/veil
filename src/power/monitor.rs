use crate::config::PausePolicy;
use crate::desktop::MonitorInfo;
use std::sync::atomic::{AtomicIsize, Ordering};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
};
use windows::Win32::System::Power::{
    GetSystemPowerStatus, RegisterPowerSettingNotification, UnregisterPowerSettingNotification,
    HPOWERNOTIFY, SYSTEM_POWER_STATUS,
};
use windows::Win32::System::RemoteDesktop::{
    WTSRegisterSessionNotification, WTSUnRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION,
};
use windows::Win32::System::SystemServices::GUID_CONSOLE_DISPLAY_STATE;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetLayeredWindowAttributes, GetWindowLongPtrW, GetWindowRect,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, IsZoomed, PostMessageW, CHILDID_SELF,
    DEVICE_NOTIFY_WINDOW_HANDLE, EVENT_OBJECT_LOCATIONCHANGE, EVENT_SYSTEM_FOREGROUND,
    EVENT_SYSTEM_MINIMIZEEND, EVENT_SYSTEM_MINIMIZESTART, GWL_EXSTYLE, LAYERED_WINDOW_ATTRIBUTES_FLAGS,
    LWA_ALPHA, OBJID_WINDOW, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_APP, WS_EX_LAYERED,
    WS_EX_TOOLWINDOW,
};

pub const WM_VEIL_OCCLUSION_EVENT: u32 = WM_APP + 2;

static HOOK_TARGET_HWND: AtomicIsize = AtomicIsize::new(0);

unsafe extern "system" fn win_event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    _hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _id_event_thread: u32,
    _dwms_event_time: u32,
) {
    if event == EVENT_OBJECT_LOCATIONCHANGE
        && (id_object != OBJID_WINDOW.0 || id_child != CHILDID_SELF as i32)
    {
        return;
    }

    let raw = HOOK_TARGET_HWND.load(Ordering::Relaxed);
    if raw != 0 {
        let target = HWND(raw as *mut core::ffi::c_void);
        let _ = PostMessageW(target, WM_VEIL_OCCLUSION_EVENT, WPARAM(event as usize), LPARAM(0));
    }
}

pub struct WinEventWatcher {
    hooks: Vec<HWINEVENTHOOK>,
}

impl WinEventWatcher {
    pub fn start(host_hwnd: HWND) -> Self {
        HOOK_TARGET_HWND.store(host_hwnd.0 as isize, Ordering::Relaxed);
        let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
        let ranges = [
            (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
            (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
            (EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE),
        ];

        let mut hooks = Vec::with_capacity(ranges.len());
        for (min_ev, max_ev) in ranges {
            let h = unsafe { SetWinEventHook(min_ev, max_ev, None, Some(win_event_proc), 0, 0, flags) };
            if !h.is_invalid() {
                hooks.push(h);
            }
        }
        Self { hooks }
    }
}

impl Drop for WinEventWatcher {
    fn drop(&mut self) {
        HOOK_TARGET_HWND.store(0, Ordering::Relaxed);
        for h in self.hooks.drain(..) {
            unsafe {
                let _ = UnhookWinEvent(h);
            }
        }
    }
}

pub struct SessionPowerWatcher {
    host_hwnd: HWND,
    wts_registered: bool,
    power_notify: Option<HPOWERNOTIFY>,
}

impl SessionPowerWatcher {
    pub fn start(host_hwnd: HWND) -> Self {
        let wts_registered =
            unsafe { WTSRegisterSessionNotification(host_hwnd, NOTIFY_FOR_THIS_SESSION) }.is_ok();
        let power_notify = unsafe {
            RegisterPowerSettingNotification(
                host_hwnd,
                &GUID_CONSOLE_DISPLAY_STATE,
                DEVICE_NOTIFY_WINDOW_HANDLE,
            )
        }
        .ok();

        Self {
            host_hwnd,
            wts_registered,
            power_notify,
        }
    }
}

impl Drop for SessionPowerWatcher {
    fn drop(&mut self) {
        unsafe {
            if let Some(h) = self.power_notify.take() {
                let _ = UnregisterPowerSettingNotification(h);
            }
            if self.wts_registered {
                let _ = WTSUnRegisterSessionNotification(self.host_hwnd);
            }
        }
    }
}

pub fn is_on_battery() -> bool {
    let mut status = SYSTEM_POWER_STATUS::default();
    if unsafe { GetSystemPowerStatus(&mut status) }.is_ok() {
        status.ACLineStatus == 0
    } else {
        false
    }
}

fn rect_area(r: RECT) -> i64 {
    let w = (r.right - r.left).max(0) as i64;
    let h = (r.bottom - r.top).max(0) as i64;
    w * h
}

fn intersection_area(a: RECT, b: RECT) -> i64 {
    let left = a.left.max(b.left);
    let top = a.top.max(b.top);
    let right = a.right.min(b.right);
    let bottom = a.bottom.min(b.bottom);
    if right <= left || bottom <= top {
        0
    } else {
        (right - left) as i64 * (bottom - top) as i64
    }
}

pub fn is_monitor_occluded(target_monitor: &MonitorInfo, policy: PausePolicy) -> bool {
    if policy == PausePolicy::Never {
        return false;
    }

    struct Search<'a> {
        monitor: &'a MonitorInfo,
        policy: PausePolicy,
        own_pid: u32,
        occluded: bool,
    }

    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let state = &mut *(lparam.0 as *mut Search<'_>);

        if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            return BOOL(1);
        }

        let mut pid: u32 = 0;
        let _ = GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == state.own_pid {
            return BOOL(1);
        }

        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        if (ex_style & WS_EX_TOOLWINDOW.0) != 0 {
            return BOOL(1);
        }

        // Skip cloaked UWP/Win11 virtual-desktop windows
        let mut cloaked: u32 = 0;
        if DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut cloaked as *mut u32 as *mut _,
            std::mem::size_of::<u32>() as u32,
        )
        .is_ok()
            && cloaked != 0
        {
            return BOOL(1);
        }

        // Skip zero-alpha layered windows
        if (ex_style & WS_EX_LAYERED.0) != 0 {
            let mut alpha: u8 = 255;
            let mut flags = LAYERED_WINDOW_ATTRIBUTES_FLAGS::default();
            if GetLayeredWindowAttributes(hwnd, None, Some(&mut alpha), Some(&mut flags)).is_ok()
                && (flags.0 & LWA_ALPHA.0) != 0
                && alpha == 0
            {
                return BOOL(1);
            }
        }

        let mut cls_buf = [0u16; 128];
        let cls_len = GetClassNameW(hwnd, &mut cls_buf) as usize;
        if cls_len > 0 {
            let cls = String::from_utf16_lossy(&cls_buf[..cls_len]);
            if matches!(
                cls.as_str(),
                "Progman"
                    | "WorkerW"
                    | "Shell_TrayWnd"
                    | "Shell_SecondaryTrayWnd"
                    | "Windows.UI.Core.CoreWindow"
            ) {
                return BOOL(1);
            }
        }

        let mut win_rect = RECT::default();
        if DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut win_rect as *mut RECT as *mut _,
            std::mem::size_of::<RECT>() as u32,
        )
        .is_err()
            && GetWindowRect(hwnd, &mut win_rect).is_err()
        {
            return BOOL(1);
        }

        match state.policy {
            PausePolicy::Never => return BOOL(0),
            PausePolicy::Fullscreen => {
                let mon_area = rect_area(state.monitor.rect);
                if mon_area > 0 {
                    let inter = intersection_area(win_rect, state.monitor.rect);
                    if inter * 100 >= mon_area * 98 {
                        state.occluded = true;
                        return BOOL(0);
                    }
                }
            }
            PausePolicy::Maximized => {
                let work_area = rect_area(state.monitor.work_area);
                if work_area > 0 {
                    let inter = intersection_area(win_rect, state.monitor.work_area);
                    let is_zoomed = IsZoomed(hwnd).as_bool();
                    if (is_zoomed && inter * 2 >= work_area) || (inter * 100 >= work_area * 95) {
                        state.occluded = true;
                        return BOOL(0);
                    }
                }
            }
        }

        BOOL(1)
    }

    let own_pid = unsafe { GetCurrentProcessId() };
    let mut search = Search {
        monitor: target_monitor,
        policy,
        own_pid,
        occluded: false,
    };
    unsafe {
        let _ = EnumWindows(
            Some(enum_proc),
            LPARAM(&mut search as *mut Search<'_> as isize),
        );
    }
    search.occluded
}
