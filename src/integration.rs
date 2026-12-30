use super::*;
use crate::gpu::Api;
use crate::model::MID;
fn frame(app: &mut Studio, events: Vec<Event>) {
    let ctx = app.ctx.clone();
    let input = RawInput {
        screen_rect: Some(r(0., 0., 594., 724.)),
        events,
        ..Default::default()
    };
    let _ = ctx.run(input, |ctx| {
        CentralPanel::default()
            .frame(Frame::NONE)
            .show(ctx, |ui| app.draw(ui));
    });
}
fn tap(app: &mut Studio, x: f32, y: f32) {
    let pos = pos2(x, y);
    let mouse = |pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    frame(
        app,
        vec![Event::PointerMoved(pos), mouse(true), mouse(false)],
    );
    frame(app, vec![]);
}
#[test]
fn tray_setting_roundtrip_and_legacy_default() {
    let dir = PathBuf::from("target/test-profiles/close-to-tray");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("session.json");
    let mut old = serde_json::to_value(crate::model::Config::default()).unwrap();
    old.as_object_mut().unwrap().remove("close_to_tray");
    std::fs::write(&path, serde_json::to_vec(&old).unwrap()).unwrap();
    let mut app = Studio::new(Context::default(), path.clone(), true);
    assert!(!app.c.close_to_tray);
    let startup = app.autostart;
    app.page = 3;
    frame(&mut app, vec![]);
    for expected in [true, false] {
        tap(&mut app, 437., 246.);
        assert_eq!(app.c.close_to_tray, expected);
        assert_eq!(app.autostart, startup);
        assert!(app.dirty);
        app.save();
        assert_eq!(files::read(&path).unwrap().close_to_tray, expected);
    }
}

