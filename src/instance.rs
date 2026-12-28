use std::{ptr::null, time::Duration};
use windows_sys::{
    w,
    Win32::{
        Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HWND},
        System::Threading::CreateMutexW,
        UI::WindowsAndMessaging::*,
    },
};

const MARK: *const u16 = if crate::LAB {
    w!("SIGHTX.Lab.Editor.080")
} else {
    w!("SIGHTX.Editor.09F14470")
};
const MUTEX: *const u16 = if crate::LAB {
    w!("Local\\SIGHTX.Lab.Editor.080")
} else {
    w!("Local\\SIGHTX.Editor.09F14470")
};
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

// Pre-0.6.9 editors do not own the mutex. Match the editor and its
// overlay in the same process, even when the executable was renamed.
unsafe fn legacy_editor() -> Option<HWND> {
    let mut editor = std::ptr::null_mut();
    loop {
        editor = FindWindowExW(
            std::ptr::null_mut(),
            editor,
            w!("Window Class"),
            w!("SIGHTX"),
        );
        if editor.is_null() {
            return None;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(editor, &mut pid);
        if pid == 0 {
            continue;
        }
        let mut overlay = std::ptr::null_mut();
        loop {
            overlay = FindWindowExW(
                std::ptr::null_mut(),
                overlay,
                w!("STATIC"),
                w!("SIGHTX Overlay"),
            );
            if overlay.is_null() {
                break;
            }
            let mut owner = 0;
            GetWindowThreadProcessId(overlay, &mut owner);
            if owner == pid {
                return Some(editor);
            }
        }
    }
}

unsafe fn show_legacy(hwnd: HWND) {
    let mut pid = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid != 0 {
        AllowSetForegroundWindow(pid);
    }
    if IsWindowVisible(hwnd) == 0 {
        // Let the legacy tray handler remove its own icon.
        PostMessageW(hwnd, crate::tray::CALLBACK, 1, WM_LBUTTONUP as isize);
    } else {
        if IsIconic(hwnd) != 0 {
            ShowWindowAsync(hwnd, SW_RESTORE);
        }
        SetForegroundWindow(hwnd);
    }
}

pub fn claim(login: bool) -> std::io::Result<Option<Instance>> {
    unsafe {
        for _ in 0..60 {
            let handle = CreateMutexW(null(), 0, MUTEX);
            if handle.is_null() {
                return Err(std::io::Error::last_os_error());
            }
            if GetLastError() != ERROR_ALREADY_EXISTS {
                let guard = Instance(handle);
                if crate::LAB {
                    return Ok(Some(guard));
                }
                if let Some(hwnd) = legacy_editor() {
                    if !login {
                        show_legacy(hwnd);
                    }
                    return Ok(None);
                }
                return Ok(Some(guard));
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
