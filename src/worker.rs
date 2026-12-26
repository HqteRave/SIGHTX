use crate::{
    hotkey,
    model::Config,
    overlay::{self, Display, Overlay},
};
use std::{
    ptr::null_mut,
    sync::{
        mpsc::{self, Receiver, Sender},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use windows_sys::Win32::UI::{Input::KeyboardAndMouse::GetAsyncKeyState, WindowsAndMessaging::*};
pub enum Cmd {
    State,
    Listen(bool),
    Stop,
    #[cfg(test)]
    Probe,
}
pub enum Notice {
    Visible(bool),
    Preset,
    Key(i32),
    Screens(Vec<Display>),
    Error,
    #[cfg(test)]
    Pixels(Option<crate::gpu::Api>, image::RgbaImage),
}
pub struct Worker {
    pub tx: Sender<Cmd>,
    pending: Arc<Mutex<Option<Config>>>,
    pub rx: Receiver<Notice>,
    thread: Option<std::thread::JoinHandle<()>>,
}
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.tx.send(Cmd::Stop);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
fn down(k: i32) -> bool {
    unsafe { GetAsyncKeyState(k) < 0 }
}
fn physical_keys(config: &Config) -> [bool; 3] {
    std::array::from_fn(|i| config.enabled[i] && down(hotkey::primary(config.keys[i])))
}
fn capture_state() -> [bool; 256] {
    std::array::from_fn(|i| {
        matches!(i, 16..=18 | 27 | 91 | 92) && down(i as i32)
            || hotkey::valid(i as i32) && down(i as i32)
    })
}
impl Worker {
    // Coalesce slider events while the graphics driver is busy.
    pub fn update(&self, c: &Config) {
        let mut pending = self.pending.lock().unwrap();
        if pending.replace(c.clone()).is_none() {
            let _ = self.tx.send(Cmd::State);
        }
    }
    pub fn start(ctx: egui::Context, mut c: Config) -> Self {
        let pending = Arc::new(Mutex::new(None::<Config>));
        let latest = pending.clone();
        let (tx, inbox) = mpsc::channel();
        let (out, rx) = mpsc::channel();
        let thread = std::thread::spawn(move || {
            let notify = |event| {
                let _ = out.send(event);
                ctx.request_repaint();
            };
            let mut ov = Overlay::new();
            let mut foreground = crate::foreground::Foreground::default();
            let mut displays = overlay::displays();
            let mut refresh = Instant::now();
            let mut redraw = true;
            let mut listening = false;
            let mut keys = [false; 256];
            let mut held = physical_keys(&c);
            let mut wake = None;
            #[cfg(test)]
            let mut probe = false;
            let mut active = false;
            let mut ok = false;
            loop {
                unsafe {
                    let mut msg = std::mem::zeroed();
                    while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                        if msg.message == WM_DISPLAYCHANGE {
                            refresh = Instant::now() - Duration::from_secs(3)
                        }
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
                while let Some(cmd) = wake.take().or_else(|| inbox.try_recv().ok()) {
                    match cmd {
                        Cmd::Stop => return,
                        #[cfg(test)]
                        Cmd::Probe => {
                            probe = true;
                            redraw = true;
                        }
                        Cmd::State => {
                            let Some(next) = latest.lock().unwrap().take() else {
                                continue;
                            };
                            if c.keys != next.keys || c.enabled != next.enabled {
                                held = physical_keys(&next)
                            }
                            redraw |= c.sight != next.sight || c.display != next.display;
                            c = next;
                        }
                        Cmd::Listen(on) => {
                            listening = on;
                            if on {
                                keys = capture_state()
                            }
                            held = physical_keys(&c)
                        }
                    }
                }
                if refresh.elapsed() >= Duration::from_secs(2) {
                    refresh = Instant::now();
                    let next = overlay::displays();
                    if displays != next {
                        displays = next;
                        notify(Notice::Screens(displays.clone()));
                        redraw = true
                    }
                }
                let pressed = physical_keys(&c);
                let mods = if pressed.contains(&true) {
                    hotkey::modifiers(down)
                } else {
                    0
                };
                let [toggle, hide, next] = hotkey::actions(c.keys, c.enabled, pressed, held, mods);
                if listening {
                    let current = capture_state();
                    if let Some(binding) = hotkey::capture(&keys, &current) {
                        notify(Notice::Key(binding));
                    }
                    keys = current;
                } else {
                    if toggle {
                        c.visible = !c.visible;
                        notify(Notice::Visible(c.visible))
                    }
                    if next && c.cycle() {
                        redraw = true;
                        notify(Notice::Preset)
                    }
                }
                held = pressed;
                let matches = c.visible && foreground.matches(c.api);
                #[cfg(not(test))]
                let probe = false;
                let needed = probe || (matches && c.visible);
                if active && (!matches || !c.visible) {
                    ov.show(false);
                    active = false;
                }
                // Windows retains the layered bitmap when hidden. Focus changes
                // and ADS need only toggle visibility, without redrawing the image.
                if redraw && needed {
                    let image = c.sight.render();
                    ok = displays
                        .iter()
                        .find(|d| d.name == c.display)
                        .or(displays.first())
                        .is_some_and(|d| ov.update(&image, d));
                    #[cfg(test)]
                    if probe {
                        if ok {
                            notify(Notice::Pixels(Some(c.api), image));
                        }
                        probe = false;
                    }
                    if !ok {
                        notify(Notice::Error);
                    }
                    redraw = false;
                }
                let aiming = hide && !listening;
                let show = ok && c.visible && matches && ov.ads(aiming);
                if active != show {
                    ov.show(show);
                    active = show
                }
                // UI commands wake the overlay immediately. With no shortcuts
                // the timeout only serves the Win32 message queue.
                let timeout = if listening || (matches && c.enabled.contains(&true)) {
                    12
                } else if active {
                    20
                } else if c.enabled[0] || c.enabled[2] {
                    24
                } else {
                    100
                };
                match inbox.recv_timeout(Duration::from_millis(timeout)) {
                    Ok(cmd) => wake = Some(cmd),
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => return,
                }
            }
        });
        Self {
            tx,
            pending,
            rx,
            thread: Some(thread),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn actions(enabled: [bool; 3], pressed: [bool; 3], held: [bool; 3]) -> [bool; 3] {
        hotkey::actions(Config::default().keys, enabled, pressed, held, 0)
    }
    #[test]
    fn independent_actions() {
        for i in 0..3 {
            let mut enabled = [true; 3];
            enabled[i] = false;
            assert_eq!(actions(enabled, [true; 3], [false; 3]), enabled)
        }
        assert_eq!(actions([false; 3], [true; 3], [false; 3]), [false; 3]);
    }
    #[test]
    fn held_keys() {
        assert_eq!(
            actions([true; 3], [true; 3], [true; 3]),
            [false, true, false]
        );
        assert_eq!(
            actions([true, false, true], [true; 3], [true; 3]),
            [false; 3]
        );
        assert_eq!(actions([true; 3], [false; 3], [true; 3]), [false; 3]);
    }
}
