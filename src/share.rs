use crate::model::Sight;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use windows_sys::Win32::{
    Foundation::GlobalFree,
    System::{DataExchange::*, Memory::*},
    UI::Input::KeyboardAndMouse::GetActiveWindow,
};

const TYPES: [&str; 9] = [
    "classic", "dot", "circle", "tight", "wide", "micro", "custom", "png", "matrix",
];
const MAX: usize = 60_000;
fn encode(s: &Sight) -> Option<String> {
    if !s.valid() {
        return None;
    }
    let [r, g, b, _] = s.rgb().0;
    let mut bytes = vec![
        TYPES.iter().position(|p| *p == s.preset)? as u8,
        s.size as u8,
        s.thick as u8,
        s.gap as u8,
        s.alpha,
        r,
        g,
        b,
        s.outline as u8 | (s.dot as u8) << 1 | (s.tint as u8) << 2,
    ];
    bytes.extend(s.edge);
    if s.preset == "custom" {
        bytes.push(s.pixels.len().isqrt() as u8);
        for chunk in s.pixels.chunks(8) {
            bytes.push(
                chunk
                    .iter()
                    .enumerate()
                    .fold(0u8, |v, (i, &p)| v | ((p as u8) << i)),
            );
        }
    } else if !s.bitmap.is_empty() {
        bytes.extend_from_slice(&s.bitmap)
    }
    let data = miniz_oxide::deflate::compress_to_vec_zlib(&bytes, 1);
    Some(format!("SX1-{}", B64.encode(data)))
}
fn decode(code: &str) -> Option<Sight> {
    if code.len() > MAX {
        return None;
    }
    let raw = B64.decode(code.trim().strip_prefix("SX1-")?).ok()?;
    let b = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(&raw, 38000).ok()?;
    if b.len() < 14 || b[8] > 7 {
        return None;
    }
    let mut s = Sight {
        preset: TYPES.get(b[0] as usize)?.to_string(),
        size: b[1] as i32,
        thick: b[2] as i32,
        gap: b[3] as i32,
        alpha: b[4],
        color: format!("#{:02x}{:02x}{:02x}", b[5], b[6], b[7]),
        outline: b[8] & 1 != 0,
        dot: b[8] & 2 != 0,
        tint: b[8] & 4 != 0,
        edge: b[9..14].try_into().ok()?,
        ..Default::default()
    };
    match s.preset.as_str() {
        "custom" => {
            let n = *b.get(14)? as usize;
            if !matches!(n, 17 | 20 | 32 | 64) || b.len() != 15 + (n * n).div_ceil(8) {
                return None;
            }
            s.pixels = (0..n * n)
                .map(|i| b[15 + i / 8] & (1 << (i % 8)) != 0)
                .collect();
            s.expand_grid();
        }
        "png" | "matrix" => s.bitmap = b[14..].into(),
        _ if b.len() != 14 => return None,
        _ => (),
    }
    s.valid().then_some(s)
}
const UNICODE: u32 = 13;
struct Clipboard;
impl Clipboard {
    fn open() -> Option<Self> {
        unsafe {
            let w = GetActiveWindow();
            (!w.is_null() && OpenClipboard(w) != 0).then(|| Self)
        }
    }
}
impl Drop for Clipboard {
    fn drop(&mut self) {
        unsafe {
            CloseClipboard();
        }
    }
}
pub fn copy(s: &Sight) -> Option<()> {
    copy_text(&encode(s)?)
}
pub fn copy_text(code: &str) -> Option<()> {
    let text: Vec<_> = code.encode_utf16().chain([0]).collect();
    let _clip = Clipboard::open()?;
    unsafe {
        let h = GlobalAlloc(GMEM_MOVEABLE, text.len() * 2);
        if h.is_null() {
            return None;
        }
        let p = GlobalLock(h) as *mut u16;
        if p.is_null() {
            GlobalFree(h);
            return None;
        }
        std::ptr::copy_nonoverlapping(text.as_ptr(), p, text.len());
        GlobalUnlock(h);
        if EmptyClipboard() == 0 || SetClipboardData(UNICODE, h).is_null() {
            GlobalFree(h);
            return None;
        }
    }
    Some(())
}
pub fn paste() -> Option<Sight> {
    let code = unsafe {
        let _clip = Clipboard::open()?;
        let h = GetClipboardData(UNICODE);
        if h.is_null() {
            return None;
        }
        let n = (GlobalSize(h) / 2).min(MAX + 1);
        let p = GlobalLock(h) as *const u16;
        if p.is_null() {
            return None;
        }
        let data = std::slice::from_raw_parts(p, n);
        let text = data
            .iter()
            .position(|&c| c == 0)
            .and_then(|i| String::from_utf16(&data[..i]).ok());
        GlobalUnlock(h);
        text?
    };
    decode(&code)
}
#[test]
fn release_example_070() {
    let sight = decode("SX1-eAFjkGBmT_n__z8zk5CcXSgAHxYETA").unwrap();
    assert_eq!(sight.size, 24);
    assert_eq!(sight.edge, [2, 18, 30, 62, 85]);
    assert!(sight.outline && sight.dot);
    assert_eq!(sight.color, "#ffffff");
}
#[test]
fn roundtrip() {
    for i in 0..6 {
        let s = Sight::standard(i);
        assert_eq!(decode(&encode(&s).unwrap()).unwrap(), s);
    }
    for n in [20, 32, 64] {
        let mut d = crate::editor::Draft::sized(n);
        d.image[(n - 1, n - 1)] = image::Rgba([255; 4]);
        let mut s = d.result(&Sight::default()).unwrap();
        s.edge = [3, 22, 33, 44, 60];
        assert_eq!(decode(&encode(&s).unwrap()), Some(s.clone()));
        assert_eq!(crate::editor::Draft::open(s).image, d.image);
    }
    for (preset, n) in [("png", 96), ("matrix", 97)] {
        let s = Sight {
            preset: preset.into(),
            bitmap: vec![123; n * n * 4].into(),
            ..Default::default()
        };
        assert_eq!(decode(&encode(&s).unwrap()), Some(s));
    }
    assert!(decode("SX1-xyz").is_none());
}

#[test]
fn share_color_and_smooth_alpha() {
    let mut d = crate::editor::Draft::sized(32);
    let mut example = Sight::standard(1);
    example.thick = 8;
    example.color = "#36e7ff".into();
    let code = encode(&example).unwrap();
    assert_eq!(decode(&code), Some(example));
    println!("cyan dot {code}");
    d.diameter = 16;
    d.stamp(image::Rgba([10, 224, 255, 255]));
    let dot = d.result(&Sight::default()).unwrap();
    assert_eq!(decode(&encode(&dot).unwrap()), Some(dot));
    d.image[(0, 0)] = image::Rgba([250, 25, 10, 255]);
    let matrix = d.result(&Sight::default()).unwrap();
    assert_eq!(matrix.preset, "matrix");
    let restored = decode(&encode(&matrix).unwrap()).unwrap();
    assert_eq!(crate::editor::Draft::open(restored).image, d.image);
}
