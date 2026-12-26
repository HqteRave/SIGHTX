use super::*;
#[derive(Default)]
pub(crate) struct Effects {
    pub fade: Option<f64>,
    pub last_bg: usize,
    pub edge: bool,
    pub edge_color: bool,
    pub boot: Option<f64>,
    pub booted: bool,
}
pub fn set_quiet(u: &Ui, off: bool) {
    let id = Id::new("animations_disabled");
    if u.data(|d| d.get_temp::<bool>(id)) == Some(off) {
        return;
    }
    u.data_mut(|d| {
        d.insert_temp(id, off);
        if off {
            d.remove_by_type::<Tween>();
            d.remove::<(Id, f64, f64)>(Id::new("tip"));
        }
    });
    let ctx = u.ctx();
    ctx.clear_animations();
    ctx.style_mut(|s| {
        s.animation_time = if off { 0. } else { 1. / 12. };
        s.visuals.text_cursor.blink = !off;
    });
}
pub fn quiet(u: &Ui) -> bool {
    u.data(|d| {
        d.get_temp::<bool>(Id::new("animations_disabled"))
            .unwrap_or(false)
    })
}
pub fn tick(u: &Ui) {
    let dt = u.input(|i| i.predicted_dt);
    u.ctx()
        .request_repaint_after(std::time::Duration::from_secs_f32(dt + 0.032));
}
pub fn progress(u: &Ui, start: &mut Option<f64>, duration: f32) -> Option<f32> {
    let elapsed = (u.input(|i| i.time) - (*start)?) as f32;
    if elapsed < 0. && !quiet(u) {
        u.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f32(
                -elapsed + u.input(|i| i.predicted_dt),
            ));
        return Some(0.);
    }
    let t = (elapsed / duration).clamp(0., 1.);
    if t >= 1. || quiet(u) {
        *start = None;
        return None;
    }
    tick(u);
    Some(t)
}
#[derive(Clone, Copy)]
struct Tween {
    at: f64,
    from: f32,
    to: f32,
}
impl Tween {
    fn value(self, now: f64) -> f32 {
        let k = (((now - self.at) as f32) / 0.145).clamp(0., 1.);
        self.from + (self.to - self.from) * k * k * (3. - 2. * k)
    }
}
pub fn slide(u: &Ui, id: Id, target: f32) -> f32 {
    if quiet(u) {
        return target;
    }
    let now = u.input(|i| i.time);

    let state = u.data_mut(|d| {
        let v = d.get_temp_mut_or_insert_with(id, || Tween {
            at: now - 1.,
            from: target,
            to: target,
        });
        if v.to != target {
            v.from = v.value(now);
            v.to = target;
            v.at = now;
        }
        *v
    });
    if now - state.at < 0.145 {
        tick(u);
        state.value(now)
    } else {
        target
    }
}
pub fn corners(u: &Ui, rect: Rect, k: f32, ink: Color32) {
    if k <= 0. {
        return;
    }
    let color = ink.gamma_multiply(k);
    let b = rect.shrink(4. * k - 2.);
    for p in [
        b.left_top(),
        b.right_top(),
        b.left_bottom(),
        b.right_bottom(),
    ] {
        let v = b.center() - p;
        let d = vec2(v.x.signum(), v.y.signum()) * 7.;
        for end in [vec2(d.x, 0.), vec2(0., d.y)] {
            u.painter().line_segment([p, p + end], (1.6_f32, color));
        }
    }
}
pub fn target(u: &Ui, a: &Response) {
    let k = slide(
        u,
        Id::new(("lock", a.rect.min.x as i32, a.rect.min.y as i32)),
        a.hovered() as u8 as f32,
    );
    corners(u, a.rect, k, accent(u))
}
pub fn selection(u: &Ui, rect: Rect, on: bool) {
    let k = slide(
        u,
        Id::new(("color", rect.min.x as i32, rect.min.y as i32)),
        on as u8 as f32,
    );
    if k > 0. {
        u.painter().rect_stroke(
            rect.expand((1. - k) * 4.),
            0.,
            (1., Color32::WHITE.gamma_multiply(k)),
            StrokeKind::Inside,
        );
    }
}
pub trait Hint {
    fn hint(self, t: impl Into<String>) -> Response;
}
impl Hint for Response {
    fn hint(self, t: impl Into<String>) -> Response {
        let id = self.id;
        self.on_hover_ui(|ui| {
            if quiet(ui) {
                ui.label(t.into());
                return;
            }
            let now = ui.input(|i| i.time);
            let (prev, start, last) = ui
                .data(|d| d.get_temp::<(Id, f64, f64)>(Id::new("tip")))
                .unwrap_or((id, now, now));
            let start = if prev != id || now - last > 0.22 {
                now
            } else {
                start
            };
            ui.data_mut(|d| d.insert_temp(Id::new("tip"), (id, start, now)));
            let k = ((now - start) as f32 / 0.12).clamp(0., 1.);
            if k < 1. {
                tick(ui);
            }
            ui.set_opacity(0.3 + 0.7 * k);
            ui.add_space(4. * (1. - k));
            ui.label(t.into());
        })
    }
}