#[test]
fn fresh_profile_starts_on_grid_and_keeps_selected_preview_on_restart() {
    let dir = PathBuf::from("target/test-profiles").join(format!("grid-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("session.json");
    assert!(!path.exists());
    let mut app = Studio::new(Context::default(), path.clone(), true);
    frame(&mut app, vec![]);
    assert_eq!(app.c.background, 0);
    assert!(app.scene.is_none());
    for _ in 0..3 {
        tap(&mut app, 440., 142.);
    }
    assert_eq!(app.c.background, 5);
    app.save();
    drop(app);
    let mut reopened = Studio::new(Context::default(), path.clone(), true);
    frame(&mut reopened, vec![]);
    assert_eq!(reopened.c.background, 5);
    assert!(reopened.scene.is_some());
    drop(reopened);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn preview_theme_and_mirror_controls() {
    let dir = PathBuf::from("target/test-profiles/preview-controls");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("session.json");
    files::save(&path, &crate::model::Config::default()).unwrap();
    let mut app = Studio::new(Context::default(), path.clone(), true);
    frame(&mut app, vec![]);
    let sight = app.c.sight.clone();
    for i in [1, 2, 5, 3, 4] {
        tap(&mut app, 440., 142.);
        assert_eq!(app.c.background, i);
        assert_eq!(app.scene.is_some(), i >= 3);
    }
    tap(&mut app, 440., 142.);
    assert_eq!(app.c.background, 0);
    for i in [4, 3, 5, 2, 1, 0] {
        tap(&mut app, 277., 142.);
        assert_eq!(app.c.background, i);
    }
    app.c.background = 6;
    frame(&mut app, vec![]);
    assert_eq!(app.c.background, 5);
    app.page = 3;
    frame(&mut app, vec![]);
    tap(&mut app, 294., 357.);
    assert_eq!(app.c.accent, 1);
    assert_eq!(app.c.sight, sight);
    app.save();
    let saved = files::read(&path).unwrap();
    assert_eq!((saved.accent, saved.background), (1, 5));
    app.page = 1;
    frame(&mut app, vec![]);
    tap(&mut app, 385., 142.);
    tap(&mut app, 432., 142.);
    assert_eq!(app.draft.symmetry, [true, true]);
    tap(&mut app, 30., 171.);
    assert_eq!(app.draft.image.pixels().filter(|p| p[3] != 0).count(), 4);
}
fn probe(app: &Studio) -> Option<Api> {
    use crate::worker::{Cmd, Notice};
    app.worker.tx.send(Cmd::Probe).unwrap();
    loop {
        match app
            .worker
            .rx
            .recv_timeout(std::time::Duration::from_secs(12))
            .unwrap()
        {
            Notice::Pixels(api, im) => {
                assert_eq!(im.as_raw(), app.c.render().as_raw());
                return api;
            }
            Notice::Error => panic!("overlay update failed"),
            _ => (),
        }
    }
}
#[test]
fn apply_drawings_and_reopen_library() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/test-profiles/apply");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("session.json");
    files::save(&path, &Config::default()).unwrap();
    std::fs::write(dir.join("library.json"), "[]").unwrap();
    let mut app = Studio::new(Context::default(), path.clone(), true);
    app.page = 1;
    app.c.visible = false;
    frame(&mut app, vec![]);
    tap(&mut app, 249., 391.);
    assert!(app.draft.image[(10, 10)][3] > 0, "center cell");
    tap(&mut app, 522., 340.);
    assert_eq!(app.page, 0);
    assert_eq!(app.c.preset, "custom");
    assert!(app.c.visible);
    probe(&app);
    tap(&mut app, 172., 97.);
    tap(&mut app, 271., 391.);
    tap(&mut app, 522., 340.);
    assert_eq!(app.c.pixels.iter().filter(|p| **p).count(), 2);
    assert_eq!(app.library.items.len(), 2);
    probe(&app);
    let mut fixture = image::RgbaImage::new(20, 20);
    fixture[(10, 10)] = image::Rgba([255; 4]);
    let mut bytes = std::io::Cursor::new(Vec::new());
    fixture
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    let png = files::png(bytes.into_inner()).unwrap();
    app.use_sight(png);
    app.save();
    drop(app);
    let mut app = Studio::new(Context::default(), path, true);
    assert_eq!(app.c.preset, "png");
    assert_eq!(app.c.recent.len(), 3);
    assert_eq!(app.library.items.len(), 3);
    probe(&app);
    frame(&mut app, vec![]);
    tap(&mut app, 300., 650.);
    assert_eq!(app.page, 0);
    tap(&mut app, 389., 650.);
    assert_eq!(app.page, 4);
    tap(&mut app, 168., 298.);
    assert_eq!(app.c.preset, "custom");
    probe(&app);
}
#[test]
fn filter_switch_preserves_overlay_pixels() {
    let mut app = Studio::new(
        Context::default(),
        PathBuf::from("target/test-profiles/gpu-switch/session.json"),
        true,
    );
    for api in [Api::Dx12, Api::Vulkan, Api::OpenGl, Api::Dx12] {
        app.c.api = api;
        app.changed();
        assert_eq!(probe(&app), Some(api))
    }
}
#[test]
fn drag_each_button_is_one_undo_step() {
    let mut app = isolated("strokes");
    app.page = 1;
    frame(&mut app, vec![]);
    for button in [PointerButton::Primary, PointerButton::Secondary] {
        let start = pos2(51., 391.);
        let end = pos2(359., 391.);
        let event = |pos, pressed| Event::PointerButton {
            button,
            pos,
            pressed,
            modifiers: Modifiers::NONE,
        };
        frame(
            &mut app,
            vec![Event::PointerMoved(start), event(start, true)],
        );
        frame(&mut app, vec![Event::PointerMoved(end)]);
        frame(&mut app, vec![event(end, false)]);
        assert_eq!(app.draft.empty(), button == PointerButton::Secondary);
    }
    tap(&mut app, 522., 296.);
    assert_eq!(app.draft.image.pixels().filter(|p| p[3] != 0).count(), 15);
    tap(&mut app, 522., 296.);
    assert!(app.draft.empty());
}
#[test]
fn disabled_slot_does_not_reappear_after_relaunch() {
    let mut app = isolated("removed");
    app.use_sight(Sight::standard(1));
    app.use_sight(Sight::standard(2));
    frame(&mut app, vec![]);
    right(&mut app, 50., 576.);
    tap(&mut app, 90., 591.);
    assert_eq!(app.c.recent.len(), 1);
    assert_eq!(app.c.preset, "circle");
    assert!(app.c.cycle());
    assert_eq!(app.c.preset, "dot");
    app.save();
    assert_eq!(files::read(&app.path).unwrap().recent, app.c.recent);
}
fn right(app: &mut Studio, x: f32, y: f32) {
    let pos = pos2(x, y);
    let secondary = |pressed| Event::PointerButton {
        pos,
        button: PointerButton::Secondary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    frame(app, vec![Event::PointerMoved(pos), secondary(true)]);
    frame(app, vec![secondary(false)]);
    frame(app, vec![]);
}
fn isolated(tag: &str) -> Studio {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target/test-profiles")
        .join(tag);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("session.json");
    files::save(&path, &Config::default()).unwrap();
    std::fs::write(dir.join("library.json"), "[]").unwrap();
    Studio::new(Context::default(), path, true)
}
#[test]
fn library_secondary_and_drag_erase() {
    let mut app = isolated("inspect");
    app.open_library(0);
    frame(&mut app, vec![]);
    let initial = app.c.sight.clone();
    right(&mut app, 195., 188.);
    tap(&mut app, 230., 201.);
    assert_eq!(app.page, 1);
    assert_eq!(app.c.sight, initial);
    assert_eq!(app.draft.result(&initial), Some(Sight::standard(2)));
    let original = app.draft.image.clone();
    right(&mut app, 238., 166.);
    assert_ne!(app.draft.image, original);
    tap(&mut app, 522., 296.);
    assert_eq!(app.draft.image, original);
    tap(&mut app, 522., 340.);
    assert_eq!(app.c.sight, Sight::standard(2));
    let mut design = Sight {
        preset: "custom".into(),
        color: "#00ffff".into(),
        ..Default::default()
    };
    design.pixels[144] = true;
    design.expand_grid();
    app.library.remember(&design);
    app.open_library(0);
    frame(&mut app, vec![]);
    right(&mut app, 55., 301.);
    tap(&mut app, 90., 314.);
    assert_eq!(app.page, 1);
    assert_eq!(app.draft.image[(10, 10)], design.rgb());
    assert_ne!(app.c.sight, design);
    tap(&mut app, 522., 340.);
    assert_eq!(app.c.sight, design);
}
#[test]
fn delete_active_from_library_menu() {
    let mut app = isolated("delete");
    let mut design = Sight::standard(2);
    design.size = 25;
    app.use_sight(design.clone());
    app.open_library(0);
    frame(&mut app, vec![]);
    right(&mut app, 55., 301.);
    tap(&mut app, 90., 375.);
    assert!(app.library.items.is_empty());
    assert!(app.catalog.is_empty());
    assert!(app.c.recent.is_empty());
    assert_ne!(app.c.sight, design);
    let app = Studio::new(Context::default(), app.path.clone(), true);
    assert!(app.library.items.is_empty());
    assert!(app.c.recent.is_empty());
    assert_ne!(app.c.sight, design);
}
#[test]
fn favorite_and_comparison_pixels() {
    let mut app = isolated("compare");
    app.open_library(0);
    let mut canvas = crate::paint::Canvas::default();
    let mut render = |events: Vec<Event>| {
        let ctx = app.ctx.clone();
        let out = ctx.run(
            RawInput {
                screen_rect: Some(r(0., 0., 470., 630.)),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ctx, |ui| app.draw(ui));
            },
        );
        canvas.render(
            &ctx.tessellate(out.shapes, 1.),
            out.textures_delta,
            1.,
            470,
            630,
        );
        canvas.snapshot()
    };
    let click = |x, y| {
        let pos = pos2(x, y);
        let mouse = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        vec![Event::PointerMoved(pos), mouse(true), mouse(false)]
    };
    render(vec![]);
    render(click(73., 172.));
    let starred = render(vec![]);
    assert!(starred
        .pixels
        .iter()
        .any(|p| *p == Color32::from_rgb(255, 211, 77)));
    for events in [click(395., 143.), click(50., 191.), click(198., 191.)] {
        render(events);
        render(vec![]);
    }
    let image = render(vec![]);
    let pixels: Vec<u8> = image.pixels.iter().flat_map(|p| p.to_array()).collect();
    image::save_buffer(
        app.path.with_file_name("compare.png"),
        &pixels,
        470,
        630,
        image::ColorType::Rgba8,
    )
    .unwrap();
    assert_eq!(image[(124, 273)], Color32::WHITE);
    assert_eq!(image[(346, 261)], Color32::WHITE);
}
#[test]
fn shelf_actions_survive_restart() {
    let mut app = isolated("shelf");
    let mut ring = Sight::standard(2);
    ring.size = 20;
    app.use_sight(ring.clone());
    app.open_library(0);
    frame(&mut app, vec![]);
    tap(&mut app, 110., 284.);
    assert!(app.library.items[0].favorite);
    assert_eq!(app.page, 4);
    right(&mut app, 55., 301.);
    tap(&mut app, 90., 335.);
    frame(&mut app, vec![Event::Text("Белый круг".into())]);
    tap(&mut app, 100., 285.);
    assert_eq!(app.library.items[0].name, "Белый круг");
    frame(&mut app, vec![]);
    right(&mut app, 55., 301.);
    tap(&mut app, 90., 354.);
    assert_eq!(app.library.items.len(), 2);
    let copy = app.library.items[1].sight.clone();
    assert!(!copy.same_design(&ring));
    assert_eq!(copy.render(), ring.render());
    drag_card(&mut app, pos2(166., 302.), pos2(55., 302.));
    assert_eq!(app.library.items[0].sight, copy);
    tap(&mut app, 390., 250.);
    assert_eq!(app.catalog.len(), 1);
    tap(&mut app, 300., 250.);
    assert_eq!(app.catalog.len(), 2);
    tap(&mut app, 395., 143.);
    tap(&mut app, 55., 302.);
    tap(&mut app, 50., 190.);
    assert_eq!(app.page, 4);
    assert_eq!(app.c.sight, ring);
    tap(&mut app, 110., 450.);
    assert_eq!(app.c.sight, copy);
    assert_eq!(app.c.recent.len(), 2);
    frame(&mut app, vec![]);
    drag_card(&mut app, pos2(51., 580.), pos2(125., 580.));
    assert_eq!(app.c.recent[0], ring);
    app.save();
    let app = Studio::new(Context::default(), app.path.clone(), true);
    assert_eq!(app.library.items.len(), 2);
    assert_eq!(app.library.items[0].sight, copy);
    assert_eq!(app.library.items[1].name, "Белый круг");
    assert!(app.library.items[1].favorite);
    assert_eq!(app.c.recent[0], ring);
}
fn drag_card(app: &mut Studio, start: Pos2, end: Pos2) {
    let mouse = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    frame(app, vec![Event::PointerMoved(start), mouse(start, true)]);
    frame(app, vec![Event::PointerMoved(end)]);
    frame(app, vec![mouse(end, false)]);
    frame(app, vec![]);
}
#[test]
fn slot_removal_persists() {
    let mut app = isolated("slots");
    let mut custom = Sight::standard(2);
    custom.size = 25;
    app.use_sight(custom.clone());
    frame(&mut app, vec![]);
    right(&mut app, 50., 576.);
    tap(&mut app, 90., 591.);
    assert!(app.c.recent.is_empty());
    assert_eq!(app.c.sight, custom);
    app.save();
    assert!(files::read(&app.path).unwrap().recent.is_empty());
    assert!(app.library.find(&custom).is_some());
}
#[test]
fn center_guides_do_not_paint_or_export() {
    let mut app = isolated("guides");
    app.page = 1;
    frame(&mut app, vec![]);
    assert!(app.show_center && app.draft.empty());
    tap(&mut app, 249., 391.);
    let before = app.draft.export(&app.c.sight);
    assert_eq!(before.pixels().filter(|p| p[3] != 0).count(), 1);
    assert_ne!(before[(10, 10)][3], 0);
    tap(&mut app, 560., 522.);
    assert!(!app.show_center);
    assert_eq!(before, app.draft.export(&app.c.sight));
    let mut bitmap = vec![0; 96 * 96 * 4];
    bitmap[(48 * 96 + 48) * 4 + 3] = 255;
    let png = Sight {
        preset: "png".into(),
        bitmap: bitmap.into(),
        ..Default::default()
    };
    app.edit_sight(png.clone());
    frame(&mut app, vec![]);
    tap(&mut app, 560., 522.);
    assert!(app.show_center);
    assert_eq!(app.draft.result(&app.c.sight), Some(png));
}
#[test]
fn sketches_keep_order_and_independent_undo() {
    let mut app = isolated("sketch-list");
    app.page = 1;
    frame(&mut app, vec![]);
    tap(&mut app, 249., 391.);
    let first = app.draft.image.clone();
    tap(&mut app, 522., 486.);
    assert!(app.draft.empty());
    tap(&mut app, 271., 391.);
    tap(&mut app, 522., 402.);
    assert_eq!(app.draft.image, first);
    tap(&mut app, 522., 427.);
    tap(&mut app, 522., 296.);
    assert!(app.draft.empty());
    for _ in 0..2 {
        tap(&mut app, 522., 486.);
    }
    assert_eq!((app.draft.page, app.draft.active), (1, 3));
    tap(&mut app, 540., 375.);
    tap(&mut app, 522., 402.);
    assert_eq!(app.draft.image, first);
    tap(&mut app, 522., 340.);
    assert_eq!(app.draft.entries.len(), 4);
    assert_eq!(app.draft.active, 0);
    app.draft.close(0);
    assert!(app.draft.empty());
}
#[test]
fn png_native_size_and_slider() {
    let mut app = isolated("native-png");
    let bytes = if let Some(file) = std::env::var_os("SIGHTX_TEST_PNG") {
        std::fs::read(file).unwrap()
    } else {
        let mut im = image::RgbaImage::new(128, 128);
        for n in 59..69 {
            im[(n, 64)] = image::Rgba([255; 4]);
            im[(64, n)] = image::Rgba([255; 4]);
        }
        let mut buf = std::io::Cursor::new(Vec::new());
        im.write_to(&mut buf, image::ImageFormat::Png).unwrap();
        buf.into_inner()
    };
    let source = image::load_from_memory(&bytes).unwrap().into_rgba8();
    let (x, y, w, h) = crate::model::ink_bounds(source.as_raw(), source.width()).unwrap();
    app.use_sight(files::png(bytes).unwrap());
    assert_eq!(app.c.size, w.max(h) as i32);
    let rendered = app.c.render();
    for j in 0..h {
        for i in 0..w {
            let pixel = source[(x + i, y + j)];
            if pixel[3] > 0 {
                assert_eq!(rendered[(MID - w / 2 + i, MID - h / 2 + j)], pixel);
            }
        }
    }
    assert_eq!(
        crate::model::ink_bounds(rendered.as_raw(), crate::model::N),
        Some((MID - w / 2, MID - h / 2, w, h))
    );
    probe(&app);
    frame(&mut app, vec![]);
    let pos = pos2(194., 355.);
    frame(
        &mut app,
        vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
        ],
    );
    assert_eq!(app.c.size, 20);
    app.save();
    assert_eq!(files::read(&app.path).unwrap().size, 20);
    probe(&app);
}
#[test]
fn png_roundtrip_editor() {
    let mut im = image::RgbaImage::new(96, 96);
    im[(20, 14)] = image::Rgba([12, 80, 94, 122]);
    let s = Sight {
        preset: "png".into(),
        bitmap: im.into_raw().into(),
        ..Default::default()
    };
    let mut draft = crate::editor::Draft::open(s.clone());
    assert_eq!(draft.result(&s), Some(s.clone()));
    draft.paint(PointerButton::Primary, 23, 18, s.rgb());
    let edited = draft.result(&s).unwrap();
    assert!(edited.valid());
    assert_eq!(edited.bitmap[(14 * 96 + 20) * 4 + 3], 122);
    draft.undo();
    assert_eq!(draft.result(&s), Some(s.clone()));
}

#[test]
fn disabling_visibility_shortcut_restores_hidden_sight() {
    let mut app = isolated("visibility-toggle");
    app.page = 2;
    app.c.visible = false;
    frame(&mut app, vec![]);
    tap(&mut app, 25., 181.);
    assert!(!app.c.enabled[0]);
    assert!(app.c.visible);
}

#[test]
fn shortcuts_rebind_conflicts_cancel_and_reload() {
    use crate::hotkey::{ALT, CTRL, ESC, SHIFT};
    let mut app = isolated("shortcuts");
    app.page = 2;
    frame(&mut app, vec![]);
    tap(&mut app, 360., 181.);
    assert_eq!(app.listening, Some(0));
    app.assign_key(ALT | 53);
    assert_eq!(app.listening, None);
    tap(&mut app, 360., 239.);
    app.assign_key(CTRL | 2);
    tap(&mut app, 360., 297.);
    app.assign_key(ALT | 53);
    assert_eq!(app.listening, Some(2));
    assert_eq!(app.c.keys[2], 120);
    app.assign_key(ESC);
    assert_eq!(app.listening, None);
    tap(&mut app, 360., 297.);
    app.assign_key(SHIFT | 121);
    app.save();
    let saved = files::read(&app.path).unwrap();
    assert_eq!(saved.keys, [ALT | 53, CTRL | 2, SHIFT | 121]);
    tap(&mut app, 360., 181.);
    app.assign_key(53);
    assert_eq!(app.c.keys[0], 53);
}

#[test]
fn palette_preview_cancel_and_apply() {
    let mut app = isolated("palette");
    let original = app.c.sight.clone();
    let mut canvas = crate::paint::Canvas::default();
    let mut render = |events: Vec<Event>| {
        let ctx = app.ctx.clone();
        let out = ctx.run(
            RawInput {
                screen_rect: Some(r(0., 0., 470., 705.)),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ctx, |ui| app.draw(ui));
            },
        );
        canvas.render(
            &ctx.tessellate(out.shapes, 1.),
            out.textures_delta,
            1.,
            470,
            705,
        );
        canvas.snapshot()
    };
    let click = |x, y| {
        let pos = pos2(x, y);
        let mouse = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        vec![Event::PointerMoved(pos), mouse(true), mouse(false)]
    };
    render(vec![]);
    render(click(384., 470.));
    render(vec![]);
    render(click(293., 451.));
    render(click(203., 394.));
    let image = render(vec![]);
    let pixels: Vec<u8> = image.pixels.iter().flat_map(|p| p.to_array()).collect();
    image::save_buffer(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/palette.png"),
        &pixels,
        470,
        705,
        image::ColorType::Rgba8,
    )
    .unwrap();
    assert_ne!(image[(30, 370)], image[(220, 370)]);
    render(click(120., 588.));
    assert_eq!(app.c.sight, original);
    frame(&mut app, vec![]);
    tap(&mut app, 384., 470.);
    tap(&mut app, 293., 451.);
    tap(&mut app, 203., 394.);
    tap(&mut app, 352., 588.);
    assert_ne!(app.c.sight.color, original.color);
    assert!(app.c.valid());
    assert!(app.palette.is_none());
}
#[test]
fn tiny_png_and_original_color() {
    let mut app = isolated("tiny");
    let mut image = image::RgbaImage::new(256, 256);
    image[(0, 0)] = image::Rgba([255, 255, 255, 1]);
    for y in 127..129 {
        for x in 127..129 {
            image[(x, y)] = image::Rgba([20, 50, 100, 200]);
        }
    }
    let mut bytes = std::io::Cursor::new(Vec::new());
    image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    app.use_sight(files::png(bytes.into_inner()).unwrap());
    assert_eq!(app.c.size, 10);
    frame(&mut app, vec![]);
    tap(&mut app, 405., 329.);
    assert_eq!(app.c.size, 2);
    tap(&mut app, 81., 470.);
    assert_eq!(app.c.mask()[(MID, MID)].0, [255, 69, 69, 200]);
    tap(&mut app, 245., 470.);
    assert_eq!(app.c.mask()[(MID, MID)].0, [20, 50, 100, 200]);
}

