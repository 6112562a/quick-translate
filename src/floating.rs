use crate::desktop::Handle;
use async_channel::Sender;
use std::{
    cell::Cell,
    mem::size_of,
    ptr::{null, null_mut},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Input::KeyboardAndMouse::{ReleaseCapture, SetCapture},
            WindowsAndMessaging::*,
        },
    },
    core::w,
};

const CLASS: *const u16 = w!("QuickTranslateFloatingIcon");
pub enum Event {
    Open,
    Moved((i32, i32)),
}
pub struct Floating {
    hwnd: HWND,
    state: Box<State>,
}
struct State {
    events: Sender<Event>,
    drag: Cell<Option<Drag>>,
    side: i32,
    threshold: i32,
}
#[derive(Clone, Copy)]
struct Drag {
    mouse: (i32, i32),
    origin: (i32, i32),
    moved: bool,
}

impl Floating {
    pub fn new(anchor: Handle, scale: f32, events: Sender<Event>) -> Option<Self> {
        let side = (44.0 * scale).round() as i32;
        let state = Box::new(State {
            events,
            drag: Cell::new(None),
            side,
            threshold: (18.0 * scale).round() as i32,
        });
        unsafe {
            let instance = GetModuleHandleW(null());
            let class = WNDCLASSW {
                lpfnWndProc: Some(window_proc),
                hInstance: instance,
                lpszClassName: CLASS,
                hCursor: LoadCursorW(null_mut(), IDC_HAND),
                ..Default::default()
            };
            RegisterClassW(&class);
            let r = anchor.rect();
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                CLASS,
                w!("轻译悬浮图标"),
                WS_POPUP,
                r.left,
                r.top,
                side,
                side,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            if hwnd.is_null() {
                return None;
            }
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, (&*state as *const State) as isize);
            let window = Self { hwnd, state };
            render_icon(hwnd, side).then_some(window)
        }
    }
    pub fn show(&self, anchor: Handle, position: Option<(i32, i32)>) {
        let anchor_rect = anchor.rect();
        let side = self.state.side;
        let (point, work, threshold) = match position {
            Some(point) => (point, work_at(point, side), None),
            None => (
                (
                    (anchor_rect.left + anchor_rect.right - side) / 2,
                    (anchor_rect.top + anchor_rect.bottom - side) / 2,
                ),
                anchor.work(),
                Some(i32::MAX),
            ),
        };
        move_to(self.hwnd, fit(point, work, side, threshold));
        unsafe {
            ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
        }
    }
    pub fn hide(&self) {
        unsafe {
            ShowWindow(self.hwnd, SW_HIDE);
        }
    }
}
impl Drop for Floating {
    fn drop(&mut self) {
        unsafe {
            SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
            DestroyWindow(self.hwnd);
        }
    }
}

fn work_at((x, y): (i32, i32), side: i32) -> RECT {
    unsafe {
        let monitor = MonitorFromPoint(
            POINT {
                x: x.saturating_add(side / 2),
                y: y.saturating_add(side / 2),
            },
            MONITOR_DEFAULTTONEAREST,
        );
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        GetMonitorInfoW(monitor, &mut info);
        info.rcWork
    }
}
fn fit((x, y): (i32, i32), work: RECT, side: i32, snap: Option<i32>) -> (i32, i32) {
    let right = (work.right - side).max(work.left);
    let bottom = (work.bottom - side).max(work.top);
    let x = x.clamp(work.left, right);
    let y = y.clamp(work.top, bottom);
    let Some(threshold) = snap else { return (x, y) };
    let (distance, point) = [
        (x - work.left, (work.left, y)),
        (right - x, (right, y)),
        (y - work.top, (x, work.top)),
        (bottom - y, (x, bottom)),
    ]
    .into_iter()
    .min_by_key(|(distance, _)| *distance)
    .unwrap();
    if distance <= threshold { point } else { (x, y) }
}
fn move_to(hwnd: HWND, (x, y): (i32, i32)) {
    unsafe {
        SetWindowPos(
            hwnd,
            null_mut(),
            x,
            y,
            0,
            0,
            SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER,
        );
    }
}

