use crate::desktop::Handle;
use std::{cell::RefCell, ptr::null};
use windows_sys::Win32::{
    Foundation::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{Shell::*, WindowsAndMessaging::*},
};

const ICON_ID: u32 = 1;
const NOTIFY: u32 = WM_APP + 0x352;
const HOOK: usize = 0x5154;
#[derive(Clone, Copy)]
pub enum Command {
    Restore,
    Dock,
    Hide,
    Settings,
    Exit,
}

struct Tray {
    hwnd: HWND,
    taskbar_created: u32,
    sender: async_channel::Sender<Command>,
    registered: bool,
}
thread_local! {
    // Window callbacks and GPUI run on the same UI thread. Never borrow across popup dispatch.
    static TRAY:RefCell<Option<Tray>>= const {RefCell::new(None)};
}

fn icon(small: bool) -> HICON {
    unsafe {
        let size = GetSystemMetrics(if small { SM_CXSMICON } else { SM_CXICON });
        LoadImageW(
            GetModuleHandleW(null()),
            ICON_ID as *const u16,
            IMAGE_ICON,
            size,
            size,
            LR_SHARED,
        )
    }
}

pub fn set_icons(handle: Handle) {
    for (slot, small) in [(ICON_BIG, false), (ICON_SMALL, true)] {
        let image = icon(small);
        if !image.is_null() {
            unsafe {
                SendMessageW(handle.raw(), WM_SETICON, slot as usize, image as isize);
            }
        }
    }
}

fn notify(hwnd: HWND, op: u32) -> bool {
    let mut data = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: ICON_ID,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
        uCallbackMessage: NOTIFY,
        hIcon: icon(true),
        ..Default::default()
    };
    for (out, c) in data
        .szTip
        .iter_mut()
        .zip("轻译 · 单击打开，右键查看菜单".encode_utf16())
    {
        *out = c
    }
    unsafe { Shell_NotifyIconW(op, &data) != 0 }
}

pub fn available() -> bool {
    TRAY.with(|t| t.borrow().as_ref().is_some_and(|s| s.registered))
}

pub fn install(main: Handle) -> Option<async_channel::Receiver<Command>> {
    let hwnd = main.raw();
    let (sender, receiver) = async_channel::unbounded();
    let taskbar_created =
        unsafe { RegisterWindowMessageW(windows_sys::core::w!("TaskbarCreated")) };
    if icon(true).is_null() || unsafe { SetWindowSubclass(hwnd, Some(callback), HOOK, 0) } == 0 {
        return None;
    }
    let registered = notify(hwnd, NIM_ADD);
    TRAY.with(|t| {
        *t.borrow_mut() = Some(Tray {
            hwnd,
            taskbar_created,
            sender,
            registered,
        })
    });
    Some(receiver)
}
pub fn uninstall() {
    let old = TRAY.with(|t| t.take());
    if let Some(t) = old {
        unsafe {
            RemoveWindowSubclass(t.hwnd, Some(callback), HOOK);
        }
        notify(t.hwnd, NIM_DELETE);
    }
}

fn popup(hwnd: HWND) -> Option<Command> {
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return None;
        }
        for (id, text) in [
            (1, "显示轻译 (&O)"),
            (2, "收起为贴边按钮 (&D)"),
            (3, "隐藏到托盘 (&H)"),
            (0, ""),
            (4, "翻译设置 (&S)…"),
            (0, ""),
            (5, "退出轻译 (&X)"),
        ] {
            let label: Vec<u16> = text.encode_utf16().chain([0]).collect();
            AppendMenuW(
                menu,
                if id == 0 { MF_SEPARATOR } else { MF_STRING },
                id,
                label.as_ptr(),
            );
        }
        let (x, y) = crate::desktop::cursor();
        SetForegroundWindow(hwnd);
        let choice = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, x, y, 0, hwnd, null());
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);
        match choice {
            1 => Some(Command::Restore),
            2 => Some(Command::Dock),
            3 => Some(Command::Hide),
            4 => Some(Command::Settings),
            5 => Some(Command::Exit),
            _ => None,
        }
    }
}
unsafe extern "system" fn callback(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    if msg == WM_NCDESTROY {
        uninstall()
    } else if msg == NOTIFY && wp == ICON_ID as usize {
        let cmd = match lp as u32 {
            WM_LBUTTONUP => Some(Command::Restore),
            WM_RBUTTONUP => popup(hwnd),
            _ => None,
        };
        if let Some(cmd) = cmd {
            send(cmd);
        }
        return 0;
    } else if msg != 0
        && TRAY.with(|t| {
            t.borrow()
                .as_ref()
                .is_some_and(|s| s.taskbar_created == msg)
        })
    {
        // Explorer may restart while both application windows are hidden.
        let ok = notify(hwnd, NIM_ADD) || notify(hwnd, NIM_MODIFY);
        TRAY.with(|t| {
            if let Some(s) = t.borrow_mut().as_mut() {
                s.registered = ok
            }
        });
        if !ok {
            send(Command::Restore)
        }
    }
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}
pub fn send(cmd: Command) {
    TRAY.with(|t| {
        if let Some(s) = t.borrow().as_ref() {
            let _ = s.sender.try_send(cmd);
        }
    });
}