#[test]
fn editor_outline_zoom_and_animation_switch() {
    let dir = PathBuf::from("target/test-profiles/lab-ui");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("session.json");
    files::save(&path, &crate::model::Config::default()).unwrap();
    let mut app = Studio::new(Context::default(), path.clone(), true);
    frame(&mut app, vec![]);
    tap(&mut app, 365., 524.);
    assert!(app.fx.edge);
    tap(&mut app, 97., 493.);
    assert_eq!(app.c.edge, [1, 54, 231, 255, 100]);
    tap(&mut app, 351., 491.);
    assert!(app.fx.edge_color && app.palette.is_some());
    tap(&mut app, 86., 586.);
    assert!(app.fx.edge && app.palette.is_none());
    tap(&mut app, 323., 585.);
    assert!(!app.fx.edge);
    app.page = 1;
    frame(&mut app, vec![]);
    for (x, n) in [(558., 64), (520., 32), (484., 20)] {
        tap(&mut app, x, 491.);
        assert_eq!(app.draft.image.width(), n);
        let pos = pos2(238., 380.);
        frame(&mut app, vec![Event::PointerMoved(pos)]);
        frame(
            &mut app,
            vec![Event::MouseWheel {
                unit: MouseWheelUnit::Point,
                delta: vec2(0., 50.),
                modifiers: Modifiers::NONE,
            }],
        );
        assert!(app.draft.zoom > 1.);
        tap(&mut app, 239., 381.);
        assert_ne!(app.draft.image[(n / 2, n / 2)][3], 0);
        tap(&mut app, 510., 618.);
        assert_eq!(app.draft.zoom, 1.);
    }
    app.page = 3;
    frame(&mut app, vec![]);
    app.smoke = 0;
    tap(&mut app, 438., 213.);
    frame(&mut app, vec![]);
    assert!(app.c.no_animations);
    assert_eq!(app.ctx.style().animation_time, 0.);
    assert!(!app.ctx.style().visuals.text_cursor.blink);
    app.save();
    assert!(files::read(&path).unwrap().no_animations);
    tap(&mut app, 438., 213.);
    frame(&mut app, vec![]);
    assert!(!app.c.no_animations && app.ctx.style().animation_time > 0.);
    assert!(!app.c.hide_sensitivity);
    tap(&mut app, 438., 312.);
    frame(&mut app, vec![]);
    app.save();
    assert!(files::read(&path).unwrap().hide_sensitivity);
    tap(&mut app, 270., 99.);
    assert_eq!(app.page, 2);
    tap(&mut app, 410., 99.);
    assert_eq!(app.page, 3);
    tap(&mut app, 438., 312.);
    frame(&mut app, vec![]);
    assert!(!app.c.hide_sensitivity);
    tap(&mut app, 235., 99.);
    assert_eq!(app.page, 5);
}
#[test]
fn lab_edge_color_and_alpha() {
    for i in [0, 2] {
        let mut s = Sight::standard(i);
        s.edge = [3, 140, 90, 10, 50];
        s.alpha = 80;
        let im = s.render();
        let end = if i == 2 { s.size } else { s.size + s.gap };
        assert_eq!(im[(MID + end as u32 + 3, MID)].0, [140, 90, 10, 102]);
        assert_eq!(im[(MID + end as u32 + 4, MID)][3], 0);
        s.edge[0] = 0;
        assert!(!s.valid());
    }
}

