//! The end of the Windows session (sign-out, restart, shut down) and an
//! installer's Restart Manager closing the app: a hidden top-level window on
//! a thread of its own hears `WM_ENDSESSION` (message-only windows are not
//! sent it) and calls back while Windows waits.

use std::sync::OnceLock;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, MSG, RegisterClassW,
    TranslateMessage, WM_ENDSESSION, WM_QUERYENDSESSION, WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP,
};

use crate::session::End;

type Callback = Box<dyn Fn(End) + Send + Sync>;

/// The window class; tests find the window by it.
const CLASS: &str = "TraybaySessionWatch";

/// The callback; one watch per process.
static ON_END: OnceLock<Callback> = OnceLock::new();

unsafe extern "system" fn session_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        // Never stand in the way of a sign-out or an installer, and answer
        // at once: the work is done when WM_ENDSESSION says the end is real.
        WM_QUERYENDSESSION => 1,
        WM_ENDSESSION => {
            // wParam 0: the end was cancelled, and the app runs on.
            if wparam != 0
                && let Some(on_end) = ON_END.get()
            {
                on_end(End::from_flags(lparam));
            }
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
}

pub fn watch_end(on_end: Callback) -> bool {
    if ON_END.set(on_end).is_err() {
        return false;
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("traybay-session".into())
        .spawn(move || {
            let class = super::wide(CLASS);
            let title = super::wide("");
            let hwnd = unsafe {
                let instance = GetModuleHandleW(std::ptr::null());
                let wc = WNDCLASSW {
                    lpfnWndProc: Some(session_proc),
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

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::Duration;

    use windows_sys::Win32::UI::WindowsAndMessaging::{
        FindWindowW, GetWindowThreadProcessId, SMTO_ABORTIFHUNG, SendMessageTimeoutW,
    };

    use super::*;

    const CLOSEAPP: LPARAM = 0x1;
    const LOGOFF: LPARAM = 0x8000_0000_u32 as LPARAM;

    /// What Windows and the Restart Manager send, as they send it (from
    /// another thread, waiting for the answer).
    fn send(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        let mut result = 0usize;
        let sent = unsafe {
            SendMessageTimeoutW(
                hwnd,
                message,
                wparam,
                lparam,
                SMTO_ABORTIFHUNG,
                5000,
                &mut result,
            )
        };
        assert_ne!(sent, 0, "message {message:#x} was not answered");
        result as LRESULT
    }

    /// The only test that starts the watch: one per process.
    #[test]
    fn the_window_answers_and_calls_back_with_the_end() {
        let (tx, rx) = mpsc::channel::<End>();
        assert!(watch_end(Box::new(move |end| {
            let _ = tx.send(end);
        })));
        assert!(!watch_end(Box::new(|_| {})), "one watch per process");

        let class = super::super::wide(CLASS);
        let hwnd = unsafe { FindWindowW(class.as_ptr(), std::ptr::null()) };
        assert!(!hwnd.is_null(), "the session window is a top-level window");
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        assert_eq!(pid, std::process::id());

        assert_eq!(send(hwnd, WM_QUERYENDSESSION, 0, CLOSEAPP), 1);
        assert_eq!(send(hwnd, WM_QUERYENDSESSION, 0, LOGOFF), 1);
        assert!(rx.try_recv().is_err(), "a query only asks");

        // A cancelled end calls nothing.
        send(hwnd, WM_ENDSESSION, 0, CLOSEAPP);
        assert!(rx.try_recv().is_err());

        let wait = Duration::from_secs(5);
        send(hwnd, WM_ENDSESSION, 1, CLOSEAPP);
        assert_eq!(rx.recv_timeout(wait).unwrap(), End::CloseApp);
        send(hwnd, WM_ENDSESSION, 1, LOGOFF);
        assert_eq!(rx.recv_timeout(wait).unwrap(), End::SignOut);
        send(hwnd, WM_ENDSESSION, 1, 0);
        assert_eq!(rx.recv_timeout(wait).unwrap(), End::ShutDown);
    }
}
