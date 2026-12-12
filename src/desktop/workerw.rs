use crate::desktop::MonitorInfo;
use crate::error::{Result, VeilError};
use crate::log_info;
use serde::Serialize;
use windows::core::w;
use windows::Win32::Foundation::{
    BOOL, COLORREF, ERROR_CLASS_ALREADY_EXISTS, HWND, LPARAM, LRESULT, POINT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    InvalidateRect, MapWindowPoints, RedrawWindow, HBRUSH, RDW_ALLCHILDREN, RDW_INVALIDATE,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, EnumWindows, FindWindowExW, FindWindowW,
    GetWindowLongPtrW, IsWindow, RegisterClassExW, SendMessageTimeoutW, SetLayeredWindowAttributes,
    SetParent, SetWindowLongPtrW, SetWindowPos, ShowWindow, CS_HREDRAW, CS_VREDRAW, GWL_EXSTYLE,
    GWL_STYLE, HWND_TOP, LWA_ALPHA, SMTO_NORMAL, SWP_FRAMECHANGED, SWP_HIDEWINDOW, SWP_NOACTIVATE,
    SW_HIDE, SW_SHOWNOACTIVATE, WNDCLASSEXW, WS_BORDER, WS_CAPTION, WS_CHILD, WS_CLIPCHILDREN,
    WS_CLIPSIBLINGS, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW,
    WS_POPUP, WS_THICKFRAME, WS_VISIBLE,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum DesktopMode {
    RaisedProgman,
    ClassicWorkerW,
}

#[derive(Debug, Clone, Copy)]
pub struct DesktopTarget {
    pub mode: DesktopMode,
    pub parent: HWND,
    pub insert_after: Option<HWND>,
}

fn find_window_opt(class_name: windows::core::PCWSTR) -> Option<HWND> {
    unsafe { FindWindowW(class_name, None) }
        .ok()
        .filter(|h| !h.is_invalid())
}

fn find_child_opt(
    parent: Option<HWND>,
    after: Option<HWND>,
    class_name: windows::core::PCWSTR,
) -> Option<HWND> {
    unsafe { FindWindowExW(parent.unwrap_or_default(), after.unwrap_or_default(), class_name, None) }
        .ok()
        .filter(|h| !h.is_invalid())
}

fn spawn_workerw(progman: HWND, wparam: usize, lparam: isize) {
    let mut result: usize = 0;
    unsafe {
        let _ = SendMessageTimeoutW(
            progman,
            0x052C,
            WPARAM(wparam),
            LPARAM(lparam),
            SMTO_NORMAL,
            1000,
            Some(&mut result),
        );
    }
}

fn find_classic_workerw() -> Option<HWND> {
    struct Search {
        defview_owner: Option<HWND>,
    }

    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let state = &mut *(lparam.0 as *mut Search);
        if find_child_opt(Some(hwnd), None, w!("SHELLDLL_DefView")).is_some() {
            state.defview_owner = Some(hwnd);
            return BOOL(0);
        }
        BOOL(1)
    }

    let mut search = Search {
        defview_owner: None,
    };
    unsafe {
        let _ = EnumWindows(
            Some(enum_proc),
            LPARAM(&mut search as *mut Search as isize),
        );
    }
    let owner = search.defview_owner?;
    find_child_opt(None, Some(owner), w!("WorkerW"))
}

pub fn discover_desktop_target() -> Result<DesktopTarget> {
    let progman = find_window_opt(w!("Progman")).ok_or(VeilError::DesktopLayerNotFound)?;

    // Ensure Explorer spawns its WorkerW layer.
    spawn_workerw(progman, 0xD, 0x1);

    let progman_ex = unsafe { GetWindowLongPtrW(progman, GWL_EXSTYLE) } as u32;
    let defview = find_child_opt(Some(progman), None, w!("SHELLDLL_DefView"));
    let child_workerw = find_child_opt(Some(progman), None, w!("WorkerW"));

    if (progman_ex & WS_EX_NOREDIRECTIONBITMAP.0) != 0
        && (defview.is_some() || child_workerw.is_some())
    {
        log_info!(
            "Desktop mode: RaisedProgman (progman={:?}, defview={:?}, workerw={:?})",
            progman,
            defview,
            child_workerw
        );
        return Ok(DesktopTarget {
            mode: DesktopMode::RaisedProgman,
            parent: progman,
            insert_after: defview,
        });
    }

    if let Some(workerw) = find_classic_workerw() {
        log_info!("Desktop mode: ClassicWorkerW (workerw={:?})", workerw);
        return Ok(DesktopTarget {
            mode: DesktopMode::ClassicWorkerW,
            parent: workerw,
            insert_after: None,
        });
    }

    // Retry once with (0, 0) payload for older Windows 10/11 builds.
    spawn_workerw(progman, 0, 0);
    if let Some(workerw) = find_classic_workerw() {
        log_info!(
            "Desktop mode: ClassicWorkerW after fallback spawn (workerw={:?})",
            workerw
        );
        return Ok(DesktopTarget {
            mode: DesktopMode::ClassicWorkerW,
            parent: workerw,
            insert_after: None,
        });
    }

    Err(VeilError::DesktopLayerNotFound)
}

unsafe extern "system" fn wallpaper_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

pub struct WallpaperWindow {
    hwnd: HWND,
    target: DesktopTarget,
}

