//! One running copy: a named mutex and one named event per request (see
//! `crate::single`).

use std::sync::Arc;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, WAIT_OBJECT_0};
use windows_sys::Win32::System::Threading::{
    CreateEventW, CreateMutexW, INFINITE, OpenMutexW, SetEvent, WaitForMultipleObjects,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};

use super::{Handle, wide};
use crate::single::{Request, TauriCopy};

const SYNCHRONIZE: u32 = 0x0010_0000;
/// The requests in the order of their events.
const REQUESTS: [Request; 3] = [Request::Show, Request::Hide, Request::Exit];

fn mutex_name(name: &str) -> Vec<u16> {
    wide(&format!("Local\\{name}-instance"))
}

fn event_name(name: &str, request: Request) -> Vec<u16> {
    let what = match request {
        Request::Show => "show",
        Request::Hide => "hide",
        Request::Exit => "exit",
    };
    wide(&format!("Local\\{name}-{what}"))
}

/// Creates (or opens) a named auto-reset event that starts unsignalled.
fn event(name: &[u16]) -> Option<Handle> {
    Handle::new(unsafe { CreateEventW(std::ptr::null(), 0, 0, name.as_ptr()) })
}

/// What [`acquire`] found.
pub enum Acquired {
    /// This is the first copy; `checked` is false when the mutex could not
    /// be created, so nothing could tell whether another copy runs.
    First { inner: Inner, checked: bool },
    /// Another copy holds the name.
    Second,
}

pub struct Inner {
    /// `None` when it could not be created (the copy runs unchecked).
    mutex: Option<Handle>,
    stop: Option<Arc<Handle>>,
    join: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        // The mutex goes first, so the copy counts as gone at once, even
        // while the waiter is still stopping.
        drop(self.mutex.take());
        if let Some(stop) = &self.stop {
            unsafe { SetEvent(stop.raw()) };
        }
        // `Exit` may drop the instance from the waiter thread itself.
        if let Some(join) = self.join.take()
            && join.thread().id() != std::thread::current().id()
        {
            let _ = join.join();
        }
    }
}

pub fn acquire(name: &str, on_request: Box<dyn Fn(Request) + Send>) -> Acquired {
    // The events first, the mutex second: whenever the mutex exists its
    // copy already holds the events open, so a request a later copy signals
    // is never lost, even when both start together (an event nobody holds
    // open would vanish with its signal).
    let events: Option<Vec<Handle>> = REQUESTS
        .iter()
        .map(|r| event(&event_name(name, *r)))
        .collect();
    let mutex_name = mutex_name(name);
    let raw = unsafe { CreateMutexW(std::ptr::null(), 0, mutex_name.as_ptr()) };
    let already = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    let mutex = Handle::new(raw);
    if mutex.is_some() && already {
        return Acquired::Second;
    }
    // A manual-reset event with no name, to stop the waiter.
    let stop = Handle::new(unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) });
    let checked = mutex.is_some();
    let (Some(events), Some(stop)) = (events, stop) else {
        return Acquired::First {
            inner: Inner {
                mutex,
                stop: None,
                join: None,
            },
            checked,
        };
    };
    let stop = Arc::new(stop);
    let waiter_stop = Arc::clone(&stop);
    let join = std::thread::Builder::new()
        .name("traybay-single".into())
        .spawn(move || {
            let mut handles: Vec<_> = events.iter().map(Handle::raw).collect();
            handles.push(waiter_stop.raw());
            loop {
                let r = unsafe {
                    WaitForMultipleObjects(handles.len() as u32, handles.as_ptr(), 0, INFINITE)
                };
                let index = r.wrapping_sub(WAIT_OBJECT_0) as usize;
                match REQUESTS.get(index) {
                    Some(request) => on_request(*request),
                    None => break,
                }
            }
            drop(events);
        })
        .ok();
    Acquired::First {
        inner: Inner {
            mutex,
            stop: Some(stop),
            join,
        },
        checked,
    }
}

pub fn is_running(name: &str) -> bool {
    let name = mutex_name(name);
    Handle::new(unsafe { OpenMutexW(SYNCHRONIZE, 0, name.as_ptr()) }).is_some()
}