fn mouse_position(hwnd: HWND, lp: LPARAM) -> (i32, i32) {
    let mut p = POINT {
        x: lp as i16 as i32,
        y: (lp >> 16) as i16 as i32,
    };
    unsafe {
        ClientToScreen(hwnd, &mut p);
    }
    (p.x, p.y)
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const State;
        if let Some(state) = state.as_ref() {
            match msg {
                WM_LBUTTONDOWN => {
                    let mut r = RECT::default();
                    GetWindowRect(hwnd, &mut r);
                    state.drag.set(Some(Drag {
                        mouse: mouse_position(hwnd, lp),
                        origin: (r.left, r.top),
                        moved: false,
                    }));
                    SetCapture(hwnd);
                    return 0;
                }
                WM_MOUSEMOVE | WM_LBUTTONUP => {
                    if let Some(mut drag) = state.drag.get() {
                        let (x, y) = mouse_position(hwnd, lp);
                        let delta = (x - drag.mouse.0, y - drag.mouse.1);
                        drag.moved |= delta.0.abs() + delta.1.abs() >= 4;
                        let point = (drag.origin.0 + delta.0, drag.origin.1 + delta.1);
                        if msg == WM_MOUSEMOVE {
                            state.drag.set(Some(drag));
                            if drag.moved {
                                move_to(hwnd, point);
                            }
                        } else {
                            state.drag.set(None);
                            ReleaseCapture();
                            let event = if drag.moved {
                                let point = fit(
                                    point,
                                    work_at(point, state.side),
                                    state.side,
                                    Some(state.threshold),
                                );
                                move_to(hwnd, point);
                                Event::Moved(point)
                            } else {
                                Event::Open
                            };
                            let _ = state.events.try_send(event);
                        }
                        return 0;
                    }
                }
                WM_CAPTURECHANGED | WM_CANCELMODE => {
                    if let Some(drag) = state.drag.take() {
                        move_to(hwnd, drag.origin);
                    }
                }
                _ => {}
            }
        }
        DefWindowProcW(hwnd, msg, wp, lp)
    }
}

fn render_icon(hwnd: HWND, side: i32) -> bool {
    let Ok(icon) = image::load_from_memory_with_format(
        include_bytes!("../assets/icon-128.png"),
        image::ImageFormat::Png,
    ) else {
        return false;
    };
    let mut pixels = icon
        .resize_exact(
            side as u32,
            side as u32,
            image::imageops::FilterType::Triangle,
        )
        .into_rgba8();
    for pixel in pixels.pixels_mut() {
        let [r, g, b, a] = pixel.0;
        let premultiply = |c| ((u16::from(c) * u16::from(a) + 127) / 255) as u8;
        pixel.0 = [premultiply(b), premultiply(g), premultiply(r), a];
    }
    unsafe {
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() {
            return false;
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: side,
                biHeight: -side,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = null_mut();
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if bitmap.is_null() {
            DeleteDC(dc);
            return false;
        }
        let previous = SelectObject(dc, bitmap);
        std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast(), pixels.len());
        let ok = UpdateLayeredWindow(
            hwnd,
            null_mut(),
            null(),
            &SIZE { cx: side, cy: side },
            dc,
            &POINT::default(),
            0,
            &BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            },
            ULW_ALPHA,
        ) != 0;
        SelectObject(dc, previous);
        DeleteObject(bitmap);
        DeleteDC(dc);
        ok
    }
}

#[test]
fn floating_position_snaps_only_near_edges() {
    let work = RECT {
        left: -800,
        top: 0,
        right: 0,
        bottom: 600,
    };
    assert_eq!(fit((-300, 200), work, 44, Some(18)), (-300, 200));
    assert_eq!(fit((-787, 200), work, 44, Some(18)), (-800, 200));
    assert_eq!(fit((-60, 200), work, 44, Some(18)), (-44, 200));
    assert_eq!(fit((-300, 548), work, 44, Some(18)), (-300, 556));
    assert_eq!(fit((-60, 200), work, 44, None), (-60, 200));
    assert_eq!(fit((100, 900), work, 44, None), (-44, 556));
}
