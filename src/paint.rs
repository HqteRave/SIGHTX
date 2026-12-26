use egui::{
    epaint::{Primitive, Vertex},
    ClippedPrimitive, Color32, ColorImage, ImageData, TextureId, TexturesDelta,
};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use windows_sys::Win32::{Foundation::HWND, Graphics::Gdi::*};
#[derive(Default)]
pub struct Canvas {
    textures: HashMap<TextureId, ColorImage>,
    pixels: Vec<u32>,
    width: usize,
    height: usize,
    last_frame: Option<u64>,
}
// egui can request several repaints for a single input. Keep only a fingerprint
// of the geometry and reuse the DIB until geometry or texture contents change.
fn fingerprint(jobs: &[ClippedPrimitive], scale: f32) -> u64 {
    let mut hash = DefaultHasher::new();
    hash.write_u32(scale.to_bits());
    for job in jobs {
        let Primitive::Mesh(mesh) = &job.primitive else {
            continue;
        };
        mesh.texture_id.hash(&mut hash);
        for p in [job.clip_rect.min, job.clip_rect.max] {
            hash.write_u32(p.x.to_bits());
            hash.write_u32(p.y.to_bits());
        }
        mesh.indices.hash(&mut hash);
        hash.write_usize(mesh.vertices.len());
        for v in &mesh.vertices {
            for p in [v.pos, v.uv] {
                hash.write_u32(p.x.to_bits());
                hash.write_u32(p.y.to_bits());
            }
            hash.write_u32(u32::from_ne_bytes(v.color.to_array()));
        }
    }
    hash.finish()
}
impl Canvas {
    // Hidden windows may not receive another WM_PAINT before restoration.
    // Keep the font atlas and persistent UI handles, discard only rebuildable data.
    pub fn suspend(&mut self, scene: Option<TextureId>, board: Option<TextureId>) {
        self.pixels = Vec::new();
        self.last_frame = None;
        for id in [scene, board].into_iter().flatten() {
            self.textures.remove(&id);
        }
    }
    pub fn render(
        &mut self,
        jobs: &[ClippedPrimitive],
        textures: TexturesDelta,
        scale: f32,
        w: usize,
        h: usize,
    ) {
        for (id, update) in textures.set {
            let size = update.image.size();
            let data = match update.image {
                ImageData::Color(c) => std::sync::Arc::unwrap_or_clone(c),
                ImageData::Font(f) => ColorImage {
                    size,
                    pixels: f.srgba_pixels(None).collect(),
                },
            };
            if update.pos.is_none() && self.textures.get(&id) == Some(&data) {
                continue;
            }
            self.last_frame = None;
            if let Some([x, y]) = update.pos {
                let tex = self.textures.get_mut(&id).unwrap();
                for (row, src) in data.pixels.chunks_exact(size[0]).enumerate() {
                    let off = (y + row) * tex.size[0] + x;
                    tex.pixels[off..off + src.len()].copy_from_slice(src);
                }
            } else {
                self.textures.insert(id, data);
            }
        }
        if jobs.is_empty() {
            self.pixels = vec![];
            self.last_frame = None;
        } else {
            let frame = fingerprint(jobs, scale);
            if self.last_frame == Some(frame)
                && self.width == w
                && self.height == h
                && textures.free.is_empty()
            {
                return;
            }
            self.last_frame = Some(frame);
            self.width = w;
            self.height = h;
            if self.pixels.capacity() < w * h {
                self.pixels.reserve_exact(w * h - self.pixels.len());
            }
            self.pixels.resize(w * h, 0);
            self.pixels.fill(0);
            for job in jobs {
                let Primitive::Mesh(mesh) = &job.primitive else {
                    continue;
                };
                let Some(texture) = self.textures.get(&mesh.texture_id) else {
                    continue;
                };
                let rect = job.clip_rect;
                let x0 = (rect.min.x * scale).round() as usize;
                let x1 = w.min((rect.max.x * scale).round() as usize);
                let y0 = (rect.min.y * scale).round() as usize;
                let y1 = h.min((rect.max.y * scale).round() as usize);
                for idx in mesh.indices.chunks_exact(3) {
                    let vertices = [idx[0], idx[1], idx[2]].map(|i| mesh.vertices[i as usize]);
                    triangle(
                        &mut self.pixels,
                        w,
                        [x0, y0, x1, y1],
                        texture,
                        vertices,
                        scale,
                    );
                }
            }
        }
        for id in textures.free {
            self.last_frame = None;
            self.textures.remove(&id);
        }
    }
    pub fn snapshot(&self) -> ColorImage {
        ColorImage {
            size: [self.width, self.height],
            pixels: self
                .pixels
                .iter()
                .map(|p| {
                    let [b, g, r, _] = p.to_le_bytes();
                    Color32::from_rgb(r, g, b)
                })
                .collect(),
        }
    }
    pub fn present(&self, hwnd: HWND) {
        if self.pixels.is_empty() {
            return;
        }
        unsafe {
            let dc = GetDC(hwnd);
            if dc.is_null() {
                return;
            }
            let (w, h) = (self.width as i32, self.height as i32);
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            info.bmiHeader.biWidth = w;
            info.bmiHeader.biHeight = -h;
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            StretchDIBits(
                dc,
                0,
                0,
                w,
                h,
                0,
                0,
                w,
                h,
                self.pixels.as_ptr().cast(),
                &info,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
            ReleaseDC(hwnd, dc);
        }
    }
}
// Sample at pixel centers and use half-open spans so shared edges are painted once.
fn triangle(
    dst: &mut [u32],
    stride: usize,
    clip: [usize; 4],
    tex: &ColorImage,
    vertices: [Vertex; 3],
    scale: f32,
) {
    let [a, b, c] = vertices;
    let pos = vertices.map(|v| v.pos.to_vec2() * scale);
    let [p, q, r] = pos;
    let (ab, ac) = (q - p, r - p);
    let det = ab.x * ac.y - ab.y * ac.x;
    if det.abs() < 0.00001 {
        return;
    }
    let top = clip[1].max((p.y.min(q.y).min(r.y) - 0.5).ceil() as usize);
    let bottom = clip[3].min((p.y.max(q.y).max(r.y) - 0.5).ceil() as usize);
    let textured = a.uv != egui::Pos2::ZERO || b.uv != egui::Pos2::ZERO || c.uv != egui::Pos2::ZERO;
    let solid = a.color == b.color && a.color == c.color;
    let base = a.color.to_array();
    let [tw, th] = tex.size;
    for y in top..bottom {
        let row = y as f32 + 0.5;
        let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
        for (mut start, mut end) in [(p, q), (q, r), (r, p)] {
            if start.y > end.y {
                std::mem::swap(&mut start, &mut end)
            }
            if row >= start.y && row < end.y {
                let x = start.x + (row - start.y) * (end.x - start.x) / (end.y - start.y);
                lo = lo.min(x);
                hi = hi.max(x)
            }
        }
        let left = clip[0].max((lo - 0.5).ceil() as usize);
        let right = clip[2].min((hi - 0.5).ceil() as usize);
        if left >= right {
            continue;
        }
        let span = &mut dst[y * stride + left..y * stride + right];
        if solid && !textured && base[3] == 255 {
            span.fill(u32::from_le_bytes([base[2], base[1], base[0], 0]));
            continue;
        }
        for (i, d) in span.iter_mut().enumerate() {
            let x = (left + i) as f32 + 0.5 - p.x;
            let u = (x * ac.y - (row - p.y) * ac.x) / det;
            let v = ((row - p.y) * ab.x - x * ab.y) / det;
            let mut color = base;
            if !solid {
                for (k, ch) in color.iter_mut().enumerate() {
                    let val = base[k] as f32;
                    *ch =
                        (val + u * (b.color[k] as f32 - val) + v * (c.color[k] as f32 - val) + 0.5)
                            as u8;
                }
            }
            if textured {
                let uv = a.uv + (b.uv - a.uv) * u + (c.uv - a.uv) * v;
                let tx = ((uv.x * tw as f32) as usize).min(tw - 1);
                let ty = ((uv.y * th as f32) as usize).min(th - 1);
                let sample = tex.pixels[ty * tw + tx].to_array();
                if sample == [0; 4] {
                    continue;
                }
                if solid && base == [255; 4] && sample[3] == 255 {
                    *d = u32::from_le_bytes([sample[2], sample[1], sample[0], 0]);
                    continue;
                }
                for k in 0..4 {
                    color[k] = ((color[k] as u16 * sample[k] as u16 + 127) / 255) as u8;
                }
            }
            let [red, green, blue, alpha] = color;
            let old = d.to_le_bytes();
            let blend = |src: u8, bg: u8| {
                src.saturating_add(((bg as u16 * (255 - alpha as u16) + 127) / 255) as u8)
            };
            *d = u32::from_le_bytes([
                blend(blue, old[0]),
                blend(green, old[1]),
                blend(red, old[2]),
                0,
            ]);
        }
    }
}
