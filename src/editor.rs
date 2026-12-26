use crate::model::{Sight, GRID, N};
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
            source: None,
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
                RgbaImage::from_raw(n, n, s.bitmap.to_vec()).unwrap()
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
            source: Some(s),
            ..Self::blank()
        }
    }
    pub fn empty(&self) -> bool {
        self.image.pixels().all(|p| p[3] == 0)
    }
    pub fn ink(&self, active: &Sight) -> Rgba<u8> {
        self.source.as_ref().unwrap_or(active).rgb()
    }
    pub fn pixel(&self, p: Rgba<u8>, active: &Sight) -> Rgba<u8> {
        if let Some(src) = &self.source {
            if src.tint && p[3] > 0 {
                let mut ink = src.rgb();
                ink[3] = p[3];
                return ink;
            }
        }
        if self.source.is_none() && p[3] > 0 {
            active.rgb()
        } else {
            p
        }
    }
    pub fn export(&self, active: &Sight) -> RgbaImage {
        let mut im = self.image.clone();
        let alpha = self.source.as_ref().unwrap_or(active).alpha as u16;
        for p in im.pixels_mut() {
            *p = self.pixel(*p, active);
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
            if src.preset != "custom" {
                let mut output = src.clone();
                if src.preset != "png" && src.preset != "matrix" {
                    output.preset = "matrix".into();
                    output.size = 17;
                    output.dot = false;
                }
                output.bitmap = self.image.as_raw().as_slice().into();
                return Some(output);
            }
        }
        let base = self.source.as_ref().unwrap_or(active);
        Some(Sight {
            copy_id: self.source.as_ref().map_or(0, |s| s.copy_id),
            pixels: self.image.pixels().map(|p| p[3] > 0).collect(),
            preset: "custom".into(),
            dot: false,
            size: if self.source.is_none() && self.image.width() > 20 {
                17
            } else if base.preset == "custom" {
                base.size
            } else {
                28
            },
            color: base.color.clone(),
            alpha: base.alpha,
            outline: base.outline,
            edge: base.edge,
            ..Default::default()
        })
    }
    fn snapshot(&mut self) {
        let limit = (128 * 1024 / self.image.as_raw().len()).clamp(1, 100);
        if self.undo.len() >= limit {
            self.undo.remove(0);
        }
        self.undo.push(self.image.clone())
    }
    pub fn undo(&mut self) {
        self.end();
        if let Some(old) = self.undo.pop() {
            self.image = old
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
                self.image[pos] = color;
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
