use egui::{
    epaint::{Primitive, Vertex},
    ClippedPrimitive, Color32, ColorImage, ImageData, TextureId, TexturesDelta,
};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use windows_sys::Win32::{Foundation::HWND, Graphics::Gdi::*};
// A 470x705 BGR image fits inside a Windows heap segment. Allocate its
// pages separately so returning to the tray actually releases the segment.
#[derive(Default)]
struct FrameBuffer {
    ptr: *mut [u8; 3],
    len: usize,
}
impl FrameBuffer {
    fn clear_or_resize(&mut self, n: usize) {
        use windows_sys::Win32::System::Memory::*;
        if n == self.len {
            self.as_flattened_mut().fill(0);
            return;
        }
        *self = Self::default();
        if n == 0 {
            return;
        }
        let bytes = std::alloc::Layout::array::<[u8; 3]>(n)
            .expect("DIB size")
            .size();
        // Newly committed pages are zeroed. The frame owns this region until drop.
        let ptr = unsafe {
            VirtualAlloc(
                std::ptr::null(),
                bytes,
                MEM_COMMIT | MEM_RESERVE,
                PAGE_READWRITE,
            )
        };
        assert!(!ptr.is_null(), "DIB allocation");
        self.ptr = ptr.cast();
        self.len = n;
    }
}
impl Drop for FrameBuffer {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe {
                use windows_sys::Win32::System::Memory::*;
                VirtualFree(self.ptr.cast(), 0, MEM_RELEASE);
            }
        }
    }
}
impl std::ops::Deref for FrameBuffer {
    type Target = [[u8; 3]];
    fn deref(&self) -> &Self::Target {
        if self.len == 0 {
            &[]
        } else {
            unsafe { std::slice::from_raw_parts(self.ptr, self.len) }
        }
    }
}
impl std::ops::DerefMut for FrameBuffer {
    fn deref_mut(&mut self) -> &mut Self::Target {
        if self.len == 0 {
            &mut []
        } else {
            unsafe { std::slice::from_raw_parts_mut(self.ptr, self.len) }
        }
    }
}
trait Pixel {
    fn rgba(&self) -> [u8; 4];
}
impl Pixel for Color32 {
    fn rgba(&self) -> [u8; 4] {
        self.to_array()
    }
}
impl Pixel for u8 {
    fn rgba(&self) -> [u8; 4] {
        [*self; 4]
    }
}
impl Pixel for [u8; 4] {
    fn rgba(&self) -> [u8; 4] {
        *self
    }
}
impl Pixel for [u8; 3] {
    fn rgba(&self) -> [u8; 4] {
        [self[0], self[1], self[2], 255]
    }
}

