use super::*;

// Degrees per count on the horizontal axis. Reference scales and units:
// https://kovaaks.com/webapp-backend/game-settings
// https://stalzone.wiki/sensitivity-converter
// https://github.com/p1nkmaanW/sens-converter/blob/main/src/games.ts
#[derive(Clone, Copy, Debug, PartialEq)]
enum Scale {
    Linear(f64),
    Affine(f64, f64),
    Fov(f64),
    Pubg,
    Zone,
    Custom,
}
use Scale::*;
const BF: Scale = Affine(0.0034377486, 0.011459162);
const SIEGE: Scale = Linear(0.018 / std::f64::consts::PI);
const ZOOMS: [f64; 14] = [
    1., 1.25, 1.5, 1.6, 1.8, 2., 2.4, 2.8, 3., 3.4, 3.5, 4., 6., 8.,
];
const GAMES: &[(&str, Scale, &str)] = &[
    ("STALZONE", Zone, "stalcraft сталкрафт сталзон"),
    ("Apex Legends", Linear(0.022), "апекс"),
    ("Battalion 1944", Linear(0.017501), ""),
    ("Battlefield 1", BF, "bf1"),
    (
        "Battlefield 6",
        Affine(0.0017362342283, 0.002314981532),
        "bf6",
    ),
    ("Battlefield Hardline", BF, "bfh"),
    ("Battlefield V", BF, "bf5 bfv"),
    ("Call of Duty: Black Ops 6", Linear(0.0066), "cod bo6"),
    (
        "Call of Duty: Modern Warfare III",
        Linear(0.0066),
        "cod mw3",
    ),
    ("Call of Duty: Warzone", Linear(0.0066), "cod варзон"),
    ("Counter-Strike 1.6", Linear(0.022), "cs16 кс"),
    ("Counter-Strike 2", Linear(0.022), "cs2 кс2 кс 2"),
    (
        "Counter-Strike: Global Offensive",
        Linear(0.022),
        "csgo cs:go ксго",
    ),
    ("Counter-Strike: Source", Linear(0.022), "css cs:s"),
    ("Deadlock", Linear(0.044), "дедлок"),
    ("Delta Force", Linear(0.03), ""),
    ("Destiny 2", Linear(0.0066), ""),
    ("Diabotical", Linear(1.0 / 60.0), ""),
    ("DOOM Eternal", Linear(0.022), ""),
    ("Escape from Tarkov", Linear(0.125), "eft тарков"),
    ("Fortnite", Linear(0.005555), "фортнайт"),
    ("FragPunk", Linear(0.05555), ""),
    ("Garry's Mod", Linear(0.022), "gmod"),
    (
        "Grand Theft Auto V",
        Affine(0.005446, 0.032809),
        "gta5 gta v гта",
    ),
    ("Gundam Evolution", Linear(0.0003888500001), ""),
    ("Half-Life 2", Linear(0.022), "hl2"),
    ("Halo Infinite", Linear(0.022222), ""),
    ("Hunt: Showdown", Linear(0.0429718162181364), "hunt 1896"),
    ("KovaaK's (Quake/Source)", Linear(0.022), "kovaaks"),
    ("Left 4 Dead 2", Linear(0.022), "l4d2"),
    ("Marvel Rivals", Linear(0.0175), ""),
    ("Overwatch 2", Linear(0.0066), "ow2 овервотч"),
    ("Paladins", Fov(0.000091176), ""),
    ("Portal 2", Linear(0.022), ""),
    ("PUBG: Battlegrounds", Pubg, "пабг"),
    ("Quake", Linear(0.022), ""),
    ("Quake II", Linear(0.022), "quake 2"),
    ("Quake III Arena", Linear(0.022), "quake 3"),
    ("Quake Champions", Linear(0.022), ""),
    ("Quake Live", Linear(0.022), ""),
    ("Rainbow Six Siege", SIEGE, "r6 r6s"),
    ("Reflex Arena", SIEGE, ""),
    ("Roblox", Linear(1.01061008), ""),
    ("Roblox Arsenal", Linear(0.375), ""),
    ("Rust", Linear(0.1125), "раст"),
    ("Splitgate", Fov(0.000104156), ""),
    ("Strinova", Linear(0.01388194363), ""),
    ("Team Fortress 2", Linear(0.022), "tf2"),
    ("THE FINALS", Linear(0.001), ""),
    ("Titanfall 2", Linear(0.022), ""),
    ("VALORANT", Linear(0.06996), "валорант"),
    (
        "360/cm",
        Custom,
        "замер manual custom cm/360 см/360 своя игра",
    ),
];
const MANUAL: usize = GAMES.len() - 1;
fn number(s: &str) -> Option<f64> {
    let s = s.trim();
    if !s
        .bytes()
        .all(|b| b.is_ascii_digit() || matches!(b, b',' | b'.'))
    {
        return None;
    }
    s.replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && *v >= 0.)
}
fn positive(s: &str) -> Option<f64> {
    number(s).filter(|v| *v > 0.)
}
#[derive(Clone)]
struct Side {
    game: usize,
    dpi: String,
    zoom: usize,
    fov: String,
}
impl Side {
    fn new(name: &str) -> Self {
        Self {
            game: GAMES.iter().position(|g| g.0 == name).unwrap(),
            dpi: "800".into(),
            zoom: 0,
            fov: "90".into(),
        }
    }
    fn scale(&self) -> Scale {
        GAMES[self.game].1
    }
    fn angle(&self) -> Option<f64> {
        positive(&self.fov).filter(|v| *v < 180.)
    }
    fn coefficients(&self) -> Option<(f64, f64)> {
        Some(match self.scale() {
            Linear(k) => (k, 0.),
            Zone => (1. / (150. * ZOOMS[self.zoom]), 0.),
            Affine(k, b) => (k, b),
            Fov(k) => (k * self.angle()?, 0.),
            _ => return None,
        })
    }
    fn increment(&self, sens: f64) -> Option<f64> {
        let v = if self.scale() == Pubg {
            if !(0.0..=100.).contains(&sens) {
                return None;
            }
            0.00005555 * self.angle()? * 10f64.powf(sens / 50.)
        } else {
            let (k, b) = self.coefficients()?;
            k * sens + b
        };
        (v > 0. && v.is_finite()).then_some(v)
    }
    fn inverse(&self, v: f64) -> Option<f64> {
        let sens = if self.scale() == Pubg {
            let s = 50. * (v / (0.00005555 * self.angle()?)).log10();
            if s > 100. + 1e-9 {
                return None;
            }
            s.min(100.)
        } else {
            let (k, b) = self.coefficients()?;
            (v - b) / k
        };
        (sens >= -1e-9 && sens.is_finite()).then_some(sens.max(0.))
    }
}
#[derive(Clone, Default)]
struct Picker {
    side: usize,
    query: String,
    page: usize,
    focus: bool,
}
#[derive(Clone, Copy, PartialEq)]
enum Method {
    Focal,
    Speed,
    Screen,
    Distance,
}
const ASPECTS: [(&str, f64); 4] = [
    ("16:9", 16. / 9.),
    ("16:10", 1.6),
    ("4:3", 4. / 3.),
    ("21:9", 21. / 9.),
];

