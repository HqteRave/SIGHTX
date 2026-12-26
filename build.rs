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
    // Decode once at build time. Opaque scenes can be sampled directly from the EXE.
    for name in ["passage", "base", "winter"] {
        let file = format!("assets/{name}.png");
        println!("cargo:rerun-if-changed={file}");
        let scene = image::open(file).unwrap().into_rgba8();
        assert_eq!(scene.dimensions(), (434, 152));
        assert!(scene.pixels().all(|p| p[3] == 255));
        fs::write(
            dir.join(format!("{name}.rgb")),
            image::DynamicImage::ImageRgba8(scene).into_rgb8().as_raw(),
        )
        .unwrap();
    }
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
    // Bake the original SVG eye paths at successive eyelid positions.
    let svg = include_str!("assets/skull.svg");
    let eyes = r##"<use href="#eye"/><use href="#eye" transform="translate(64 0) scale(-1 1)"/>"##;
    assert!(svg.contains(eyes));
    // Separate the existing ring from the face for the short entrance.
    let cut = svg.find("<path fill=\"#fafafa\"").unwrap();
    let ring = format!("{}</svg>", &svg[..cut]);
    let head = format!(
        "{}{}",
        &svg[..svg.find("<g fill=\"#ced3da\"").unwrap()],
        &svg[cut..]
    );
    let mut still = RgbaImage::new(44, 132);
    for (i, doc) in [svg, &head, &ring].iter().enumerate() {
        let tree = resvg::usvg::Tree::from_data(doc.as_bytes(), &Default::default()).unwrap();
        let mut pix = resvg::tiny_skia::Pixmap::new(352, 352).unwrap();
        resvg::render(
            &tree,
            resvg::tiny_skia::Transform::from_scale(5.5, 5.5),
            &mut pix.as_mut(),
        );
        let src = RgbaImage::from_raw(352, 352, pix.data().to_vec()).unwrap();
        imageops::replace(
            &mut still,
            &imageops::resize(&src, 44, 44, FilterType::Lanczos3),
            0,
            i as i64 * 44,
        );
    }
    fs::write(dir.join("idle.rgba"), still.as_raw()).unwrap();
    for side in [44, 88] {
        let mut strip = RgbaImage::new(side, side * 21);
        for frame in 0..=20 {
            let wink = frame > 10;
            let t = if wink { frame - 10 } else { frame } as f32 / 10.;
            let eye = |k: f32| {
                format!(
                    r##"<use href="#eye" transform="translate(0 34) scale(1 {}) translate(0 -34)"/>"##,
                    1. - 0.81 * k
                )
            };
            let pair = format!(
                r#"{}<g transform="translate(64 0) scale(-1 1)">{}</g>"#,
                eye(if wink { 0. } else { t }),
                eye(t)
            );
            let tilt = if wink { -8. * t } else { 0. };
            let art = svg
                .replace(eyes, &pair)
                .replace(
                    "<path fill=\"#fafafa\"",
                    &format!("<g transform=\"rotate({tilt} 32 34)\"><path fill=\"#fafafa\""),
                )
                .replace("</svg>", "</g></svg>");
            let tree = resvg::usvg::Tree::from_data(art.as_bytes(), &Default::default()).unwrap();
            let mut pixmap = resvg::tiny_skia::Pixmap::new(352, 352).unwrap();
            resvg::render(
                &tree,
                resvg::tiny_skia::Transform::from_scale(5.5, 5.5),
                &mut pixmap.as_mut(),
            );
            let src = RgbaImage::from_raw(352, 352, pixmap.data().to_vec()).unwrap();
            let small = imageops::resize(&src, side, side, FilterType::Lanczos3);
            imageops::replace(&mut strip, &small, 0, (frame * side) as i64);
        }
        fs::write(dir.join(format!("motion{side}.rgba")), strip.as_raw()).unwrap();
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
