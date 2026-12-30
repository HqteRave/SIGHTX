use egui::*;
use std::time::Duration;

// Each animation pose has its own ID, so the frame hash detects a blink
// without allocating a texture or copying pixels into the Windows heap.
const STILL: u64 = 10;
const ASSEMBLY: u64 = 11;
const SMALL: u64 = 20;
const LARGE: u64 = 50;
pub fn is_pose(id: u64) -> bool {
    matches!(id,SMALL..=40|LARGE..=70)
}
pub fn pixels(id: u64) -> Option<([usize; 2], &'static [[u8; 4]])> {
    let idle = include_bytes!(concat!(env!("OUT_DIR"), "/idle.rgba"));
    let (bytes, side, frame): (&[u8], usize, usize) = match id {
        STILL => (idle, 44, 0),
        ASSEMBLY => return Some(([44, 132], idle.as_chunks::<4>().0)),
        SMALL..=40 => (
            include_bytes!(concat!(env!("OUT_DIR"), "/motion44.rgba")),
            44,
            (id - SMALL) as usize,
        ),
        LARGE..=70 => (
            include_bytes!(concat!(env!("OUT_DIR"), "/motion88.rgba")),
            88,
            (id - LARGE) as usize,
        ),
        _ => return None,
    };
    let n = side * side * 4;
    Some((
        [side, side],
        bytes[frame * n..(frame + 1) * n].as_chunks::<4>().0,
    ))
}
#[derive(Default)]
pub struct Motion {
    current: usize,
    over: bool,
    wink: Option<f64>,
    next: Option<f64>,
    cycle: usize,
}