#[derive(Clone)]
struct Calculator {
    sides: [Side; 2],
    sens: String,
    distance: String,
    reference_sens: String,
    reference_distance: String,
    picker: Option<Picker>,
    method: Method,
    vertical: String,
    percent: String,
    aspect: usize,
}
impl Default for Calculator {
    fn default() -> Self {
        Self {
            sides: [Side::new("Counter-Strike 2"), Side::new("STALZONE")],
            sens: "1.5".into(),
            distance: String::new(),
            reference_sens: String::new(),
            reference_distance: String::new(),
            picker: None,
            method: Method::Focal,
            vertical: "100".into(),
            percent: "0".into(),
            aspect: 0,
        }
    }
}
impl Calculator {
    fn cm(&self) -> Option<f64> {
        let src = &self.sides[0];
        if src.scale() == Custom {
            return positive(&self.distance);
        }
        Some(914.4 / (src.increment(number(&self.sens)?)? * positive(&src.dpi)?))
    }
    fn zone_pair(&self) -> bool {
        self.sides.iter().all(|s| s.scale() == Zone)
    }
    fn target_cm(&self) -> Option<f64> {
        let cm = self.cm()?;
        if !self.zone_pair() || self.method == Method::Distance {
            return Some(cm);
        }
        // Compare angular motion at the same point in each scope's field of view.
        let half = positive(&self.vertical).filter(|v| *v < 180.)?.to_radians() / 2.;
        let [a, b] = self.sides.each_ref().map(|s| half / ZOOMS[s.zoom]);
        let ratio = match self.method {
            Method::Focal => b.tan() / a.tan(),
            Method::Speed => (b * b.sin()) / (a * a.sin()),
            Method::Screen => {
                let p =
                    number(&self.percent).filter(|v| *v <= 100.)? / 100. * ASPECTS[self.aspect].1;
                if p == 0. {
                    b.tan() / a.tan()
                } else {
                    (p * b.tan()).atan() / (p * a.tan()).atan()
                }
            }
            Method::Distance => unreachable!(),
        };
        Some(cm / ratio).filter(|v| v.is_finite() && *v > 0.)
    }
    fn result(&self) -> Option<f64> {
        let cm = self.target_cm()?;
        let dest = &self.sides[1];
        if dest.scale() == Custom {
            return Some(
                positive(&self.reference_sens)? * positive(&self.reference_distance)? / cm,
            );
        }
        dest.inverse(914.4 / (positive(&dest.dpi)? * cm))
    }
}
fn decimal(v: f64) -> String {
    if v == 0. {
        return "0".into();
    }
    if !(0.000001..1e8).contains(&v) {
        return format!("{v:.5e}");
    }
    format!("{v:.6}")
        .trim_end_matches('0')
        .trim_end_matches('.')
        .into()
}
fn choices(query: &str) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    (0..GAMES.len())
        .filter(|&i| {
            query.is_empty()
                || GAMES[i].0.to_lowercase().contains(&query)
                || GAMES[i].2.contains(&query)
        })
        .collect()
}

