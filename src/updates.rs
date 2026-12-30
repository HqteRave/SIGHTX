use std::{
    ffi::c_void,
    ptr::{null, null_mut},
    sync::mpsc::{self, Receiver},
};
use windows_sys::{w, Win32::Networking::WinHttp::*};
mod install;
pub use install::{cleanup_previous, Package, Restart};
#[derive(Default)]
pub struct Updates {
    pub newer: Option<String>,
    pub state: &'static str,
    pub progress: Option<u8>,
    pub completed_until: Option<std::time::Instant>,
    pub error: Option<&'static str>,
    transfer: Option<Receiver<install::Event>>,
    ready: Option<Package>,
    pending: Option<Receiver<Result<Option<String>, ()>>>,
}
impl Updates {
    pub fn start(&mut self, ctx: egui::Context) {
        if self.pending.is_some() || self.progress.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.error = None;
        self.pending = Some(rx);
        self.state = "ПРОВЕРКА...";
        std::thread::spawn(move || {
            let _ = tx.send(query_in_child());
            ctx.request_repaint();
        });
    }
    pub fn download(&mut self, ctx: egui::Context) {
        let Some(tag) = self.newer.clone() else {
            return;
        };
        if self.progress.is_some() || self.pending.is_some() {
            return;
        }
        self.error = None;
        self.progress = Some(0);
        self.state = "ЗАГРУЗКА...";
        let (tx, rx) = mpsc::channel();
        self.transfer = Some(rx);
        std::thread::spawn(move || {
            let result = install::fetch(&tag, |percent| {
                tx.send(install::Event::Progress(percent)).map_err(|_| ())?;
                ctx.request_repaint();
                Ok(())
            });
            let _ = tx.send(install::Event::Done(result));
            ctx.request_repaint();
        });
    }
    pub fn fail(&mut self, reason: &'static str) {
        self.progress = None;
        self.error = Some(reason);
        self.state = reason;
        self.transfer = None;
        self.ready = None;
    }
    pub fn take_package(&mut self) -> Option<Package> {
        self.ready.take()
    }
    pub fn poll(&mut self) {
        while let Some(rx) = &self.transfer {
            match rx.try_recv() {
                Ok(install::Event::Progress(n)) => {
                    self.progress = Some(n);
                    if n >= 98 {
                        self.state = "ПРОВЕРКА...";
                    }
                }
                Ok(install::Event::Done(Ok(p))) => {
                    self.ready = Some(p);
                    self.progress = Some(99);
                    self.state = "УСТАНОВКА...";
                    self.transfer = None;
                }
                Ok(install::Event::Done(Err(msg))) => self.fail(msg),
                Err(mpsc::TryRecvError::Empty) => break,
                Err(_) => self.fail("ОШИБКА ЗАГРУЗКИ"),
            }
        }
        let Some(rx) = self.pending.as_ref() else {
            return;
        };
        match rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return,
            Ok(Ok(v)) => {
                self.error = None;
                self.newer = v;
                self.state = if self.newer.is_some() {
                    "ЕСТЬ ОБНОВЛЕНИЕ"
                } else {
                    "ВЕРСИЯ АКТУАЛЬНА"
                };
            }
            _ => self.state = "НЕТ СВЯЗИ С GITHUB",
        }
        self.pending = None;
    }
}
// WinHTTP and TLS retain process-wide caches. Keep those in a short-lived
// invocation of this same portable executable, without creating another editor.
pub const QUERY: &str = "--sightx-release-query";
pub fn run_query() {
    match check() {
        Ok(Some(tag)) => println!("{tag}"),
        Ok(None) => println!("current"),
        Err(()) => std::process::exit(1),
    }
}
fn query_in_child() -> Result<Option<String>, ()> {
    use std::os::windows::process::CommandExt;
    let result = std::process::Command::new(std::env::current_exe().map_err(|_| ())?)
        .arg(QUERY)
        .creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW)
        .output()
        .map_err(|_| ())?;
    if !result.status.success() {
        return Err(());
    }
    let tag = std::str::from_utf8(&result.stdout).map_err(|_| ())?.trim();
    if tag == "current" {
        return Ok(None);
    }
    version(tag)?;
    Ok(Some(tag.to_owned()))
}
pub fn open_release(tag: &str) {
    if version(tag).is_err() {
        return;
    }
    let url = wide(&format!(
        "https://github.com/HqteRave/SIGHTX/releases/tag/{tag}"
    ));
    unsafe {
        windows_sys::Win32::UI::Shell::ShellExecuteW(
            null_mut(),
            w!("open"),
            url.as_ptr(),
            null(),
            null(),
            1,
        );
    }
}
fn version(s: &str) -> Result<[u32; 3], ()> {
    if s.len() > 24
        || !s
            .strip_prefix('v')
            .unwrap_or(s)
            .bytes()
            .all(|b| b.is_ascii_digit() || b == b'.')
    {
        return Err(());
    }
    let parts = s
        .strip_prefix('v')
        .unwrap_or(s)
        .split('.')
        .map(|p| p.parse::<u32>().map_err(|_| ()))
        .collect::<Result<Vec<_>, _>>()?;
    parts.try_into().map_err(|_| ())
}
fn parse(data: &[u8]) -> Result<Option<String>, ()> {
    #[derive(serde::Deserialize)]
    struct Release {
        tag_name: String,
        prerelease: bool,
        draft: bool,
    }
    let r: Release = serde_json::from_slice(data).map_err(|_| ())?;
    if r.draft || r.prerelease || !r.tag_name.starts_with('v') {
        return Ok(None);
    }
    let remote = version(&r.tag_name)?;
    if crate::LAB && !cfg!(test) {
        // Stable releases must never replace the user's experimental build.
        let asset = format!("SIGHTX-Lab-{}-x64.exe", r.tag_name.trim_start_matches('v'));
        let json: serde_json::Value = serde_json::from_slice(data).map_err(|_| ())?;
        if !json["assets"]
            .as_array()
            .is_some_and(|items| items.iter().any(|a| a["name"] == asset))
        {
            return Ok(None);
        }
    }
    Ok((remote > version(env!("CARGO_PKG_VERSION"))?).then_some(r.tag_name))
}
struct Handle(*mut c_void);
impl Handle {
    fn new(p: *mut c_void) -> Result<Self, ()> {
        if p.is_null() {
            Err(())
        } else {
            Ok(Self(p))
        }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn check() -> Result<Option<String>, ()> {
    parse(&metadata("latest")?)
}
fn metadata(endpoint: &str) -> Result<Vec<u8>, ()> {
    let mut data = Vec::new();
    get(
        true,
        &format!("/repos/HqteRave/SIGHTX/releases/{endpoint}"),
        |part| {
            if data.len() + part.len() > 512 * 1024 {
                return Err(());
            }
            data.extend_from_slice(part);
            Ok(())
        },
    )?;
    Ok(data)
}
fn get(api: bool, path: &str, mut consume: impl FnMut(&[u8]) -> Result<(), ()>) -> Result<(), ()> {
    let host = if api {
        w!("api.github.com")
    } else {
        w!("github.com")
    };
    let path = wide(path);
    unsafe {
        let session = Handle::new(WinHttpOpen(
            w!("SIGHTX update check"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ))?;
        WinHttpSetTimeouts(session.0, 4000, 4000, 5000, 5000);
        let server = Handle::new(WinHttpConnect(session.0, host, 443, 0))?;
        let req = Handle::new(WinHttpOpenRequest(
            server.0,
            w!("GET"),
            path.as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        let policy = if api {
            WINHTTP_OPTION_REDIRECT_POLICY_NEVER
        } else {
            WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP
        };
        if WinHttpSetOption(
            req.0,
            WINHTTP_OPTION_REDIRECT_POLICY,
            (&policy as *const u32).cast(),
            4,
        ) == 0
        {
            return Err(());
        }
        if WinHttpSendRequest(req.0, null(), 0, null(), 0, 0, 0) == 0
            || WinHttpReceiveResponse(req.0, null_mut()) == 0
        {
            return Err(());
        }
        let mut code = 0u32;
        let mut size = 4;
        if WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&mut code as *mut u32).cast(),
            &mut size,
            null_mut(),
        ) == 0
            || code != 200
        {
            return Err(());
        }
        let mut buf = [0u8; 8192];
        loop {
            let mut n = 0;
            if WinHttpReadData(req.0, buf.as_mut_ptr().cast(), buf.len() as u32, &mut n) == 0 {
                return Err(());
            }
            if n == 0 {
                break;
            }
            consume(&buf[..n as usize])?;
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stable_only() {
        assert!(version("v0.6.10").unwrap() > version("0.6.9").unwrap());
        for (tag, pre, draft, want) in [
            ("v99.0.0", false, false, true),
            ("v0.6.8", false, false, false),
            ("v99.0.0", true, false, false),
            ("v99.0.0", false, true, false),
        ] {
            let json = serde_json::json!({"tag_name":tag,"prerelease":pre,"draft":draft});
            assert_eq!(parse(json.to_string().as_bytes()).unwrap().is_some(), want);
        }
        assert!(parse(b"{}").is_err());
    }
    #[test]
    #[ignore = "online GitHub API"]
    fn live() {
        check().unwrap();
    }
}
