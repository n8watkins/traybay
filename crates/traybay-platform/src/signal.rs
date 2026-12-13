//! Stopping processes: a polite request first, force only for processes the
//! caller verified (spec 3.4 and 7.2).

use std::io;

/// Asks a process to close: WM_CLOSE to its windows on Windows, SIGTERM
/// elsewhere. Returns whether the request was delivered.
pub fn close_request(pid: u32) -> bool {
    #[cfg(windows)]
    {
        crate::win::system::close_request(pid)
    }
    #[cfg(unix)]
    {
        #[allow(unsafe_code)]
        let result = unsafe { libc::kill(pid as libc::pid_t, libc::SIGTERM) };
        result == 0
    }
    // Neither (the web demo's wasm32): there are no processes.
    #[cfg(not(any(windows, unix)))]
    {
        let _ = pid;
        false
    }
}

/// Collects the exit of `pid` if it is a child of this process that has
/// exited and that no `Child` handle waits for any more (one the host
/// started before it was restarted), so it does not linger as a zombie.
/// Returns whether it reaped one. A no-op on Windows, which has no zombies.
pub fn reap(pid: u32) -> bool {
    #[cfg(windows)]
    {
        let _ = pid;
        false
    }
    #[cfg(unix)]
    {
        let mut status = 0;
        #[allow(unsafe_code)]
        let reaped = unsafe { libc::waitpid(pid as libc::pid_t, &mut status, libc::WNOHANG) };
        reaped == pid as libc::pid_t
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = pid;
        false
    }
}

/// Ends a process at once. The caller must have verified that the process
/// belongs to the app.
pub fn force_stop(pid: u32) -> io::Result<()> {
    #[cfg(windows)]
    {
        crate::win::system::terminate(pid)
    }
    #[cfg(unix)]
    {
        #[allow(unsafe_code)]
        let result = unsafe { libc::kill(pid as libc::pid_t, libc::SIGKILL) };
        if result != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = pid;
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
}