pub fn send(name: &str, request: Request, wait: Duration) -> bool {
    if !is_running(name) {
        return false;
    }
    // The user just started this copy, so it may hand the foreground on: the
    // running copy's window then opens in front, where Escape reaches it.
    // Only to show it: a copy that hides or exits the running one leaves no
    // right to take the foreground behind (D39).
    if request == Request::Show {
        unsafe { AllowSetForegroundWindow(ASFW_ANY) };
    }
    if let Some(event) = event(&event_name(name, request)) {
        unsafe { SetEvent(event.raw()) };
        if request != Request::Exit {
            return true;
        }
        // Held open until the copy has seen it (an auto-reset event whose
        // last handle closes is gone, signalled or not).
        let end = Instant::now() + wait;
        while is_running(name) {
            if Instant::now() >= end {
                return false;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        drop(event);
        return true;
    }
    false
}

/// What tauri-plugin-single-instance 2.4 sends with its arguments
/// (`WMCOPYDATA_SINGLE_INSTANCE_DATA`, `platform_impl/windows.rs`).
const TAURI_COPYDATA: usize = 1542;

/// The Tauri app's mutex: `<identifier>-sim`, in the session's namespace.
fn tauri_mutex(identifier: &str) -> String {
    format!("{identifier}-sim")
}

/// The bytes a later copy of a Tauri app started with `args` sends: the
/// working folder and the arguments (the program's name first), joined by
/// `|`, then a NUL. The plugin reads them as a C string and splits on `|`.
fn tauri_message(args: &[&str]) -> Vec<u8> {
    // No working folder: the app ignores it for `--exit`.
    let mut text = String::new();
    for arg in args {
        text.push('|');
        text.push_str(arg);
    }
    text.push('\0');
    text.into_bytes()
}

pub fn tauri_copy_exit(identifier: &str, wait: Duration) -> TauriCopy {
    use windows_sys::Win32::System::DataExchange::COPYDATASTRUCT;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        FindWindowW, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_COPYDATA,
    };

    let mutex = tauri_mutex(identifier);
    if !super::system::mutex_exists(&mutex) {
        return TauriCopy::None;
    }
    let class = wide(&format!("{identifier}-sic"));
    let title = wide(&format!("{identifier}-siw"));
    let window = unsafe { FindWindowW(class.as_ptr(), title.as_ptr()) };
    if !window.is_null() {
        // As a later copy started with `--exit` would: the app's own handler
        // stops its host and exits (app/src-tauri/src/main.rs).
        let bytes = tauri_message(&["traybay.exe", "--exit"]);
        let data = COPYDATASTRUCT {
            dwData: TAURI_COPYDATA,
            cbData: bytes.len() as u32,
            lpData: bytes.as_ptr() as *mut _,
        };
        let mut answer = 0usize;
        // The app handles it on its main thread, stopping its host first:
        // a hung or slow window does not hold this copy up, and the mutex
        // below says whether it went.
        unsafe {
            SendMessageTimeoutW(
                window,
                WM_COPYDATA,
                0,
                &data as *const COPYDATASTRUCT as isize,
                SMTO_ABORTIFHUNG,
                5000,
                &mut answer,
            )
        };
    }
    let end = Instant::now() + wait;
    while super::system::mutex_exists(&mutex) {
        if Instant::now() >= end {
            return TauriCopy::StillRunning {
                asked: !window.is_null(),
            };
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    TauriCopy::Exited
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::sync::mpsc;

    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::DataExchange::COPYDATASTRUCT;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, MSG,
        PostQuitMessage, RegisterClassExW, TranslateMessage, WM_COPYDATA, WNDCLASSEXW, WS_POPUP,
    };

    use super::*;

    /// What the stand-in for the Tauri app heard.
    static HEARD: Mutex<Option<String>> = Mutex::new(None);

    unsafe extern "system" fn stand_in(
        window: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if message == WM_COPYDATA {
            let data = unsafe { &*(lparam as *const COPYDATASTRUCT) };
            if data.dwData == TAURI_COPYDATA {
                let text = unsafe { std::ffi::CStr::from_ptr(data.lpData as *const _) };
                *HEARD.lock().unwrap() = Some(text.to_string_lossy().into_owned());
                unsafe { PostQuitMessage(0) };
            }
            return 1;
        }
        unsafe { DefWindowProcW(window, message, wparam, lparam) }
    }

    /// A stand-in for a running Tauri app with the plugin's names: it holds
    /// the mutex and its message window until it hears `--exit`.
    #[test]
    fn a_running_tauri_copy_is_asked_to_exit() {
        let identifier = format!("test.traybay.{}", std::process::id());
        assert_eq!(
            tauri_copy_exit(&identifier, Duration::ZERO),
            TauriCopy::None
        );
        let (ready_tx, ready) = mpsc::channel();
        let id = identifier.clone();
        let app = std::thread::spawn(move || {
            let mutex = wide(&tauri_mutex(&id));
            let held = Handle::new(unsafe { CreateMutexW(std::ptr::null(), 1, mutex.as_ptr()) });
            let class = wide(&format!("{id}-sic"));
            let title = wide(&format!("{id}-siw"));
            let instance = unsafe { GetModuleHandleW(std::ptr::null()) };
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(stand_in),
                hInstance: instance,
                lpszClassName: class.as_ptr(),
                ..unsafe { std::mem::zeroed() }
            };
            unsafe { RegisterClassExW(&wc) };
            let window = unsafe {
                CreateWindowExW(
                    0,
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
            ready_tx.send(!window.is_null()).unwrap();
            let mut msg: MSG = unsafe { std::mem::zeroed() };
            while unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) } > 0 {
                unsafe {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            unsafe { DestroyWindow(window) };
            drop(held);
        });
        assert!(ready.recv().unwrap(), "the stand-in's window");
        assert_eq!(
            tauri_copy_exit(&identifier, Duration::from_secs(10)),
            TauriCopy::Exited
        );
        app.join().unwrap();
        assert_eq!(
            HEARD.lock().unwrap().as_deref(),
            Some("|traybay.exe|--exit")
        );
    }

    #[test]
    fn the_message_is_the_plugins() {
        assert_eq!(tauri_message(&["a.exe", "--exit"]), b"|a.exe|--exit\0");
    }
}
