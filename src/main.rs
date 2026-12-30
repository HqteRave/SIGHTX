#![windows_subsystem = "windows"]
mod desktop;
mod editor;
mod files;
mod gpu;
mod hotkey;
mod instance;
mod library;
mod model;
mod motion;
mod overlay;
mod paint;
mod picker;
mod share;
mod startup;
mod tray;
mod ui;
mod updates;
mod worker;
use egui::*;
use model::Config;
use std::{fs, path::PathBuf, sync::mpsc::Receiver};
use worker::{Cmd, Notice, Worker};
const LAB: bool = cfg!(feature = "lab");
struct Studio {
    ctx: Context,
    c: Config,
    worker: Worker,
    screens: Vec<overlay::Display>,
    path: PathBuf,
    page: usize,
    height: f32,
    status: &'static str,
    dirty: bool,
    preserve_session: bool,
    autostart: bool,
    listening: Option<usize>,
    save_at: Option<std::time::Instant>,
    draft: editor::Sketches,
    board_tex: Option<TextureHandle>,
    show_center: bool,
    scene: Option<TextureId>,
    updates: updates::Updates,
    palette: Option<ui::Palette>,
    preview: TextureHandle,
    light: TextureHandle,
    logo: motion::Motion,
    fx: ui::Effects,
    icons: Vec<TextureHandle>,
    library: library::Library,
    library_page: usize,
    shelf: ui::Shelf,
    catalog: Vec<TextureHandle>,
    standards: Vec<TextureHandle>,
    pending: Option<Receiver<Option<model::Sight>>>,
    fonts_parked: bool,
    smoke: usize,
}
impl Studio {
    fn editor_fonts() -> FontDefinitions {
        let mut fonts = FontDefinitions::default();
        let pixel = FontFamily::Name("pixel".into());
        fonts.font_data.insert(
            "pixel".into(),
            FontData::from_static(include_bytes!("../assets/pressstart2p.ttf")).into(),
        );
        fonts.families.insert(pixel.clone(), vec!["pixel".into()]);
        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            fonts
                .families
                .entry(family)
                .or_default()
                .insert(0, "pixel".into());
        }
        fonts
    }
    fn new(ctx: Context, path: PathBuf, smoke: bool) -> Self {
        let pixel = FontFamily::Name("pixel".into());
        // Populate the atlas only with glyphs actually used by this profile.
        ctx.options_mut(|o| o.preload_font_glyphs = false);
        ctx.set_fonts(Self::editor_fonts());
        ctx.style_mut(|style| {
            for (kind, font) in &mut style.text_styles {
                *font = FontId::new(
                    match kind {
                        TextStyle::Heading => 11.,
                        TextStyle::Small => 7.,
                        _ => 9.,
                    },
                    pixel.clone(),
                );
            }
        });
        if let Some(size) = ctx.input(|i| i.viewport().monitor_size) {
            let zoom = ((size.y - 64.) / 724.).clamp(0.55, 1.);
            if zoom < 1. {
                ctx.set_zoom_factor(zoom)
            }
        }
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        let mut status = "ГОТОВО";
        let mut preserve_session = false;
        let mut c = if path.try_exists().unwrap_or(true) {
            files::read(&path).unwrap_or_else(|_| {
                preserve_session = true;
                status = "ОШИБКА ЧТЕНИЯ НАСТРОЕК";
                Config::default()
            })
        } else {
            Config::default()
        };
        // A manual hide is temporary. Every new session starts with the sight visible.
        c.visible = true;
        let icons = ui::icons(&ctx, &c);
        let mut library = library::Library::load(path.with_file_name("library.json"));
        for s in c.recent.iter().rev() {
            library.remember(s);
        }
        if library.recovered {
            status = "БИБЛИОТЕКА ВОССТАНОВЛЕНА ИЗ КОПИИ";
        }
        if !smoke && library.flush().is_err() {
            status = "ОШИБКА БИБЛИОТЕКИ"
        }
        let standards = Vec::new();
        let autostart = startup::enabled(!smoke).unwrap_or_else(|_| {
            status = "ОШИБКА АВТОЗАПУСКА";
            false
        });
        let mut updates = updates::Updates::default();
        if !smoke && !cfg!(test) {
            updates.start(ctx.clone());
        }
        Self {
            updates,
            scene: None,
            worker: Worker::start(ctx.clone(), c.clone()),
            screens: overlay::displays(),
            save_at: None,
            draft: editor::Sketches::new(if matches!(c.preset.as_str(), "custom" | "matrix") {
                editor::Draft::open(c.sight.clone())
            } else {
                editor::Draft::blank()
            }),
            board_tex: None,
            show_center: true,
            logo: motion::Motion::default(),
            fx: Default::default(),
            light: ui::status_light(&ctx),
            palette: None,
            preview: ui::texture(&ctx, &c),
            c,
            ctx,
            path,
            page: 0,
            height: 0.,
            status,
            dirty: false,
            preserve_session,
            autostart,
            listening: None,

            icons,
            library,
            library_page: 0,
            shelf: ui::Shelf::default(),
            catalog: Vec::new(),
            standards,
            pending: None,
            fonts_parked: false,
            smoke: smoke as usize,
        }
    }
    fn screen(&self) -> usize {
        self.screens
            .iter()
            .position(|d| d.name == self.c.display)
            .unwrap_or(0)
    }
    fn refresh_preview(&mut self) {
        self.palette = None;
        self.fx.edge_color = false;
        self.preview
            .set(ui::preview_image(&self.c.sight), TextureOptions::NEAREST);
    }
    fn changed(&mut self) {
        self.refresh_preview();
        self.worker.update(&self.c);
        self.schedule_save();
        self.status = "ГОТОВО";
        self.ctx.request_repaint()
    }
    fn schedule_save(&mut self) {
        self.dirty = true;
        let wait = std::time::Duration::from_millis(450);
        self.save_at = Some(std::time::Instant::now() + wait);
        self.ctx.request_repaint_after(wait);
    }
    fn save(&mut self) {
        self.save_at = None;
        // The open catalog must keep its order while a context menu is active.
        if self.page != 4 {
            self.library.remember(&self.c.sight);
        }
        // Preserve the original profile before replacing unreadable settings.
        if self.preserve_session {
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            if fs::copy(
                &self.path,
                self.path.with_extension(format!("corrupt-{stamp}.json")),
            )
            .is_ok()
            {
                self.preserve_session = false;
            }
        }
        let settings_ok = !self.preserve_session && files::save(&self.path, &self.c).is_ok();
        if self.library.flush().is_ok() && settings_ok {
            self.dirty = false
        } else {
            self.status = "ОШИБКА ЗАПИСИ"
        }
    }
    fn install_update(
        &mut self,
        package: updates::Package,
    ) -> Result<updates::Restart, &'static str> {
        if self.pending.is_some() || self.preserve_session || self.library.blocked {
            return Err("ПРОВЕРЬТЕ СОХРАНЕНИЕ");
        }
        self.dirty = true;
        self.save();
        if self.dirty {
            return Err("ОШИБКА СОХРАНЕНИЯ");
        }
        for draft in &self.draft.entries {
            if let Some(mut drawing) = draft.result(&self.c.sight) {
                if draft.source.as_ref() == Some(&drawing) || drawing.is_standard() {
                    continue;
                }
                drawing.copy_id = 0;
                if self.library.items.iter().any(|item| {
                    let mut saved = item.sight.clone();
                    saved.copy_id = 0;
                    saved == drawing
                }) {
                    continue;
                }
                if !drawing.valid() {
                    return Err("ПРОВЕРЬТЕ ЭСКИЗ");
                }
                self.library.duplicate(drawing, "эскиза");
            }
        }
        self.library.flush().map_err(|_| "ОШИБКА СОХРАНЕНИЯ")?;
        package.install()
    }
    fn delete_sight(&mut self, index: usize) {
        let removed = self.library.remove(index);
        self.c.recent.retain(|s| !s.same_design(&removed));
        if self.c.sight.same_design(&removed) {
            self.c.sight = self
                .c
                .recent
                .first()
                .cloned()
                .unwrap_or_else(|| model::Sight::standard(0));
        }
        self.icons = ui::icons(&self.ctx, &self.c);
        self.changed();
        self.open_library(self.library_page);
        self.status = "ПРИЦЕЛ УДАЛЁН";
        self.save();
    }
    fn open_library(&mut self, index: usize) {
        self.listen(None);
        if self.page != 4 {
            self.library.remember(&self.c.sight);
            self.shelf.reset_tools();
        }
        self.shelf.indices = self
            .library
            .items
            .iter()
            .enumerate()
            .filter(|(_, card)| {
                if self.shelf.favorites {
                    card.favorite
                } else {
                    !card.sight.is_standard()
                }
            })
            .map(|(i, _)| i)
            .collect();
        let index = index.min(self.shelf.indices.len().saturating_sub(1) / 12);
        self.library_page = index;
        self.catalog = self
            .shelf
            .indices
            .iter()
            .skip(index * 12)
            .take(12)
            .enumerate()
            .map(|(i, &index)| ui::thumbnail(&self.ctx, &self.library.items[index].sight, i))
            .collect();
        if self.standards.is_empty() {
            self.standards = (0..6)
                .map(|i| ui::thumbnail(&self.ctx, &model::Sight::standard(i), i))
                .collect();
        }
        self.page = 4;
        self.ctx.request_repaint();
    }
    fn use_sight(&mut self, sight: model::Sight) {
        if matches!(sight.preset.as_str(), "custom" | "matrix") {
            self.draft.open(sight.clone());
        }
        self.apply_sight(sight);
    }
    fn apply_sight(&mut self, sight: model::Sight) {
        self.listen(None);
        self.library.remember(&self.c.sight);
        self.c.sight = sight;
        self.c.visible = true;
        self.library.remember(&self.c.sight);
        self.activate();
        self.status = "ПРИЦЕЛ ПРИМЕНЁН";

        self.page = 0;
    }
    fn edit_sight(&mut self, sight: model::Sight) {
        self.draft.open(sight);
        self.listen(None);
        self.page = 1;
        self.status = "ОТКРЫТО В РЕДАКТОРЕ";
        self.ctx.request_repaint();
    }
    fn apply_grid(&mut self) {
        let Some(next) = self.draft.result(&self.c.sight) else {
            self.status = "СЕТКА ПУСТА";
            return;
        };
        self.apply_sight(next);
    }
    fn activate(&mut self) {
        self.c.remember();
        self.icons = ui::icons(&self.ctx, &self.c);
        self.changed();
    }
    fn assign_key(&mut self, k: i32) {
        if let Some(i) = self.listening {
            if k == hotkey::ESC {
                self.listen(None);
                self.status = "ОТМЕНЕНО"
            } else {
                let mut next = self.c.clone();
                next.keys[i] = k;
                if next.valid() {
                    self.c = next;
                    self.changed();
                    self.listen(None);
                    self.status = if self.c.enabled[i] {
                        "НАЗНАЧЕНО"
                    } else {
                        "НАЗНАЧЕНО / ВКЛЮЧИТЕ ФЛАЖОК"
                    }
                } else {
                    self.status = "ЗАНЯТО / ВЫБЕРИТЕ ДРУГОЕ"
                }
            }
        }
    }
    fn listen(&mut self, target: Option<usize>) {
        self.listening = target;
        let _ = self.worker.tx.send(Cmd::Listen(target.is_some()));
    }
}
impl Drop for Studio {
    fn drop(&mut self) {
        if self.dirty && self.smoke == 0 {
            self.save()
        }
    }
}
impl Studio {
    fn update(&mut self, ctx: &Context, visible: bool) {
        if self.listening.is_some() && !ctx.input(|i| i.focused) {
            self.listen(None)
        }
        self.updates.poll();
        while let Ok(note) = self.worker.rx.try_recv() {
            match note {
                #[cfg(test)]
                Notice::Pixels(..) => (),
                // Ignore toggle events queued before the shortcut was disabled.
                Notice::Visible(_) if !self.c.enabled[0] => continue,
                Notice::Visible(on) => {
                    self.c.visible = on;
                    self.schedule_save();
                    self.status = if on {
                        "ПРИЦЕЛ ВКЛЮЧЁН"
                    } else {
                        "ПРИЦЕЛ ВЫКЛЮЧЕН"
                    }
                }
                Notice::Preset => {
                    if self.c.cycle() {
                        self.icons = ui::icons(&self.ctx, &self.c);
                        self.refresh_preview();
                        self.schedule_save();
                        self.status = "ПРИЦЕЛ ИЗМЕНЁН"
                    }
                }
                Notice::Screens(v) => self.screens = v,
                Notice::Error => self.status = "ОШИБКА ОВЕРЛЕЯ",
                Notice::Key(k) => self.assign_key(k),
            }
        }
        if let Some(path) = ctx.input(|i| {
            i.raw
                .dropped_files
                .first()
                .filter(|_| matches!(self.page, 0 | 3))
                .and_then(|f| f.path.clone())
        }) {
            self.import(path)
        }
        if let Some(Ok(data)) = self.pending.as_ref().map(|rx| rx.try_recv()) {
            self.pending = None;
            if let Some(data) = data {
                self.use_sight(data);
                self.status = "PNG ДОБАВЛЕН"
            } else {
                self.status = "НЕВЕРНЫЙ ФАЙЛ PNG"
            }
        }
        if self.smoke == 0 {
            if let Some(deadline) = self.save_at {
                if std::time::Instant::now() >= deadline {
                    self.save()
                } else {
                    ctx.request_repaint_after(
                        deadline.saturating_duration_since(std::time::Instant::now()),
                    )
                }
            }
        }
        // Drain worker messages and save timers even when the editor is hidden.
        if !visible && self.smoke == 0 {
            self.logo = motion::Motion::default();
            self.scene = None;
            self.board_tex = None;
            return;
        }
        CentralPanel::default()
            .frame(Frame::NONE.fill(Color32::BLACK))
            .show(ctx, |u| self.draw(u));
        if self.smoke > 0 && std::env::args().any(|s| s == "--measure") {
            if self.smoke == 1 {
                let ctx = ctx.clone();
                std::thread::spawn(move || {
                    for _ in 0..2 {
                        std::thread::sleep(std::time::Duration::from_millis(3500));
                        ctx.request_repaint();
                    }
                });
            }
            self.smoke += 1;
            let elapsed = ctx.input(|i| i.time);
            if elapsed >= 7. {
                let _ = fs::write(
                    self.path.with_file_name("frames.txt"),
                    format!("{} frames, {} s", self.smoke - 1, elapsed),
                );
                ctx.send_viewport_cmd(ViewportCommand::Close);
            } else if elapsed >= 3.5 && self.c.visible {
                self.c.visible = false;
                self.changed()
            }
            return;
        }
        if self.smoke > 0 {
            if self.smoke % 5 == 3 {
                ctx.send_viewport_cmd(ViewportCommand::Screenshot(Default::default()));
            }
            if let Some(img) = ctx.input(|input| {
                input.events.iter().find_map(|e| {
                    if let Event::Screenshot { image, .. } = e {
                        Some(image.clone())
                    } else {
                        None
                    }
                })
            }) {
                let pixels: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_array()).collect();
                let _ = image::save_buffer(
                    self.path.with_file_name(format!("page{}.png", self.page)),
                    &pixels,
                    img.width() as u32,
                    img.height() as u32,
                    image::ColorType::Rgba8,
                );
            }
            if self.smoke % 5 == 0 {
                let _ = fs::write(
                    self.path.with_extension(format!("tab{}", self.page)),
                    format!(
                        "{} {:?} displays={} startup={}",
                        self.status,
                        ctx.screen_rect(),
                        self.screens.len(),
                        self.autostart
                    ),
                );
                if self.page == 3 {
                    self.page = 5;
                } else if self.page == 5 {
                    self.open_library(0)
                } else if self.page == 4 {
                    ctx.send_viewport_cmd(ViewportCommand::Close)
                } else {
                    self.page += 1
                }
            }
            self.smoke += 1;
            ctx.request_repaint_after(std::time::Duration::from_millis(60));
        }
    }
}
fn local_storage() -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::UI::Shell::{SHGetFolderPathW, CSIDL_LOCAL_APPDATA};
    if let Some(path) = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
    {
        return Some(path);
    }
    // Never silently store the user's only profile in a temporary directory.
    let mut buf = [0u16; 260];
    let result = unsafe {
        SHGetFolderPathW(
            std::ptr::null_mut(),
            CSIDL_LOCAL_APPDATA as i32,
            std::ptr::null_mut(),
            0,
            buf.as_mut_ptr(),
        )
    };
    let len = buf.iter().position(|&c| c == 0)?;
    (result == 0 && len > 0).then(|| PathBuf::from(std::ffi::OsString::from_wide(&buf[..len])))
}
fn main() {
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new(picker::FLAG)) {
        if picker::run().is_err() {
            std::process::exit(1);
        }
        return;
    }
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new(updates::QUERY)) {
        updates::run_query();
        return;
    }
    let smoke = std::env::args().any(|a| a == "--smoke" || a == "--measure");
    let dir = local_storage()
        .expect("Local AppData unavailable")
        .join(if LAB { "SIGHTX-Lab" } else { "SIGHTX" })
        .join(if smoke { "test-data" } else { "" });
    fs::create_dir_all(&dir).unwrap();
    let session = dir.join("session.json");
    let _instance = if smoke {
        None
    } else {
        match instance::claim(startup::login_launch(false)) {
            Ok(Some(guard)) => Some(guard),
            Ok(None) => return,
            Err(e) => {
                let _ = fs::write(dir.join("errors.log"), e.to_string());
                return;
            }
        }
    };
    if !smoke && !LAB && !session.exists() {
        if let Some(old) = std::env::current_exe().ok().and_then(|p| {
            let dir = p.parent()?;
            let local = dir.join("data/session.json");
            if local.exists() {
                return Some(local);
            }
            if dir.file_name()? == "dist" && dir.parent()?.join("SIGHTX.exe").is_file() {
                return Some(dir.parent()?.join("data/session.json"));
            }
            None
        }) {
            if let Ok(previous) = files::read(&old) {
                let _ = files::save(&session, &previous);
            }
        }
    }
    let log = dir.join("errors.log");
    let panic_log = log.clone();
    std::panic::set_hook(Box::new(move |e| {
        let _ = fs::write(&panic_log, e.to_string());
    }));
    let result = desktop::run(session, smoke);
    drop(_instance);
    match result {
        Ok(Some(restart)) => {
            if let Err(e) = restart.launch() {
                let _ = fs::write(log, e.to_string());
            }
        }
        Ok(None) => {}
        Err(e) => {
            let _ = fs::write(log, e.to_string());
        }
    }
}