fn create_raw_window(monitor: &MonitorInfo) -> Result<HWND> {
    let hinstance = unsafe { GetModuleHandleW(None) }
        .map_err(|e| VeilError::Win32("GetModuleHandleW", e))?;

    let class_name = w!("VeilWallpaperClass");
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(wallpaper_wndproc),
        hInstance: hinstance.into(),
        hbrBackground: HBRUSH::default(),
        lpszClassName: class_name,
        ..Default::default()
    };

    let atom = unsafe { RegisterClassExW(&wc) };
    if atom == 0 {
        let err = windows::core::Error::from_win32();
        if err.code() != ERROR_CLASS_ALREADY_EXISTS.to_hresult() {
            return Err(VeilError::Win32("RegisterClassExW(VeilWallpaperClass)", err));
        }
    }

    let ex_style = WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_LAYERED;
    let init_style = WS_POPUP | WS_CLIPSIBLINGS | WS_CLIPCHILDREN;

    let hwnd = unsafe {
        CreateWindowExW(
            ex_style,
            class_name,
            w!("Veil Wallpaper"),
            init_style,
            monitor.rect.left,
            monitor.rect.top,
            monitor.width(),
            monitor.height(),
            None,
            None,
            hinstance,
            None,
        )
    }
    .map_err(|e| VeilError::Win32("CreateWindowExW(VeilWallpaperClass)", e))?;

    unsafe {
        SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA)
            .map_err(|e| VeilError::Win32("SetLayeredWindowAttributes", e))?;
    }

    Ok(hwnd)
}

impl WallpaperWindow {
    pub fn create(monitor: &MonitorInfo) -> Result<Self> {
        let target = discover_desktop_target()?;
        let hwnd = create_raw_window(monitor)?;
        let win = Self { hwnd, target };
        win.attach_and_position(monitor, false)?;
        Ok(win)
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    pub fn mode(&self) -> DesktopMode {
        self.target.mode
    }

    pub fn set_visible(&self, visible: bool) {
        unsafe {
            let cmd = if visible { SW_SHOWNOACTIVATE } else { SW_HIDE };
            let _ = ShowWindow(self.hwnd, cmd);
        }
    }

    pub fn is_alive(&self) -> bool {
        unsafe { IsWindow(self.hwnd).as_bool() && IsWindow(self.target.parent).as_bool() }
    }

    pub fn reattach(&mut self, monitor: &MonitorInfo, visible: bool) -> Result<()> {
        self.target = discover_desktop_target()?;
        if !unsafe { IsWindow(self.hwnd).as_bool() } {
            log_info!("Wallpaper HWND was destroyed with Explorer; recreating...");
            self.hwnd = create_raw_window(monitor)?;
        }
        self.attach_and_position(monitor, visible)
    }

    pub fn reposition(&self, monitor: &MonitorInfo) -> Result<()> {
        let (x, y, w, h) = self.map_monitor_to_parent(monitor);
        let insert_after = self.target.insert_after.unwrap_or(HWND_TOP);
        unsafe {
            SetWindowPos(self.hwnd, insert_after, x, y, w, h, SWP_NOACTIVATE)
                .map_err(|e| VeilError::Win32("SetWindowPos(reposition)", e))?;
        }
        Ok(())
    }

    fn attach_and_position(&self, monitor: &MonitorInfo, visible: bool) -> Result<()> {
        unsafe {
            SetParent(self.hwnd, self.target.parent)
                .map_err(|e| VeilError::Win32("SetParent", e))?;

            let cur_style = GetWindowLongPtrW(self.hwnd, GWL_STYLE) as u32;
            let drop_bits = (WS_POPUP | WS_CAPTION | WS_THICKFRAME | WS_BORDER | WS_VISIBLE).0;
            let add_bits = (WS_CHILD | WS_CLIPSIBLINGS | WS_CLIPCHILDREN).0
                | if visible { WS_VISIBLE.0 } else { 0 };
            let next_style = (cur_style & !drop_bits) | add_bits;
            SetWindowLongPtrW(self.hwnd, GWL_STYLE, next_style as isize);
        }

        let (x, y, w, h) = self.map_monitor_to_parent(monitor);
        let insert_after = self.target.insert_after.unwrap_or(HWND_TOP);
        let vis_flag = if visible {
            windows::Win32::UI::WindowsAndMessaging::SWP_SHOWWINDOW
        } else {
            SWP_HIDEWINDOW
        };

        unsafe {
            SetWindowPos(
                self.hwnd,
                insert_after,
                x,
                y,
                w,
                h,
                SWP_NOACTIVATE | SWP_FRAMECHANGED | vis_flag,
            )
            .map_err(|e| VeilError::Win32("SetWindowPos(attach)", e))?;
        }

        log_info!(
            "Attached WallpaperWindow hwnd={:?} under parent={:?} insert_after={:?} rect=({},{},{}x{}) visible={}",
            self.hwnd,
            self.target.parent,
            insert_after,
            x,
            y,
            w,
            h,
            visible
        );
        Ok(())
    }

    fn map_monitor_to_parent(&self, monitor: &MonitorInfo) -> (i32, i32, i32, i32) {
        let mut pts = [
            POINT {
                x: monitor.rect.left,
                y: monitor.rect.top,
            },
            POINT {
                x: monitor.rect.right,
                y: monitor.rect.bottom,
            },
        ];
        unsafe {
            let _ = MapWindowPoints(None, self.target.parent, &mut pts);
        }
        let x = pts[0].x;
        let y = pts[0].y;
        let w = (pts[1].x - pts[0].x).max(1);
        let h = (pts[1].y - pts[0].y).max(1);
        (x, y, w, h)
    }
}

impl Drop for WallpaperWindow {
    fn drop(&mut self) {
        unsafe {
            if IsWindow(self.hwnd).as_bool() {
                let _ = DestroyWindow(self.hwnd);
            }
            if IsWindow(self.target.parent).as_bool() {
                let _ = InvalidateRect(self.target.parent, None, true);
                let _ = RedrawWindow(
                    self.target.parent,
                    None,
                    None,
                    RDW_INVALIDATE | RDW_ALLCHILDREN,
                );
            }
        }
    }
}
