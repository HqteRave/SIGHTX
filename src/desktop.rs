use crate::{paint::Canvas, Studio};
use egui::{Context, ViewportCommand, ViewportId};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::os::windows::ffi::OsStringExt;
use windows_sys::Win32::UI::Shell::{
    DefSubclassProc, DragAcceptFiles, DragFinish, DragQueryFileW, SetWindowSubclass,
};
use winit::platform::windows::WindowAttributesExtWindows;
thread_local! {static DROP:std::cell::Cell<Option<PathBuf>>=const{std::cell::Cell::new(None)};}
// File-only drops don't need an OLE drag-and-drop context.
unsafe extern "system" fn file_drop(
    hwnd: HWND,
    msg: u32,
    wp: usize,
    lp: isize,
    _: usize,
    _: usize,
) -> isize {
    if msg == crate::instance::RESTORE {
        crate::tray::restore(hwnd);
        return 0;
    }
    if msg != WM_DROPFILES {
        return DefSubclassProc(hwnd, msg, wp, lp);
    }
    let handle = wp as *mut std::ffi::c_void;
    let len = DragQueryFileW(handle, 0, std::ptr::null_mut(), 0);
    if (1..=32768).contains(&len) {
        let mut path = vec![0u16; len as usize + 1];
        if DragQueryFileW(handle, 0, path.as_mut_ptr(), len + 1) == len {
            DROP.set(Some(
                std::ffi::OsString::from_wide(&path[..len as usize]).into(),
            ));
            windows_sys::Win32::Graphics::Gdi::InvalidateRect(hwnd, std::ptr::null(), 0);
        }
    }
    DragFinish(handle);
    0
}
use std::{path::PathBuf, time::Instant};
use windows_sys::Win32::{
    Foundation::HWND, System::LibraryLoader::GetModuleHandleW, UI::WindowsAndMessaging::*,
};
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalPosition, LogicalSize, PhysicalSize},
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    window::{Window, WindowId},
};

