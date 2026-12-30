use crate::model::{dot_coverage, ink_bounds, Sight, GRID, MAX_DOT, N};
use egui::PointerButton;
use image::{Rgba, RgbaImage};
pub struct Sketches {
    pub entries: Vec<Draft>,
    pub active: usize,
    pub page: usize,
}
impl Sketches {
    pub fn new(initial: Draft) -> Self {
        Self {
            entries: vec![initial],
            active: 0,
            page: 0,
        }
    }
    pub fn select(&mut self, index: usize) {
        self.entries[self.active].end();
        self.active = index;
        self.entries[index].changed = true;
        self.page = index / 3;
    }
    pub fn add(&mut self, draft: Draft) {
        self.entries.push(draft);
        self.select(self.entries.len() - 1);
    }
    pub fn open(&mut self, sight: Sight) {
        let draft = Draft::open(sight);
        if let Some(index) = self
            .entries
            .iter()
            .position(|d| d.source == draft.source && d.image == draft.image)
        {
            self.select(index);
        } else {
            self.add(draft);
        }
    }
    pub fn close(&mut self, index: usize) {
        self.entries.remove(index);
        if self.entries.is_empty() {
            self.entries.push(Draft::blank());
        }
        if self.active > index {
            self.active -= 1;
        }
        self.active = self.active.min(self.entries.len() - 1);
        self.entries[self.active].changed = true;
        self.page = self.page.min((self.entries.len() - 1) / 3);
    }
}
impl std::ops::Deref for Sketches {
    type Target = Draft;
    fn deref(&self) -> &Draft {
        &self.entries[self.active]
    }
}
impl std::ops::DerefMut for Sketches {
    fn deref_mut(&mut self) -> &mut Draft {
        &mut self.entries[self.active]
    }
}
pub struct Draft {
    pub source: Option<Sight>,
    pub image: RgbaImage,
    pub changed: bool,
    pub brush: Option<Rgba<u8>>,
    pub diameter: i32,
    pub symmetry: [bool; 2],
    pub zoom: f32,
    pub offset: egui::Vec2,
    undo: Vec<RgbaImage>,
    stroke: Option<(PointerButton, i32, i32)>,
}
impl Draft {
    pub fn blank() -> Self {
        Self::sized(GRID as u32)
    }
    pub fn sized(n: u32) -> Self {
        Self {
            zoom: 1.,
            offset: egui::Vec2::ZERO,
            image: RgbaImage::new(n, n),
            changed: true,
            source: None,
            brush: None,
            diameter: 8,
            symmetry: [false; 2],
            undo: vec![],
            stroke: None,
        }
    }
    fn pixels(s: &Sight) -> RgbaImage {
        let n = s.pixels.len().isqrt();
        match s.preset.as_str() {
            "custom" => RgbaImage::from_fn(n as u32, n as u32, |x, y| {
                if s.pixels[n * y as usize + x as usize] {
                    s.rgb()
                } else {
                    Rgba([0; 4])
                }
            }),
            "png" | "matrix" => {
                let n = (s.bitmap.len() / 4).isqrt() as u32;
                let mut im = RgbaImage::from_raw(n, n, s.bitmap.to_vec()).unwrap();
                if s.tint {
                    let ink = s.rgb();
                    for p in im.pixels_mut().filter(|p| p[3] > 0) {
                        p.0[..3].copy_from_slice(&ink.0[..3]);
                    }
                }
                im
            }
            _ => {
                let mut raw = s.clone();
                raw.outline = false;
                let mask = raw.mask();
                let mid = N / 2;
                let r = mask
                    .enumerate_pixels()
                    .filter(|(_, _, p)| p[3] > 0)
                    .map(|(x, y, _)| x.abs_diff(mid).max(y.abs_diff(mid)))
                    .max()
                    .unwrap_or(0)
                    .max(8);
                image::imageops::crop_imm(&mask, mid - r, mid - r, 2 * r + 1, 2 * r + 1).to_image()
            }
        }
    }
    pub fn open(mut s: Sight) -> Self {
        s.expand_grid();
        Self {
            image: Self::pixels(&s),
            diameter: if s.preset == "dot" { s.thick } else { 8 },
            source: Some(s),
            ..Self::blank()
        }
    }
    pub fn empty(&self) -> bool {
        self.image.pixels().all(|p| p[3] == 0)
    }
    pub fn ink(&self, active: &Sight) -> Rgba<u8> {
        self.brush
            .unwrap_or_else(|| self.source.as_ref().unwrap_or(active).rgb())
    }
    // Only a pure, centered disk can be resized as a vector dot. A single
    // extra stroke makes the result an ordinary full-color drawing.
    fn disk(&self) -> Option<(i32, Rgba<u8>)> {
        let n = self.image.width();
        let (x, y, w, h) = ink_bounds(self.image.as_raw(), n)?;
        let mid = n / 2;
        if w != h || w < 2 || w > MAX_DOT as u32 || x != mid - w / 2 || y != x {
            return None;
        }
        let mut ink = self.image[(mid, mid)];
        ink[3] = 255;
        for j in y..y + w {
            for i in x..x + w {
                let a = dot_coverage(i as i32 - mid as i32, j as i32 - mid as i32, w as i32);
                let p = self.image[(i, j)];
                if p[3] != a || a > 0 && p.0[..3] != ink.0[..3] {
                    return None;
                }
            }
        }
        Some((w as i32, ink))
    }
    pub fn resize_dot(&mut self, delta: i32) {
        let old = self.disk();
        let n = self.image.width() as i32;
        self.diameter = (old.map_or(self.diameter, |v| v.0) + delta).clamp(2, n.min(MAX_DOT));
        if let Some((d, ink)) = old {
            if d != self.diameter {
                self.stamp(ink);
            }
        }
    }
    pub fn stamp(&mut self, ink: Rgba<u8>) {
        self.end();
        let n = self.image.width() as i32;
        let d = self.diameter.clamp(2, n.min(MAX_DOT));
        self.snapshot();
        if self.disk().is_some() {
            self.image.fill(0);
        }
        for y in -d / 2..(d + 1) / 2 {
            for x in -d / 2..(d + 1) / 2 {
                let a = dot_coverage(x, y, d);
                if a == 0 {
                    continue;
                }
                let mut color = ink;
                color[3] = a;
                self.image[((n / 2 + x) as u32, (n / 2 + y) as u32)] = color;
            }
        }
    }
    pub fn export(&self, active: &Sight) -> RgbaImage {
        let mut im = self.image.clone();
        let alpha = self.source.as_ref().unwrap_or(active).alpha as u16;
        for p in im.pixels_mut() {
            p[3] = ((p[3] as u16 * alpha + 50) / 100) as u8;
        }
        im
    }
    pub fn result(&self, active: &Sight) -> Option<Sight> {
        if self.empty() {
            return None;
        }
        if let Some(src) = &self.source {
            if self.image == Self::pixels(src) {
                return Some(src.clone());
            }
        }
        let base = self.source.as_ref().unwrap_or(active);
        let hex = |p: Rgba<u8>| format!("#{:02x}{:02x}{:02x}", p[0], p[1], p[2]);
        if let Some((diameter, ink)) = self.disk() {
            return Some(Sight {
                copy_id: self.source.as_ref().map_or(0, |s| s.copy_id),
                thick: diameter,
                color: hex(ink),
                alpha: base.alpha,
                outline: base.outline,
                edge: base.edge,
                ..Sight::standard(1)
            });
        }
        let mut colored = self.image.pixels().filter(|p| p[3] != 0);
        let first = *colored.next()?;
        let bitmap_source = self.source.as_ref().filter(|s| s.preset != "custom");
        if bitmap_source.is_some() || first[3] != 255 || colored.any(|p| *p != first) {
            let original = bitmap_source.filter(|s| matches!(s.preset.as_str(), "png" | "matrix"));
            let mut output = original.cloned().unwrap_or_else(|| Sight {
                copy_id: self.source.as_ref().map_or(0, |s| s.copy_id),
                preset: "matrix".into(),
                size: 17,
                dot: false,
                color: hex(first),
                alpha: base.alpha,
                outline: base.outline,
                edge: base.edge,
                ..Default::default()
            });
            output.tint = false;
            output.bitmap = self.image.as_raw().as_slice().into();
            return Some(output);
        }
        Some(Sight {
            copy_id: self.source.as_ref().map_or(0, |s| s.copy_id),
            pixels: self.image.pixels().map(|p| p[3] > 0).collect(),
            preset: "custom".into(),
            dot: false,
            // New drawings use one screen pixel per cell, like color matrices.
            size: self
                .source
                .as_ref()
                .map_or(if self.image.width() > 20 { 17 } else { 11 }, |s| s.size),
            color: hex(first),
            alpha: base.alpha,
            outline: base.outline,
            edge: base.edge,
            ..Default::default()
        })
    }
    fn snapshot(&mut self) {
        self.changed = true;
        let limit = (128 * 1024 / self.image.as_raw().len()).clamp(1, 100);
        if self.undo.len() >= limit {
            self.undo.remove(0);
        }
        self.undo.push(self.image.clone())
    }
    pub fn undo(&mut self) {
        self.end();
        if let Some(old) = self.undo.pop() {
            self.changed = true;
            self.image = old;
            if let Some((d, _)) = self.disk() {
                self.diameter = d;
            }
        }
    }
    pub fn clear(&mut self) {
        self.end();
        if !self.empty() {
            self.snapshot();
            self.image.fill(0)
        }
    }
    pub fn end(&mut self) {
        self.stroke = None
    }
    pub fn paint(&mut self, button: PointerButton, x: i32, y: i32, ink: Rgba<u8>) {
        let color = if button == PointerButton::Secondary {
            Rgba([0; 4])
        } else {
            ink
        };
        let [mx, my] = self.symmetry;
        let (w, h) = (self.image.width() - 1, self.image.height() - 1);
        let points = |x: u32, y: u32| {
            let (rx, ry) = (if mx { w - x } else { x }, if my { h - y } else { y });
            [(x, y), (rx, y), (x, ry), (rx, ry)]
        };
        let (px, py) = match self.stroke {
            Some((last, a, b)) if last == button => (a, b),
            _ => {
                if points(x as u32, y as u32)
                    .iter()
                    .all(|&p| self.image[p] == color)
                {
                    return;
                }
                self.snapshot();
                (x, y)
            }
        };
        let steps = (x - px).abs().max((y - py).abs()).max(1);
        for k in 0..=steps {
            let ix = px + (x - px) * k / steps;
            let iy = py + (y - py) * k / steps;
            for pos in points(ix as u32, iy as u32) {
                if self.image[pos] != color {
                    self.changed = true;
                    self.image[pos] = color;
                }
            }
        }
        self.stroke = Some((button, x, y));
    }
}
#[test]
fn mirror_strokes() {
    for (axes, count) in [
        ([false, false], 1),
        ([true, false], 2),
        ([false, true], 2),
        ([true, true], 4),
    ] {
        let mut d = Draft::blank();
        d.symmetry = axes;
        d.paint(PointerButton::Primary, 1, 2, Rgba([255; 4]));
        d.end();
        assert_eq!(d.image.pixels().filter(|p| p[3] > 0).count(), count);
        d.paint(PointerButton::Secondary, 1, 2, Rgba([255; 4]));
        d.end();
        assert!(d.empty());
        d.undo();
        assert!(!d.empty());
        d.undo();
        assert!(d.empty());
    }
}