const SCENES: [&[u8; 434 * 152 * 3]; 3] = [
    include_bytes!(concat!(env!("OUT_DIR"), "/passage.rgb")),
    include_bytes!(concat!(env!("OUT_DIR"), "/base.rgb")),
    include_bytes!(concat!(env!("OUT_DIR"), "/winter.rgb")),
];
#[derive(Default)]
pub struct Canvas {
    textures: HashMap<TextureId, ColorImage>,
    font: Vec<u8>,
    font_size: [usize; 2],
    pixels: FrameBuffer,
    width: usize,
    height: usize,
    last_frame: Option<(u64, Option<u64>)>,
}
// egui can request several repaints for a single input. Keep only a fingerprint
// of the geometry and reuse the DIB until geometry or texture contents change.
fn fingerprint(jobs: &[ClippedPrimitive], scale: f32) -> (u64, Option<u64>, egui::Rect) {
    let mut logo = None;
    let mut region = egui::Rect::NOTHING;
    let mut hash = DefaultHasher::new();
    hash.write_u32(scale.to_bits());
    for job in jobs {
        let Primitive::Mesh(mesh) = &job.primitive else {
            continue;
        };
        // Only the blink texture changes during idle animation. Keep all
        // geometry, clipping and other texture IDs in the main fingerprint.
        match mesh.texture_id {
            TextureId::User(id) if logo.is_none() && crate::motion::is_pose(id) => {
                logo = Some(id);
                TextureId::User(u64::MAX).hash(&mut hash);
                for v in &mesh.vertices {
                    region.extend_with(v.pos);
                }
            }
            other => other.hash(&mut hash),
        }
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
    (hash.finish(), logo, region)
}
impl Canvas {
    // Hidden windows may not receive another WM_PAINT before restoration.
    // Keep the font atlas and persistent UI handles, discard only rebuildable data.
    pub fn suspend(&mut self, board: Option<TextureId>) {
        self.pixels = FrameBuffer::default();
        self.last_frame = None;
        if let Some(id) = board {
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
                ImageData::Font(f) => {
                    // egui's premultiplied white glyph has identical RGBA channels.
                    debug_assert_eq!(id, TextureId::Managed(0));
                    let alpha = f.srgba_pixels(None).map(|c| c.a());
                    if let Some([x, y]) = update.pos {
                        let stride = self.font_size[0];
                        let mut src = alpha;
                        for row in y..y + size[1] {
                            let off = row * stride + x;
                            for (dst, a) in self.font[off..off + size[0]].iter_mut().zip(&mut src) {
                                *dst = a;
                            }
                        }
                    } else {
                        self.font_size = size;
                        self.font = alpha.collect();
                    }
                    self.last_frame = None;
                    continue;
                }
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
            self.pixels = FrameBuffer::default();
            self.last_frame = None;
        } else {
            let (frame, logo, region) = fingerprint(jobs, scale);
            let partial = self.width == w
                && self.height == h
                && textures.free.is_empty()
                && self.last_frame.is_some_and(|(old, _)| old == frame);
            if partial && self.last_frame == Some((frame, logo)) {
                return;
            }
            self.last_frame = Some((frame, logo));
            self.width = w;
            self.height = h;
            // A top-down 24-bit DIB does not need a fourth byte per pixel.
            let stride = w.next_multiple_of(4);
            let dirty = if partial && logo.is_some() && region.is_positive() {
                let left = w.min((region.min.x * scale).floor() as usize);
                let right = w.min((region.max.x * scale).ceil() as usize);
                let top = h.min((region.min.y * scale).floor() as usize);
                let bottom = h.min((region.max.y * scale).ceil() as usize);
                for y in top..bottom {
                    self.pixels[y * stride + left..y * stride + right].fill([0; 3]);
                }
                [left, top, right, bottom]
            } else {
                self.pixels.clear_or_resize(stride * h);
                [0, 0, w, h]
            };
            for job in jobs {
                let Primitive::Mesh(mesh) = &job.primitive else {
                    continue;
                };
                let rect = job.clip_rect;
                let x0 = (rect.min.x * scale).round() as usize;
                let x1 = w.min((rect.max.x * scale).round() as usize);
                let y0 = (rect.min.y * scale).round() as usize;
                let y1 = h.min((rect.max.y * scale).round() as usize);
                let clip = [
                    x0.max(dirty[0]),
                    y0.max(dirty[1]),
                    x1.min(dirty[2]),
                    y1.min(dirty[3]),
                ];
                if clip[0] >= clip[2] || clip[1] >= clip[3] {
                    continue;
                }
                let dst = &mut *self.pixels;
                match mesh.texture_id {
                    TextureId::User(i) => {
                        if let Some((size, pixels)) = crate::motion::pixels(i) {
                            draw_mesh(dst, stride, clip, size, pixels, mesh, scale);
                        } else if let Some(rgb) = SCENES.get(i as usize) {
                            draw_mesh(
                                dst,
                                stride,
                                clip,
                                [434, 152],
                                rgb.as_chunks::<3>().0,
                                mesh,
                                scale,
                            );
                        }
                    }
                    TextureId::Managed(0) if !self.font.is_empty() => {
                        draw_mesh(dst, stride, clip, self.font_size, &self.font, mesh, scale)
                    }
                    id => {
                        if let Some(tex) = self.textures.get(&id) {
                            draw_mesh(dst, stride, clip, tex.size, &tex.pixels, mesh, scale);
                        }
                    }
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
                .chunks_exact(self.width.next_multiple_of(4).max(1))
                .flat_map(|row| {
                    row[..self.width]
                        .iter()
                        .map(|&[b, g, r]| Color32::from_rgb(r, g, b))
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
            info.bmiHeader.biWidth = self.width.next_multiple_of(4) as i32;
            info.bmiHeader.biHeight = -h;
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 24;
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
fn draw_mesh<T: Pixel>(
    dst: &mut [[u8; 3]],
    stride: usize,
    clip: [usize; 4],
    size: [usize; 2],
    pixels: &[T],
    mesh: &egui::Mesh,
    scale: f32,
) {
    for idx in mesh.indices.chunks_exact(3) {
        let vertices = [idx[0], idx[1], idx[2]].map(|i| mesh.vertices[i as usize]);
        triangle(dst, stride, clip, (size, pixels), vertices, scale);
    }
}
fn triangle<T: Pixel>(
    dst: &mut [[u8; 3]],
    stride: usize,
    clip: [usize; 4],
    tex: ([usize; 2], &[T]),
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
    let [tw, th] = tex.0;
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
            if base[0] == base[1] && base[1] == base[2] {
                span.as_flattened_mut().fill(base[0]);
            } else {
                span.fill([base[2], base[1], base[0]]);
            }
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
                let sample = tex.1[ty * tw + tx].rgba();
                if sample == [0; 4] {
                    continue;
                }
                if solid && base == [255; 4] && sample[3] == 255 {
                    *d = [sample[2], sample[1], sample[0]];
                    continue;
                }
                for k in 0..4 {
                    color[k] = ((color[k] as u16 * sample[k] as u16 + 127) / 255) as u8;
                }
            }
            let [red, green, blue, alpha] = color;
            let old = *d;
            let blend = |src: u8, bg: u8| {
                src.saturating_add(((bg as u16 * (255 - alpha as u16) + 127) / 255) as u8)
            };
            *d = [
                blend(blue, old[0]),
                blend(green, old[1]),
                blend(red, old[2]),
            ];
        }
    }
}

#[cfg(test)]
mod compact_tests {
    use super::*;

    #[test]
    fn blink_matches_full_frame() {
        let mut cached = Canvas::default();
        for scale in [0.75, 1., 1.5] {
            for id in [20, 23, 30, 25, 20, 50, 60, 50] {
                let mut mesh = egui::Mesh::with_texture(TextureId::User(id));
                mesh.add_rect_with_uv(
                    egui::Rect::from_min_size(egui::pos2(12.3, 7.1), egui::vec2(44., 44.)),
                    egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                    Color32::WHITE,
                );
                let jobs = [ClippedPrimitive {
                    clip_rect: egui::Rect::EVERYTHING,
                    primitive: Primitive::Mesh(mesh),
                }];
                cached.render(&jobs, Default::default(), scale, 96, 96);
                let mut full = Canvas::default();
                full.render(&jobs, Default::default(), scale, 96, 96);
                assert!(cached.snapshot().pixels == full.snapshot().pixels);
            }
        }
    }
    #[test]
    fn backgrounds_match_decoded_png() {
        for (data, file) in SCENES.iter().zip(["passage", "base", "winter"]) {
            let expected = image::open(format!("assets/{file}.png"))
                .unwrap()
                .into_rgba8();
            assert_eq!(expected.dimensions(), (434, 152));
            assert!(data
                .as_chunks::<3>()
                .0
                .iter()
                .zip(expected.pixels())
                .all(|(rgb, p)| rgb.rgba() == p.0));
        }
    }

    #[test]
    fn compact_font_keeps_all_channels_and_partial_updates() {
        let mut canvas = Canvas::default();
        let mut full = egui::FontImage::new([32, 8]);
        let mut part = egui::FontImage::new([4, 3]);
        for (i, value) in full.pixels.iter_mut().enumerate() {
            *value = i as f32 / 255.;
        }
        part.pixels.fill(0.35);
        for pos in [None, Some([5, 3])] {
            let f = if let Some([x, y]) = pos {
                for j in 0..3 {
                    for i in 0..4 {
                        full[(x + i, y + j)] = part[(i, j)];
                    }
                }
                part.clone()
            } else {
                full.clone()
            };
            let mut delta = TexturesDelta::default();
            delta.set.push((
                TextureId::Managed(0),
                egui::epaint::ImageDelta {
                    image: ImageData::Font(f),
                    pos,
                    options: egui::TextureOptions::LINEAR,
                },
            ));
            canvas.render(&[], delta, 1., 470, 705);
            assert_eq!(canvas.font.len(), full.pixels.len());
            assert!(canvas
                .font
                .iter()
                .zip(full.srgba_pixels(None))
                .all(|(v, c)| v.rgba() == c.to_array()));
        }
    }
}