fn ease(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

impl Motion {
    pub fn suspend(&mut self) {
        *self = Self::default();
    }
    pub fn still(&mut self, ui: &Ui) {
        self.suspend();
        ui.painter().image(
            TextureId::User(STILL),
            Rect::from_min_size(pos2(18., 19.), vec2(44., 44.)),
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::WHITE,
        );
    }
    pub fn assemble(&mut self, ui: &Ui, k: f32) {
        let id = TextureId::User(ASSEMBLY);
        let rect = Rect::from_min_size(pos2(18., 19.), vec2(44., 44.));
        let t = ease(k);
        ui.painter().image(
            id,
            rect,
            Rect::from_min_max(pos2(0., 1. / 3.), pos2(1., 2. / 3.)),
            Color32::WHITE,
        );
        for x in 0..2 {
            for y in 0..2 {
                let shift = vec2(x as f32, y as f32);
                let quad = Rect::from_min_size(
                    rect.min + shift * 22. + (shift * 2. - Vec2::splat(1.)) * 10. * (1. - t),
                    Vec2::splat(22.),
                );
                let uv = Rect::from_min_size(
                    pos2(shift.x / 2., (4. + shift.y) / 6.),
                    vec2(0.5, 1. / 6.),
                );
                ui.painter()
                    .image(id, quad, uv, Color32::WHITE.gamma_multiply(0.35 + 0.65 * t));
            }
        }
    }
    pub fn paint(&mut self, ui: &Ui, accent: Color32) {
        let rect = Rect::from_min_size(pos2(18., 19.), vec2(44., 44.));
        let strip = if ui.ctx().pixels_per_point() <= 1. {
            SMALL
        } else {
            LARGE
        };
        let (now, over) = ui.input(|i| {
            (
                i.time,
                i.pointer.hover_pos().is_some_and(|p| rect.contains(p)),
            )
        });
        if over && !self.over && self.wink.is_none() {
            self.wink = Some(now);
            self.next = Some(now + 4.3);
        }
        self.over = over;
        let mut frame = 0;
        let mut spark = 0.;
        let mut active = false;
        let next = *self.next.get_or_insert(now + 1.05);
        if let Some(start) = self.wink {
            let t = (now - start) as f32;
            if t < 0.64 {
                let pose = ease(t / 0.13) * (1. - ease((t - 0.28) / 0.23));
                let step = (pose * 10.).round() as usize;
                if step > 0 {
                    frame = 10 + step;
                }
                spark = ease((t - 0.10) / 0.13) * (1. - ease((t - 0.23) / 0.36));
                active = true;
            } else {
                self.wink = None;
            }
        } else if now >= next {
            let t = (now - next) as f32;
            let double = self.cycle % 3 == 1;
            let local = if double && t > 0.30 { t - 0.30 } else { t };
            if t < if double { 0.54 } else { 0.24 } {
                let pose = ease(local / 0.077) * (1. - ease((local - 0.109) / 0.13));
                frame = (pose * 10.).round() as usize;
                active = true;
            } else {
                self.next = Some(now + [4.6, 6.2, 5.3, 4.0][self.cycle % 4]);
                self.cycle += 1;
            }
        }
        // egui subtracts predicted_dt from each delay. Compensate so a
        // short blink cannot request a continuous stream of immediate frames.
        let predicted = ui.input(|i| Duration::from_secs_f32(i.predicted_dt));
        let wait = if active {
            Duration::from_millis(32)
        } else {
            Duration::from_secs_f64((self.next.unwrap() - now).max(0.01))
        };
        ui.ctx().request_repaint_after(predicted + wait);
        self.current = frame;
        ui.painter().image(
            TextureId::User(strip + frame as u64),
            rect,
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::WHITE,
        );
        if spark > 0.01 {
            let p = pos2(59., 21.) + vec2(2., -2.) * (1. - spark);
            for (dir, len) in [(Vec2::X, 5.0), (Vec2::Y, 7.0)] {
                let arm = dir * len * spark;
                ui.painter().line_segment(
                    [p - arm, p + arm],
                    Stroke::new(1.55_f32, accent.gamma_multiply(spark)),
                );
            }
            ui.painter().circle_filled(p, 1.65 * spark, Color32::WHITE);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_mapped_frames_have_their_original_size() {
        for (first, side) in [(SMALL, 44), (LARGE, 88)] {
            for i in 0..=20 {
                let (size, raw) = pixels(first + i).unwrap();
                assert_eq!(size, [side, side]);
                assert_eq!(raw.len(), side * side);
            }
        }
        assert_eq!(pixels(STILL).unwrap().1.len(), 44 * 44);
        assert_eq!(pixels(ASSEMBLY).unwrap().1.len(), 44 * 132);
        assert!(pixels(0).is_none());
    }
    #[test]
    fn blink_wink_and_suspend() {
        let ctx = Context::default();
        let mut motion = Motion::default();
        let mut draw = |time, enter| {
            let input = RawInput {
                time: Some(time),
                events: if enter {
                    vec![Event::PointerMoved(pos2(40., 40.))]
                } else {
                    vec![]
                },
                ..Default::default()
            };
            let out = ctx.run(input, |ctx| {
                CentralPanel::default().show(ctx, |ui| motion.paint(ui, Color32::WHITE));
            });
            let id = TextureId::User(SMALL + motion.current as u64);
            assert!(out
                .shapes
                .iter()
                .any(|s| matches!(&s.shape,Shape::Mesh(m) if m.texture_id==id)));
            let frame = motion.current;
            (frame, out.viewport_output[&ViewportId::ROOT].repaint_delay)
        };
        assert_eq!(draw(0., false).0, 0);
        draw(0.1, false);
        assert_eq!(draw(1.14, false).0, 10);
        assert_eq!(draw(1.35, false).0, 0);
        draw(2., true);
        // Let egui consume the immediate repaint triggered by pointer input.
        draw(2.03, false);
        draw(2.06, false);
        let (frame, delay) = draw(2.2, false);
        assert_eq!(frame, 20);
        assert_eq!(delay, Duration::from_millis(32));
        assert_eq!(draw(2.8, false).0, 0);
        motion.suspend();
        assert!(motion.current == 0 && motion.next.is_none());
    }
}