fn pick(u: &mut Ui, c: &mut Calculator) {
    let p = c.picker.as_mut().unwrap();
    let mut close = u.input(|i| i.key_pressed(Key::Escape));
    close |= button(u, r(357., 132., 96., 26.), "НАЗАД", false);
    text(
        u,
        17.,
        145.,
        if p.side == 0 {
            "ИСХОДНАЯ ИГРА"
        } else {
            "ЦЕЛЕВАЯ ИГРА"
        },
        12.,
        240,
        Align2::LEFT_CENTER,
    );
    let search = r(17., 170., 436., 35.);
    panel(u, search, 15, 76);
    let edit = u.put(
        search.shrink2(vec2(9., 6.)),
        TextEdit::singleline(&mut p.query)
            .id_salt("game-search")
            .char_limit(38)
            .hint_text("Поиск игры...")
            .frame(false),
    );
    if p.focus {
        edit.request_focus();
        p.focus = false
    }
    if edit.changed() {
        p.page = 0;
    }
    let ids = choices(&p.query);
    const ROWS: usize = 9;
    let pages = ids.len().div_ceil(ROWS).max(1);
    let wheel = u.input(|i| i.raw_scroll_delta.y);
    if button(u, r(339., 545., 49., 28.), "<", false) || wheel > 0. {
        p.page = p.page.saturating_sub(1)
    }
    if button(u, r(404., 545., 49., 28.), ">", false) || wheel < 0. {
        p.page += 1
    }
    p.page = p.page.min(pages - 1);
    let seq = ids.iter().skip(p.page * ROWS).take(ROWS);
    let mut pick = None;
    if ids.is_empty() {
        label(u, 17., 236., "ИГРА НЕ НАЙДЕНА");
        if button(u, r(17., 260., 436., 32.), GAMES[MANUAL].0, false) {
            pick = Some(MANUAL)
        }
    }
    for (i, &id) in seq.enumerate() {
        let y = 214. + i as f32 * 35.;
        let area = r(17., y, 436., 32.);
        let a = click(u, area);
        let selected = c.sides[p.side].game == id;
        panel(
            u,
            area,
            if a.hovered() { 35 } else { 16 },
            if selected { 180 } else { 40 },
        );
        if selected {
            u.painter().rect_filled(r(17., y, 3., 32.), 0., accent(u));
        }
        text(
            u,
            29.,
            y + 16.,
            GAMES[id].0,
            9.,
            if selected { 255 } else { 211 },
            Align2::LEFT_CENTER,
        );
        let tag = match GAMES[id].1 {
            Zone => "1X - 8X",
            Pubg | Fov(_) => "FOV",
            Custom => "ЗАМЕР",
            _ => ">",
        };
        text(u, 440., y + 16., tag, 7., 160, Align2::RIGHT_CENTER);
        if a.clicked() || i == 0 && !close && u.input(|i| i.key_pressed(Key::Enter)) {
            pick = Some(id);
        }
    }
    label(
        u,
        17.,
        559.,
        &format!(
            "СТРАНИЦА {} / {}   ·   ИГРЫ {}",
            p.page + 1,
            pages,
            ids.iter().filter(|&&i| i != MANUAL).count()
        ),
    );
    if let Some(id) = pick {
        c.sides[p.side].game = id;
        close = true
    }
    if close {
        edit.surrender_focus();
        c.picker = None;
        u.ctx().request_repaint()
    }
}
fn field(u: &mut Ui, x: f32, y: f32, title: &str, value: &mut String) {
    input(u, x, y, 201., title, value);
}
fn input(u: &mut Ui, x: f32, y: f32, width: f32, title: &str, value: &mut String) {
    label(u, x, y, title);
    let rect = r(x, y + 12., width, 31.);
    panel(u, rect, 9, 50);
    let response = u.put(
        rect.shrink2(vec2(7., 5.)),
        TextEdit::singleline(value)
            .id_salt(("sens", title, y as i32))
            .char_limit(12)
            .frame(false)
            .font(FontId::new(11., FontFamily::Name("pixel".into()))),
    );
    if response.has_focus() || number(value).is_none() {
        let color = if response.has_focus() {
            accent(u)
        } else {
            ACCENTS[4]
        };
        u.painter()
            .rect_stroke(rect, 0., (1., color), StrokeKind::Inside);
    }
}