#[test]
fn smooth_dots_resize_without_changing_their_center() {
    let mut draft = Draft::sized(64);
    let ink = Rgba([54, 231, 255, 255]);
    let mut active = Sight::default();
    active.outline = false;
    for d in 2..=MAX_DOT {
        draft.diameter = d;
        draft.stamp(ink);
        let mut dot = draft.result(&active).unwrap();
        assert!(dot.valid());
        assert_eq!(dot.preset, "dot");
        assert_eq!(dot.thick, d);
        let rendered = dot.render();
        let left = N / 2 - d as u32 / 2;
        assert_eq!(
            ink_bounds(rendered.as_raw(), N),
            Some((left, left, d as u32, d as u32))
        );
        assert!(rendered.pixels().any(|p| (1..255).contains(&p[3])));
        let patch = image::imageops::crop_imm(&rendered, N / 2 - 32, N / 2 - 32, 64, 64).to_image();
        assert_eq!(patch, draft.export(&active));
        dot.outline = true;
        dot.edge = [3, 25, 70, 80, 80];
        let outlined = dot.render();
        let size = d as u32 + 6;
        for y in 0..size {
            for x in 0..size {
                let at = |i, j| outlined[(left - 3 + i, left - 3 + j)];
                assert_eq!(at(x, y), at(size - 1 - x, y));
                assert_eq!(at(x, y), at(y, x));
            }
        }
    }
    draft.undo();
    assert_eq!(draft.disk(), Some((MAX_DOT - 1, ink)));
}
