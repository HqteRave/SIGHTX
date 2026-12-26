// Windows Shell extensions can keep large caches alive until process exit.
// Run only the native picker in a short-lived invocation of this portable EXE.
use std::{
    ffi::{OsStr, OsString},
    io::{self, Write},
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        process::CommandExt,
    },
    path::PathBuf,
    process::Command,
};

pub const FLAG: &str = "--sightx-file-picker";
#[derive(Copy, Clone)]
pub enum Kind {
    OpenPng,
    SavePng,
    OpenLibrary,
    SaveLibrary,
}
impl Kind {
    fn name(self) -> &'static str {
        match self {
            Self::OpenPng => "open-png",
            Self::SavePng => "save-png",
            Self::OpenLibrary => "open-library",
            Self::SaveLibrary => "save-library",
        }
    }
    fn parse(s: &OsStr) -> Option<Self> {
        [
            Self::OpenPng,
            Self::SavePng,
            Self::OpenLibrary,
            Self::SaveLibrary,
        ]
        .into_iter()
        .find(|k| s == k.name())
    }
    fn show(self) -> Option<PathBuf> {
        let dlg = rfd::FileDialog::new();
        match self {
            Self::OpenPng => dlg.add_filter("PNG", &["png"]).pick_file(),
            Self::SavePng => dlg
                .add_filter("PNG", &["png"])
                .set_file_name("sightx.png")
                .save_file(),
            Self::OpenLibrary => dlg.add_filter("SIGHTX", &["json"]).pick_file(),
            Self::SaveLibrary => dlg
                .add_filter("SIGHTX", &["json"])
                .set_file_name("SIGHTX-library.json")
                .save_file(),
        }
    }
}

fn encode(path: &OsStr) -> Vec<u8> {
    path.encode_wide().flat_map(u16::to_le_bytes).collect()
}
fn decode(bytes: &[u8]) -> io::Result<Option<PathBuf>> {
    if bytes.is_empty() {
        return Ok(None);
    }
    if bytes.len() % 2 != 0 || bytes.len() > 65536 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let units: Vec<_> = bytes
        .chunks_exact(2)
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
        .collect();
    let path = PathBuf::from(OsString::from_wide(&units));
    if units.contains(&0) || !path.is_absolute() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(Some(path))
}
pub fn run() -> io::Result<()> {
    let kind = std::env::args_os()
        .nth(2)
        .as_deref()
        .and_then(Kind::parse)
        .ok_or(io::ErrorKind::InvalidInput)?;
    if let Some(path) = kind.show() {
        io::stdout().lock().write_all(&encode(path.as_os_str()))?;
    }
    Ok(())
}
fn request(kind: Kind) -> io::Result<Option<PathBuf>> {
    let out = Command::new(std::env::current_exe()?)
        .args([FLAG, kind.name()])
        .creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW)
        .output()?;
    if !out.status.success() {
        return Err(io::ErrorKind::Other.into());
    }
    decode(&out.stdout)
}
pub fn choose(kind: Kind) -> Option<PathBuf> {
    // Keep the existing dialog available if local policy blocks a subprocess.
    request(kind).unwrap_or_else(|_| kind.show())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paths_cancel_and_invalid_reply() {
        let p = PathBuf::from(r"C:\Скриншоты\тест ⛷.png");
        assert_eq!(decode(&encode(p.as_os_str())).unwrap(), Some(p));
        assert_eq!(decode(&[]).unwrap(), None);
        for p in ["relative.png", "C:\\bad\0name"] {
            assert!(decode(&encode(OsStr::new(p))).is_err());
        }
        assert!(decode(&[0]).is_err());
        for k in [
            Kind::OpenPng,
            Kind::SavePng,
            Kind::OpenLibrary,
            Kind::SaveLibrary,
        ] {
            assert_eq!(Kind::parse(OsStr::new(k.name())).unwrap().name(), k.name());
        }
    }
}