#[test]
fn release_showcase() {
    let dir = PathBuf::from("target/test-profiles/showcase");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("session.json");
    let mut c = crate::model::Config::default();
    c.accent = 1;
    c.background = 5;
    c.size = 24;
    c.edge = [2, 18, 30, 62, 85];
    files::save(&path, &c).unwrap();
    let ctx = Context::default();
    let mut app = Studio::new(ctx.clone(), path, true);
    app.smoke = 0;
    let mut canvas = crate::paint::Canvas::default();
    let mut draw = |t, events: Vec<Event>, file: &str| {
        if file == "progress.png" {
            app.updates.newer = Some(concat!("v", env!("CARGO_PKG_VERSION")).into());
            app.updates.progress = Some(68);
        } else {
            app.updates.newer = None;
            app.updates.progress = None;
        }
        let (w, h) = match app.page {
            1 => (594, 698),
            4 => (470, 630),
            _ => (470, 705),
        };
        let out = ctx.run(
            RawInput {
                time: Some(t),
                screen_rect: Some(r(0., 0., w as f32, h as f32)),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ctx, |ui| app.draw(ui));
            },
        );
        canvas.render(
            &ctx.tessellate(out.shapes, 1.),
            out.textures_delta,
            1.,
            w,
            h,
        );
        if !file.is_empty() {
            let img = canvas.snapshot();
            let pixels: Vec<u8> = img.pixels.iter().flat_map(|p| p.to_array()).collect();
            image::save_buffer(
                dir.join(file),
                &pixels,
                w as u32,
                h as u32,
                image::ColorType::Rgba8,
            )
            .unwrap();
        }
        app.page
    };
    let click = |x, y| {
        let pos = pos2(x, y);
        let mouse = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        vec![Event::PointerMoved(pos), mouse(true), mouse(false)]
    };
    draw(0., vec![], "");
    draw(0.44, vec![], "intro.png");
    draw(0.55, vec![], "progress.png");
    draw(0.7, click(370., 524.), "");
    draw(0.98, vec![], "edge.png");
    draw(1.1, click(302., 582.), "");
    draw(1.3, vec![], "");
    assert_eq!(draw(1.45, click(410., 648.), ""), 4);
    draw(1.5, vec![], "");
    draw(1.6, vec![Event::PointerMoved(pos2(193., 190.))], "");
    draw(1.78, vec![], "target.png");
    assert_eq!(draw(1.82, click(193., 190.), ""), 0);
    draw(1.95, vec![], "applied.png");
    assert_eq!(draw(2.24, click(177., 96.), ""), 1);
    draw(2.32, vec![], "underline.png");
    draw(2.6, click(557., 490.), "");
    draw(2.8, click(382., 141.), "");
    draw(2.9, click(425., 141.), "");
    let mut time = 3.;
    for (x, y) in (0..7)
        .map(|i| (i, 6 - i))
        .chain((9..14).map(|i| (i, 0)))
        .chain((9..14).map(|i| (0, i)))
        .chain([(0, 0)])
    {
        let mut events = click(
            237. + (x as f32 + 0.5) * 6.875,
            379. + (y as f32 + 0.5) * 6.875,
        );
        let up = events.pop().unwrap();
        draw(time, events, "");
        draw(time + 0.01, vec![up], "");
        time += 0.03;
    }
    draw(4., vec![Event::PointerMoved(pos2(237., 379.))], "");
    for i in 0..3 {
        draw(
            4.1 + i as f64 * 0.1,
            vec![Event::MouseWheel {
                unit: MouseWheelUnit::Point,
                delta: vec2(0., 50.),
                modifiers: Modifiers::NONE,
            }],
            "",
        );
    }
    draw(4.5, vec![Event::PointerGone], "");
    draw(4.8, vec![], "large.png");
    draw(5., click(52., 622.), "");
    draw(5.1, click(315., 622.), "");
    draw(5.4, vec![Event::PointerGone], "dot-editor.png");

    draw(5.75, click(78., 621.), "");
    draw(5.9, click(297., 439.), "");
    draw(6.2, vec![Event::PointerGone], "colors.png");

    assert!(app.draft.zoom > 1.);
    assert_eq!(app.draft.image.width(), 64);
}

