use gpui::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::*,
    UI::WindowsAndMessaging::*,
};

#[derive(Clone, Copy)]
pub struct Handle(isize);
pub fn handle(w: &Window) -> Handle {
    let RawWindowHandle::Win32(h) = HasWindowHandle::window_handle(w).unwrap().as_raw() else {
        unreachable!()
    };
    Handle(h.hwnd.get())
}
pub fn cursor() -> (i32, i32) {
    unsafe {
        let mut p = POINT::default();
        GetCursorPos(&mut p);
        (p.x, p.y)
    }
}
impl Handle {
    pub fn visible(self) -> bool {
        unsafe { IsWindowVisible(self.raw()) != 0 }
    }
    pub(crate) fn raw(self) -> HWND {
        self.0 as HWND
    }
    pub fn restore(self) {
        unsafe {
            let hwnd = self.raw();
            let mode = if IsIconic(hwnd) != 0 {
                SW_RESTORE
            } else {
                SW_SHOW
            };
            ShowWindowAsync(hwnd, mode);
            SetForegroundWindow(hwnd);
        }
    }
    pub fn rect(self) -> RECT {
        unsafe {
            let mut r = RECT::default();
            GetWindowRect(self.raw(), &mut r);
            r
        }
    }
    pub(crate) fn work(self) -> RECT {
        unsafe {
            let mut m = MONITORINFO::default();
            m.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            GetMonitorInfoW(
                MonitorFromWindow(self.raw(), MONITOR_DEFAULTTONEAREST),
                &mut m,
            );
            m.rcWork
        }
    }
    pub fn place(self, x: i32, y: i32, pin: bool) {
        unsafe {
            SetWindowPos(
                self.raw(),
                if pin { HWND_TOPMOST } else { HWND_NOTOPMOST },
                x,
                y,
                0,
                0,
                SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }
    pub fn beside(self, anchor: Handle, pin: bool) {
        let area = anchor.work();
        let r = self.rect();
        let parent = anchor.rect();
        let width = r.right - r.left;
        let height = r.bottom - r.top;
        let x = if parent.right + width + 8 <= area.right {
            parent.right + 8
        } else if parent.left - width - 8 >= area.left {
            parent.left - width - 8
        } else if parent.left - area.left > area.right - parent.right {
            area.left
        } else {
            (area.right - width).max(area.left)
        };
        let y = parent
            .top
            .clamp(area.top, (area.bottom - height).max(area.top));
        self.place(x, y, pin);
    }
    pub fn show(self, yes: bool) {
        unsafe {
            ShowWindowAsync(self.raw(), if yes { SW_SHOW } else { SW_HIDE });
        }
    }
}
// Request a single working-set trim after idle. Committed allocations stay valid.
pub fn trim_idle_pages() {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut std::ffi::c_void;
        fn SetProcessWorkingSetSize(process: *mut std::ffi::c_void, min: usize, max: usize) -> i32;
    }
    unsafe {
        SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}
