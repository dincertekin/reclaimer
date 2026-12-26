//! Windows: reading a drive needs administrator rights, but the rest of
//! Reclaimer doesn't. So Reclaimer starts itself a second time as
//! administrator, for which Windows asks the user. That copy only opens the
//! drive, read-only, gives the open handle to the first one and exits.

use std::fs::File;
use std::io;
use std::iter;
use std::mem;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr;

use windows_sys::Win32::Foundation::{DUPLICATE_SAME_ACCESS, DuplicateHandle, HANDLE};
use windows_sys::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetExitCodeProcess, INFINITE, OpenProcess, PROCESS_DUP_HANDLE,
    WaitForSingleObject,
};
use windows_sys::Win32::UI::Shell::{
    SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
    ShellExecuteExW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;

use super::OPEN_DRIVE;

/// Asks the user for administrator rights and opens the drive with them.
/// `None` if they refused or it couldn't be opened.
pub fn open_with_authorization(drive: u32) -> io::Result<Option<File>> {
    let program = wide(std::env::current_exe()?.as_os_str());
    let parameters = format!("{OPEN_DRIVE} {drive} {}", std::process::id());
    let Some(process) = run_as_administrator(&program, &wide(parameters.as_ref())) else {
        return Ok(None);
    };

    let mut code = 0_u32;
    // SAFETY: `process` is a live handle and `code` outlives the call.
    let ok = unsafe {
        WaitForSingleObject(process.as_raw_handle(), INFINITE);
        GetExitCodeProcess(process.as_raw_handle(), &raw mut code)
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(handle_in(code).map(|handle| {
        // SAFETY: the other copy made this handle for us, in our process, and
        // nothing else knows about it.
        unsafe { File::from_raw_handle(handle) }
    }))
}

/// What the administrator copy does: opens the drive and gives process `pid`
/// a handle to it. Returns that handle's value, to exit with.
pub fn hand_over(drive: u32, pid: u32) -> io::Result<u32> {
    let file = super::windows::open_read_only(drive)?;
    // SAFETY: OpenProcess takes no pointers. Its handle is owned from here on.
    let process = unsafe {
        let process = OpenProcess(PROCESS_DUP_HANDLE, 0, pid);
        if process.is_null() {
            return Err(io::Error::last_os_error());
        }
        OwnedHandle::from_raw_handle(process)
    };
    let mut theirs: HANDLE = ptr::null_mut();
    // SAFETY: all handles are live and `theirs` outlives the call.
    let ok = unsafe {
        DuplicateHandle(
            GetCurrentProcess(),
            file.as_raw_handle(),
            process.as_raw_handle(),
            &raw mut theirs,
            0,
            0,
            DUPLICATE_SAME_ACCESS,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    // Windows only uses the low 32 bits of a handle, so an exit code holds one.
    Ok(theirs as usize as u32)
}

/// The handle an exit code stands for, if it is one. Handles are multiples of
/// four; failures are odd (1, or 101 for a panic), and crashes have the top
/// bit set.
fn handle_in(code: u32) -> Option<HANDLE> {
    let is_handle = code != 0 && code.is_multiple_of(4) && code < 0x8000_0000;
    is_handle.then_some(code as usize as HANDLE)
}

/// `None` if it didn't start, for example because the user said no.
fn run_as_administrator(program: &[u16], parameters: &[u16]) -> Option<OwnedHandle> {
    let verb = wide("runas".as_ref());
    let mut info = SHELLEXECUTEINFOW {
        cbSize: mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        // Give us the process to wait for, on a thread without a message loop.
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: verb.as_ptr(),
        lpFile: program.as_ptr(),
        lpParameters: parameters.as_ptr(),
        nShow: SW_HIDE,
        ..Default::default()
    };
    let com = (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32;
    // SAFETY: the strings are NUL-terminated and outlive the call, `info` has
    // its size set, and COM is only closed if it was opened here.
    let started = unsafe {
        let com_ready = CoInitializeEx(ptr::null(), com) >= 0;
        let started = ShellExecuteExW(&raw mut info) != 0;
        if com_ready {
            CoUninitialize();
        }
        started
    };
    if !started || info.hProcess.is_null() {
        return None;
    }
    // SAFETY: SEE_MASK_NOCLOSEPROCESS makes this handle ours to close.
    Some(unsafe { OwnedHandle::from_raw_handle(info.hProcess) })
}

fn wide(text: &std::ffi::OsStr) -> Vec<u16> {
    text.encode_wide().chain(iter::once(0)).collect()
}

#[cfg(test)]
mod tests {
    use std::os::windows::fs::FileExt;

    use super::*;

    /// Everything but the question to the user, handing a drive to ourselves.
    #[test]
    fn a_handed_over_drive_can_be_read() {
        let code = match hand_over(0, std::process::id()) {
            Ok(code) => code,
            // Not running as administrator, or a computer without a drive 0.
            Err(e) => return eprintln!("skipped: {e}"),
        };
        let handle = handle_in(code).unwrap();
        // SAFETY: `hand_over` just made this handle for us.
        let drive = unsafe { File::from_raw_handle(handle) };
        let mut sectors = [0; 4096];
        assert_eq!(drive.seek_read(&mut sectors, 0).unwrap(), sectors.len());
        assert!(drive.seek_write(&sectors, 0).is_err(), "must be read-only");
    }

    #[test]
    fn failures_are_not_handles() {
        for code in [0, 1, 101, 0xC000_0005, 0xC000_0374] {
            assert!(handle_in(code).is_none(), "{code:#x}");
        }
        assert!(handle_in(0x1A4).is_some());
    }
}
