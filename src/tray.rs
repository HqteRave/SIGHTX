use windows_sys::Win32::{
    Foundation::{HWND, POINT},
    Graphics::Gdi::*,
    UI::{
        Controls::{DRAWITEMSTRUCT, MEASUREITEMSTRUCT, ODS_SELECTED, ODT_MENU},
        HiDpi::GetDpiForWindow,
        Shell::{
            DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass, Shell_NotifyIconW, NIF_ICON,
            NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
        },
        WindowsAndMessaging::*,
    },
};

pub(crate) const CALLBACK: u32 = WM_APP + 0x531;
const OPEN: u32 = 1;
const EXIT: u32 = 2;

fn notify(hwnd: HWND, action: u32) -> bool {
    unsafe {
        let mut data: NOTIFYICONDATAW = std::mem::zeroed();
        data.cbSize = std::mem::size_of_val(&data) as u32;
        data.hWnd = hwnd;
        data.uID = 1;
        if action != NIM_DELETE {
            data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
            data.uCallbackMessage = CALLBACK;
            data.hIcon = SendMessageW(hwnd, WM_GETICON, ICON_SMALL as usize, 0) as HICON;
            if data.hIcon.is_null() {
                return false;
            }
            for (dst, ch) in data
                .szTip
                .iter_mut()
                .zip((if crate::LAB { "SIGHTX LAB" } else { "SIGHTX" }).encode_utf16())
            {
                *dst = ch;
            }
        }
        Shell_NotifyIconW(action, &data) != 0
    }
}

pub fn ensure_icon(hwnd: HWND) -> bool {
    unsafe {
        let restart = RegisterWindowMessageW(windows_sys::w!("TaskbarCreated"));
        if restart == 0 || SetWindowSubclass(hwnd, Some(callback), 2, restart as usize) == 0 {
            return false;
        }
        if !notify(hwnd, NIM_MODIFY) && !notify(hwnd, NIM_ADD) {
            RemoveWindowSubclass(hwnd, Some(callback), 2);
            return false;
        }
        true
    }
}

pub fn remove(hwnd: HWND) {
    unsafe {
        RemoveWindowSubclass(hwnd, Some(callback), 2);
        notify(hwnd, NIM_DELETE);
    }
}

pub fn restore(hwnd: HWND) {
    unsafe {
        if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
            ShowWindow(hwnd, SW_RESTORE);
        }
        SetForegroundWindow(hwnd);
        windows_sys::Win32::Graphics::Gdi::InvalidateRect(hwnd, std::ptr::null(), 0);
    }
}

const BG: u32 = 0x0b0b0b;

unsafe fn font_size(hwnd: HWND) -> i32 {
    ((GetDpiForWindow(hwnd) * 9 + 48) / 96).max(9) as i32
}

unsafe fn draw_row(hwnd: HWND, item: &DRAWITEMSTRUCT) {
    let dc = item.hDC;
    let saved = SaveDC(dc);
    let size = font_size(hwnd);
    let selected = item.itemState & ODS_SELECTED != 0;
    let fg = if selected { 0xffffff } else { 0xbcbcbc };
    let mut rect = item.rcItem;
    let brush = GetStockObject(DC_BRUSH) as HBRUSH;
    SetDCBrushColor(dc, if selected { 0x222222 } else { BG });
    FillRect(dc, &rect, brush);
    if item.itemID == EXIT {
        let mut line = rect;
        line.bottom = line.top + 1;
        SetDCBrushColor(dc, 0x303030);
        FillRect(dc, &line, brush);
    }
    if selected {
        let mut bar = rect;
        bar.right = bar.left + size / 3;
        SetDCBrushColor(dc, fg);
        FillRect(dc, &bar, brush);
    }

    let font = CreateFontW(
        -size,
        0,
        0,
        0,
        400,
        0,
        0,
        0,
        DEFAULT_CHARSET as u32,
        0,
        0,
        NONANTIALIASED_QUALITY as u32,
        0,
        windows_sys::w!("Press Start 2P"),
    );
    SelectObject(dc, font);
    SetBkMode(dc, TRANSPARENT as i32);
    SetTextColor(dc, fg);
    let flags = DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX;
    let mut icon = rect;
    icon.right = icon.left + 4 * size;
    if item.itemID == OPEN {
        let x = icon.left + 2 * size;
        let y = (rect.top + rect.bottom) / 2;
        let mut square = windows_sys::Win32::Foundation::RECT {
            left: x - size / 2 - 1,
            top: y - size / 2 - 1,
            right: x + size / 2 + 2,
            bottom: y + size / 2 + 2,
        };
        SetDCBrushColor(dc, fg);
        FrameRect(dc, &square, brush);
        square.bottom = square.top + 3;
        FillRect(dc, &square, brush);
    } else {
        DrawTextW(dc, windows_sys::w!("X"), -1, &mut icon, flags | DT_CENTER);
    }
    rect.left = icon.right;
    let label = if item.itemID == OPEN {
        windows_sys::w!("ОТКРЫТЬ ПРОГРАММУ")
    } else {
        windows_sys::w!("ЗАКРЫТЬ ПРОГРАММУ ПОЛНОСТЬЮ")
    };
    DrawTextW(dc, label, -1, &mut rect, flags);
    RestoreDC(dc, saved);
    DeleteObject(font);
}

