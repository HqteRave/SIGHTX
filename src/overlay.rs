use crate::model::N;
use std::{
    mem::{size_of, zeroed},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*, UI::WindowsAndMessaging::*};
#[derive(Clone, Debug, serde::Serialize, PartialEq)]
pub struct Display {
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}
pub fn displays() -> Vec<Display> {
    unsafe extern "system" fn collect(m: HMONITOR, _: HDC, _: *mut RECT, l: LPARAM) -> BOOL {
        let mut info: MONITORINFOEXW = zeroed();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(m, &mut info.monitorInfo) != 0 {
            let r = info.monitorInfo.rcMonitor;
            let name = String::from_utf16_lossy(&info.szDevice)
                .trim_end_matches('\0')
                .to_owned();
            let v = &mut *(l as *mut Vec<Display>);
            let d = Display {
                name,
                x: r.left,
                y: r.top,
                w: r.right - r.left,
                h: r.bottom - r.top,
            };
            if info.monitorInfo.dwFlags & 1 != 0 {
                v.insert(0, d)
            } else {
                v.push(d)
            }
        }
        1
    }
    let mut v = vec![];
    unsafe {
        EnumDisplayMonitors(null_mut(), null(), Some(collect), &mut v as *mut _ as isize);
    }
    v
}
// Preserve the original hotspot, including asymmetric designs and faint edges.
fn margins(img: &image::RgbaImage) -> (i32, i32) {
    let mut x = N / 2;
    let mut y = N / 2;
    for (i, j, p) in img.enumerate_pixels() {
        if p[3] != 0 {
            x = x.min(i).min(N - 1 - i);
            y = y.min(j).min(N - 1 - j);
        }
    }
    (x as i32, y as i32)
}
pub struct Overlay {
    hwnd: HWND,
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    source: POINT,
    dst: POINT,
    size: SIZE,
    hidden: bool,
}
impl Overlay {
    pub fn new() -> Self {
        unsafe {
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TOPMOST
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE
                    | WS_EX_TRANSPARENT,
                windows_sys::w!("STATIC"),
                windows_sys::w!("SIGHTX Overlay"),
                WS_POPUP,
                0,
                0,
                N as i32,
                N as i32,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            );
            let dc = CreateCompatibleDC(null_mut());
            let mut bi: BITMAPINFO = zeroed();
            bi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            bi.bmiHeader.biWidth = N as i32;
            // The second tile contains no reticle. Fully transparent windows
            // can make DWM switch flip modes on every press and release.
            bi.bmiHeader.biHeight = -(2 * N as i32);
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            let mut bits = null_mut();
            let bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            assert!(!hwnd.is_null() && !dc.is_null() && !bmp.is_null() && !bits.is_null());
            let old = SelectObject(dc, bmp);
            std::ptr::write_bytes(bits.cast::<u8>(), 0, (N * N * 8) as usize);
            // One black pixel at 1/255 opacity after SourceConstantAlpha.
            let center = N * N + (N / 2) * N + N / 2;
            *bits.cast::<u8>().add((center * 4 + 3) as usize) = 255;
            Self {
                hwnd,
                dc,
                bmp,
                old,
                bits: bits.cast(),
                source: POINT { x: 0, y: 0 },
                dst: POINT { x: 0, y: 0 },
                size: SIZE { cx: 0, cy: 0 },
                hidden: false,
            }
        }
    }
    pub fn show(&self, on: bool) {
        unsafe {
            if on {
                SetWindowPos(
                    self.hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            } else {
                ShowWindow(self.hwnd, SW_HIDE);
            }
        }
    }
    pub fn update(&mut self, img: &image::RgbaImage, d: &Display) -> bool {
        let (cx, cy) = (d.x + d.w / 2, d.y + d.h / 2);
        unsafe {
            assert_eq!(img.dimensions(), (N, N));
            let buf = std::slice::from_raw_parts_mut(self.bits, (N * N * 4) as usize);
            for (out, p) in buf.chunks_exact_mut(4).zip(img.pixels()) {
                let a = p[3];
                let mul = |c: u8| ((c as u16 * a as u16 + 127) / 255) as u8;
                out.copy_from_slice(&[mul(p[2]), mul(p[1]), mul(p[0]), a]);
            }
            let (x, y) = margins(img);
            let dst = POINT {
                x: cx - (N / 2) as i32 + x,
                y: cy - (N / 2) as i32 + y,
            };
            let size = SIZE {
                cx: N as i32 - 2 * x,
                cy: N as i32 - 2 * y,
            };
            self.source = POINT { x, y };
            self.dst = dst;
            self.size = size;
            self.present(self.hidden)
        }
    }
    pub fn ads(&mut self, hidden: bool) -> bool {
        if hidden == self.hidden {
            return true;
        }
        if !self.present(hidden) {
            return false;
        }
        self.hidden = hidden;
        true
    }
    fn present(&self, hidden: bool) -> bool {
        unsafe {
            let blend = BLENDFUNCTION {
                BlendOp: 0,
                BlendFlags: 0,
                SourceConstantAlpha: if hidden { 1 } else { 255 },
                AlphaFormat: 1,
            };
            UpdateLayeredWindow(
                self.hwnd,
                null_mut(),
                &self.dst,
                &self.size,
                self.dc,
                &POINT {
                    x: self.source.x,
                    y: self.source.y + if hidden { N as i32 } else { 0 },
                },
                0,
                &blend,
                ULW_ALPHA,
            ) != 0
        }
    }
}
impl Drop for Overlay {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bmp);
            DeleteDC(self.dc);
            DestroyWindow(self.hwnd);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_asymmetric_and_translucent_pixels() {
        let mut img = image::RgbaImage::new(N, N);
        assert_eq!(margins(&img), ((N / 2) as i32, (N / 2) as i32));
        img.put_pixel(N / 2 + 5, N / 2 - 3, image::Rgba([255, 255, 255, 1]));
        assert_eq!(margins(&img), ((N / 2 - 5) as i32, (N / 2 - 3) as i32));
        img.put_pixel(0, N - 1, image::Rgba([0, 0, 0, 255]));
        assert_eq!(margins(&img), (0, 0));
    }
    #[test]
    #[ignore = "needs an unlocked interactive desktop"]
    fn ads_visible_pixels() {
        let mut d = displays().remove(0);
        d.w = 300;
        d.h = 300;
        let mut background = Overlay::new();
        let mut window = Overlay::new();
        let paint = |rgb| image::RgbaImage::from_pixel(N, N, image::Rgba(rgb));
        assert!(background.update(&paint([0, 0, 0, 255]), &d));
        background.show(true);
        assert!(window.update(&paint([255, 0, 255, 255]), &d));
        window.show(true);
        for hidden in [false, true, false, true, false] {
            assert!(window.ads(hidden));
            std::thread::sleep(std::time::Duration::from_millis(100));
            unsafe {
                let dc = GetDC(null_mut());
                let pixel = GetPixel(dc, d.x + 150, d.y + 150);
                ReleaseDC(null_mut(), dc);
                assert_eq!(pixel, if hidden { 0 } else { 0xff00ff }, "hidden={hidden}");
            }
        }
    }
    #[test]
    fn overlay_lifecycle() {
        let screen = displays().into_iter().next().expect("connected display");
        let img = crate::model::Config::default().render();
        for _ in 0..3 {
            let mut window = Overlay::new();
            assert!(window.update(&img, &screen));
            unsafe {
                let style = GetWindowLongW(window.hwnd, GWL_EXSTYLE) as u32;
                let required = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_NOACTIVATE;
                assert_eq!(style & required, required);
                let mut rect = zeroed();
                assert_ne!(GetWindowRect(window.hwnd, &mut rect), 0);
                assert_eq!(
                    ((rect.left + rect.right) / 2, (rect.top + rect.bottom) / 2),
                    (screen.x + screen.w / 2, screen.y + screen.h / 2)
                );
                window.show(true);
                for hidden in [true, true, false, true, false] {
                    assert!(window.ads(hidden));
                    assert_ne!(IsWindowVisible(window.hwnd), 0);
                }
                assert_ne!(IsWindowVisible(window.hwnd), 0);
                window.show(false);
                assert_eq!(IsWindowVisible(window.hwnd), 0);
                let hwnd = window.hwnd;
                drop(window);
                assert_eq!(IsWindow(hwnd), 0);
            }
        }
    }
}
