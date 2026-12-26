use std::{
    ffi::c_void,
    ptr::{null, null_mut},
    sync::mpsc::{self, Receiver},
};
use windows_sys::{w, Win32::Networking::WinHttp::*};
#[derive(Default)]
pub struct Updates {
    pub newer: Option<String>,
    pub state: &'static str,
    pending: Option<Receiver<Result<Option<String>, ()>>>,
}
impl Updates {
    pub fn start(&mut self, ctx: egui::Context) {
        if self.pending.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        self.state = "ПРОВЕРКА...";
        std::thread::spawn(move || {
            let _ = tx.send(query_in_child());
            ctx.request_repaint();
        });
    }
    pub fn poll(&mut self) {
        let Some(rx) = self.pending.as_ref() else {
            return;
        };
        match rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return,
            Ok(Ok(v)) => {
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
pub fn open() {
    unsafe {
        windows_sys::Win32::UI::Shell::ShellExecuteW(
            null_mut(),
            w!("open"),
            w!("https://github.com/HqteRave/SIGHTX/releases/latest"),
            null(),
            null(),
            1,
        );
    }
}
fn version(s: &str) -> Result<[u32; 3], ()> {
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
    if r.draft || r.prerelease {
        return Ok(None);
    }
    let remote = version(&r.tag_name)?;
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
fn check() -> Result<Option<String>, ()> {
    unsafe {
        let session = Handle::new(WinHttpOpen(
            w!("SIGHTX update check"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ))?;
        WinHttpSetTimeouts(session.0, 4000, 4000, 5000, 5000);
        let server = Handle::new(WinHttpConnect(session.0, w!("api.github.com"), 443, 0))?;
        let req = Handle::new(WinHttpOpenRequest(
            server.0,
            w!("GET"),
            w!("/repos/HqteRave/SIGHTX/releases/latest"),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        ))?;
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
        let mut data = Vec::new();
        loop {
            let mut n = 0;
            if WinHttpReadData(req.0, buf.as_mut_ptr().cast(), buf.len() as u32, &mut n) == 0 {
                return Err(());
            }
            if n == 0 {
                break;
            }
            data.extend_from_slice(&buf[..n as usize]);
            if data.len() > 512 * 1024 {
                return Err(());
            }
        }
        parse(&data)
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