#[test]
fn tray_fonts_restore_on_first_frame() {
    let path = PathBuf::from("target/test-profiles/restore-fonts/session.json");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let ctx = Context::default();
    let mut app = Studio::new(ctx.clone(), path, true);
    app.c.background = 5;
    let mut canvas = crate::paint::Canvas::default();
    let draw = |app: &mut Studio, canvas: &mut crate::paint::Canvas| {
        let output = ctx.run(
            RawInput {
                max_texture_side: Some(1024),
                screen_rect: Some(r(0., 0., 470., 705.)),
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ctx, |ui| app.draw(ui));
            },
        );
        canvas.render(
            &ctx.tessellate(output.shapes, 1.),
            output.textures_delta,
            1.,
            470,
            705,
        );
        canvas.snapshot()
    };
    draw(&mut app, &mut canvas);
    let before = draw(&mut app, &mut canvas);
    for _ in 0..3 {
        crate::desktop::suspend(&mut canvas, &mut app);
        assert!(app.fonts_parked);
        ctx.set_fonts(Studio::editor_fonts());
        app.fonts_parked = false;
        let restored = draw(&mut app, &mut canvas);
        assert_eq!(restored.size, before.size);
        assert!(
            restored.pixels == before.pixels,
            "first frame after tray restore changed"
        );
    }
}

