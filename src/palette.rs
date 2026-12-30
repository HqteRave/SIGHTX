use super::*;

pub(crate) struct Palette {
    pub(super) brush: bool,
    h: f32,
    s: f32,
    v: f32,
    hex: String,
    field: TextureHandle,
    spectrum: TextureHandle,
}
fn rgb(h: f32, s: f32, v: f32) -> [u8; 3] {
    let channel = |n: f32| {
        let k = (n + h * 6.) % 6.;
        (255. * v * (1. - s * k.min(4. - k).clamp(0., 1.))).round() as u8
    };
    [channel(5.), channel(3.), channel(1.)]
}
fn hsv([r, g, b]: [u8; 3]) -> (f32, f32, f32) {
    let [r, g, b] = [r, g, b].map(|v| v as f32 / 255.);
    let v = r.max(g).max(b);
    let d = v - r.min(g).min(b);
    if d == 0. {
        return (0., 0., v);
    }
    let h = if v == r {
        (g - b) / d
    } else if v == g {
        2. + (b - r) / d
    } else {
        4. + (r - g) / d
    };
    (h.rem_euclid(6.) / 6., d / v, v)
}
fn field(h: f32) -> ColorImage {
    let pixels = (0..256 * 180)
        .map(|i| {
            let [r, g, b] = rgb(h, (i % 256) as f32 / 255., 1. - (i / 256) as f32 / 179.);
            Color32::from_rgb(r, g, b)
        })
        .collect();
    ColorImage {
        size: [256, 180],
        pixels,
    }
}
fn parse(s: &str) -> Option<[u8; 3]> {
    let s = s.trim().trim_start_matches('#');
    if s.len() != 6 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let [_, r, g, b] = u32::from_str_radix(s, 16).ok()?.to_be_bytes();
    Some([r, g, b])
}
fn drag(u: &Ui, area: Rect, key: &str) -> Option<Pos2> {
    let a = u
        .interact(area, Id::new(key), Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::Crosshair);
    if a.clicked() || a.is_pointer_button_down_on() {
        a.interact_pointer_pos().map(|p| area.clamp(p))
    } else {
        None
    }
}
impl Palette {
    pub(super) fn new(ctx: &Context, color: &str) -> Self {
        let (h, s, v) = hsv(parse(color).unwrap_or([255; 3]));
        let pixels = (0..180)
            .map(|i| {
                let [r, g, b] = rgb(i as f32 / 179., 1., 1.);
                Color32::from_rgb(r, g, b)
            })
            .collect();
        Self {
            brush: false,
            h,
            s,
            v,
            hex: color.to_uppercase(),
            field: ctx.load_texture("sv", field(h), TextureOptions::NEAREST),
            spectrum: ctx.load_texture(
                "hue",
                ColorImage {
                    size: [1, 180],
                    pixels,
                },
                TextureOptions::NEAREST,
            ),
        }
    }
}
impl Studio {
    pub(super) fn palette_view(&mut self, u: &mut Ui) {
        let mut p = self.palette.take().unwrap();
        label(
            u,
            17.,
            332.,
            if p.brush {
                "ЦВЕТ КИСТИ"
            } else if self.fx.edge_color {
                "02 / ОБВОДКА"
            } else {
                "02 / ПАЛИТРА"
            },
        );
        text(u, 453., 332., "СВОЙ ЦВЕТ", 8., 156, Align2::RIGHT_CENTER);
        let square = r(18., 353., 256., 180.);
        let strip = r(286., 353., 17., 180.);
        let old = p.h;
        let mut changed = false;
        if let Some(pos) = drag(u, strip, "hue-bar") {
            p.h = ((pos.y - strip.top()) / 179.).clamp(0., 1.);
            changed = true;
        }
        if let Some(pos) = drag(u, square, "sv-field") {
            p.s = ((pos.x - square.left()) / 255.).clamp(0., 1.);
            p.v = 1. - ((pos.y - square.top()) / 179.).clamp(0., 1.);
            changed = true;
        }
        if changed {
            let [r, g, b] = rgb(p.h, p.s, p.v);
            p.hex = format!("#{r:02X}{g:02X}{b:02X}");
        }
        label(u, 319., 364., "HEX");
        panel(u, r(319., 380., 134., 31.), 16, 72);
        let input = u.put(
            r(328., 389., 116., 15.),
            TextEdit::singleline(&mut p.hex)
                .char_limit(7)
                .frame(false)
                .font(FontId::new(10., FontFamily::Name("pixel".into()))),
        );
        let valid = parse(&p.hex);
        if input.changed() {
            if let Some(c) = valid {
                let (h, s, v) = hsv(c);
                if s > 0. {
                    p.h = h;
                }
                p.s = s;
                p.v = v;
                changed = true;
            }
        }
        if old != p.h {
            p.field.set(field(p.h), TextureOptions::NEAREST);
        }
        for (area, tex) in [(square, &p.field), (strip, &p.spectrum)] {
            panel(u, area.expand(1.), 8, 70);
            u.painter()
                .image(tex.id(), area, r(0., 0., 1., 1.), Color32::WHITE);
        }
        let pointer = square.min + vec2(p.s * 255., (1. - p.v) * 179.);
        for (area, ink) in [
            (Rect::from_center_size(pointer, Vec2::splat(11.)), 0),
            (Rect::from_center_size(pointer, Vec2::splat(9.)), 255),
            (Rect::from_center_size(pointer, Vec2::splat(7.)), 0),
        ] {
            u.painter()
                .rect_stroke(area, 0., (1., g(ink)), StrokeKind::Inside);
        }
        let y = strip.top() + p.h * 179.;
        panel(u, r(283., y - 2., 23., 5.), 0, 0);
        panel(u, r(284., y - 1., 21., 3.), 255, 0);
        let [red, green, blue] = rgb(p.h, p.s, p.v);
        for (i, (title, val)) in [("R", red), ("G", green), ("B", blue)]
            .into_iter()
            .enumerate()
        {
            let y = 432. + i as f32 * 19.;
            label(u, 319., y, title);
            panel(u, r(337., y - 2., 76., 4.), 43, 0);
            if val > 0 {
                panel(u, r(337., y - 2., 76. * val as f32 / 255., 4.), 222, 0);
            }
            text(u, 453., y, &val.to_string(), 8., 220, Align2::RIGHT_CENTER);
        }
        panel(u, r(319., 488., 134., 46.), 9, 66);
        let [a, b, c, _] = if p.brush {
            self.draft.ink(&self.c.sight).0
        } else if self.fx.edge_color {
            let [_, r, g, b, _] = self.c.edge;
            [r, g, b, 255]
        } else {
            self.c.rgb().0
        };
        u.painter()
            .rect_filled(r(321., 490., 64., 42.), 0., Color32::from_rgb(a, b, c));
        u.painter().rect_filled(
            r(387., 490., 64., 42.),
            0.,
            Color32::from_rgb(red, green, blue),
        );
        if valid.is_none() {
            label(u, 17., 551., "Введите 6 символов HEX");
        }
        if !p.brush && changed && valid.is_some() {
            let mut preview = self.c.sight.clone();
            if self.fx.edge_color {
                preview.edge[1..4].copy_from_slice(&[red, green, blue]);
                preview.outline = true;
            } else {
                preview.color = format!("#{red:02x}{green:02x}{blue:02x}");
                preview.tint = matches!(preview.preset.as_str(), "png" | "matrix");
            }
            self.preview
                .set(super::preview_image(&preview), TextureOptions::NEAREST);
            self.ctx.request_repaint();
        }
        let cancel = button(u, r(17., 570., 211., 35.), "ОТМЕНА", false)
            || u.input(|i| i.key_pressed(Key::Escape));
        let apply = button(u, r(240., 570., 213., 35.), "ПРИМЕНИТЬ", valid.is_some())
            || u.input(|i| i.key_pressed(Key::Enter));
        if p.brush {
            if !cancel {
                if apply && valid.is_some() {
                    self.draft.brush = Some(image::Rgba([red, green, blue, 255]));
                } else {
                    self.palette = Some(p);
                    return;
                }
            }
            self.ctx.request_repaint();
            return;
        }
        if cancel {
            self.fx.edge_color = false;
            self.refresh_preview();
        } else if apply && valid.is_some() {
            let active = self.c.recent.iter().position(|s| *s == self.c.sight);
            if self.fx.edge_color {
                self.fx.edge_color = false;
                self.c.outline = true;
                self.c.edge[1..4].copy_from_slice(&[red, green, blue]);
            } else {
                self.c.color = format!("#{red:02x}{green:02x}{blue:02x}");
                self.c.tint = matches!(self.c.preset.as_str(), "png" | "matrix");
            }
            if let Some(i) = active {
                self.c.recent.remove(i);
                self.activate()
            } else {
                self.changed()
            }
        } else {
            self.palette = Some(p);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hsv_roundtrip() {
        for color in [
            [0, 0, 0],
            [255, 255, 255],
            [255, 0, 0],
            [1, 240, 71],
            [22, 19, 235],
            [173, 92, 33],
        ] {
            let (h, s, v) = hsv(color);
            assert_eq!(rgb(h, s, v), color);
        }
        assert_eq!(parse("#25a6FF"), Some([37, 166, 255]));
        assert_eq!(parse("a123"), None);
    }
}
