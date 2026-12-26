use image::{
    imageops::{self, FilterType},
    ImageFormat, RgbaImage,
};
use std::{env, fs, io::Cursor, path::PathBuf, process::Command};
fn word(v: &mut Vec<u8>, n: u16) {
    v.extend(n.to_le_bytes())
}
fn dword(v: &mut Vec<u8>, n: u32) {
    v.extend(n.to_le_bytes())
}
fn resource(v: &mut Vec<u8>, kind: u16, id: u16, data: &[u8]) {
    dword(v, data.len() as u32);
    dword(v, 32);
    for n in [65535, kind, 65535, id] {
        word(v, n)
    }
    dword(v, 0);
    word(v, if kind == 0 { 0 } else { 0x1030 });
    word(v, 0);
    dword(v, 0);
    dword(v, 0);
    v.extend(data);
    while v.len() % 4 != 0 {
        v.push(0)
    }
}
// Store small Windows icons as BGRA bitmaps so the shell does not need a
// PNG decoder during normal startup. The artwork and alpha are unchanged.
fn icon_dib(im: &RgbaImage) -> Vec<u8> {
    let n = im.width();
    let mut data = Vec::new();
    for value in [40, n, n * 2] {
        dword(&mut data, value);
    }
    word(&mut data, 1);
    word(&mut data, 32);
    data.resize(40, 0);
    for y in (0..n).rev() {
        for x in 0..n {
            let [r, g, b, a] = im[(x, y)].0;
            data.extend([b, g, r, a]);
        }
    }
    let pitch = n.div_ceil(32) * 4;
    for y in (0..n).rev() {
        let offset = data.len();
        data.resize(offset + pitch as usize, 0);
        for x in 0..n {
            if im[(x, y)][3] == 0 {
                data[offset + (x / 8) as usize] |= 128 >> (x % 8);
            }
        }
    }
    data
}
fn main() {
    let dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    println!("cargo:rerun-if-changed=assets/skull.svg");
    let art = resvg::usvg::Tree::from_data(include_bytes!("assets/skull.svg"), &Default::default())
        .unwrap();
    let mut canvas = resvg::tiny_skia::Pixmap::new(352, 352).unwrap();
    resvg::render(
        &art,
        resvg::tiny_skia::Transform::from_scale(5.5, 5.5),
        &mut canvas.as_mut(),
    );
    let source = RgbaImage::from_raw(352, 352, canvas.data().to_vec()).unwrap();
    for side in [44, 55, 66, 77, 88, 132] {
        let scaled = imageops::resize(&source, side, side, FilterType::Lanczos3);
        fs::write(dir.join(format!("skull{side}.rgba")), scaled.as_raw()).unwrap();
    }
    let sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256];
    let mut res = vec![];
    resource(&mut res, 0, 0, &[]);
    let mut group = vec![];
    word(&mut group, 0);
    word(&mut group, 1);
    word(&mut group, sizes.len() as u16);
    for (index, n) in sizes.into_iter().enumerate() {
        let id = index as u16 + 1;
        let mut im = imageops::resize(&source, n, n, FilterType::Lanczos3);
        // The egui header uses premultiplied color. Windows icons use straight RGBA.
        for px in im.pixels_mut() {
            let alpha = px[3] as u32;
            if alpha != 0 {
                for v in &mut px.0[..3] {
                    *v = (((*v as u32) * 255 + alpha / 2) / alpha).min(255) as u8;
                }
            }
        }
        let bytes = if n <= 64 {
            icon_dib(&im)
        } else {
            let mut data = Cursor::new(Vec::new());
            im.write_to(&mut data, ImageFormat::Png).unwrap();
            data.into_inner()
        };
        resource(&mut res, 3, id, &bytes);
        group.extend([n as u8, n as u8, 0, 0]);
        word(&mut group, 1);
        word(&mut group, 32);
        dword(&mut group, bytes.len() as u32);
        word(&mut group, id);
    }
    resource(&mut res, 14, 1, &group);
    fs::write(dir.join("icon.res"), res).unwrap();
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg={}", dir.join("icon.res").display());
        return;
    }
    assert!(Command::new("windres")
        .current_dir(&dir)
        .args(["-J", "res", "-O", "coff", "icon.res", "icon.o"])
        .status()
        .unwrap()
        .success());
    println!("cargo:rustc-link-arg={}", dir.join("icon.o").display());
}