#[test]
fn intro_runs_once_and_respects_both_switches() {
    for off in [false, true] {
        let ctx = Context::default();
        let mut app = Studio::new(
            ctx.clone(),
            PathBuf::from("target/test-profiles/intro-test/session.json"),
            true,
        );
        app.smoke = 0;
        app.c.no_animations = off;
        let mut render = |time| {
            let out = ctx.run(
                RawInput {
                    time: Some(time),
                    screen_rect: Some(r(0., 0., 470., 705.)),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default()
                        .frame(Frame::NONE)
                        .show(ctx, |ui| app.draw(ui));
                },
            );
            let start = app.fx.boot;
            let pieces = out
                .shapes
                .iter()
                .filter(|s| matches!(&s.shape,Shape::Mesh(m) if m.texture_id==TextureId::User(11)))
                .count();
            (start, pieces)
        };
        if off {
            assert_eq!(render(0.), (None, 0));
        } else {
            let (start, parts) = render(0.);
            assert!(start.unwrap() > 0.1 && parts >= 5);
            assert!(render(0.55).0.is_some());
        }
        assert_eq!(render(0.85), (None, 0));
        assert_eq!(render(2.0), (None, 0));
    }
}

#[test]
fn button_geometry_unchanged_while_held() {
    let ctx = Context::default();
    ctx.set_fonts(Studio::editor_fonts());
    let pos = pos2(50., 30.);
    for (time, pressed) in [(0., false), (0.2, true), (0.4, true)] {
        let out = ctx.run(
            RawInput {
                time: Some(time),
                events: vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    button(ui, r(20., 20., 80., 30.), "TEST", false);
                });
            },
        );
        assert!(out
            .shapes
            .iter()
            .any(|s| matches!(&s.shape,Shape::Rect(g) if g.rect==r(20.,20.,80.,30.))));
    }
}

