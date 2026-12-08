//! Moving a file or folder to the Recycle Bin, with no window
//! (`SHFileOperationW` with `FOF_ALLOWUNDO`).

use std::io;
use std::path::Path;

use windows_sys::Win32::UI::Shell::{
    FO_DELETE, FOF_ALLOWUNDO, FOF_NO_UI, SHFILEOPSTRUCTW, SHFileOperationW,
};

/// Moves `path` (absolute) to the Recycle Bin. Windows deletes an item that
/// is too large for the Recycle Bin instead, as Explorer does after asking;
/// here nothing asks.
pub fn to_recycle_bin(path: &Path) -> io::Result<()> {
    let Some(text) = path.to_str() else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "the path is not valid Unicode",
        ));
    };
    // A list of paths, each ended by a null, and the list by another.
    let mut from: Vec<u16> = text.encode_utf16().collect();
    from.extend([0, 0]);
    let mut op = SHFILEOPSTRUCTW {
        hwnd: std::ptr::null_mut(),
        wFunc: FO_DELETE,
        pFrom: from.as_ptr(),
        pTo: std::ptr::null(),
        fFlags: (FOF_ALLOWUNDO | FOF_NO_UI) as u16,
        fAnyOperationsAborted: 0,
        hNameMappings: std::ptr::null_mut(),
        lpszProgressTitle: std::ptr::null(),
    };
    // SAFETY: `op` and the null-terminated list it points to live for the call.
    let code = unsafe { SHFileOperationW(&mut op) };
    if code != 0 {
        return Err(io::Error::other(format!(
            "the Recycle Bin refused it (code {code:#x})"
        )));
    }
    if op.fAnyOperationsAborted != 0 {
        return Err(io::Error::other(
            "moving it to the Recycle Bin was cancelled",
        ));
    }
    Ok(())
}
