use std::{ptr::null, time::Duration};
use windows_sys::{
    w,
    Win32::{
        Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HWND},
        System::Threading::CreateMutexW,
        UI::WindowsAndMessaging::*,
    },
};

const MARK: *const u16 = w!("SIGHTX.Editor.09F14470");
pub const RESTORE: u32 = WM_APP + 0x532;

pub struct Instance(HANDLE);
impl Drop for Instance {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}

// A per-desktop marker avoids matching unrelated windows with the same title.
unsafe extern "system" fn find(hwnd: HWND, data: isize) -> i32 {
    if !GetPropW(hwnd, MARK).is_null() {
        *(data as *mut HWND) = hwnd;
        return 0;
    }
    1
}

pub fn claim(login: bool) -> std::io::Result<Option<Instance>> {
    unsafe {
        for _ in 0..60 {
            let handle = CreateMutexW(null(), 0, w!("Local\\SIGHTX.Editor.09F14470"));
            if handle.is_null() {
                return Err(std::io::Error::last_os_error());
            }
            if GetLastError() != ERROR_ALREADY_EXISTS {
                return Ok(Some(Instance(handle)));
            }
            CloseHandle(handle);
            if login {
                return Ok(None);
            }
            let mut hwnd: HWND = std::ptr::null_mut();
            EnumWindows(Some(find), &mut hwnd as *mut HWND as isize);
            if !hwnd.is_null() {
                let mut pid = 0;
                GetWindowThreadProcessId(hwnd, &mut pid);
                if pid != 0 {
                    AllowSetForegroundWindow(pid);
                }
                if PostMessageW(hwnd, RESTORE, 0, 0) != 0 {
                    return Ok(None);
                }
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    Err(std::io::Error::other(
        "SIGHTX already running but editor unavailable",
    ))
}
pub fn mark(hwnd: HWND) {
    unsafe {
        SetPropW(hwnd, MARK, 1usize as HANDLE);
    }
}