struct Desktop {
    restart: Option<crate::updates::Restart>,
    notes: Option<String>,
    ctx: Context,
    session: PathBuf,
    smoke: bool,
    window: Option<Window>,
    input: Option<egui_winit::State>,
    studio: Option<Studio>,
    canvas: Canvas,
    wake: Option<Instant>,
    pending: Option<egui::Event>,
}
fn hwnd(window: &Window) -> HWND {
    let RawWindowHandle::Win32(w) = window.window_handle().unwrap().as_raw() else {
        unreachable!()
    };
    w.hwnd.get() as HWND
}
pub(crate) fn suspend(canvas: &mut Canvas, app: &mut Studio) {
    app.scene = None;
    app.logo.suspend();
    canvas.suspend(app.board_tex.take().map(|tex| tex.id()));
    if app.fonts_parked {
        return;
    }
    // Windows may omit WM_PAINT once the editor is hidden. Apply the empty
    // font set immediately, without replaying input or touching the worker.
    let ctx = &app.ctx;
    let mut input = egui::RawInput {
        max_texture_side: Some(1024),
        focused: false,
        ..Default::default()
    };
    input
        .viewports
        .get_mut(&ViewportId::ROOT)
        .unwrap()
        .native_pixels_per_point = ctx.native_pixels_per_point();
    ctx.set_fonts(egui::FontDefinitions::empty());
    let output = ctx.run(input, |_| {});
    canvas.render(&[], output.textures_delta, output.pixels_per_point, 0, 0);
    app.fonts_parked = true;
    {
        // Ask the process allocator once to return unused heap pages.
        // This does not discard live data or trim the process working set.
        use windows_sys::Win32::System::Memory::{
            GetProcessHeap, HeapOptimizeResources, HeapSetInformation,
        };
        let info = [1u32, 0]; // HEAP_OPTIMIZE_RESOURCES_INFORMATION v1, flags=0
        unsafe {
            HeapSetInformation(
                GetProcessHeap(),
                HeapOptimizeResources,
                info.as_ptr().cast(),
                std::mem::size_of_val(&info),
            );
        }
    }
}
fn close(
    events: &ActiveEventLoop,
    w: &Window,
    studio: Option<&mut Studio>,
    smoke: bool,
    canvas: &mut Canvas,
) {
    let handle = hwnd(w);
    // The tray's explicit exit command posts WM_CLOSE to the hidden window.
    if unsafe { IsWindowVisible(handle) } == 0 {
        crate::tray::remove(handle);
    } else if let Some(app) = studio.filter(|app| !smoke && app.c.close_to_tray) {
        app.listen(None);
        if app.dirty {
            app.save();
        }
        if crate::tray::ensure_icon(handle) {
            unsafe {
                ShowWindow(handle, SW_HIDE);
            }
            suspend(canvas, app);
        } else {
            app.status = "НЕ УДАЛОСЬ СОЗДАТЬ ЗНАЧОК В ТРЕЕ";
        }
        w.request_redraw();
        return;
    }
    events.exit();
}
fn set_icons(window: &Window) {
    unsafe {
        for (kind, metric) in [(ICON_SMALL, SM_CXSMICON), (ICON_BIG, SM_CXICON)] {
            let px = GetSystemMetrics(metric);
            let icon = LoadImageW(
                GetModuleHandleW(std::ptr::null()),
                1usize as *const u16,
                IMAGE_ICON,
                px,
                px,
                LR_SHARED,
            );
            if !icon.is_null() {
                SendMessageW(hwnd(window), WM_SETICON, kind as usize, icon as isize);
            }
        }
    }
}
pub fn run(
    session: PathBuf,
    smoke: bool,
) -> Result<Option<crate::updates::Restart>, Box<dyn std::error::Error>> {
    let events = EventLoop::<Instant>::with_user_event().build()?;
    let proxy = events.create_proxy();
    let ctx = Context::default();
    ctx.set_request_repaint_callback(move |req| {
        if let Some(deadline) =
            Instant::now().checked_add(req.delay.max(std::time::Duration::from_millis(16)))
        {
            let _ = proxy.send_event(deadline);
        }
    });
    let mut app = Desktop {
        restart: None,
        notes: std::env::args_os()
            .nth(1)
            .filter(|arg| arg == "--sightx-updated")
            .and_then(|_| std::env::args_os().nth(2))
            .and_then(|arg| arg.into_string().ok())
            .filter(|tag| !smoke && tag == concat!("v", env!("CARGO_PKG_VERSION"))),
        session,
        smoke,
        ctx,
        window: None,
        input: None,
        studio: None,
        canvas: Canvas::default(),
        wake: None,
        pending: None,
    };
    events.run_app(&mut app)?;
    Ok(app.restart)
}
impl ApplicationHandler<Instant> for Desktop {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        // Start hidden before Windows can paint or activate the editor. The
        // worker must be running even if no redraw arrives until restoration.
        let start_in_tray = if crate::startup::login_launch(self.smoke) {
            let app = Studio::new(self.ctx.clone(), self.session.clone(), self.smoke);
            let hidden = app.autostart && app.c.close_to_tray;
            self.studio = Some(app);
            hidden
        } else {
            false
        };
        let win = events
            .create_window(
                Window::default_attributes()
                    .with_visible(!start_in_tray)
                    .with_active(!start_in_tray)
                    .with_drag_and_drop(false)
                    .with_title(if crate::LAB { "SIGHTX LAB" } else { "SIGHTX" })
                    .with_position(LogicalPosition::new(32., 12.))
                    .with_inner_size(LogicalSize::new(470., 705.))
                    .with_decorations(false)
                    .with_resizable(false),
            )
            .unwrap();
        set_icons(&win);
        unsafe {
            if SetWindowSubclass(hwnd(&win), Some(file_drop), 1, 0) != 0 {
                DragAcceptFiles(hwnd(&win), 1);
                if !self.smoke {
                    crate::instance::mark(hwnd(&win));
                }
            }
        }
        self.input = Some(egui_winit::State::new(
            self.ctx.clone(),
            ViewportId::ROOT,
            &win,
            Some(win.scale_factor() as f32),
            None,
            Some(1024),
        ));
        if start_in_tray && !crate::tray::ensure_icon(hwnd(&win)) {
            if let Some(app) = self.studio.as_mut() {
                app.status = "НЕ УДАЛОСЬ СОЗДАТЬ ЗНАЧОК В ТРЕЕ";
            }
            win.set_visible(true);
        }
        win.request_redraw();
        self.window = Some(win);
    }
    fn user_event(&mut self, _: &ActiveEventLoop, deadline: Instant) {
        self.wake = Some(self.wake.map_or(deadline, |old| old.min(deadline)))
    }
    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        if let Some(t) = self.wake {
            if t <= Instant::now() {
                self.wake = None;
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
            } else {
                events.set_control_flow(ControlFlow::WaitUntil(t));
                return;
            }
        }
        events.set_control_flow(ControlFlow::Wait);
    }
    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let (Some(w), Some(state)) = (&self.window, &mut self.input) else {
            return;
        };
        if matches!(event, WindowEvent::CloseRequested) {
            close(
                events,
                w,
                self.studio.as_mut(),
                self.smoke,
                &mut self.canvas,
            );
            return;
        }
        let response = state.on_window_event(w, &event);
        if !matches!(event, WindowEvent::RedrawRequested) {
            if response.repaint {
                if matches!(event, WindowEvent::CursorMoved { .. }) {
                    let deadline = Instant::now() + std::time::Duration::from_millis(12);
                    self.wake = Some(self.wake.map_or(deadline, |old| old.min(deadline)));
                } else {
                    w.request_redraw()
                }
            }
            return;
        }
        let size = w.inner_size();
        let mut input = state.take_egui_input(w);
        if let Some(path) = DROP.take() {
            input.dropped_files.push(egui::DroppedFile {
                path: Some(path),
                ..Default::default()
            });
        }
        egui_winit::update_viewport_info(
            input.viewports.entry(ViewportId::ROOT).or_default(),
            &self.ctx,
            w,
            self.studio.is_none(),
        );
        if let Some(event) = self.pending.take() {
            input.events.push(event)
        }
        let ctx = &self.ctx;
        let had_tray = self.studio.as_ref().is_some_and(|s| s.c.close_to_tray);
        let studio = self
            .studio
            .get_or_insert_with(|| Studio::new(ctx.clone(), self.session.clone(), self.smoke));
        let visible = unsafe { IsWindowVisible(hwnd(w)) != 0 }
            && size.width > 0
            && size.height > 0
            && !w.is_minimized().unwrap_or(false);
        if visible && studio.fonts_parked {
            ctx.set_fonts(Studio::editor_fonts());
            studio.fonts_parked = false;
        }
        if visible && self.notes.is_some() {
            studio.updates.completed_until =
                Some(Instant::now() + std::time::Duration::from_secs(3));
        }
        let output = ctx.run(input, |ctx| studio.update(ctx, visible));
        if !self.smoke && had_tray != studio.c.close_to_tray {
            if !studio.c.close_to_tray {
                crate::tray::remove(hwnd(w));
            } else if !crate::tray::ensure_icon(hwnd(w)) {
                studio.status = "НЕ УДАЛОСЬ СОЗДАТЬ ЗНАЧОК В ТРЕЕ";
                w.request_redraw();
            }
        }
        state.handle_platform_output(w, output.platform_output);
        let scale = output.pixels_per_point;
        let jobs = if visible {
            ctx.tessellate(output.shapes, scale)
        } else {
            vec![]
        };
        self.canvas.render(
            &jobs,
            output.textures_delta,
            scale,
            size.width as usize,
            size.height as usize,
        );
        if visible {
            self.canvas.present(hwnd(w));
            if let Some(tag) = self.notes.take() {
                std::thread::spawn(move || {
                    crate::updates::cleanup_previous();
                    crate::updates::open_release(&tag);
                });
            }
        }
        if let Some(package) = studio.updates.take_package() {
            match studio.install_update(package) {
                Ok(restart) => {
                    self.restart = Some(restart);
                    crate::tray::remove(hwnd(w));
                    events.exit();
                    return;
                }
                Err(reason) => {
                    studio.updates.fail(reason);
                    w.request_redraw();
                }
            }
        }
        for cmd in output
            .viewport_output
            .into_values()
            .flat_map(|v| v.commands)
        {
            match cmd {
                ViewportCommand::Close => {
                    close(events, w, Some(studio), self.smoke, &mut self.canvas)
                }
                ViewportCommand::Minimized(v) => {
                    if v {
                        suspend(&mut self.canvas, studio);
                    }
                    w.set_minimized(v)
                }
                ViewportCommand::StartDrag => {
                    let _ = w.drag_window();
                }
                ViewportCommand::InnerSize(v) => {
                    let dimensions = PhysicalSize::new(
                        (v.x * scale).round() as u32,
                        (v.y * scale).round() as u32,
                    );
                    if dimensions != size {
                        let _ = w.request_inner_size(dimensions);
                        w.request_redraw()
                    }
                }
                ViewportCommand::Screenshot(user_data) if visible => {
                    self.pending = Some(egui::Event::Screenshot {
                        viewport_id: ViewportId::ROOT,
                        user_data,
                        image: self.canvas.snapshot().into(),
                    });
                    w.request_redraw();
                }
                _ => (),
            }
        }
    }
}
