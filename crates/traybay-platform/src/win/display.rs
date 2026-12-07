//! A watch for display changes (see `crate::theme::watch_display`): a hidden
//! top-level window on a thread of its own, which the broadcast messages for
//! a changed layout, resolution or scale reach (message-only windows are not
//! sent them).

use std::sync::OnceLock;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, MSG, RegisterClassW,
    TranslateMessage, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_SETTINGCHANGE, WNDCLASSW,
    WS_EX_TOOLWINDOW, WS_POPUP,
};

type Callback = Box<dyn Fn() + Send + Sync>;

const CLASS: &str = "TraybayDisplayWatch";

/// The callback; one watch per process.
static ON_CHANGE: OnceLock<Callback> = OnceLock::new();

unsafe extern "system" fn display_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if matches!(message, WM_DISPLAYCHANGE | WM_DPICHANGED | WM_SETTINGCHANGE)
        && let Some(changed) = ON_CHANGE.get()
    {
        changed();
    }
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

pub fn watch(changed: Callback) -> bool {
    if ON_CHANGE.set(changed).is_err() {
        return false;
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("traybay-display".into())
        .spawn(move || {
            let class = super::wide(CLASS);
            let title = super::wide("");
            let hwnd = unsafe {
                let instance = GetModuleHandleW(std::ptr::null());
                let wc = WNDCLASSW {
                    lpfnWndProc: Some(display_proc),
                    hInstance: instance,
                    lpszClassName: class.as_ptr(),
                    ..std::mem::zeroed()
                };
                RegisterClassW(&wc);
                CreateWindowExW(
                    WS_EX_TOOLWINDOW,
                    class.as_ptr(),
                    title.as_ptr(),
                    WS_POPUP,
                    0,
                    0,
                    0,
                    0,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    instance,
                    std::ptr::null(),
                )
            };
            let _ = tx.send(!hwnd.is_null());
            if hwnd.is_null() {
                return;
            }
            let mut msg: MSG = unsafe { std::mem::zeroed() };
            while unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) } > 0 {
                unsafe {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        });
    spawned.is_ok() && rx.recv().unwrap_or(false)
}
