use super::*;

struct Sample {
    sight: Sight,
    title: String,
    texture: TextureHandle,
    extent: (u32, u32),
}
#[derive(Default)]
pub(crate) struct Shelf {
    pub indices: Vec<usize>,
    pub favorites: bool,
    rename: Option<(usize, String, bool)>,
    comparison: Option<Vec<Sample>>,
}
impl Shelf {
    pub fn reset_tools(&mut self) {
        self.rename = None;
        self.comparison = None;
    }
}

pub(super) fn ghost(u: &Ui, icon: &TextureHandle) {
    if let Some(pos) = u.input(|i| i.pointer.interact_pos()) {
        let painter = u
            .ctx()
            .layer_painter(LayerId::new(Order::Tooltip, Id::new("moving-card")));
        let rect = Rect::from_center_size(pos, vec2(44., 44.));
        painter.rect_filled(rect, 0., Color32::from_black_alpha(212));
        painter.rect_stroke(rect, 0., (1., Color32::WHITE), StrokeKind::Inside);
        painter.image(
            icon.id(),
            rect.shrink(5.),
            r(0., 0., 1., 1.),
            Color32::WHITE,
        );
        u.ctx().set_cursor_icon(CursorIcon::Grabbing);
    }
}
fn star(u: &Ui, rect: Rect, on: bool) -> bool {
    let area = r(rect.right() - 19., rect.top() + 1., 18., 18.);
    let a = click(u, area);
    let color = if on {
        Color32::from_rgb(255, 211, 77)
    } else if a.hovered() {
        g(245)
    } else {
        g(133)
    };
    let rows = [
        0b00000100000,
        0b00001110000,
        0b00001110000,
        0b11111111111,
        0b01111111110,
        0b00111111100,
        0b00111111100,
        0b00111011100,
        0b01110001110,
        0b01100000110,
    ];
    let mut mesh = Mesh::default();
    for (y, bits) in rows.iter().enumerate() {
        for x in 0..11 {
            let bit = 1 << x;
            if bits & bit == 0 {
                continue;
            }
            if !on
                && y > 0
                && y + 1 < rows.len()
                && rows[y - 1] & bit != 0
                && rows[y + 1] & bit != 0
                && bits & (bit << 1) != 0
                && bits & (bit >> 1) != 0
            {
                continue;
            }
            mesh.add_colored_rect(
                r(
                    area.left() + 3. + x as f32,
                    area.top() + 4. + y as f32,
                    1.,
                    1.,
                ),
                color,
            );
        }
    }
    u.painter().add(Shape::mesh(mesh));
    a.hint(if on {
        "Убрать из избранного"
    } else {
        "В избранное"
    })
    .clicked()
}
fn slot(i: usize) -> Rect {
    r(
        17. + 111. * (i % 4) as f32,
        274. + 78. * (i / 4) as f32,
        103.,
        70.,
    )
}
fn clipped(title: &str, n: usize) -> String {
    if title.chars().count() <= n {
        title.to_owned()
    } else {
        format!("{}..", title.chars().take(n - 2).collect::<String>())
    }
}
impl Studio {
    fn refresh_shelf(&mut self, page: usize) {
        self.open_library(page);
        self.schedule_save();
    }
    fn choose_card(&mut self, sight: Sight, title: String) {
        if let Some(pair) = &mut self.shelf.comparison {
            if let Some(index) = pair.iter().position(|p| p.sight == sight) {
                pair.remove(index);
            } else {
                let image = sight.render();
                let extent = crate::model::ink_bounds(image.as_raw(), crate::model::N)
                    .map_or((0, 0), |(_, _, w, h)| (w, h));
                let texture = self.ctx.load_texture(
                    "compare",
                    ColorImage::from_rgba_unmultiplied(crate::model::TEXTURE_SIZE, image.as_raw()),
                    TextureOptions::NEAREST,
                );
                pair.push(Sample {
                    sight,
                    title,
                    texture,
                    extent,
                });
            }
            self.ctx.request_repaint();
        } else {
            self.use_sight(sight);
        }
    }
    fn comparison_view(&mut self, u: &mut Ui) {
        label(u, 17., 145., "СРАВНЕНИЕ / МАСШТАБ 1:1");
        let mut pick = None;
        for (i, s) in self.shelf.comparison.as_ref().unwrap().iter().enumerate() {
            let x = 17. + 222. * i as f32;
            panel(u, r(x, 165., 214., 320.), 12, 55);
            text(
                u,
                x + 107.,
                187.,
                &clipped(&s.title, 24),
                8.,
                235,
                Align2::CENTER_CENTER,
            );
            panel(u, r(x + 9., 207., 196., 132.), 19, 39);
            let px = u.ctx().pixels_per_point();
            let origin =
                ((vec2(x + 107., 273.) * px).round() - Vec2::splat(crate::model::MID as f32)) / px;
            u.painter().image(
                s.texture.id(),
                Rect::from_min_size(origin.to_pos2(), Vec2::splat(crate::model::N as f32 / px)),
                r(0., 0., 1., 1.),
                Color32::WHITE,
            );
            for (row, (key, value)) in [
                ("ГАБАРИТЫ", format!("{} x {} px", s.extent.0, s.extent.1)),
                ("НЕПРОЗРАЧНОСТЬ", format!("{}%", s.sight.alpha)),
                (
                    "ОБВОДКА",
                    if s.sight.outline {
                        "ВКЛ"
                    } else {
                        "ВЫКЛ"
                    }
                    .to_owned(),
                ),
            ]
            .iter()
            .enumerate()
            {
                let y = 360. + row as f32 * 24.;
                text(u, x + 13., y, key, 7., 156, Align2::LEFT_CENTER);
                text(u, x + 201., y, value, 8., 235, Align2::RIGHT_CENTER);
            }
            if button(u, r(x + 12., 435., 190., 34.), "ПРИМЕНИТЬ", false) {
                pick = Some(s.sight.clone());
            }
        }
        if button(u, r(17., 504., 211., 30.), "ВЫБРАТЬ ЗАНОВО", false) {
            self.shelf.comparison = Some(vec![]);
        }
        if button(u, r(239., 504., 214., 30.), "К БИБЛИОТЕКЕ", false)
            || u.input(|i| i.key_pressed(Key::Escape))
        {
            self.shelf.comparison = None;
        }
        if let Some(s) = pick {
            self.shelf.comparison = None;
            self.use_sight(s);
        }
    }
    fn rename_view(&mut self, u: &mut Ui) {
        let (index, name, focus) = self.shelf.rename.as_mut().unwrap();
        label(u, 17., 160., "НАЗВАНИЕ ПРИЦЕЛА");
        panel(u, r(17., 181., 436., 44.), 18, 72);
        let a = u.put(
            r(27., 195., 413., 18.),
            TextEdit::singleline(name)
                .char_limit(24)
                .frame(false)
                .font(FontId::new(10., FontFamily::Name("pixel".into()))),
        );
        if *focus {
            a.request_focus();
            *focus = false;
        }
        text(u, 17., 244., "До 24 символов", 8., 153, Align2::LEFT_CENTER);
        if button(u, r(17., 270., 210., 32.), "СОХРАНИТЬ", true)
            || u.input(|i| i.key_pressed(Key::Enter))
        {
            self.library.rename(*index, name);
            self.shelf.rename = None;
            self.schedule_save();
            self.status = "НАЗВАНИЕ СОХРАНЕНО";
        } else if button(u, r(242., 270., 211., 32.), "ОТМЕНА", false)
            || u.input(|i| i.key_pressed(Key::Escape))
        {
            self.shelf.rename = None;
        }
    }
    fn duplicate_card(&mut self, s: Sight, title: &str) {
        let index = self.library.duplicate(s, title);
        self.shelf.favorites = false;
        self.refresh_shelf(0);
        let pos = self.shelf.indices.iter().position(|&i| i == index).unwrap();
        if pos >= 12 {
            self.open_library(pos / 12);
        }
        self.status = "КОПИЯ СОЗДАНА";
    }
    pub(super) fn library_view(&mut self, u: &mut Ui) {
        if self.shelf.rename.is_some() {
            self.rename_view(u);
            return;
        }
        if self
            .shelf
            .comparison
            .as_ref()
            .is_some_and(|pair| pair.len() == 2)
        {
            self.comparison_view(u);
            return;
        }
        let comparing = self.shelf.comparison.is_some();
        let selected = |s: &Sight| {
            self.shelf
                .comparison
                .as_ref()
                .map_or(self.c.sight == *s, |p| p.iter().any(|v| v.sight == *s))
        };
        let heading = match self.shelf.comparison.as_ref().map(Vec::len) {
            Some(0) => "ВЫБЕРИТЕ ПЕРВЫЙ ПРИЦЕЛ",
            Some(_) => "ВЫБЕРИТЕ ВТОРОЙ ПРИЦЕЛ",
            None => "БИБЛИОТЕКА / СТАНДАРТНЫЕ",
        };
        label(u, 17., 144., heading);
        if button(
            u,
            r(347., 131., 106., 24.),
            if comparing {
                "ОТМЕНА"
            } else {
                "СРАВНИТЬ"
            },
            comparing,
        ) || (comparing && u.input(|i| i.key_pressed(Key::Escape)))
        {
            self.shelf.comparison = if comparing { None } else { Some(vec![]) };
            return;
        }
        for i in 0..6 {
            let rect = r(17. + 74. * i as f32, 162., 66., 64.);
            let s = Sight::standard(i);
            let a = click(u, rect);
            panel(
                u,
                rect,
                9,
                if a.hovered() || selected(&s) { 225 } else { 45 },
            );
            u.painter().image(
                self.standards[i].id(),
                r(rect.left() + 17., 167., 33., 33.),
                r(0., 0., 1., 1.),
                Color32::WHITE,
            );
            text(
                u,
                rect.center().x,
                211.,
                s.title(),
                10.,
                186,
                Align2::CENTER_CENTER,
            );
            target(u, &a);
            if star(u, rect, self.library.find(&s).is_some()) {
                self.library.star_standard(s);
                self.refresh_shelf(self.library_page);
                return;
            }
            if !comparing {
                let mut edit = false;
                let mut duplicate = false;
                a.context_menu(|ui| {
                    edit = ui.button("Открыть в редакторе").clicked();
                    duplicate = ui.button("Дублировать").clicked();
                    if edit || duplicate {
                        ui.close_menu();
                    }
                });
                if edit {
                    self.edit_sight(s);
                    return;
                }
                if duplicate {
                    let name = s.title();
                    self.duplicate_card(s, name);
                    return;
                }
            }
            if a.clicked() {
                let title = s.title().to_owned();
                self.choose_card(s, title);
                return;
            }
        }
        let total = self.shelf.indices.len();
        label(
            u,
            17.,
            252.,
            &format!(
                "{} / {total}",
                if self.shelf.favorites {
                    "ИЗБРАННОЕ"
                } else {
                    "МОИ ПРИЦЕЛЫ"
                }
            ),
        );
        let all = button(u, r(276., 239., 55., 25.), "ВСЕ", !self.shelf.favorites);
        let fav = button(
            u,
            r(337., 239., 116., 25.),
            "ИЗБРАННОЕ",
            self.shelf.favorites,
        );
        if all || fav {
            self.shelf.favorites = fav;
            self.open_library(0);
            return;
        }
        if total == 0 {
            panel(u, r(17., 277., 436., 164.), 9, 44);
            let fav = self.shelf.favorites;
            text(
                u,
                235.,
                326.,
                if fav {
                    "Пока нет избранных"
                } else {
                    "Здесь будут ваши прицелы"
                },
                14.,
                226,
                Align2::CENTER_CENTER,
            );
            text(
                u,
                235.,
                350.,
                if fav {
                    "Нажмите звёздочку на карточке прицела."
                } else {
                    "Добавьте PNG или нарисуйте прицел в редакторе."
                },
                11.,
                155,
                Align2::CENTER_CENTER,
            );
            if !fav && button(u, r(157., 382., 156., 30.), "ОТКРЫТЬ РЕДАКТОР", false)
            {
                self.page = 1;
            }
        }
        let start = self.library_page * 12;
        let pages = total.div_ceil(12);
        let prev = r(17., 508., 95., 26.);
        let next = r(358., 508., 95., 26.);
        let mut moving = None;
        for i in 0..self.catalog.len() {
            let index = self.shelf.indices[start + i];
            let card = &self.library.items[index];
            let rect = slot(i);
            let a = u
                .interact(rect, Id::new(("card", index)), Sense::click_and_drag())
                .on_hover_cursor(CursorIcon::PointingHand);
            panel(
                u,
                rect,
                9,
                if a.hovered() || selected(&card.sight) {
                    225
                } else {
                    45
                },
            );
            u.painter().image(
                self.catalog[i].id(),
                r(rect.left() + 35., rect.top() + 8., 33., 33.),
                r(0., 0., 1., 1.),
                Color32::WHITE,
            );
            let title = card.label();
            text(
                u,
                rect.center().x,
                rect.top() + 55.,
                &clipped(&title, 12),
                7.,
                201,
                Align2::CENTER_CENTER,
            );
            target(u, &a);
            let standard = card.sight.is_standard();
            if star(u, rect, card.favorite) {
                if standard {
                    self.library.remove(index);
                } else {
                    self.library.toggle_star(index);
                }
                self.refresh_shelf(self.library_page);
                return;
            }
            if !comparing {
                let mut edit = false;
                let mut rename = false;
                let mut duplicate = false;
                let mut delete = false;
                a.context_menu(|ui| {
                    edit = ui.button("Открыть в редакторе").clicked();
                    if !standard {
                        rename = ui.button("Переименовать").clicked();
                    }
                    duplicate = ui.button("Дублировать").clicked();
                    if !standard {
                        delete = ui.button("Удалить из библиотеки").clicked();
                    }
                    if edit || rename || duplicate || delete {
                        ui.close_menu();
                    }
                });
                if edit {
                    self.edit_sight(card.sight.clone());
                    return;
                }
                if rename {
                    self.shelf.rename = Some((index, card.name.clone(), true));
                    self.ctx.request_repaint();
                    return;
                }
                if duplicate {
                    self.duplicate_card(card.sight.clone(), &title);
                    return;
                }
                if delete {
                    self.delete_sight(index);
                    return;
                }
                if a.dragged_by(PointerButton::Primary) || a.drag_stopped_by(PointerButton::Primary)
                {
                    moving = Some((i, index, a.drag_stopped_by(PointerButton::Primary)));
                }
            }
            if a.hint(format!("{title}\nПКМ — действия")).clicked() {
                self.choose_card(card.sight.clone(), title);
                return;
            }
        }
        if let Some((i, index, released)) = moving {
            if !released {
                ghost(u, &self.catalog[i]);
            }
            if let Some(pos) = u.input(|i| i.pointer.interact_pos()) {
                let target = if self.library_page > 0 && prev.contains(pos) {
                    Some((start - 1, prev))
                } else if self.library_page + 1 < pages && next.contains(pos) {
                    Some((start + 12, next))
                } else {
                    (0..self.catalog.len())
                        .find(|&j| slot(j).contains(pos))
                        .map(|j| (start + j, slot(j)))
                };
                if let Some((to, rect)) = target {
                    u.painter().rect_stroke(
                        rect,
                        0.,
                        (2., Color32::from_rgb(88, 215, 230)),
                        StrokeKind::Inside,
                    );
                    if released && to != start + i {
                        self.library.reorder(index, self.shelf.indices[to]);
                        self.refresh_shelf(to / 12);
                        return;
                    }
                }
            }
        }
        if pages > 1 {
            text(
                u,
                235.,
                521.,
                &format!("{} / {}", self.library_page + 1, pages),
                9.,
                155,
                Align2::CENTER_CENTER,
            );
            if self.library_page > 0 && button(u, prev, "НАЗАД", false) {
                self.open_library(self.library_page - 1);
            }
            if self.library_page + 1 < pages && button(u, next, "ДАЛЕЕ", false) {
                self.open_library(self.library_page + 1);
            }
        } else if total > 0 && !comparing {
            text(
                u,
                235.,
                522.,
                "Перетащите карточку  /  ПКМ для действий",
                8.,
                146,
                Align2::CENTER_CENTER,
            );
        }
    }
}