#[test]
fn damaged_settings_are_preserved_on_next_save() {
    let dir = PathBuf::from(format!(
        "target/test-profiles/session-repair-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("session.json");
    std::fs::write(&path, b"{broken").unwrap();
    let mut app = Studio::new(Context::default(), path.clone(), true);
    app.c.close_to_tray = true;
    app.save();
    assert!(files::read(&path).unwrap().close_to_tray);
    assert!(std::fs::read_dir(dir).unwrap().flatten().any(|e| e
        .file_name()
        .to_string_lossy()
        .starts_with("session.corrupt-")
        && std::fs::read(e.path()).unwrap() == b"{broken"));
}

#[test]
fn legacy_mode_is_ignored_and_sight_starts_visible() {
    let dir = PathBuf::from("target/test-profiles/game-modes");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("session.json");
    let mut legacy = serde_json::to_value(Config::default()).unwrap();
    legacy["game_mode"] = "Stalzone".into();
    legacy["visible"] = false.into();
    legacy["api"] = "Vulkan".into();
    std::fs::write(&path, serde_json::to_vec(&legacy).unwrap()).unwrap();
    let mut app = Studio::new(Context::default(), path.clone(), true);
    let before = app.c.sight.clone();
    frame(&mut app, vec![]);
    assert!(app.c.visible);
    tap(&mut app, 420., 99.);
    assert_eq!(app.page, 3);
    app.save();
    let saved = files::read(&path).unwrap();
    assert!(saved.visible);
    assert_eq!(saved.sight, before);
    assert_eq!(saved.api, Api::Vulkan);
    assert!(serde_json::to_value(saved)
        .unwrap()
        .get("game_mode")
        .is_none());
    for (x, page) in [(232., 5), (329., 2), (141., 1), (54., 0)] {
        tap(&mut app, x, 99.);
        assert_eq!(app.page, page);
    }
}

#[test]
fn brush_and_dot_editor() {
    let mut app = isolated("brush-colors");
    app.page = 1;
    frame(&mut app, vec![]);
    tap(&mut app, 52., 621.);
    tap(&mut app, 312., 621.);
    tap(&mut app, 448., 621.);
    let cyan = image::Rgba([54, 231, 255, 255]);
    assert_eq!(app.draft.image[(10, 10)], cyan);
    tap(&mut app, 520., 340.);
    assert_eq!(app.c.preset, "dot");
    assert_eq!(app.c.thick, 9);
    tap(&mut app, 310., 410.);
    assert_eq!(app.c.thick, 16);
    assert_eq!(app.c.render()[(MID, MID)], cyan);
    probe(&app);
    tap(&mut app, 159., 97.);
    tap(&mut app, 78., 621.);
    tap(&mut app, 51., 193.);
    let red = image::Rgba([255, 69, 69, 255]);
    assert_eq!(app.draft.image[(1, 1)], red);
    assert_eq!(app.draft.image[(10, 10)], cyan);
    tap(&mut app, 215., 621.);
    assert!(app.palette.is_some());
    tap(&mut app, 129., 472.);
    tap(&mut app, 320., 580.);
    assert!(app.palette.is_none());
    assert_ne!(app.draft.ink(&app.c.sight), red);
    assert_eq!(app.c.rgb(), cyan);
    let expected = app.draft.image.clone();
    let mut png = std::io::Cursor::new(Vec::new());
    app.draft
        .export(&app.c.sight)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    assert_eq!(
        image::load_from_memory(png.get_ref()).unwrap().into_rgba8(),
        expected
    );
    tap(&mut app, 522., 340.);
    assert_eq!(app.c.preset, "matrix");
    assert_eq!(app.c.render()[(MID - 9, MID - 9)], red);
    assert_eq!(app.c.render()[(MID, MID)], cyan);
    app.save();
    let restored = files::read(&app.path).unwrap();
    assert_eq!(crate::editor::Draft::open(restored.sight).image, expected);
    probe(&app);
}
