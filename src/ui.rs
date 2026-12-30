use crate::{
    files,
    model::{Config, Sight},
    startup, Studio,
};
use egui::*;
#[path = "effects.rs"]
mod effects;
#[path = "sensitivity.rs"]
mod sensitivity;
pub(crate) use effects::Effects;
use effects::*;
#[path = "catalog.rs"]
mod catalog;
#[path = "palette.rs"]
mod palette;
pub(crate) use catalog::Shelf;
pub(crate) use palette::Palette;
use std::{path::PathBuf, sync::mpsc};
fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}
fn g(v: u8) -> Color32 {
    Color32::from_gray(v)
}
fn panel(u: &Ui, rect: Rect, bg: u8, border: u8) {
    u.painter().rect_filled(rect, 0., g(bg));
    if border != 0 {
        u.painter()
            .rect_stroke(rect, 0., (1., g(border)), StrokeKind::Inside);
    }
}
fn text(u: &Ui, x: f32, y: f32, t: &str, size: f32, level: u8, align: Align2) {
    let size = if size == 10. {
        7.
    } else if size == 11. {
        8.
    } else if size == 12. {
        9.
    } else if size == 14. {
        11.
    } else {
        size
    };
    let f = FontId::new(size, FontFamily::Name("pixel".into()));
    // Share one shaped label between its glow, hover colors and foreground.
    let layout = u
        .painter()
        .layout_no_wrap(t.to_owned(), f, Color32::PLACEHOLDER);
    let paint = |dx: f32, dy: f32, color| {
        let pos = align.anchor_size(pos2(x + dx, y + dy), layout.size()).min;
        u.painter().galley(pos, layout.clone(), color);
    };
    if level == 255 && size == 9. {
        for (radius, alpha) in [(1.5, 16), (3., 7)] {
            for i in 0..4 {
                let angle = i as f32 * std::f32::consts::TAU / 4.;
                paint(
                    radius * angle.cos(),
                    radius * angle.sin(),
                    Color32::from_rgba_premultiplied(alpha, alpha, alpha, alpha),
                );
            }
        }
    } else if level >= 220 && size <= 13. {
        for (dx, dy) in [(-1., 0.), (1., 0.), (0., 1.), (0., -1.)] {
            paint(dx, dy, Color32::from_rgba_premultiplied(12, 12, 12, 12));
        }
    }
    paint(0., 0., g(level));
}

fn label(u: &Ui, x: f32, y: f32, t: &str) {
    text(u, x, y, t, 8., 145, Align2::LEFT_CENTER)
}
fn click(u: &Ui, rect: Rect) -> Response {
    u.interact(
        rect,
        u.id().with((rect.min.x as i32, rect.min.y as i32)),
        Sense::click(),
    )
    .on_hover_cursor(CursorIcon::PointingHand)
}
const ACCENTS: [Color32; 6] = [
    Color32::WHITE,
    Color32::from_rgb(92, 219, 255),
    Color32::from_rgb(128, 244, 176),
    Color32::from_rgb(255, 202, 102),
    Color32::from_rgb(255, 134, 134),
    Color32::from_rgb(196, 160, 255),
];
fn accent(u: &Ui) -> Color32 {
    u.ctx()
        .data(|d| d.get_temp(Id::new("sightx-accent")))
        .unwrap_or(Color32::WHITE)
}
fn tint(a: Color32, b: Color32, t: f32) -> Color32 {
    let f = |x: u8, y: u8| egui::lerp((x as f32)..=(y as f32), t) as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}
