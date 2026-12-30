use image::{Rgba, RgbaImage};
use serde::{Deserialize, Serialize};
// Two 30px arms, 18px gap on either side, 4px outline and the center.
pub const N: u32 = 2 * (30 + 18 + 4) + 1;
pub const MID: u32 = N / 2;
pub const TEXTURE_SIZE: [usize; 2] = [N as usize; 2];
pub const GRID: usize = 20;
pub const MAX_DOT: i32 = 32;

// Coordinates relative to the center pixel. Even diameters straddle the
// two central pixels, matching the existing crosshair alignment.
pub fn dot_coverage(x: i32, y: i32, diameter: i32) -> u8 {
    let parity = 1 - diameter % 2;
    let (x, y) = ((2 * x + parity).abs(), (2 * y + parity).abs());
    let r2 = diameter * diameter;
    if (x + 1).pow(2) + (y + 1).pow(2) <= r2 {
        return 255;
    }
    if (x - 1).max(0).pow(2) + (y - 1).max(0).pow(2) >= r2 {
        return 0;
    }
    if diameter == 1 {
        return 255;
    }
    // Only boundary pixels need subpixel sampling.
    let mut hits = 0;
    for i in 0..8 {
        let dx2 = (x * 8 + 2 * i - 7).pow(2);
        for j in 0..8 {
            hits += i32::from(dx2 + (y * 8 + 2 * j - 7).pow(2) <= 64 * r2);
        }
    }
    ((hits * 255 + 32) / 64) as u8
}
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
    pub api: crate::gpu::Api, // Retained for profiles shared with 0.7.0.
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
    #[serde(default)]
    pub no_animations: bool,
    #[serde(default)]
    pub hide_sensitivity: bool,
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
    #[serde(default = "default_edge")]
    pub edge: [u8; 5],
    pub dot: bool,
    pub pixels: Vec<bool>,
    pub bitmap: std::sync::Arc<[u8]>,
}
fn default_edge() -> [u8; 5] {
    [1, 0, 0, 0, 100]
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
            edge: default_edge(),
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
            no_animations: false,
            hide_sensitivity: false,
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
            && (1..=if self.preset == "dot" { MAX_DOT } else { 8 }).contains(&self.thick)
            && (0..=18).contains(&self.gap)
            && (10..=100).contains(&self.alpha)
            && (1..=4).contains(&self.edge[0])
            && self.edge[4] <= 100
            && self.color.len() == 7
            && self.color.starts_with('#')
            && self.color.bytes().skip(1).all(|b| b.is_ascii_hexdigit())
            && (self.pixels.len() == 289
                || (self.preset == "custom" && matches!(self.pixels.len(), 400 | 1024 | 4096)))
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
        self.outline && !matches!(self.preset.as_str(), "circle" | "dot")
    }
    fn round_dot(&self, fill: Rgba<u8>) -> RgbaImage {
        let mut im = RgbaImage::new(N, N);
        let outer = self.thick
            + if self.outline {
                2 * self.edge[0] as i32
            } else {
                0
            };
        let edge = self.edge_color(255);
        let range = -outer / 2..(outer + 1) / 2;
        for y in range.clone() {
            for x in range.clone() {
                let a = dot_coverage(x, y, self.thick) as u32;
                let border = if outer > self.thick {
                    ((dot_coverage(x, y, outer) as u32 - a) * edge[3] as u32 + 127) / 255
                } else {
                    0
                };
                let alpha = a + border;
                if alpha == 0 {
                    continue;
                }
                let channel = |i: usize| {
                    ((fill[i] as u32 * a + edge[i] as u32 * border + alpha / 2) / alpha) as u8
                };
                im[((MID as i32 + x) as u32, (MID as i32 + y) as u32)] =
                    Rgba([channel(0), channel(1), channel(2), alpha as u8]);
            }
        }
        im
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
            } else if self.outline && covered(self.edge[0] as i32) {
                self.edge_color(255)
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
        if self.preset == "dot" {
            return self.round_dot(color);
        }
        if self.preset == "circle" {
            return self.ring(color);
        }
        let t = self.thick;
        let g = self.gap;
        let s = self.size;
        if matches!(self.preset.as_str(), "custom" | "matrix") {
            let matrix = self.preset == "matrix";
            let (w, n) = if matrix {
                let n = (self.bitmap.len() / 4).isqrt() as u32;
                (((n * s as u32 + 8) / 17).clamp(1, 97), n)
            } else {
                let n = self.pixels.len().isqrt() as u32;
                (
                    if n > 20 {
                        (n * s as u32 / 17).clamp(1, 96)
                    } else {
                        n * ((s as u32 + 5) / 11).max(1)
                    },
                    n,
                )
            };
            let mut out = RgbaImage::new(N, N);
            let origin = MID - w / 2;
            // Project all ink when shrinking. In a collision keep the strongest pixel.
            let map = |i| {
                if w < n {
                    (i, origin + (2 * i + 1) * w / (2 * n))
                } else {
                    (i * n / w, origin + i)
                }
            };
            for y in 0..w.max(n) {
                let (sy, dy) = map(y);
                for x in 0..w.max(n) {
                    let (sx, dx) = map(x);
                    let i = (sy * n + sx) as usize;
                    let pixel = if matrix {
                        Rgba(self.bitmap[i * 4..i * 4 + 4].try_into().unwrap())
                    } else if self.pixels[i] {
                        color
                    } else {
                        continue;
                    };
                    if pixel[3] > out[(dx, dy)][3] {
                        out[(dx, dy)] = pixel;
                    }
                }
            }
            return out;
        }
        let im = RgbaImage::from_fn(N, N, |x, y| {
            let (x, y) = (x as i32 - MID as i32, y as i32 - MID as i32);
            let line = |v: i32| (-t / 2..(t + 1) / 2).contains(&v);
            let center = line(x) && line(y);
            let arm = |v: i32| (g + 1..=g + s).contains(&v.abs()) || g == 0 && v == 0;
            let hit = line(x) && arm(y) || line(y) && arm(x) || self.dot && center;
            if hit {
                color
            } else {
                Rgba([0; 4])
            }
        });
        im
    }
    fn edge_color(&self, a: u8) -> Rgba<u8> {
        let [_, r, g, b, opacity] = self.edge;
        Rgba([r, g, b, ((a as u16 * opacity as u16 + 50) / 100) as u8])
    }
    pub fn render(&self) -> RgbaImage {
        let mut im = self.mask();
        if self.needs_pixel_outline() && self.edge[4] > 0 {
            let radius = self.edge[0] as u32;
            // Only consider occupied pixels. The source alpha fits on the stack.
            let mut mask = [0u8; (N * N) as usize];
            for (i, p) in im.pixels().enumerate() {
                mask[i] = p[3];
            }
            for (i, &a) in mask.iter().enumerate() {
                if a == 0 {
                    continue;
                }
                let (x, y) = (i as u32 % N, i as u32 / N);
                let edge = self.edge_color(a);
                for j in y.saturating_sub(radius)..=(y + radius).min(N - 1) {
                    for k in x.saturating_sub(radius)..=(x + radius).min(N - 1) {
                        if mask[(j * N + k) as usize] == 0 && im[(k, j)][3] < edge[3] {
                            im[(k, j)] = edge;
                        }
                    }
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
        for x in MID - 5..=MID + 5 {
            assert_eq!(im[(x, MID - 31)], black);
            assert_eq!(im[(x, MID - 30)], white);
            assert_eq!(im[(x, MID - 29)], white);
            assert_eq!(im[(x, MID - 28)], black);
        }
        for x in [MID - 6, MID + 6] {
            assert_ne!(im[(x, MID - 30)], white);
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
                for x in 0..=MID {
                    for y in 0..=MID {
                        let p = im[(x, y)];
                        assert_eq!(p, im[(N - 1 - x, y)]);
                        assert_eq!(p, im[(x, N - 1 - y)]);
                        assert_eq!(p, im[(y, x)]);
                        assert!(p[3] == 0 || p[3] == 255);
                    }
                }
                let width = (0..MID).filter(|&x| im[(x, MID)][0] == 255).count();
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
            assert_eq!(
                ink_bounds(s.mask().as_raw(), N),
                Some((MID - 10, MID - 10, 20, 20))
            );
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
        assert_eq!(im.get_pixel(MID, MID).0, [255, 255, 255, 128]);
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

#[cfg(test)]
mod release_checks {
    use super::*;
    #[test]
    fn shrinking_keeps_thin_strokes() {
        for n in [32usize, 64, 97] {
            let mut s = Sight {
                size: 2,
                outline: false,
                ..Default::default()
            };
            if n == 97 {
                s.preset = "matrix".into();
                let mut data = vec![0; n * n * 4];
                data[n * n * 4 - 4..].copy_from_slice(&[42, 63, 123, 255]);
                s.bitmap = data.into();
            } else {
                s.preset = "custom".into();
                s.pixels = vec![false; n * n];
                s.pixels[n * n - 1] = true;
            }
            assert!(s.valid());
            assert_eq!(s.render().pixels().filter(|p| p[3] != 0).count(), 1, "{n}");
        }
    }
    #[test]
    fn widest_outline_is_not_clipped() {
        let mut s = Sight::standard(0);
        s.size = 30;
        s.gap = 18;
        s.edge = [4, 22, 33, 44, 100];
        s.outline = true;
        let img = s.render();
        assert_eq!(ink_bounds(img.as_raw(), img.width()).unwrap().2, 105);
    }
}