unsafe fn menu(hwnd: HWND) -> u32 {
    let mut pt = POINT { x: 0, y: 0 };
    if GetCursorPos(&mut pt) == 0 {
        return OPEN;
    }
    let popup = CreatePopupMenu();
    if popup.is_null() {
        return OPEN;
    }
    let mut action = OPEN;
    if AppendMenuW(
        popup,
        MF_STRING,
        OPEN as usize,
        windows_sys::w!("Открыть программу"),
    ) != 0
        && AppendMenuW(
            popup,
            MF_STRING,
            EXIT as usize,
            windows_sys::w!("Закрыть программу полностью"),
        ) != 0
    {
        // Keep the native labels and menu navigation, replace only the painting.
        let bytes = include_bytes!("../assets/pressstart2p.ttf");
        let mut count = 0;
        let resource = AddFontMemResourceEx(
            bytes.as_ptr().cast(),
            bytes.len() as u32,
            std::ptr::null_mut(),
            &mut count,
        );
        let mut info: MENUINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of_val(&info) as u32;
        info.fMask = MIM_BACKGROUND;
        info.hbrBack = CreateSolidBrush(BG);
        SetMenuInfo(popup, &info);
        let mut item: MENUITEMINFOW = std::mem::zeroed();
        item.cbSize = std::mem::size_of_val(&item) as u32;
        item.fMask = MIIM_FTYPE;
        item.fType = MFT_OWNERDRAW;
        for id in [OPEN, EXIT] {
            SetMenuItemInfoW(popup, id, 0, &item);
        }
        SetMenuDefaultItem(popup, OPEN, 0);
        SetForegroundWindow(hwnd);
        action = TrackPopupMenu(
            popup,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            pt.x,
            pt.y,
            0,
            hwnd,
            std::ptr::null(),
        ) as u32;
        PostMessageW(hwnd, WM_NULL, 0, 0);
        if !resource.is_null() {
            RemoveFontMemResourceEx(resource);
        }
        DestroyMenu(popup);
        DeleteObject(info.hbrBack);
        return action;
    }
    DestroyMenu(popup);
    action
}

// This subclass exists only while the main window is in the notification area.
unsafe extern "system" fn callback(
    hwnd: HWND,
    msg: u32,
    wp: usize,
    lp: isize,
    _: usize,
    restart: usize,
) -> isize {
    if msg == WM_MEASUREITEM && wp == 0 && lp != 0 {
        let item = &mut *(lp as *mut MEASUREITEMSTRUCT);
        if item.CtlType == ODT_MENU && matches!(item.itemID, OPEN | EXIT) {
            let size = font_size(hwnd) as u32;
            item.itemWidth = size * 33;
            item.itemHeight = size * 4;
            return 1;
        }
    }
    if msg == WM_DRAWITEM && wp == 0 && lp != 0 {
        let item = &*(lp as *const DRAWITEMSTRUCT);
        if item.CtlType == ODT_MENU && matches!(item.itemID, OPEN | EXIT) {
            draw_row(hwnd, item);
            return 1;
        }
    }
    if msg == CALLBACK && wp == 1 {
        let action = match lp as u32 {
            WM_LBUTTONUP => OPEN,
            WM_RBUTTONUP => menu(hwnd),
            _ => 0,
        };
        match action {
            OPEN => restore(hwnd),
            EXIT => {
                // A close request on a visible editor would send it back to the tray.
                ShowWindow(hwnd, SW_HIDE);
                PostMessageW(hwnd, WM_CLOSE, 0, 0);
            }
            _ => (),
        }
        return 0;
    }
    if msg == restart as u32 && !notify(hwnd, NIM_ADD) {
        // Explorer restarted. Never leave the user without a way back.
        remove(hwnd);
        restore(hwnd);
    } else if msg == WM_NCDESTROY {
        remove(hwnd);
    }
    DefSubclassProc(hwnd, msg, wp, lp)
}