fn draw_side(u: &mut Ui, c: &mut Calculator, i: usize) {
    let y = 163. + 157. * i as f32;
    let s = &mut c.sides[i];
    let mode = s.scale();
    panel(u, r(17., y, 436., 148.), 15, 45);
    text(
        u,
        29.,
        y + 18.,
        if i == 0 {
            "01 / ИСХОДНАЯ ИГРА"
        } else {
            "02 / ЦЕЛЕВАЯ ИГРА"
        },
        12.,
        230,
        Align2::LEFT_CENTER,
    );
    let select = r(29., y + 33., 412., 31.);
    let a = click(u, select).hint(match GAMES[s.game].0 {
        "STALZONE" => "По STALZONE Wiki. Выберите кратность прицела.",
        "Escape from Tarkov" => "Базовое значение. Экипировка может менять скорость поворота.",
        "360/cm" => "Замерьте путь мыши за полный оборот без ускорения. Нужна линейная шкала.",
        _ => "Выбрать игру или найти по названию",
    });
    panel(u, select, 9, if a.hovered() { 165 } else { 60 });
    text(
        u,
        40.,
        y + 49.,
        GAMES[s.game].0,
        9.,
        235,
        Align2::LEFT_CENTER,
    );
    text(u, 428., y + 49., ">", 9., 170, Align2::RIGHT_CENTER);
    if a.clicked() {
        c.picker = Some(Picker {
            side: i,
            focus: true,
            ..Default::default()
        });
        u.ctx().request_repaint()
    }
    let dy = y + 83.;
    if mode == Custom {
        if i == 0 {
            field(u, 29., dy, "СМ ЗА ОБОРОТ", &mut c.distance)
        } else {
            field(u, 29., dy, "ТЕКУЩАЯ СЕНСА", &mut c.reference_sens);
            field(
                u,
                240.,
                dy,
                "СМ ЗА ОБОРОТ ПРИ НЕЙ",
                &mut c.reference_distance,
            )
        }
        return;
    }
    let extra = matches!(mode, Zone | Fov(_) | Pubg);
    let (stride, width) = if extra && i == 0 {
        (141., 130.)
    } else {
        (211., 201.)
    };
    input(u, 29., dy, width, "DPI МЫШИ", &mut s.dpi);
    if i == 0 {
        let title = if GAMES[s.game].0 == "Fortnite" {
            "СЕНСА X, %"
        } else {
            "СЕНСА"
        };
        input(u, 29. + stride, dy, width, title, &mut c.sens);
    }
    if extra {
        let x = if i == 0 { 311. } else { 240. };
        if mode == Zone {
            dropdown(
                u,
                x,
                dy,
                width,
                "КРАТНОСТЬ",
                &mut s.zoom,
                &ZOOMS.map(|z| format!("{z}x")),
            );
        } else {
            input(u, x, dy, width, "FOV", &mut s.fov)
        }
    }
}

