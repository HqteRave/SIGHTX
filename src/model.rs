use image::{Rgba, RgbaImage};
use serde::{Deserialize, Serialize};
pub const N: u32 = 101;
pub const GRID: usize = 20;
// Ignore transparent canvas margins, including those in previously saved PNGs.
pub fn ink_bounds(bytes: &[u8], width: u32) -> Option<(u32, u32, u32, u32)> {
    let (mut left, mut top, mut right, mut bottom) = (width, u32::MAX, 0, 0);
    for (i, px) in bytes.chunks_exact(4).enumerate() {
        if px[3] == 0 {
            continue;
        }
        let (x, y) = (i as u32 % width, i as u32 / width);
        left = left.min(x);
        top = top.min(y);
        right = right.max(x + 1);
        bottom = bottom.max(y + 1);
    }
    (right > 0).then(|| (left, top, right - left, bottom - top))
}
#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Config {
    pub version: u8,
    #[serde(flatten)]
    pub sight: Sight,
    #[serde(default)]
    pub recent: Vec<Sight>,
    #[serde(default)]
    pub api: crate::gpu::Api,
    pub keys: [i32; 3],
    #[serde(default = "enabled_actions")]
    pub enabled: [bool; 3],
    pub display: String,
    pub visible: bool,
    #[serde(default)]
    pub close_to_tray: bool,
    #[serde(default)]
    pub accent: usize,
    #[serde(default)]
    pub background: usize,
}
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Sight {
    #[serde(default)]
    pub copy_id: u64,
    pub preset: String,
    pub size: i32,
    pub thick: i32,
    pub gap: i32,
    pub alpha: u8,
    pub color: String,
    #[serde(default)]
    pub tint: bool,
    pub outline: bool,
    pub dot: bool,
    pub pixels: Vec<bool>,
    pub bitmap: std::sync::Arc<[u8]>,
}
impl Default for Sight {
    fn default() -> Self {
        Self {
            copy_id: 0,
            preset: "classic".into(),
            size: 17,
            thick: 3,
            gap: 7,
            alpha: 100,
            color: "#ffffff".into(),
            tint: false,
            outline: true,
            dot: true,
            pixels: vec![false; 289],
            bitmap: Default::default(),
        }
    }
}
impl std::ops::Deref for Config {
    type Target = Sight;
    fn deref(&self) -> &Sight {
        &self.sight
    }
}
impl std::ops::DerefMut for Config {
    fn deref_mut(&mut self) -> &mut Sight {
        &mut self.sight
    }
}
const LEGACY_SHAPES: [&str; 6] = ["classic", "dot", "circle", "tight", "wide", "micro"];
fn enabled_actions() -> [bool; 3] {
    [true; 3]
}
impl Default for Config {
    fn default() -> Self {
        Self {
            version: 2,
            sight: Sight::default(),
            recent: Vec::new(),
            api: Default::default(),
            keys: [119, 2, 120],
            enabled: enabled_actions(),
            display: String::new(),

            visible: true,
            close_to_tray: false,
            accent: 0,
            background: 0,
        }
    }
}
impl Config {
    pub fn remember(&mut self) {
        self.recent.retain(|p| !p.same_design(&self.sight));
        self.recent.insert(0, self.sight.clone());
        self.recent.truncate(6);
    }
    pub fn cycle(&mut self) -> bool {
        if self.recent.is_empty() {
            return false;
        }
        if self.recent[0] == self.sight {
            if self.recent.len() == 1 {
                return false;
            }
            self.recent.rotate_left(1);
        }
        self.sight = self.recent[0].clone();
        true
    }
    pub fn valid(&self) -> bool {
        self.version == 2
            && self.sight.valid()
            && self.recent.len() <= 6
            && self.recent.iter().all(Sight::valid)
            && self.display.len() <= 128
            && self
                .keys
                .iter()
                .enumerate()
                .all(|(i, k)| crate::hotkey::valid(*k) && !self.keys[..i].contains(k))
    }
}
impl Sight {
    // The old 17-cell board has two equally close placements for an even cross.
    // Add padding on the shorter side without stretching or dropping any pixels.
    pub fn expand_grid(&mut self) {
        if self.preset != "custom" || self.pixels.len() != 17 * 17 {
            return;
        }
        let padding = |axis: fn(usize) -> usize| {
            let mut coords = self
                .pixels
                .iter()
                .enumerate()
                .filter(|(_, p)| **p)
                .map(|(i, _)| axis(i));
            let (lo, hi) = coords
                .by_ref()
                .fold((16, 0), |(lo, hi), v| (lo.min(v), hi.max(v)));
            if lo + hi == 17 {
                1
            } else {
                2
            }
        };
        let (dx, dy) = (padding(|i| i % 17), padding(|i| i / 17));
        let mut expanded = vec![false; GRID * GRID];
        for (y, row) in self.pixels.chunks_exact(17).enumerate() {
            let start = (y + dy) * GRID + dx;
            expanded[start..start + 17].copy_from_slice(row);
        }
        self.pixels = expanded;
    }
    pub fn standard(i: usize) -> Self {
        let (size, thick, gap, dot) = [
            (17, 3, 7, true),
            (2, 4, 0, true),
            (12, 2, 3, false),
            (13, 2, 3, true),
            (24, 3, 11, false),
            (5, 2, 0, true),
        ][i];
        Self {
            preset: LEGACY_SHAPES[i].into(),
            size,
            thick,
            gap,
            dot,
            ..Default::default()
        }
    }
    pub fn title(&self) -> &'static str {
        match self.preset.as_str() {
            "classic" => "Крест",
            "dot" => "Точка",
            "circle" => "Кольцо",
            "wide" => "Широкий",
            "tight" => "Узкий",
            "micro" => "Микро",
            "custom" | "matrix" => "Рисунок",
            _ => "PNG",
        }
    }

    pub fn is_standard(&self) -> bool {
        self.copy_id == 0
            && LEGACY_SHAPES
                .iter()
                .position(|p| *p == self.preset)
                .is_some_and(|i| *self == Self::standard(i))
    }
    pub fn same_design(&self, other: &Self) -> bool {
        if self.copy_id != 0 || other.copy_id != 0 {
            return self.copy_id == other.copy_id;
        }
        if self.preset != other.preset {
            return false;
        }
        match self.preset.as_str() {
            "png" | "matrix" => self.bitmap == other.bitmap,
            "custom" => self.pixels == other.pixels,
            _ => self == other,
        }
    }
    pub fn min_size(&self) -> i32 {
        if self.preset == "png" {
            1
        } else {
            2
        }
    }
    pub fn max_size(&self) -> i32 {
        if self.preset == "png" {
            96
        } else {
            30
        }
    }
    pub fn valid(&self) -> bool {
        (self.min_size()..=self.max_size()).contains(&self.size)
            && (1..=8).contains(&self.thick)
            && (0..=18).contains(&self.gap)
            && (10..=100).contains(&self.alpha)
            && self.color.len() == 7
            && self.color.starts_with('#')
            && self.color.bytes().skip(1).all(|b| b.is_ascii_hexdigit())
            && (self.pixels.len() == 289
                || (self.preset == "custom" && self.pixels.len() == GRID * GRID))
            && match self.preset.as_str() {
                "png" => self.bitmap.len() == 96 * 96 * 4,
                "matrix" => {
                    let n = (self.bitmap.len() / 4).isqrt();
                    (17..=97).contains(&n) && n * n * 4 == self.bitmap.len()
                }
                "custom" => self.pixels.contains(&true) && self.bitmap.is_empty(),
                s => LEGACY_SHAPES.contains(&s) && self.bitmap.is_empty(),
            }
    }
    pub fn rgb(&self) -> Rgba<u8> {
        let [_, r, g, b] = u32::from_str_radix(&self.color[1..], 16)
            .unwrap()
            .to_be_bytes();
        Rgba([r, g, b, 255])
    }
    // Rasterize one octant using integer midpoints, then reflect it.
    // Rounding the major coordinate gives flat, symmetric runs at the poles.
    fn disk(x: i32, y: i32, radius: i32) -> bool {
        if radius < 0 {
            return false;
        }
        let minor = x.abs().min(y.abs());
        let major = x.abs().max(y.abs());
        major == 0 || 4 * minor * minor + (2 * major - 1).pow(2) <= 4 * radius * radius
    }
    pub fn needs_pixel_outline(&self) -> bool {
        self.outline && self.preset != "circle"
    }
    fn ring(&self, color: Rgba<u8>) -> RgbaImage {
        let outer = self.size;
        let inner = if self.thick >= outer {
            -1
        } else {
            outer - self.thick
        };
        let dot =
            |v: i32, pad: i32| (-self.thick / 2 - pad..(self.thick + 1) / 2 + pad).contains(&v);
        RgbaImage::from_fn(N, N, |x, y| {
            let x = x as i32 - (N / 2) as i32;
            let y = y as i32 - (N / 2) as i32;
            let covered = |pad: i32| {
                (Self::disk(x, y, outer + pad) && !Self::disk(x, y, inner - pad))
                    || (self.dot && dot(x, pad) && dot(y, pad))
            };
            if covered(0) {
                color
            } else if self.outline && covered(1) {
                Rgba([0, 0, 0, 255])
            } else {
                Rgba([0; 4])
            }
        })
    }
    pub fn mask(&self) -> RgbaImage {
        let mut image = self.raw_mask();
        if self.tint && matches!(self.preset.as_str(), "png" | "matrix") {
            let ink = self.rgb();
            for pixel in image.pixels_mut() {
                if pixel[3] > 0 {
                    pixel.0[..3].copy_from_slice(&ink.0[..3]);
                }
            }
        }
        image
    }
    fn raw_mask(&self) -> RgbaImage {
        if self.preset == "png" {
            let mut out = RgbaImage::new(N, N);
            let Some((left, top, w, h)) = ink_bounds(&self.bitmap, 96) else {
                return out;
            };
            let span = w.max(h);
            let scaled = |n: u32| ((n * self.size as u32 + span / 2) / span).max(1);
            let (dw, dh) = (scaled(w), scaled(h));
            // When shrinking, project every source pixel so thin strokes cannot
            // fall between sampling points and disappear entirely.
            if dw < w || dh < h {
                for y in 0..h {
                    for x in 0..w {
                        let i = (((top + y) * 96 + left + x) * 4) as usize;
                        let dx = N / 2 - dw / 2 + (2 * x + 1) * dw / (2 * w);
                        let dy = N / 2 - dh / 2 + (2 * y + 1) * dh / (2 * h);
                        if self.bitmap[i + 3] > out[(dx, dy)][3] {
                            out[(dx, dy)] = Rgba(self.bitmap[i..i + 4].try_into().unwrap());
                        }
                    }
                }
                return out;
            }
            for y in 0..dh {
                for x in 0..dw {
                    let sx = left + (2 * x + 1) * w / (2 * dw);
                    let sy = top + (2 * y + 1) * h / (2 * dh);
                    let i = ((sy * 96 + sx) * 4) as usize;
                    if self.bitmap[i + 3] != 0 {
                        out[(N / 2 - dw / 2 + x, N / 2 - dh / 2 + y)] =
                            Rgba(self.bitmap[i..i + 4].try_into().unwrap());
                    }
                }
            }
            return out;
        }
        let color = self.rgb();
        if self.preset == "circle" {
            return self.ring(color);
        }
        let t = self.thick;
        let g = self.gap;
        let s = self.size;
        let im = RgbaImage::from_fn(N, N, |x, y| {
            let (x, y) = (x as i32 - 50, y as i32 - 50);
            let line = |v: i32| (-t / 2..(t + 1) / 2).contains(&v);
            let center = line(x) && line(y);
            let hit = match self.preset.as_str() {
                "custom" | "matrix" => {
                    let (w, n) = if self.preset == "matrix" {
                        let n = (self.bitmap.len() / 4).isqrt() as i32;
                        (((n * s + 8) / 17).clamp(1, 97), n)
                    } else {
                        let n = self.pixels.len().isqrt() as i32;
                        (n * ((s + 5) / 11).max(1), n)
                    };
                    let (a, b) = (x + w / 2, y + w / 2);
                    if a < 0 || b < 0 || a >= w || b >= w {
                        return Rgba([0; 4]);
                    }
                    let idx = ((b * n / w) * n + a * n / w) as usize;
                    if self.preset != "custom" {
                        if self.bitmap[idx * 4 + 3] == 0 {
                            return Rgba([0; 4]);
                        }
                        return Rgba(self.bitmap[idx * 4..idx * 4 + 4].try_into().unwrap());
                    }
                    self.pixels[idx]
                }
                "dot" => center,
                _ => {
                    let arm = |v: i32| (g + 1..=g + s).contains(&v.abs()) || g == 0 && v == 0;
                    line(x) && arm(y) || line(y) && arm(x) || self.dot && center
                }
            };
            if hit {
                color
            } else {
                Rgba([0; 4])
            }
        });
        im
    }
    pub fn render(&self) -> RgbaImage {
        let mut im = self.mask();
        if self.needs_pixel_outline() {
            let mask = im.clone();
            for (x, y, p) in im.enumerate_pixels_mut() {
                if p[3] == 0 && x > 0 && y > 0 && x < N - 1 && y < N - 1 {
                    p[3] = (y - 1..=y + 1)
                        .flat_map(|j| (x - 1..=x + 1).map(move |i| (i, j)))
                        .map(|(i, j)| mask.get_pixel(i, j)[3])
                        .max()
                        .unwrap();
                }
            }
        }
        for p in im.pixels_mut() {
            p[3] = ((p[3] as u16 * self.alpha as u16 + 50) / 100) as u8
        }
        im
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ring_from_screenshot_has_flat_poles_and_one_pixel_outline() {
        let mut s = Sight::standard(2);
        s.size = 30;
        s.thick = 2;
        s.outline = true;
        let im = s.render();
        let white = Rgba([255; 4]);
        let black = Rgba([0, 0, 0, 255]);
        for x in 45..=55 {
            assert_eq!(im[(x, 19)], black);
            assert_eq!(im[(x, 20)], white);
            assert_eq!(im[(x, 21)], white);
            assert_eq!(im[(x, 22)], black);
        }
        for x in [44, 56] {
            assert_ne!(im[(x, 20)], white);
        }
    }
    #[test]
    fn rings_have_mirror_symmetry_and_uniform_axis_width() {
        let mut s = Sight::standard(2);
        for radius in 2..=30 {
            for thickness in 1..=8 {
                s.size = radius;
                s.thick = thickness;
                let im = s.render();
                for x in 0..=50 {
                    for y in 0..=50 {
                        let p = im[(x, y)];
                        assert_eq!(p, im[(100 - x, y)]);
                        assert_eq!(p, im[(x, 100 - y)]);
                        assert_eq!(p, im[(y, x)]);
                        assert!(p[3] == 0 || p[3] == 255);
                    }
                }
                let width = (0..50).filter(|&x| im[(x, 50)][0] == 255).count();
                assert_eq!(width, thickness.min(radius) as usize);
            }
        }
    }
    #[test]
    fn personal_history() {
        let mut c = Config::default();
        assert!(!c.cycle());
        for i in 0..8 {
            c.preset = "custom".into();
            c.pixels.fill(false);
            c.pixels[i] = true;
            c.remember()
        }
        assert_eq!(c.recent.len(), 6);
        assert!(c.recent[0].pixels[7]);
        c.sight = c.recent[2].clone();
        c.remember();
        assert!(c.pixels[5]);
        c.alpha = 67;
        c.remember();
        assert_eq!(c.recent.len(), 6);
        for _ in 0..6 {
            assert!(c.cycle())
        }
        assert!(c.pixels[5]);
        assert_eq!(c.alpha, 67);
        assert_eq!(c.keys, [119, 2, 120]);
    }
    #[test]
    fn legacy_even_cross_is_centered_on_twenty_cells() {
        for start in [3, 4] {
            let mut s = Sight {
                preset: "custom".into(),
                size: 18,
                outline: false,
                ..Default::default()
            };
            for i in start..start + 10 {
                for j in start + 4..start + 6 {
                    s.pixels[j * 17 + i] = true;
                    s.pixels[i * 17 + j] = true;
                }
            }
            s.expand_grid();
            assert!(s.valid());
            let draft = crate::editor::Draft::open(s.clone());
            assert_eq!(draft.image.dimensions(), (20, 20));
            assert_eq!(ink_bounds(draft.image.as_raw(), 20), Some((5, 5, 10, 10)));
            assert_eq!(ink_bounds(s.mask().as_raw(), N), Some((40, 40, 20, 20)));
            assert_eq!(s.pixels.iter().filter(|p| **p).count(), 36);
            assert_eq!(draft.result(&s), Some(s));
        }
    }
    #[test]
    fn single_pixel() {
        let mut c = Config::default();
        c.preset = "custom".into();
        c.pixels[144] = true;
        c.size = 8;
        c.alpha = 50;
        let im = c.render();
        assert_eq!(im.get_pixel(50, 50).0, [255, 255, 255, 128]);
        assert_eq!(im.pixels().filter(|p| p[3] > 0).count(), 9)
    }
    #[test]
    fn enabled_flags_persist_and_old_profiles_keep_bindings() {
        let mut c = Config::default();
        c.enabled = [true, false, false];
        let mut data = serde_json::to_value(&c).unwrap();
        let restored: Config = serde_json::from_value(data.clone()).unwrap();
        assert_eq!(restored.enabled, c.enabled);
        assert_eq!(restored.keys, c.keys);
        data.as_object_mut().unwrap().remove("enabled");
        let old: Config = serde_json::from_value(data).unwrap();
        assert_eq!(old.enabled, [true; 3]);
        assert_eq!(old.keys, c.keys);
    }
    #[test]
    fn validation() {
        let mut c = Config::default();
        assert!(c.valid());
        c.keys[1] = 119;
        assert!(!c.valid());
        c.keys[1] = 2;
        c.pixels.clear();
        assert!(!c.valid())
    }
}
