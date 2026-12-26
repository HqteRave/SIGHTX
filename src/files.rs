use crate::model::{Config, Sight};
use image::{imageops, ImageFormat, RgbaImage};
use std::{
    fs,
    io::{BufWriter, Cursor, Write},
    path::Path,
};
pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
pub fn read(path: &Path) -> Result<Config> {
    if fs::metadata(path)?.len() > 2_000_000 {
        return Err("file too large".into());
    }
    let raw = fs::read(path)?;
    let mut c: Config = serde_json::from_slice(&raw)?;
    c.sight.expand_grid();
    for sight in &mut c.recent {
        sight.expand_grid();
    }
    if c.version == 1 {
        c.version = 2;
    }
    if !c.valid() {
        return Err("invalid profile".into());
    }
    if c.recent.is_empty() && c.sight != Default::default() {
        // Missing history in old profiles differs from an intentionally cleared list.
        #[derive(serde::Deserialize)]
        struct History {
            recent: Option<serde::de::IgnoredAny>,
        }
        if serde_json::from_slice::<History>(&raw)?.recent.is_none() {
            c.remember()
        }
    }
    Ok(c)
}
pub fn save(path: &Path, c: &Config) -> Result<()> {
    if !c.valid() {
        return Err("invalid settings".into());
    }
    atomic_json(path, c)?;
    Ok(())
}
pub fn atomic_json(path: &Path, value: &impl serde::Serialize) -> std::io::Result<()> {
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let result = (|| {
        let mut writer = BufWriter::new(fs::File::create(&tmp)?);
        serde_json::to_writer(&mut writer, value)?;
        writer.flush()?;
        drop(writer);
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}
pub fn png(bytes: Vec<u8>) -> Result<Sight> {
    if bytes.len() > 16 * 1024 * 1024 {
        return Err("PNG > 16 MB".into());
    }
    let mut reader = image::ImageReader::with_format(Cursor::new(bytes), ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(96 << 20);
    reader.limits(limits);
    let source = reader.decode()?.into_rgba8();
    // Ignore stray almost invisible border pixels without discarding a faint sight.
    let peak = source.pixels().map(|p| p[3]).max().unwrap_or(0);
    let mut bounds = (source.width(), source.height(), 0u32, 0u32);
    for (x, y, p) in source.enumerate_pixels() {
        if p[3] > peak / 32 {
            bounds.0 = bounds.0.min(x);
            bounds.1 = bounds.1.min(y);
            bounds.2 = bounds.2.max(x + 1);
            bounds.3 = bounds.3.max(y + 1);
        }
    }
    if bounds.2 == 0 {
        return Err("empty".into());
    }
    let (x, y, w, h) = (bounds.0, bounds.1, bounds.2 - bounds.0, bounds.3 - bounds.1);
    let cropped = imageops::crop_imm(&source, x, y, w, h);
    let img = if w.max(h) <= 96 {
        cropped.to_image()
    } else {
        let scale = |n: u32| ((n * 96 + w.max(h) / 2) / w.max(h)).max(1);
        let (width, height) = (scale(w), scale(h));
        let mut reduced = RgbaImage::new(width, height);
        for j in 0..h {
            for i in 0..w {
                let src = source[(x + i, y + j)];
                if src[3] == 0 {
                    continue;
                }
                let dst = &mut reduced[(
                    (2 * i + 1) * width / (2 * w),
                    (2 * j + 1) * height / (2 * h),
                )];
                if src[3] > dst[3] {
                    *dst = src;
                }
            }
        }
        reduced
    };
    let mut out = RgbaImage::new(96, 96);
    imageops::overlay(
        &mut out,
        &img,
        ((96 - img.width()) / 2).into(),
        ((96 - img.height()) / 2).into(),
    );
    Ok(Sight {
        preset: "png".into(),
        bitmap: out.into_raw().into(),
        size: w.max(h).clamp(10, 96) as i32,
        outline: false,
        dot: false,
        ..Default::default()
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::MID;
    #[test]
    fn retired_switch_does_not_change_animation_preference() {
        let dir = std::path::PathBuf::from("target/test-profiles/retired-switch");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("session.json");
        for off in [false, true] {
            let mut config = serde_json::to_value(Config::default()).unwrap();
            config["economy"] = true.into();
            config["no_animations"] = off.into();
            fs::write(&path, serde_json::to_vec(&config).unwrap()).unwrap();
            let c = read(&path).unwrap();
            assert_eq!(c.no_animations, off);
            assert!(serde_json::to_value(c).unwrap().get("economy").is_none());
        }
    }
    #[test]
    fn migrate_economy_profile() {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/test-profiles");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("old-api.json");
        let mut config = serde_json::to_value(Config::default()).unwrap();
        config["api"] = "Economy".into();
        config.as_object_mut().unwrap().remove("tint");
        fs::write(&path, serde_json::to_vec(&config).unwrap()).unwrap();
        let c = read(&path).unwrap();
        assert_eq!(c.api, crate::gpu::Api::Dx12);
        assert!(!c.tint);
    }
    #[test]
    fn roundtrip() {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/test-profiles");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("sample.json");
        let mut c = Config::default();
        save(&path, &c).unwrap();
        c.preset = "png".into();
        c.bitmap = vec![255; 96 * 96 * 4].into();
        c.remember();
        save(&path, &c).unwrap();
        assert_eq!(read(&path).unwrap().recent, c.recent);
        fs::write(&path, "{}").unwrap();
        assert!(read(&path).is_err());
    }
    #[test]
    fn padded_crosshair() {
        for (canvas, side) in [(128, 10), (96, 8)] {
            let image = RgbaImage::from_fn(canvas, canvas, |x, y| {
                let center = canvas / 2;
                let dx = (2 * x + 1).abs_diff(2 * center);
                let dy = (2 * y + 1).abs_diff(2 * center);
                if dx.max(dy) < side && dx.min(dy) < 2 {
                    image::Rgba([255; 4])
                } else {
                    image::Rgba([0; 4])
                }
            });
            let mut out = Cursor::new(Vec::new());
            image.write_to(&mut out, ImageFormat::Png).unwrap();
            let bitmap = if canvas == 96 {
                image.into_raw().into()
            } else {
                let imported = png(out.into_inner()).unwrap();
                assert_eq!(imported.size, 10);
                assert_eq!(
                    crate::model::ink_bounds(imported.render().as_raw(), crate::model::N),
                    Some((MID - 5, MID - 5, 10, 10))
                );
                imported.bitmap
            };
            assert_eq!(crate::model::ink_bounds(&bitmap, 96).unwrap().2, side);
            let mut s = crate::model::Sight {
                bitmap,
                preset: "png".into(),
                outline: false,
                ..Default::default()
            };
            for n in 1..=96 {
                s.size = n as i32;
                assert!(s.valid());
                assert_eq!(
                    crate::model::ink_bounds(s.render().as_raw(), crate::model::N),
                    Some((MID - n / 2, MID - n / 2, n, n))
                );
            }
        }
    }
    #[test]
    fn png_scale() {
        let mut out = Cursor::new(Vec::new());
        RgbaImage::from_pixel(40, 20, image::Rgba([1, 2, 3, 111]))
            .write_to(&mut out, ImageFormat::Png)
            .unwrap();
        let sight = png(out.into_inner()).unwrap();
        assert_eq!(sight.size, 40);
        assert_eq!(
            crate::model::ink_bounds(sight.render().as_raw(), crate::model::N),
            Some((MID - 20, MID - 10, 40, 20))
        );
        let data = sight.bitmap;
        assert_eq!(data[3], 0);
        assert_eq!(crate::model::ink_bounds(&data, 96), Some((28, 38, 40, 20)));
        assert_eq!(data[(96 * 48 + 48) * 4 + 3], 111);
        assert!(png(vec![1, 2, 3]).is_err())
    }
}