fn dropdown(
    u: &mut Ui,
    x: f32,
    y: f32,
    width: f32,
    title: &str,
    selected: &mut usize,
    items: &[impl AsRef<str>],
) {
    label(u, x, y, title);
    u.scope_builder(UiBuilder::new().max_rect(r(x, y + 12., width, 31.)), |ui| {
        ui.spacing_mut().interact_size.y = 30.;
        ui.spacing_mut().combo_width = width;
        ui.visuals_mut().widgets.inactive.weak_bg_fill = g(9);
        ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::new(1_f32, g(50));
        ComboBox::from_id_salt((title, y as i32))
            .width(width)
            .height(208.)
            .selected_text(items[*selected].as_ref())
            .show_ui(ui, |ui| {
                ui.spacing_mut().interact_size.y = 24.;
                for (i, v) in items.iter().enumerate() {
                    ui.selectable_value(selected, i, v.as_ref());
                }
            });
    });
}
const EXTRA: f32 = 66.;
pub(super) fn height(ctx: &Context) -> f32 {
    let pair = ctx.data(|d| {
        d.get_temp::<Calculator>(Id::new("sightx-sensitivity"))
            .is_some_and(|c| c.zone_pair())
    });
    if pair {
        641. + EXTRA
    } else {
        641.
    }
}
fn zone_controls(u: &mut Ui, c: &mut Calculator) {
    panel(u, r(17., 477., 436., EXTRA - 9.), 15, 45);
    let mut method = c.method as usize;
    dropdown(
        u,
        29.,
        487.,
        155.,
        "МЕТОД",
        &mut method,
        &[
            "По фокусу",
            "Скорость обзора",
            "Зона экрана",
            "См за оборот",
        ],
    );
    c.method = [
        Method::Focal,
        Method::Speed,
        Method::Screen,
        Method::Distance,
    ][method];
    if c.method != Method::Distance {
        input(u, 194., 487., 66., "FOV", &mut c.vertical);
    }
    if c.method == Method::Screen {
        input(u, 270., 487., 63., "ЗОНА %", &mut c.percent);
        dropdown(
            u,
            343.,
            487.,
            98.,
            "ЭКРАН",
            &mut c.aspect,
            &ASPECTS.map(|a| a.0),
        );
    }
}