fn button(u: &Ui, rect: Rect, t: &str, active: bool) -> bool {
    let a = click(u, rect);
    let hint = match t {
        "20" | "32" | "64" => "Создать новый квадратный холст",
        _ if t.starts_with("ОБНОВИТЬ  v") || t.starts_with("ПОВТОРИТЬ  v") => {
            "Скачать, проверить и перезапустить SIGHTX. Эскизы сохранятся в библиотеке"
        }
        "КОПИРОВАТЬ" => "Скопировать код текущего прицела",
        "ВСТАВИТЬ" => "Применить прицел из кода в буфере обмена",
        "ОБВОДКА  >" => "Толщина, цвет и прозрачность контура",
        "X" => "Закрыть окно по настройке трея",
        "-" if rect.top() > 600. => "Уменьшить диаметр точки",
        "+" if rect.top() > 600. => "Увеличить диаметр точки",
        "-" => "Свернуть на панель задач",
        "ПРИМЕНИТЬ" if rect.top() == 570. => "Подтвердить выбор цвета",
        "ПРИМЕНИТЬ" => "Выбрать рисунок и добавить его в библиотеку",
        "ОЧИСТИТЬ" => "Очистить текущий эскиз. Действие можно отменить",
        "ВЕРНУТЬ НАЗАД" => "Отменить последний мазок вместе с отражениями",
        "БИБЛИОТЕКА" => "Стандартные, сохранённые и избранные прицелы",
        "ТОЧКА" => "Добавить круглую точку в центр. Минус и плюс меняют диаметр",
        "ИМПОРТ PNG" => "Выберите PNG или перетащите файл в окно",
        "ИМПОРТ JSON" => "Объединить с библиотекой. Имеющиеся рисунки сохранятся",
        "ЭКСПОРТ JSON" => "Сохранить прицелы, имена, избранное и порядок одним файлом",
        "ПРОВЕРИТЬ" => "Проверить последнюю стабильную версию на GitHub",
        "СОХРАНИТЬ PNG" => "Сохранить рисунок на прозрачном фоне",
        "ПО X" => "Отразить слева направо",
        "ПО Y" => "Отразить сверху вниз",
        "<" | ">" if rect.top() < 150. => "Листайте фоны. Можно нажать на сам предпросмотр",
        "<" | ">" => "Переключить страницу",
        "ОРИГИНАЛ" => "Вернуть исходные цвета рисунка",
        "СВОЙ ЦВЕТ" if rect.top() > 600. => "Выбрать цвет кисти по палитре или HEX",
        "СВОЙ ЦВЕТ" => "Выбрать цвет прицела по палитре или HEX",
        "1:1" => "Использовать исходный размер изображения",
        "НОВЫЙ 20 X 20" => "Создать пустой эскиз, сохранив предыдущий",
        "К ПРИЦЕЛУ" => "Вернуться к настройке прицела",
        _ if t.starts_with("ОБНОВИТЬ") => "Открыть последний релиз SIGHTX на GitHub",
        _ if rect.left() == 275. && rect.width() == 178. => {
            "Задать новую клавишу или сочетание. Esc — отмена"
        }
        _ => t,
    };
    let a = a.hint(hint);
    let hover = slide(u, a.id.with("hover"), a.hovered() as u8 as f32);
    let lit = slide(u, a.id.with("lit"), active as u8 as f32);

    let color = accent(u);
    u.painter()
        .rect_filled(rect, 0., tint(g(17 + (hover * 20.) as u8), color, lit));
    u.painter().rect_stroke(
        rect,
        0.,
        (1., tint(g(56), color, hover.max(lit))),
        StrokeKind::Inside,
    );
    text(
        u,
        rect.center().x,
        rect.center().y,
        t,
        if rect.width() < 98. || t.chars().count() as f32 * 8. > rect.width() - 12. {
            7.
        } else {
            8.
        },
        (213. - lit * 205.) as u8,
        Align2::CENTER_CENTER,
    );
    a.clicked()
}
fn toggle(u: &Ui, x: f32, y: f32, on: bool) -> bool {
    let rect = r(x, y - 8., 30., 16.);
    let a = click(u, rect).hint(match (x as i32, y as i32) {
        (422, 213) => "Мгновенное переключение без анимаций интерфейса и логотипа",
        (422, 279) => {
            "Запускать SIGHTX при входе в Windows. Если включён трей, окно останется скрытым"
        }
        (_, 246) => "Крестик скроет редактор. Правый клик в трее откроет меню выхода",
        (_, 522) => "Направляющие не попадут в готовый прицел",
        (_, 332) => "Включить или отключить обводку",
        (83, _) => "Включить или отключить обводку",
        _ => "Точка в центре прицела",
    });
    let t = slide(u, a.id.with("toggle"), on as u8 as f32);
    panel(u, rect, 35, if on || a.hovered() { 200 } else { 68 });
    u.painter().rect_filled(
        r(x + 3. + 14. * t, y - 5., 10., 10.),
        0.,
        tint(g(115), accent(u), t),
    );
    a.clicked()
}
pub fn status_light(ctx: &Context) -> TextureHandle {
    // Sample a round core and a Gaussian halo together to avoid stepped edges.
    let mut pixels = Vec::with_capacity(48 * 48);
    for y in 0..48 {
        for x in 0..48 {
            let d = ((x as f32 - 23.5).hypot(y as f32 - 23.5)) * 0.5;
            let core = (3.25 - d).clamp(0., 1.);
            let halo = 0.28 * (-d * d / 25.).exp();
            let value = 8. + 247. * (core + (1. - core) * halo);
            pixels.push(g(value.round() as u8));
        }
    }
    ctx.load_texture(
        "status_light",
        ColorImage {
            size: [48, 48],
            pixels,
        },
        TextureOptions::LINEAR,
    )
}
fn led(u: &Ui, light: &TextureHandle, x: f32, y: f32, on: bool) {
    let center = pos2(x + 3., y + 4.);
    if on {
        u.painter().image(
            light.id(),
            Rect::from_center_size(center, Vec2::splat(24.)),
            r(0., 0., 1., 1.),
            Color32::WHITE,
        );
    } else {
        u.painter().circle_filled(center, 3., g(70));
    }
}
// Trim symmetric transparent margins without shifting or scaling the sight.
pub(super) fn preview_image(s: &Sight) -> ColorImage {
    let image = s.render();
    let mid = crate::model::MID;
    let radius =
        crate::model::ink_bounds(image.as_raw(), image.width()).map_or(0, |(x, y, w, h)| {
            [x, y, x + w - 1, y + h - 1]
                .into_iter()
                .map(|v| v.abs_diff(mid))
                .max()
                .unwrap()
        });
    let size = 2 * radius + 1;
    let mut pixels = Vec::with_capacity((size * size) as usize);
    for y in mid - radius..=mid + radius {
        for x in mid - radius..=mid + radius {
            let [r, g, b, a] = image[(x, y)].0;
            pixels.push(Color32::from_rgba_unmultiplied(r, g, b, a));
        }
    }
    ColorImage {
        size: [size as usize; 2],
        pixels,
    }
}
pub fn texture(ctx: &Context, c: &Config) -> TextureHandle {
    ctx.load_texture("cross", preview_image(&c.sight), TextureOptions::NEAREST)
}
pub fn icons(ctx: &Context, c: &Config) -> Vec<TextureHandle> {
    c.recent
        .iter()
        .enumerate()
        .map(|(i, s)| thumbnail(ctx, s, i))
        .collect()
}
pub fn thumbnail(ctx: &Context, s: &Sight, i: usize) -> TextureHandle {
    let img = s.render();
    let radius = img
        .enumerate_pixels()
        .filter(|(_, _, p)| p[3] > 0)
        .map(|(x, y, _)| {
            x.abs_diff(crate::model::MID)
                .max(y.abs_diff(crate::model::MID))
        })
        .max()
        .unwrap_or(1);
    let scale = (13.0 / (radius.max(1) as f32)).min(1.0);
    let mut mini = image::RgbaImage::new(33, 33);
    for (x, y, p) in img.enumerate_pixels() {
        if p[3] == 0 {
            continue;
        }
        let to = |n: u32| (16. + ((n as f32 - crate::model::MID as f32) * scale).round()) as u32;
        let pixel = mini.get_pixel_mut(to(x), to(y));
        if pixel[3] == 0 || p.0[..3].iter().any(|&v| v > 0) {
            *pixel = *p
        }
    }
    ctx.load_texture(
        format!("recent{i}"),
        ColorImage::from_rgba_unmultiplied([33, 33], mini.as_raw()),
        TextureOptions::NEAREST,
    )
}
impl Studio {
    pub fn draw(&mut self, u: &mut Ui) {
        let extra = if self.page == 1 { 124. } else { 0. };
        let width = 470. + extra;
        let height = if self.page == 5 {
            sensitivity::height(u.ctx())
        } else {
            [705., 698., 436., 614., 630.][self.page]
        };
        let color = ACCENTS[self.c.accent % ACCENTS.len()];
        u.ctx()
            .data_mut(|d| d.insert_temp(Id::new("sightx-accent"), color));
        let ctx = u.ctx().clone();
        let off = self.c.no_animations || self.smoke > 0;
        set_quiet(u, off);
        if off {
            self.fx.booted = true;
            self.fx.boot = None;
            self.fx.fade = None;
        }
        if self.height != height {
            self.height = height;
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(width, height)))
        }
        panel(u, r(0., 0., width, height), 11, 48);
        panel(u, r(0., 0., width, 77.), 8, 0);
        let header = u.interact(
            r(1., 4., 388. + extra, 73.),
            Id::new("title"),
            Sense::drag(),
        );
        if header.drag_started() {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag)
        }
        if !self.fx.booted {
            // Let the window become visible before the one-shot entrance starts.
            self.fx.boot = Some(ctx.input(|i| i.time) + 0.18);
            self.fx.booted = true;
        }
        if let Some(k) = progress(u, &mut self.fx.boot, 0.58) {
            self.logo.assemble(u, k);
        } else if quiet(u) {
            self.logo.still(u)
        } else {
            self.logo.paint(u, color)
        }
        text(
            u,
            73.,
            31.,
            if crate::LAB { "SIGHTX LAB" } else { "SIGHTX" },
            13.,
            255,
            Align2::LEFT_CENTER,
        );
        text(
            u,
            73.,
            52.,
            "РЕДАКТОР ПРИЦЕЛОВ",
            8.,
            170,
            Align2::LEFT_CENTER,
        );
        if button(u, r(401. + extra, 30., 22., 22.), "-", false) {
            ctx.send_viewport_cmd(ViewportCommand::Minimized(true))
        }
        if button(u, r(429. + extra, 30., 22., 22.), "X", false) {
            ctx.send_viewport_cmd(ViewportCommand::Close)
        }
        let pages: &[usize] = if self.c.hide_sensitivity {
            &[0, 1, 2, 3]
        } else {
            &[0, 1, 5, 2, 3]
        };
        let tab = (width - 2.) / pages.len() as f32;
        for (i, &page) in pages.iter().enumerate() {
            let (t, hint) = match page {
                0 => ("ПРИЦЕЛ", "Форма, цвет и предпросмотр"),
                1 => ("РЕДАКТОР", "Рисование и симметрия"),
                2 => ("КЛАВИШИ", "Назначения клавиш"),
                3 => ("НАСТРОЙКИ", "Монитор, оформление и обновления"),
                5 => ("СЕНСА", "Пересчёт чувствительности мыши"),
                _ => unreachable!(),
            };
            let x = 1. + tab * i as f32;
            let a = click(u, r(x, 78., tab, 43.)).hint(hint);
            let on = self.page == page;
            let k = slide(u, a.id.with("tab"), on as u8 as f32);
            let hover = slide(u, a.id.with("tab_hover"), a.hovered() as u8 as f32);
            panel(u, a.rect, 7 + (13. * k + 7. * hover) as u8, 28);
            text(
                u,
                x + tab * 0.5,
                99.,
                t,
                8.,
                if on {
                    255
                } else if a.hovered() {
                    180
                } else {
                    108
                },
                Align2::CENTER_CENTER,
            );
            if a.clicked() {
                self.page = page;
                self.listen(None);
                ctx.request_repaint()
            }
        }
        let at = slide(
            u,
            Id::new("underline"),
            pages.iter().position(|p| *p == self.page).unwrap_or(0) as f32,
        );
        u.painter()
            .rect_filled(r(19. + tab * at, 119., tab - 36., 2.), 0., color);
        if self
            .palette
            .as_ref()
            .is_some_and(|p| self.page != usize::from(p.brush))
        {
            self.refresh_preview();
            self.fx.edge_color = false;
        }
        if self.page != 0 {
            self.fx.edge = false;
            self.scene = None;
        }
        if self.page != 4 {
            self.standards.clear();
            self.catalog.clear();
        }
        if self.page != 1 {
            self.board_tex = None;
        }
        match self.page {
            0 => self.cross(u),
            1 => self.edit(u),
            2 => self.keys(u),
            3 => self.cfg(u),
            5 => sensitivity::draw(u, &mut self.status),
            _ => self.library_view(u),
        }
        let y = height - if matches!(self.page, 0 | 4) { 83. } else { 57. };
        let full = matches!(self.page, 0 | 4);
        if full {
            panel(u, r(1., y, width - 2., 56.), 8, 34);
        } else {
            panel(u, r(1., y, width - 2., 1.), 34, 0);
        }
        let log_y = y + if full { 28. } else { 15. };
        led(u, &self.light, 17., log_y - 4., self.c.visible);
        if self.status != "ГОТОВО" {
            text(u, 32., log_y, self.status, 7., 145, Align2::LEFT_CENTER);
        }
        if self.page == 0 {
            if button(u, r(326., y + 12., 126., 32.), "БИБЛИОТЕКА", true) {
                self.open_library(0)
            }
        } else if self.page == 4 && button(u, r(346., y + 13., 106., 30.), "К ПРИЦЕЛУ", false)
        {
            self.page = 0
        }
        text(
            u,
            17.,
            height - 14.,
            if crate::LAB {
                "SIGHTX LAB / ТЕСТ"
            } else {
                concat!("SIGHTX / СБОРКА ", env!("CARGO_PKG_VERSION"))
            },
            7.,
            95,
            Align2::LEFT_CENTER,
        );
        if let Some(until) = self.updates.completed_until.take() {
            if let Some(delay) = until.checked_duration_since(std::time::Instant::now()) {
                self.updates.completed_until = Some(until);
                u.ctx().request_repaint_after(delay);
                text(
                    u,
                    width - 212.,
                    height - 17.,
                    "ОБНОВЛЕНО",
                    8.,
                    230,
                    Align2::LEFT_CENTER,
                );
                text(
                    u,
                    width - 17.,
                    height - 17.,
                    "100%",
                    8.,
                    255,
                    Align2::RIGHT_CENTER,
                );
                u.painter()
                    .rect_filled(r(width - 212., height - 8., 195., 3.), 0., color);
                return;
            }
        }
        if let Some(tag) = &self.updates.newer {
            let rect = r(width - 212., height - 25., 195., 20.);
            if let Some(percent) = self.updates.progress {
                let title = match percent {
                    0 => "ПОДКЛЮЧЕНИЕ",
                    98 => "ПРОВЕРКА",
                    99.. => "УСТАНОВКА",
                    _ => "ЗАГРУЗКА",
                };
                text(
                    u,
                    rect.left(),
                    height - 17.,
                    title,
                    8.,
                    220,
                    Align2::LEFT_CENTER,
                );
                text(
                    u,
                    rect.right(),
                    height - 17.,
                    &format!("{percent}%"),
                    8.,
                    255,
                    Align2::RIGHT_CENTER,
                );
                let track = r(rect.left(), height - 8., rect.width(), 3.);
                u.painter().rect_filled(track, 0., g(48));
                u.painter().rect_filled(
                    r(
                        track.left(),
                        track.top(),
                        track.width() * percent as f32 / 100.,
                        3.,
                    ),
                    0.,
                    color,
                );
            } else {
                let title = if let Some(reason) = self.updates.error {
                    if self.status == "ГОТОВО" {
                        self.status = reason;
                    }
                    format!("ПОВТОРИТЬ  {tag}")
                } else {
                    format!("ОБНОВИТЬ  {tag}")
                };
                if button(u, rect, &title, true) {
                    self.status = "ГОТОВО";
                    self.updates.download(self.ctx.clone());
                }
            }
            return;
        }
        text(
            u,
            452. + extra,
            height - 14.,
            "ТОЧНОСТЬ ДО ПИКСЕЛЯ",
            7.,
            95,
            Align2::RIGHT_CENTER,
        )
    }
    fn edge_view(&mut self, u: &mut Ui) {
        let slot = self.c.recent.iter().position(|s| *s == self.c.sight);
        let old = self.c.edge;
        label(u, 17., 332., "02 / ОБВОДКА");
        let was_on = self.c.outline;
        if toggle(u, 422., 332., self.c.outline) {
            self.c.outline = !self.c.outline;
        }
        for (j, (i, name, lo, hi)) in [(0, "ТОЛЩИНА", 1, 4), (4, "НЕПРОЗРАЧНОСТЬ", 0, 100)]
            .into_iter()
            .enumerate()
        {
            let y = 377. + j as f32 * 42.;
            label(u, 17., y, name);
            let a = u
                .interact(
                    r(138., y - 12., 270., 24.),
                    Id::new(("edge", i)),
                    Sense::click_and_drag(),
                )
                .on_hover_cursor(CursorIcon::PointingHand);
            if a.is_pointer_button_down_on() {
                if let Some(pos) = a.interact_pointer_pos() {
                    self.c.edge[i] = lo
                        + (((pos.x - 142.) / 260.).clamp(0., 1.) * (hi - lo) as f32).round() as u8;
                }
            }
            let v = self.c.edge[i];
            let x = 260. * (v - lo) as f32 / (hi - lo) as f32;
            panel(u, r(142., y - 2., 260., 4.), 52, 0);
            panel(u, r(142., y - 2., x, 4.), 235, 0);
            u.painter().circle_filled(pos2(142. + x, y), 6.5, accent(u));
            let n = v;
            text(
                u,
                453.,
                y,
                &format!("{n}{}", if i == 0 { " PX" } else { "%" }),
                8.,
                230,
                Align2::RIGHT_CENTER,
            );
        }
        label(u, 17., 461., "ЦВЕТ ОБВОДКИ");
        for (j, col) in [
            [0, 0, 0],
            [255, 255, 255],
            [54, 231, 255],
            [255, 69, 69],
            [255, 223, 69],
            [199, 125, 255],
        ]
        .into_iter()
        .enumerate()
        {
            let rect = r(17. + j as f32 * 35., 480., 26., 26.);
            panel(u, rect, 8, 68);
            selection(u, rect, self.c.edge[1..4] == col);
            u.painter().rect_filled(
                rect.shrink(3.),
                0.,
                Color32::from_rgb(col[0], col[1], col[2]),
            );
            if click(u, rect).clicked() {
                self.c.edge[1..4].copy_from_slice(&col);
            }
        }
        let [_, a, b, c, _] = self.c.edge;
        u.painter()
            .rect_filled(r(237., 480., 48., 26.), 0., Color32::from_rgb(a, b, c));
        if button(u, r(307., 478., 146., 30.), "СВОЙ ЦВЕТ", false) {
            self.fx.edge_color = true;
            self.palette = Some(Palette::new(&self.ctx, &format!("#{a:02x}{b:02x}{c:02x}")));
            self.ctx.request_repaint();
        }
        if button(u, r(17., 567., 170., 37.), "СБРОСИТЬ", false) {
            self.c.edge = [1, 0, 0, 0, 100];
        }
        if button(u, r(198., 567., 255., 37.), "ГОТОВО", true)
            || u.input(|i| i.key_pressed(Key::Escape))
        {
            self.fx.edge = false;
            self.ctx.request_repaint();
        }
        if old != self.c.edge || was_on != self.c.outline {
            if old != self.c.edge {
                self.c.outline = true;
            }
            if let Some(i) = slot {
                self.c.recent.remove(i);
                self.activate()
            } else {
                self.changed()
            }
        }
    }
    fn cross(&mut self, u: &mut Ui) {
        label(u, 17., 142., "01 / ПРЕДПРОСМОТР");
        let area = r(17., 157., 436., 154.);
        let names = ["СЕТКА", "СВЕТЛЫЙ", "ТЁМНЫЙ", "ПЕРЕХОД", "БАЗА", "ЗИМА"];
        // Keep saved background IDs stable when changing the preview order.
        let order = [0, 1, 2, 5, 3, 4];
        let mut index = order
            .iter()
            .position(|&id| id == self.c.background)
            .unwrap_or(3); // Retired winter scene falls back to Winter.
        let preview =
            click(u, area).hint("ЛКМ — следующий фон, ПКМ — предыдущий. Прицел показан 1:1");
        if button(u, r(265., 131., 27., 21.), "<", false) || preview.secondary_clicked() {
            index = (index + order.len() - 1) % order.len();
        }
        if button(u, r(426., 131., 27., 21.), ">", false) || preview.clicked() {
            index = (index + 1) % order.len();
        }
        let bg = order[index];
        text(u, 359., 142., names[bg], 8., 217, Align2::CENTER_CENTER);
        if bg != self.c.background {
            self.fx.last_bg = self.c.background;
            self.fx.fade = Some(u.input(|i| i.time));
            self.c.background = bg;
            self.schedule_save();
        }
        // Fade through charcoal so the previous scene never needs its own cache.
        let transition = progress(u, &mut self.fx.fade, 0.15);
        let bg = if transition.is_some_and(|k| k < 0.5) {
            self.fx.last_bg
        } else {
            bg
        };
        if bg < 3 {
            self.scene = None;
        }
        panel(
            u,
            area,
            match bg {
                1 => 235,
                2 => 22,
                _ => 5,
            },
            42,
        );
        if bg >= 3 {
            let id = TextureId::User((bg - 3) as u64);
            self.scene = Some(id);
            u.painter()
                .image(id, area.shrink(1.), r(0., 0., 1., 1.), Color32::WHITE);
        }
        if bg == 0 {
            for i in 0..27 {
                panel(u, r(18. + 16. * i as f32, 158., 1., 152.), 14, 0)
            }
            for j in 0..10 {
                panel(u, r(18., 158. + 16. * j as f32, 434., 1.), 14, 0)
            }
            text(
                u,
                27.,
                171.,
                "SIGHTX // ПРИЦЕЛ",
                7.,
                92,
                Align2::LEFT_CENTER,
            );
            if let Some(d) = self.screens.get(self.screen()) {
                text(
                    u,
                    443.,
                    171.,
                    &format!("{} x {}", d.w, d.h),
                    7.,
                    92,
                    Align2::RIGHT_CENTER,
                )
            }
        }
        let p = u.ctx().pixels_per_point();
        if let Some(k) = transition {
            u.painter().rect_filled(
                area.shrink(1.),
                0.,
                Color32::from_black_alpha(((1. - (2. * k - 1.).abs()) * 245.) as u8),
            );
        }
        let center = area.center();

        let diameter = self.preview.size()[0] as f32;
        let center_pixel = (diameter - 1.) * 0.5;
        let origin = pos2(
            ((center.x * p).round() - center_pixel) / p,
            ((center.y * p).round() - center_pixel) / p,
        );
        u.painter().image(
            self.preview.id(),
            Rect::from_min_size(origin, Vec2::splat(diameter) / p),
            r(0., 0., 1., 1.),
            Color32::WHITE,
        );
        if self.palette.is_some() {
            self.palette_view(u);
            return;
        }
        if self.fx.edge {
            self.edge_view(u);
            return;
        }
        label(u, 17., 332., "02 / ПАРАМЕТРЫ ПРИЦЕЛА");
        let active_slot = self.c.recent.iter().position(|p| p == &self.c.sight);
        let mut changed = false;
        if self.c.preset == "png" && button(u, r(376., 319., 77., 23.), "1:1", false) {
            if let Some((_, _, w, h)) = crate::model::ink_bounds(&self.c.bitmap, 96) {
                self.c.size = w.max(h) as i32;
                changed = true;
            }
        }
        for (i, (name, lo, hi)) in [
            (
                if self.c.preset == "png" {
                    "РАЗМЕР (PX)"
                } else {
                    "РАЗМЕР"
                },
                self.c.min_size(),
                self.c.max_size(),
            ),
            ("ТОЛЩИНА", 1, 8),
            ("ЗАЗОР", 0, 18),
            ("НЕПРОЗРАЧНОСТЬ", 10, 100),
        ]
        .iter()
        .copied()
        .enumerate()
        {
            let is_dot = self.c.preset == "dot";
            if is_dot && (i == 1 || i == 2) {
                continue;
            }
            let y = 355.
                + if is_dot && i == 3 {
                    22.
                } else {
                    i as f32 * 22.
                };
            let (name, lo, hi) = if is_dot && i == 0 {
                ("ДИАМЕТР (PX)", 1, crate::model::MAX_DOT)
            } else {
                (name, lo, hi)
            };
            let mut v = [self.c.size, self.c.thick, self.c.gap, self.c.alpha as i32][i];
            if is_dot && i == 0 {
                v = self.c.thick;
            }
            let enabled = match self.c.preset.as_str() {
                "circle" => i != 2,
                "dot" => i == 0 || i == 3,
                "png" | "matrix" | "custom" => i == 0 || i == 3,
                _ => true,
            };
            let rect = r(135., y - 10., 277., 20.);
            if enabled {
                let a = u
                    .interact(rect, Id::new(name), Sense::click_and_drag())
                    .on_hover_cursor(CursorIcon::PointingHand);
                let a = a.hint(format!("{} · {}–{}", name, lo, hi));
                if a.is_pointer_button_down_on() {
                    if let Some(pos) = a.interact_pointer_pos() {
                        let old = v;
                        v = lo
                            + (((pos.x - 141.) / 265.).clamp(0., 1.) * (hi - lo) as f32).round()
                                as i32;
                        match i {
                            0 if is_dot => self.c.thick = v,
                            0 => self.c.size = v,
                            1 => self.c.thick = v,
                            2 => self.c.gap = v,
                            _ => self.c.alpha = v as u8,
                        }
                        changed |= old != v
                    }
                }
            }
            label(u, 17., y, name);
            let x = 141. + 265. * (v - lo) as f32 / (hi - lo) as f32;
            panel(u, r(141., y - 2., 265., 4.), 52, 0);
            panel(
                u,
                r(141., y - 2., x - 141., 4.),
                if enabled { 235 } else { 75 },
                0,
            );
            u.painter()
                .circle_filled(pos2(x, y), 6.5, if enabled { accent(u) } else { g(85) });
            text(
                u,
                453.,
                y,
                &format!("{}{}", v, if i == 3 { "%" } else { "" }),
                9.,
                if enabled { 235 } else { 100 },
                Align2::RIGHT_CENTER,
            )
        }
        if self.c.preset == "dot" {
            for (i, diameter) in [2, 4, 6, 8, 12, 16, 24, 32].into_iter().enumerate() {
                if button(
                    u,
                    r(17. + 55. * i as f32, 397., 51., 27.),
                    &diameter.to_string(),
                    self.c.thick == diameter,
                ) {
                    self.c.thick = diameter;
                    changed = true;
                }
            }
        }
        label(u, 17., 446., "03 / ЦВЕТ");
        let bitmap = matches!(self.c.preset.as_str(), "png" | "matrix");
        if bitmap && button(u, r(209., 457., 109., 28.), "ОРИГИНАЛ", !self.c.tint) {
            self.c.tint = false;
            changed = true;
        }
        for (i, color) in ["#ffffff", "#36e7ff", "#ff4545", "#ffdf45", "#c77dff"]
            .iter()
            .enumerate()
        {
            let rect = r(17. + i as f32 * 28., 461., 20., 20.);
            panel(
                u,
                rect,
                6,
                if (!bitmap || self.c.tint) && self.c.color == *color {
                    245
                } else {
                    55
                },
            );
            u.painter()
                .rect_filled(rect.shrink(2.), 0., Color32::from_hex(color).unwrap());
            selection(u, rect, (!bitmap || self.c.tint) && self.c.color == *color);
            if click(u, rect).clicked() {
                self.c.color = color.to_string();
                self.c.tint = bitmap;
                changed = true
            }
        }
        let [a, b, c, _] = self.c.rgb().0;
        let swatch = r(157., 461., 23., 20.);
        panel(u, swatch, 8, 85);
        u.painter()
            .rect_filled(swatch.shrink(2.), 0., Color32::from_rgb(a, b, c));
        let custom = click(u, swatch).hint("Выбрать свой цвет");
        if button(u, r(327., 457., 126., 28.), "СВОЙ ЦВЕТ", false) || custom.clicked() {
            self.palette = Some(Palette::new(&self.ctx, &self.c.color));
            self.ctx.request_repaint();
        }
        label(u, 17., 502., "04 / ДОПОЛНИТЕЛЬНО");
        label(u, 17., 524., "ОБВОДКА");
        if toggle(u, 83., 524., self.c.outline) {
            self.c.outline = !self.c.outline;
            changed = true
        }
        if !matches!(self.c.preset.as_str(), "png" | "matrix" | "custom" | "dot") {
            label(u, 133., 524., "ТОЧКА В ЦЕНТРЕ");
            if toggle(u, 254., 524., self.c.dot) {
                self.c.dot = !self.c.dot;
                changed = true;
            }
        }
        if button(u, r(310., 511., 143., 25.), "ОБВОДКА  >", false) {
            self.fx.edge = true;
            self.ctx.request_repaint();
        }
        label(u, 17., 548., "05 / БЫСТРЫЙ ВЫБОР");
        text(
            u,
            453.,
            548.,
            &format!("НЕДАВНИЕ {}/6", self.icons.len()),
            8.,
            125,
            Align2::RIGHT_CENTER,
        );
        for i in 0..6 {
            let rect = r(17. + i as f32 * 74., 562., 66., 45.);
            let a = u
                .interact(rect, Id::new(("quick", i)), Sense::click_and_drag())
                .on_hover_cursor(CursorIcon::PointingHand);
            let Some(icon) = self.icons.get(i) else {
                panel(u, rect, 8, if a.hovered() { 135 } else { 41 });
                text(
                    u,
                    rect.center().x,
                    rect.center().y,
                    "+",
                    12.,
                    100,
                    Align2::CENTER_CENTER,
                );
                if a.hint("Добавить PNG").clicked() {
                    self.pick_png()
                }
                continue;
            };
            let on = self.c.recent[i] == self.c.sight;
            panel(
                u,
                rect,
                if on { 21 } else { 8 },
                if on || a.hovered() { 245 } else { 41 },
            );
            u.painter().image(
                icon.id(),
                r(rect.min.x + 17., rect.min.y + 6., 33., 33.),
                r(0., 0., 1., 1.),
                Color32::WHITE,
            );
            if a.dragged_by(PointerButton::Primary) {
                catalog::ghost(u, icon);
            }
            if a.drag_stopped_by(PointerButton::Primary) {
                if let Some(pos) = u.input(|i| i.pointer.interact_pos()) {
                    if let Some(j) =
                        (0..6).find(|j| r(17. + 74. * *j as f32, 562., 66., 45.).contains(pos))
                    {
                        let target = j.min(self.icons.len() - 1);
                        let item = self.c.recent.remove(i);
                        self.c.recent.insert(target, item);
                        self.icons = icons(&self.ctx, &self.c);
                        self.changed();
                        return;
                    }
                }
            }
            let mut remove = false;
            a.context_menu(|ui| {
                if ui.button("Убрать из быстрого выбора").clicked() {
                    remove = true;
                    ui.close_menu();
                }
            });
            if remove {
                let removed = self.c.recent.remove(i);
                self.library.remember(&removed);
                drop(self.icons.remove(i));
                self.changed();
                self.status = "СЛОТ ОСВОБОЖДЁН";
                return;
            }
            let title = self
                .library
                .find(&self.c.recent[i])
                .map(|index| self.library.items[index].label())
                .unwrap_or_else(|| self.c.recent[i].title().to_owned());
            if a.hint(format!(
                "{title}\nПеретащите для перестановки\nПКМ — убрать из слотов"
            ))
            .clicked()
            {
                self.use_sight(self.c.recent[i].clone());
                return;
            }
        }
        if changed {
            if let Some(i) = active_slot {
                self.c.recent.remove(i);
                self.activate()
            } else {
                self.changed()
            }
        }
    }
    fn center_guides(&self, u: &Ui, grid: Rect) {
        let image = &self.draft.image;
        let n = image.width();
        let mid = grid.center();
        let px = u.ctx().pixels_per_point();
        let guide_color = Color32::WHITE;
        let dot = |pos: Pos2, size: f32| {
            let width = (size * px).round().max(1.);
            let start = (pos.to_vec2() * px - Vec2::splat(width * 0.5)).round() / px;
            let rect = Rect::from_min_size(start.to_pos2(), Vec2::splat(width / px));
            u.painter()
                .rect_filled(rect.expand(1. / px), 0., Color32::from_black_alpha(175));
            u.painter().rect_filled(rect, 0., guide_color);
        };
        // Keep the painted center visible. Even grids meet at a cell boundary.
        let odd = n % 2 == 1;
        let radius = grid.width() / n as f32 * if odd { 0.5 } else { 1. };
        if !odd {
            let center = Rect::from_center_size(mid, Vec2::splat(2. * radius));
            u.painter()
                .rect_stroke(center, 0., (1. / px, guide_color), StrokeKind::Inside);
            if radius >= 10. {
                for axis in [Vec2::X, Vec2::Y] {
                    u.painter().line_segment(
                        [mid - axis * radius, mid + axis * radius],
                        (1. / px, guide_color),
                    );
                }
            }
        }
        for sign in [-1., 1.] {
            let edge = sign * (grid.width() / 2. + 3.);
            dot(mid + vec2(edge, 0.), 4.);
            dot(mid + vec2(0., edge), 4.);
            for y in [-radius, radius] {
                dot(mid + vec2(sign * radius, y), 3.);
            }
        }
        if odd && image[(n / 2, n / 2)][3] == 0 {
            dot(mid, if n <= 31 { 4. } else { 2. });
        }
    }
    fn sketch_list(&mut self, u: &mut Ui) {
        let total = self.draft.entries.len();
        label(u, 471., 376., "ЭСКИЗЫ");
        if total > 3 {
            if button(u, r(531., 366., 20., 20.), "<", false) {
                self.draft.page = self.draft.page.saturating_sub(1);
            }
            if button(u, r(555., 366., 20., 20.), ">", false) {
                self.draft.page = (self.draft.page + 1).min((total - 1) / 3);
            }
        }
        panel(u, r(471., 390., 104., 70.), 8, 45);
        let start = self.draft.page * 3;
        for index in start..(start + 3).min(total) {
            let rect = r(472., 391. + 23. * (index - start) as f32, 102., 22.);
            let response = click(u, rect);
            let active = index == self.draft.active;
            let name = self.draft.entries[index]
                .source
                .as_ref()
                .map_or("Эскиз", Sight::title);
            panel(
                u,
                rect,
                if active {
                    35
                } else if response.hovered() {
                    22
                } else {
                    8
                },
                0,
            );
            if active {
                panel(u, r(rect.left(), rect.top(), 2., 23.), 245, 0);
            }
            text(
                u,
                480.,
                rect.center().y,
                &format!("{:02}  {}", index + 1, name),
                7.,
                if active { 255 } else { 164 },
                Align2::LEFT_CENTER,
            );
            let mut close = false;
            response.context_menu(|ui| {
                if ui.button("Закрыть без сохранения").clicked() {
                    close = true;
                    ui.close_menu();
                }
            });
            if close {
                self.draft.close(index);
                self.status = "ЭСКИЗ ЗАКРЫТ";
                self.ctx.request_repaint();
                break;
            }
            if response.hint("ЛКМ — открыть   ПКМ — закрыть").clicked() {
                self.draft.select(index);
                self.status = "ЭСКИЗ ОТКРЫТ";
                self.ctx.request_repaint();
            }
        }
        label(u, 471., 469., "НОВЫЙ ХОЛСТ");
        for (i, n) in [20, 32, 64].into_iter().enumerate() {
            if button(
                u,
                r(471. + 36. * i as f32, 480., 32., 23.),
                &n.to_string(),
                false,
            ) {
                self.draft.add(crate::editor::Draft::sized(n));
                self.status = "НОВЫЙ ЭСКИЗ";
                self.ctx.request_repaint();
            }
        }
    }
    fn brush_controls(&mut self, u: &mut Ui) {
        let pen = self.draft.ink(&self.c.sight);
        let [red, green, blue, _] = pen.0;
        for (i, rgb) in [
            [255, 255, 255],
            [54, 231, 255],
            [255, 69, 69],
            [255, 223, 69],
            [199, 125, 255],
            [0, 0, 0],
        ]
        .into_iter()
        .enumerate()
        {
            let rect = r(17. + i as f32 * 25., 611., 21., 21.);
            let selected = pen.0[..3] == rgb;
            panel(u, rect, 8, if selected { 255 } else { 72 });
            u.painter().rect_filled(
                rect.shrink(3.),
                0.,
                Color32::from_rgb(rgb[0], rgb[1], rgb[2]),
            );
            selection(u, rect, selected);
            if click(u, rect).clicked() {
                self.draft.brush = Some(image::Rgba([rgb[0], rgb[1], rgb[2], 255]));
                self.ctx.request_repaint();
            }
        }
        if button(u, r(171., 609., 102., 25.), "СВОЙ ЦВЕТ", false) {
            let mut p = Palette::new(&self.ctx, &format!("#{red:02x}{green:02x}{blue:02x}"));
            p.brush = true;
            self.palette = Some(p);
            self.ctx.request_repaint();
        }
        u.painter().rect_filled(
            r(173., 631., 98., 2.),
            0.,
            Color32::from_rgb(red, green, blue),
        );
        if button(u, r(284., 609., 76., 25.), "ТОЧКА", false) {
            self.draft.stamp(pen);
            self.ctx.request_repaint();
        }
        for (x, delta, title) in [(366., -1, "-"), (436., 1, "+")] {
            if button(u, r(x, 609., 23., 25.), title, false) {
                self.draft.resize_dot(delta);
                self.ctx.request_repaint();
            }
        }
        text(
            u,
            412.,
            622.,
            &format!("{} px", self.draft.diameter),
            8.,
            220,
            Align2::CENTER_CENTER,
        );
    }
    fn edit(&mut self, u: &mut Ui) {
        if self.palette.is_some() {
            if let Some(tex) = &self.board_tex {
                u.painter().image(
                    tex.id(),
                    r(17., 142., 164., 164.),
                    r(0., 0., 1., 1.),
                    Color32::WHITE,
                );
            }
            label(u, 202., 192., "ЦВЕТ НОВЫХ ШТРИХОВ");
            label(u, 202., 218., "ГОТОВЫЙ РИСУНОК СОХРАНИТ ЦВЕТА");
            self.palette_view(u);
            return;
        }
        let side = self.draft.image.width() as usize;
        label(u, 17., 143., &format!("РЕДАКТОР / СЕТКА {side} X {side}"));
        label(u, 275., 143., "СИММЕТРИЯ");
        for (i, name) in ["ПО X", "ПО Y"].iter().enumerate() {
            if button(
                u,
                r(359. + i as f32 * 52., 131., 48., 22.),
                name,
                self.draft.symmetry[i],
            ) {
                self.draft.end();
                self.draft.symmetry[i] = !self.draft.symmetry[i];
            }
        }
        let board = r(17., 159., 442., 442.);
        panel(u, board, 8, 52);
        let a = u
            .interact(board, Id::new("grid"), Sense::click_and_drag())
            .on_hover_cursor(CursorIcon::Crosshair);
        let base = pos2(18., 160.);
        if a.hovered() {
            let wheel = u.input(|i| i.raw_scroll_delta.y);
            if wheel != 0. {
                let anchor =
                    (u.input(|i| i.pointer.hover_pos()).unwrap_or(board.center()) - base) / 440.;
                let prev = self.draft.zoom;
                self.draft.zoom = (prev * if wheel > 0. { 1.25 } else { 0.8 }).clamp(1., 8.);
                let z = self.draft.zoom;
                self.draft.offset = (self.draft.offset + anchor * (1. / prev - 1. / z))
                    .clamp(Vec2::ZERO, Vec2::splat(1. - 1. / z));
                self.draft.end();
            }
            if u.input(|i| i.pointer.button_down(PointerButton::Middle)) {
                let z = self.draft.zoom;
                self.draft.offset = (self.draft.offset
                    - u.input(|i| i.pointer.delta()) / (440. * z))
                    .clamp(Vec2::ZERO, Vec2::splat(1. - 1. / z));
            }
        }
        let zoom = self.draft.zoom;
        let origin = base - self.draft.offset * 440. * zoom;
        let cell = 440. * zoom / side as f32;
        let pen = self.draft.ink(&self.c.sight);
        let pointer = u.input(|i| i.pointer.clone());
        let tool = [PointerButton::Secondary, PointerButton::Primary]
            .into_iter()
            .find(|&b| {
                a.clicked_by(b) || (a.is_pointer_button_down_on() && pointer.button_down(b))
            });
        if let (Some(button), Some(pos)) = (
            tool,
            a.interact_pointer_pos().filter(|p| board.contains(*p)),
        ) {
            let index = |d: f32| ((d / cell) as i32).clamp(0, side as i32 - 1);
            if pointer.button_pressed(button) {
                self.draft.end()
            }
            self.draft.paint(
                button,
                index(pos.x - origin.x),
                index(pos.y - origin.y),
                pen,
            );
            if pointer.button_released(button) {
                self.draft.end()
            }
        } else {
            self.draft.end()
        }
        // Zoom, pointer motion and UI animations reuse the same cell texture.
        if self.board_tex.is_none() || self.draft.changed {
            self.draft.changed = false;
            let mut pixels = Vec::with_capacity(side * side);
            for (x, y, p) in self.draft.image.enumerate_pixels() {
                let [red, green, blue, alpha] = p.0;
                let background = if (x + y) % 2 == 0 { 18 } else { 26 };
                let blend = |v: u8| {
                    ((v as u16 * alpha as u16 + background * (255 - alpha as u16)) / 255) as u8
                };
                pixels.push(Color32::from_rgb(blend(red), blend(green), blend(blue)));
            }
            let image = ColorImage {
                size: [side, side],
                pixels,
            };
            if let Some(tex) = self.board_tex.as_mut() {
                tex.set(image, TextureOptions::NEAREST)
            } else {
                self.board_tex = Some(u.ctx().load_texture("grid", image, TextureOptions::NEAREST))
            }
        }
        u.painter().image(
            self.board_tex.as_ref().unwrap().id(),
            board.shrink(1.),
            Rect::from_min_size(self.draft.offset.to_pos2(), Vec2::splat(1. / zoom)),
            Color32::WHITE,
        );
        let px = u.ctx().pixels_per_point();
        for k in 1..side {
            let at = |origin: f32| ((origin + k as f32 * cell) * px).round() / px;
            let (x, y) = (at(origin.x), at(origin.y));
            if (18.0..458.).contains(&x) {
                panel(u, r(x, 160., 1. / px, 440.), 8, 0)
            }
            if (160.0..600.).contains(&y) {
                panel(u, r(18., y, 440., 1. / px), 8, 0)
            }
        }
        label(u, 471., 522., "ЦЕНТР");
        if toggle(u, 545., 522., self.show_center) {
            self.show_center = !self.show_center;
        }
        if self.show_center {
            if zoom == 1. {
                self.center_guides(u, board.shrink(1.));
            } else {
                let center = origin + Vec2::splat(220. * zoom);
                u.painter().with_clip_rect(board.shrink(1.)).rect_stroke(
                    Rect::from_center_size(
                        center,
                        Vec2::splat(if side % 2 == 0 { cell * 2. } else { cell }),
                    ),
                    0.,
                    (1., Color32::WHITE),
                    StrokeKind::Inside,
                );
            }
        }
        for (i, (key, action)) in [("ЛКМ", "Рисовать"), ("ПКМ", "Стирать")].iter().enumerate()
        {
            let y = 173. + i as f32 * 31.;
            panel(u, r(471., y - 11., 33., 22.), 22, 66);
            text(u, 487., y, key, 8., 238, Align2::CENTER_CENTER);
            text(u, 512., y, action, 7., 181, Align2::LEFT_CENTER);
        }
        text(u, 471., 229., "Колесо — зум", 7., 156, Align2::LEFT_CENTER);
        if button(u, r(471., 248., 104., 27.), "ОЧИСТИТЬ", false) {
            self.draft.clear()
        }
        if button(u, r(471., 282., 104., 27.), "ВЕРНУТЬ НАЗАД", false) {
            self.draft.undo()
        }
        if button(u, r(471., 324., 104., 33.), "ПРИМЕНИТЬ", true) {
            self.apply_grid()
        }
        self.sketch_list(u);
        self.brush_controls(u);
        if button(
            u,
            r(471., 609., 104., 24.),
            &format!("{}% / 1:1", (zoom * 100.).round() as i32),
            false,
        ) {
            self.draft.zoom = 1.;
            self.draft.offset = Vec2::ZERO;
            self.ctx.request_repaint();
        }
        label(u, 471., 547., "ЭКСПОРТ");
        if button(u, r(471., 563., 104., 28.), "СОХРАНИТЬ PNG", false) {
            if self.draft.empty() {
                self.status = "СЕТКА ПУСТА";
                return;
            }
            if let Some(p) = crate::picker::choose(crate::picker::Kind::SavePng) {
                let im = self.draft.export(&self.c.sight);
                self.status = if !self.library.protected(&p)
                    && p != self.path
                    && im.save_with_format(p, image::ImageFormat::Png).is_ok()
                {
                    "PNG СОХРАНЁН"
                } else {
                    "ОШИБКА ЗАПИСИ"
                };
            }
        }
    }
    fn keys(&mut self, u: &mut Ui) {
        label(u, 17., 143., "ГОРЯЧИЕ КЛАВИШИ");
        for (i, (name, desc)) in [
            ("Видимость прицела", "Показать или скрыть прицел"),
            ("Скрывать при прицеливании", "Скрывать при удержании"),
            ("Следующий прицел", "Перебор недавних прицелов"),
        ]
        .iter()
        .enumerate()
        {
            let y = 181. + i as f32 * 58.;
            let control = click(u, r(17., y - 22., 250., 44.))
                .hint("Включить или отключить назначение без сброса клавиши");
            if control.clicked() {
                self.listen(None);
                self.c.enabled[i] = !self.c.enabled[i];
                if i == 0 && !self.c.enabled[0] {
                    self.c.visible = true;
                }
                self.changed();
            }
            let enabled = self.c.enabled[i];
            let box_rect = r(17., y - 8., 16., 16.);
            panel(
                u,
                box_rect,
                if enabled { 238 } else { 15 },
                if enabled || control.hovered() {
                    238
                } else {
                    90
                },
            );
            if enabled {
                u.painter().add(Shape::line(
                    vec![pos2(20., y), pos2(24., y + 4.), pos2(30., y - 4.)],
                    Stroke::new(2_f32, g(12)),
                ));
            }
            text(
                u,
                44.,
                y - 8.,
                name,
                12.,
                if enabled { 220 } else { 139 },
                Align2::LEFT_CENTER,
            );
            text(
                u,
                44.,
                y + 10.,
                desc,
                10.,
                if enabled { 151 } else { 103 },
                Align2::LEFT_CENTER,
            );
            panel(u, r(17., y + 27., 436., 1.), 33, 0);
            use crate::hotkey;
            let display = if self.listening == Some(i) {
                let m = u.input(|input| input.modifiers);
                let mods = hotkey::modifiers(|key| match key {
                    16 => m.shift,
                    17 => m.ctrl,
                    18 => m.alt,
                    _ => false,
                });
                if mods == 0 {
                    "НАЖМИТЕ".to_owned()
                } else {
                    hotkey::label(mods)
                }
            } else {
                hotkey::label(self.c.keys[i])
            };
            if button(
                u,
                r(275., y - 14., 178., 28.),
                &display,
                self.listening == Some(i),
            ) {
                self.listen((self.listening != Some(i)).then_some(i));
                self.status = "ГОТОВО";
            }
        }
        panel(u, r(17., 332., 436., 39.), 17, 58);
        text(
            u,
            28.,
            344.,
            "Нажмите справа, затем клавишу или сочетание.",
            11.,
            190,
            Align2::LEFT_CENTER,
        );
        text(
            u,
            28.,
            360.,
            "Alt+5, Shift+F10, Ctrl+ПКМ. Esc — отмена.",
            11.,
            190,
            Align2::LEFT_CENTER,
        )
    }
    fn cfg(&mut self, u: &mut Ui) {
        label(u, 17., 143., "МОНИТОР");
        let i = self.screen();
        let title = |j: usize, d: &crate::overlay::Display| {
            format!(
                "Монитор {}  {}  ·  {} x {}",
                j + 1,
                if j == 0 { "(основной)" } else { "" },
                d.w,
                d.h
            )
        };
        let mut selected = i;
        u.scope_builder(UiBuilder::new().max_rect(r(17., 156., 436., 33.)), |u| {
            u.spacing_mut().interact_size.y = 32.;
            u.visuals_mut().widgets.inactive.weak_bg_fill = g(10);
            u.visuals_mut().widgets.inactive.bg_stroke = Stroke::new(1_f32, g(55));
            ComboBox::from_id_salt("monitor")
                .width(436.)
                .selected_text(self.screens.get(i).map(|d| title(i, d)).unwrap_or_default())
                .show_ui(u, |u| {
                    for (j, d) in self.screens.iter().enumerate() {
                        u.selectable_value(&mut selected, j, title(j, d));
                    }
                });
        });
        if selected != i {
            self.c.display = self.screens[selected].name.clone();
            self.changed()
        }
        label(u, 17., 213., "ОТКЛЮЧИТЬ ВСЕ АНИМАЦИИ");
        if toggle(u, 422., 213., self.c.no_animations) {
            self.c.no_animations = !self.c.no_animations;
            self.schedule_save();
            self.status = if self.c.no_animations {
                "АНИМАЦИИ ОТКЛЮЧЕНЫ"
            } else {
                "АНИМАЦИИ ВКЛЮЧЕНЫ"
            };
            self.ctx.request_repaint();
        }
        let previous = (self.autostart, self.c.close_to_tray);
        label(u, 17., 246., "ОСТАВЛЯТЬ ПРОГРАММУ В ТРЕЕ");
        if toggle(u, 422., 246., self.c.close_to_tray) {
            self.c.close_to_tray = !self.c.close_to_tray;
            self.schedule_save();
            self.status = if self.c.close_to_tray {
                "КРЕСТИК СКРОЕТ ОКНО В ТРЕЙ"
            } else {
                "КРЕСТИК ЗАКРОЕТ ПРОГРАММУ"
            };
        }
        label(u, 17., 279., "ЗАПУСКАТЬ С WINDOWS");
        if toggle(u, 422., 279., self.autostart) {
            match startup::set(!self.autostart) {
                Ok(()) => {
                    self.autostart = !self.autostart;
                    self.status = if self.autostart {
                        "АВТОЗАПУСК ВКЛЮЧЁН"
                    } else {
                        "АВТОЗАПУСК ОТКЛЮЧЁН"
                    }
                }
                Err(_) => self.status = "ОШИБКА АВТОЗАПУСКА",
            }
        }
        if self.autostart && self.c.close_to_tray && previous != (true, true) {
            self.status = "ПРИ ВХОДЕ В WINDOWS — СРАЗУ В ТРЕЙ";
        }
        label(u, 17., 312., "КАЛЬКУЛЯТОР СЕНСЫ");
        if toggle(u, 422., 312., !self.c.hide_sensitivity) {
            self.c.hide_sensitivity = !self.c.hide_sensitivity;
            self.schedule_save();
            self.status = if self.c.hide_sensitivity {
                "СЕНСА ОТКЛЮЧЕНА"
            } else {
                "СЕНСА ВКЛЮЧЕНА"
            };
            self.ctx.request_repaint();
        }
        panel(u, r(17., 333., 436., 1.), 37, 0);
        label(u, 17., 357., "АКЦЕНТ ИНТЕРФЕЙСА");
        for (i, &c) in ACCENTS.iter().enumerate() {
            let area = r(245. + 36. * i as f32, 345., 28., 24.);
            let a = click(u, area).hint(
                [
                    "Монохромный",
                    "Ледяной",
                    "Мята",
                    "Янтарь",
                    "Коралл",
                    "Сирень",
                ][i],
            );
            panel(
                u,
                area,
                12,
                if i == self.c.accent {
                    245
                } else if a.hovered() {
                    145
                } else {
                    50
                },
            );
            u.painter().rect_filled(area.shrink(4.), 0., c);
            selection(u, area, i == self.c.accent);
            if a.clicked() {
                self.c.accent = i;
                self.schedule_save();
                self.status = "ЦВЕТ ИНТЕРФЕЙСА ИЗМЕНЁН";
            }
        }
        label(u, 17., 394., "ПРИЦЕЛ");
        if button(u, r(325., 381., 128., 27.), "ИМПОРТ PNG", false) {
            self.pick_png()
        }
        label(u, 17., 433., "БИБЛИОТЕКА");
        if button(u, r(187., 420., 128., 27.), "ИМПОРТ JSON", false) {
            if let Some(path) = crate::picker::choose(crate::picker::Kind::OpenLibrary) {
                self.status = match self.library.import(&path) {
                    Ok(0) => "БИБЛИОТЕКА ОБЪЕДИНЕНА",
                    Ok(_) => "ПРИЦЕЛЫ ИМПОРТИРОВАНЫ",
                    Err(_) => "ОШИБКА ИМПОРТА БИБЛИОТЕКИ",
                };
            }
        }
        if button(u, r(325., 420., 128., 27.), "ЭКСПОРТ JSON", false) {
            if let Some(path) = crate::picker::choose(crate::picker::Kind::SaveLibrary) {
                self.library.remember(&self.c.sight);
                self.status = if path != self.path && self.library.export(&path).is_ok() {
                    "БИБЛИОТЕКА СОХРАНЕНА"
                } else {
                    "ОШИБКА ЭКСПОРТА"
                };
            }
        }
        label(u, 17., 472., "КОД ПРИЦЕЛА");
        if button(u, r(187., 459., 128., 27.), "КОПИРОВАТЬ", false) {
            self.status = if crate::share::copy(&self.c.sight).is_some() {
                "КОД СКОПИРОВАН"
            } else {
                "БУФЕР ОБМЕНА НЕДОСТУПЕН"
            };
            self.ctx.request_repaint();
        }
        if button(u, r(325., 459., 128., 27.), "ВСТАВИТЬ", false) {
            if let Some(mut s) = crate::share::paste() {
                if let Some(existing) = self.library.items.iter().find(|p| {
                    let mut v = s.clone();
                    v.copy_id = p.sight.copy_id;
                    v == p.sight
                }) {
                    s.copy_id = existing.sight.copy_id;
                } else if self.library.items.iter().any(|p| p.sight.same_design(&s))
                    || self.c.sight.same_design(&s) && self.c.sight != s
                {
                    s.copy_id = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_nanos() as u64;
                }
                self.use_sight(s);
            } else {
                self.status = "В БУФЕРЕ НЕТ КОДА SIGHTX";
                self.ctx.request_repaint();
            }
        }
        label(u, 17., 511., "ОБНОВЛЕНИЯ");
        text(
            u,
            306.,
            511.,
            self.updates.state,
            7.,
            163,
            Align2::RIGHT_CENTER,
        );
        if button(u, r(325., 498., 128., 27.), "ПРОВЕРИТЬ", false) {
            self.updates.start(self.ctx.clone());
        }
        if self.library.blocked {
            self.status = "ОШИБКА БИБЛИОТЕКИ · ЗАПИСЬ ЗАБЛОКИРОВАНА";
        }
    }
    fn pick_png(&mut self) {
        if let Some(p) = crate::picker::choose(crate::picker::Kind::OpenPng) {
            self.import(p)
        }
    }
    pub fn import(&mut self, path: PathBuf) {
        if self.pending.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        let ctx = self.ctx.clone();
        self.status = "ЗАГРУЗКА PNG";
        std::thread::spawn(move || {
            let data = std::fs::metadata(&path)
                .ok()
                .filter(|m| m.len() <= 16 << 20)
                .and_then(|_| std::fs::read(path).ok())
                .and_then(|b| files::png(b).ok());
            let _ = tx.send(data);
            ctx.request_repaint();
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn checkbox_clicks_preserve_keys() {
        let ctx = Context::default();
        let mut app = Studio::new(
            ctx.clone(),
            PathBuf::from("target/test-profiles/ui-clicks.json"),
            true,
        );
        app.page = 2;
        let keys = app.c.keys;
        let mut frame = |events: Vec<Event>| {
            let input = RawInput {
                screen_rect: Some(r(0., 0., 470., 462.)),
                events,
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ctx, |ui| app.draw(ui));
            });
            (app.c.enabled, app.c.keys)
        };
        frame(vec![]);
        let mut expected = [true; 3];
        for index in [1, 0, 2, 1, 2, 0] {
            let pos = pos2(25., 181. + index as f32 * 58.);
            let button = |pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            frame(vec![Event::PointerMoved(pos), button(true)]);
            expected[index] = !expected[index];
            assert_eq!(frame(vec![button(false)]), (expected, keys));
        }
    }
}

#[cfg(test)]
#[path = "integration.rs"]
mod integration;