pub(super) fn draw(u: &mut Ui, status: &mut &'static str) {
    let id = Id::new("sightx-sensitivity");
    let mut c = u
        .ctx()
        .data(|d| d.get_temp::<Calculator>(id))
        .unwrap_or_default();
    if c.picker.is_some() {
        pick(u, &mut c);
        u.ctx().data_mut(|d| d.insert_temp(id, c));
        return;
    }
    if button(u, r(361., 130., 92., 24.), "СБРОС", false) {
        c = Calculator::default();
        *status = "ГОТОВО";
    }
    text(
        u,
        17.,
        142.,
        "КАЛЬКУЛЯТОР ЧУВСТВИТЕЛЬНОСТИ",
        12.,
        255,
        Align2::LEFT_CENTER,
    );
    draw_side(u, &mut c, 0);
    draw_side(u, &mut c, 1);
    let offset = if c.zone_pair() {
        zone_controls(u, &mut c);
        EXTRA
    } else {
        0.
    };
    panel(u, r(17., offset + 477., 436., 96.), 20, 62);
    label(
        u,
        29.,
        offset + 496.,
        if c.zone_pair() {
            "НОВЫЕ СМ ЗА ОБОРОТ"
        } else {
            "СМ ЗА ОБОРОТ"
        },
    );
    label(u, 240., offset + 496., "НОВАЯ ЧУВСТВИТЕЛЬНОСТЬ");
    let result = c.result().map(decimal);
    let distance = c.target_cm().map(decimal);
    for (x, value) in [(29., &distance), (240., &result)] {
        text(
            u,
            x,
            offset + 521.,
            value.as_deref().unwrap_or("---"),
            13.,
            255,
            Align2::LEFT_CENTER,
        );
    }
    if let Some(value) = result {
        if button(
            u,
            r(240., offset + 539., 201., 24.),
            "КОПИРОВАТЬ ЧИСЛО",
            false,
        ) {
            *status = if crate::share::copy_text(&value).is_some() {
                "ЧИСЛО СКОПИРОВАНО"
            } else {
                "БУФЕР ОБМЕНА НЕДОСТУПЕН"
            };
        }
    } else {
        label(u, 29., offset + 551., "ПРОВЕРЬТЕ ЗНАЧЕНИЯ И ДИАПАЗОН ИГРЫ");
    }
    u.ctx().data_mut(|d| d.insert_temp(id, c));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversion_preserves_physical_turn() {
        let mut c = Calculator::default();
        assert!((c.cm().unwrap() - 34.636363636).abs() < 1e-8);
        c.sides[1] = Side::new("VALORANT");
        assert_eq!(decimal(c.result().unwrap()), "0.471698");
        c.sides[1] = Side::new("Counter-Strike 2");
        c.sides[1].dpi = "1600".into();
        assert_eq!(decimal(c.result().unwrap()), "0.75");
    }

    #[test]
    fn calibration_requires_positive_measurements() {
        let mut c = Calculator {
            sides: [Side::new("360/cm"), Side::new("360/cm")],
            ..Calculator::default()
        };
        assert_eq!(c.result(), None);
        c.distance = "40".into();
        c.reference_sens = "1,5".into();
        c.reference_distance = "20".into();
        assert_eq!(c.result(), Some(0.75));
        for s in ["0", "-2", "NaN", "inf", "1.2,3", "1e9", ""] {
            assert_eq!(positive(s), None);
        }
    }
    #[test]
    fn all_scales_round_trip_at_multiple_dpi() {
        assert!(MANUAL >= 50);
        for (name, scale, _) in &GAMES[..MANUAL] {
            for dpi in [400., 800., 1600.] {
                let mut s = Side::new(name);
                s.dpi = dpi.to_string();
                let mut c = Calculator {
                    sides: [s.clone(), s],
                    ..Calculator::default()
                };
                for sens in [0.5, 1., 10., 50.] {
                    c.sens = sens.to_string();
                    assert!(
                        (c.result().unwrap() - sens).abs() < 1e-8,
                        "{name} {scale:?}"
                    );
                }
            }
        }
    }
    #[test]
    fn wiki_scopes_and_dpi() {
        let mut c = Calculator {
            sides: [Side::new("STALZONE"), Side::new("STALZONE")],
            sens: "2,55".into(),
            ..Default::default()
        };
        for s in &mut c.sides {
            s.dpi = "1600".into();
        }
        for (i, sens, cm) in [(5, 1.996, 85.92), (11, 1.897, 180.72), (13, 1.875, 365.82)] {
            c.sides[1].zoom = i;
            assert!((c.result().unwrap() - sens).abs() < 0.0005);
            assert!((c.target_cm().unwrap() - cm).abs() < 0.005);
        }
        c.sides[0].zoom = 13;
        c.sides[1].zoom = 0;
        c.vertical = "90".into();
        c.sens = "3".into();
        for (method, p, expected) in [
            (Method::Speed, "0", 21.642),
            (Method::Screen, "0", 3.807),
            (Method::Screen, "56", 3.005),
            (Method::Screen, "100", 2.290),
        ] {
            c.method = method;
            c.percent = p.into();
            assert!((c.result().unwrap() - expected).abs() < 0.0005);
        }
        c.sides[1].dpi = "800".into();
        assert!((c.result().unwrap() - 4.58).abs() < 0.001);
        c.percent = "101".into();
        assert_eq!(c.result(), None);
        c.vertical = "180".into();
        c.method = Method::Focal;
        assert_eq!(c.result(), None);
        c.sides[0] = Side::new("Counter-Strike: Global Offensive");
        c.sens = "0.944628".into();
        assert!((c.target_cm().unwrap() - 55.).abs() < 0.00001);
    }
    #[test]
    fn zone_distances_and_search() {
        let mut c = Calculator::default();
        c.sides[0] = Side::new("STALZONE");
        c.sides[0].dpi = "1600".into();
        c.sens = "2,55".into();
        assert!((c.cm().unwrap() - 33.61764705882353).abs() < 1e-8);
        c.method = Method::Distance;
        for (z, zoom) in ZOOMS.iter().enumerate() {
            c.sides[1].zoom = z;
            assert!((c.result().unwrap() - 5.1 * zoom).abs() < 1e-8);
            c.sides[0].zoom = z;
            assert!((c.cm().unwrap() - 33.61764705882353 * zoom).abs() < 1e-8);
            c.sides[0].zoom = 0;
        }
        assert_eq!(choices("360/cm"), vec![MANUAL]);
        assert_eq!(choices("cm/360"), vec![MANUAL]);
        assert_eq!(choices("сталкрафт"), vec![0]);
        assert_eq!(choices("CS2"), vec![Side::new("Counter-Strike 2").game]);
    }
    #[test]
    fn special_scales_and_bounds() {
        let mut s = Side::new("PUBG: Battlegrounds");
        assert!((s.increment(50.).unwrap() - 0.049995).abs() < 1e-8);
        assert_eq!(s.increment(101.), None);
        s.fov = "0".into();
        assert_eq!(s.increment(50.), None);
        assert_eq!(Side::new("Battlefield 6").inverse(0.001), None);
        assert!((Side::new("Battlefield V").increment(10.).unwrap() - 0.045836648).abs() < 1e-9);
    }

    #[test]
    fn search_both_sides_and_scope() {
        let ctx = Context::default();
        ctx.set_fonts(Studio::editor_fonts());
        let mut status = "ГОТОВО";
        let mut run = |events: Vec<Event>| {
            let out = ctx.run(
                RawInput {
                    screen_rect: Some(r(0., 0., 470., 641.)),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default()
                        .frame(Frame::NONE)
                        .show(ctx, |u| draw(u, &mut status));
                },
            );
            assert!(!out.shapes.is_empty());
            ctx.data(|d| {
                d.get_temp::<Calculator>(Id::new("sightx-sensitivity"))
                    .unwrap()
            })
        };
        let click = |x, y| {
            let pos = pos2(x, y);
            let ev = |pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            vec![Event::PointerMoved(pos), ev(true), ev(false)]
        };
        run(vec![]);
        run(click(123., 210.));
        assert!(run(vec![]).picker.is_some());
        run(click(418., 558.));
        assert_eq!(run(vec![]).picker.unwrap().page, 1);
        run(click(67., 185.));
        run(vec![Event::Text("стал".into())]);
        assert_eq!(run(vec![]).picker.unwrap().query, "стал");
        let c = run(click(90., 228.));
        assert_eq!(c.sides[0].scale(), Zone);
        run(vec![]);
        run(click(113., 366.));
        run(vec![]);
        run(vec![Event::Text("rust".into())]);
        let c = run(click(90., 228.));
        assert_eq!(GAMES[c.sides[1].game].0, "Rust");
        run(vec![]);
        run(click(375., 270.));
        for _ in 0..4 {
            run(vec![]);
        }
        run(click(370., 335.));
        assert_eq!(run(vec![]).sides[0].zoom, 1);
        run(click(123., 210.));
        run(vec![]);
        run(vec![Event::Text("missing-game".into())]);
        assert_eq!(run(click(105., 275.)).sides[0].scale(), Custom);
    }
}
