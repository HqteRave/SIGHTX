use super::{get, metadata, version};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, OpenOptions},
    io::{Read, Seek, Write},
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt},
    path::{Path, PathBuf},
    process::Command,
};
use windows_sys::Win32::Storage::FileSystem::{
    MoveFileExW, FILE_SHARE_DELETE, FILE_SHARE_READ, MOVEFILE_WRITE_THROUGH,
};

type Result<T> = std::result::Result<T, &'static str>;
const CONNECTION: &str = "НЕТ СВЯЗИ С GITHUB";
const INVALID: &str = "ОШИБКА ПРОВЕРКИ";
const WRITE: &str = "НЕТ ДОСТУПА К ПАПКЕ";
const SIZE_LIMIT: usize = 32 * 1024 * 1024;

pub(super) enum Event {
    Progress(u8),
    Done(Result<Package>),
}
#[derive(serde::Deserialize)]
struct Release {
    tag_name: String,
    prerelease: bool,
    draft: bool,
    assets: Vec<Asset>,
}
#[derive(serde::Deserialize)]
struct Asset {
    name: String,
    size: usize,
    digest: Option<String>,
}
fn select(data: &[u8], tag: &str, lab: bool) -> Result<Asset> {
    let release: Release = serde_json::from_slice(data).map_err(|_| INVALID)?;
    let digits = tag.strip_prefix('v').ok_or(INVALID)?;
    version(tag).map_err(|_| INVALID)?;
    if release.tag_name != tag || release.prerelease || release.draft {
        return Err(INVALID);
    }
    let channel = if lab { "SIGHTX-Lab" } else { "SIGHTX" };
    let name = format!("{channel}-{digits}-x64.exe");
    let mut assets = release.assets.into_iter().filter(|a| a.name == name);
    let asset = assets.next().ok_or(if lab {
        "НЕТ СБОРКИ LAB"
    } else {
        "НЕТ ФАЙЛА EXE"
    })?;
    if assets.next().is_some()
        || !(1024..=SIZE_LIMIT).contains(&asset.size)
        || !asset
            .digest
            .as_deref()
            .and_then(|d| d.strip_prefix("sha256:"))
            .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return Err(INVALID);
    }
    Ok(asset)
}
// Stream the on-disk file through a bounded buffer, including on recheck.
// Do not reserve the full update size in the running editor.
fn verify(mut input: impl Read, asset: &Asset) -> Result<()> {
    let mut header = [0; 2];
    input.read_exact(&mut header).map_err(|_| INVALID)?;
    if header != *b"MZ" {
        return Err(INVALID);
    }
    let mut hasher = Sha256::new();
    hasher.update(header);
    let mut size = 2;
    let mut buf = [0u8; 16384];
    loop {
        let n = input.read(&mut buf).map_err(|_| WRITE)?;
        if n == 0 {
            break;
        }
        size += n;
        if size > asset.size {
            return Err(INVALID);
        }
        hasher.update(&buf[..n]);
    }
    let hash = format!("sha256:{:x}", hasher.finalize());
    if size != asset.size || asset.digest.as_deref() != Some(hash.as_str()) {
        return Err(INVALID);
    }
    Ok(())
}
pub struct Package {
    staged: PathBuf,
    exe: PathBuf,
    asset: Asset,
    tag: String,
}
impl Drop for Package {
    fn drop(&mut self) {
        if !self.staged.as_os_str().is_empty() {
            let _ = fs::remove_file(&self.staged);
        }
    }
}
pub(super) fn fetch(
    tag: &str,
    mut progress: impl FnMut(u8) -> std::result::Result<(), ()>,
) -> Result<Package> {
    if version(tag).map_err(|_| INVALID)? <= version(env!("CARGO_PKG_VERSION")).unwrap() {
        return Err(INVALID);
    }
    let asset = select(
        &metadata(&format!("tags/{tag}")).map_err(|_| CONNECTION)?,
        tag,
        crate::LAB,
    )?;
    let path = format!("/HqteRave/SIGHTX/releases/download/{tag}/{}", asset.name);
    let exe = std::env::current_exe().map_err(|_| WRITE)?;
    let staged = exe.with_extension(format!("sightx-{}.part", std::process::id()));
    let file = OpenOptions::new()
        .write(true)
        .read(true)
        .create_new(true)
        .share_mode(0)
        .open(&staged)
        .map_err(|_| WRITE)?;
    let package = Package {
        staged,
        exe,
        asset,
        tag: tag.into(),
    };
    let mut file = file;
    let mut received = 0;
    let mut last = 0;
    let mut reason = CONNECTION;
    get(false, &path, |chunk| {
        received += chunk.len();
        if received > package.asset.size {
            reason = INVALID;
            return Err(());
        }
        file.write_all(chunk).map_err(|_| {
            reason = WRITE;
        })?;
        let n = (received * 97 / package.asset.size) as u8;
        if n > last {
            progress(n)?;
            last = n;
        }
        Ok(())
    })
    .map_err(|_| reason)?;
    progress(98).map_err(|_| CONNECTION)?;
    file.sync_all()
        .and_then(|_| file.rewind())
        .map_err(|_| WRITE)?;
    verify(&mut file, &package.asset)?;
    drop(file);
    Ok(package)
}
// Same volume, no REPLACE_EXISTING: never overwrite a user's existing backup.
fn move_file(from: &Path, to: &Path) -> std::io::Result<()> {
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    if unsafe {
        MoveFileExW(
            wide(from).as_ptr(),
            wide(to).as_ptr(),
            MOVEFILE_WRITE_THROUGH,
        )
    } == 0
    {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}
pub struct Restart {
    exe: PathBuf,
    backup: PathBuf,
    tag: String,
}
impl Package {
    pub fn install(mut self) -> Result<Restart> {
        // Check the actual bytes again immediately before the swap.
        let mut file = OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE)
            .open(&self.staged)
            .map_err(|_| WRITE)?;
        verify(&mut file, &self.asset)?;
        let backup = self.exe.with_extension(format!(
            "v{}-{}.bak",
            env!("CARGO_PKG_VERSION"),
            std::process::id()
        ));
        move_file(&self.exe, &backup).map_err(|_| WRITE)?;
        if move_file(&self.staged, &self.exe).is_err() {
            move_file(&backup, &self.exe).map_err(|_| "ПРОВЕРЬТЕ ФАЙЛ BAK")?;
            return Err(WRITE);
        }
        self.staged.clear();
        Ok(Restart {
            exe: self.exe.clone(),
            backup,
            tag: self.tag.clone(),
        })
    }
}
impl Restart {
    pub fn launch(self) -> std::io::Result<()> {
        match Command::new(&self.exe)
            .arg("--sightx-updated")
            .arg(&self.tag)
            .arg(env!("CARGO_PKG_VERSION"))
            .spawn()
        {
            Ok(_) => Ok(()),
            Err(e) => {
                let failed = self.backup.with_extension("failed");
                move_file(&self.exe, &failed)?;
                move_file(&self.backup, &self.exe)?;
                let _ = fs::remove_file(failed);
                Command::new(&self.exe).spawn()?;
                Err(e)
            }
        }
    }
}

// Derive the backup path locally. Never accept a file path from the command line.
fn parent_pid() -> Option<u32> {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, INVALID_HANDLE_VALUE},
        System::Diagnostics::ToolHelp::*,
    };
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of_val(&entry) as u32;
        let mut found = None;
        let mut ok = Process32FirstW(snapshot, &mut entry);
        while ok != 0 {
            if entry.th32ProcessID == std::process::id() {
                found = Some(entry.th32ParentProcessID);
                break;
            }
            ok = Process32NextW(snapshot, &mut entry);
        }
        CloseHandle(snapshot);
        found.filter(|pid| *pid != 0)
    }
}

fn previous_exe(exe: &Path, pid: u32, old: Option<&str>) -> Option<PathBuf> {
    let current = version(env!("CARGO_PKG_VERSION")).ok()?;
    let candidate = |v: &str| {
        let [a, b, c] = version(v).ok()?;
        if [a, b, c] >= current || v != format!("{a}.{b}.{c}") {
            return None;
        }
        Some(exe.with_extension(format!("v{v}-{pid}.bak")))
    };
    if let Some(v) = old {
        return candidate(v);
    }
    // Older updaters did not pass their version. Require a unique match.
    let suffix = format!("-{pid}.bak");
    let mut matches = fs::read_dir(exe.parent()?)
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let name = path.file_name()?.to_str()?.strip_suffix(&suffix)?;
            let (_, v) = name.rsplit_once(".v")?;
            (candidate(v)? == path).then_some(path)
        });
    let path = matches.next()?;
    matches.next().is_none().then_some(path)
}

pub fn cleanup_previous() {
    let (Ok(exe), Some(pid)) = (std::env::current_exe(), parent_pid()) else {
        return;
    };
    let arg = std::env::args_os().nth(3);
    let Some(path) = previous_exe(&exe, pid, arg.as_ref().map(|s| s.to_str().unwrap_or(""))) else {
        return;
    };
    remove_backup(&path);
}

fn remove_backup(path: &Path) {
    // The previous process or a scanner can still have the image mapped.
    for delay in [0, 80, 200, 500, 1000, 2000] {
        std::thread::sleep(std::time::Duration::from_millis(delay));
        if !fs::symlink_metadata(path).is_ok_and(|m| m.is_file()) {
            return;
        }
        let mut header = [0; 2];
        if fs::File::open(path)
            .and_then(|mut f| f.read_exact(&mut header))
            .is_ok()
        {
            if header != *b"MZ" || fs::remove_file(path).is_ok() {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cleanup_targets_only_the_previous_executable() {
        let dir =
            PathBuf::from("target/test-profiles").join(format!("cleanup-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("my.app.exe");
        let backup = dir.join("my.app.v0.8.99-321.bak");
        let other = dir.join("my.app.v0.8.99-322.bak");
        fs::write(&other, b"MZother").unwrap();
        fs::write(&backup, b"personal").unwrap();
        assert_eq!(previous_exe(&exe, 321, None), Some(backup.clone()));
        assert_eq!(
            previous_exe(&exe, 321, Some("0.8.99")),
            Some(backup.clone())
        );
        for v in ["../other", "0.9.0", "v0.8.99", "0.8.99-322.bak"] {
            assert!(previous_exe(&exe, 321, Some(v)).is_none());
        }
        remove_backup(&backup);
        assert_eq!(fs::read(&backup).unwrap(), b"personal");
        fs::write(&backup, b"MZold").unwrap();
        remove_backup(&backup);
        assert!(!backup.exists());
        assert_eq!(fs::read(&other).unwrap(), b"MZother");
    }
    #[test]
    fn failed_launch_restores_previous_file() {
        let dir =
            PathBuf::from("target/test-profiles").join(format!("rollback-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("bad.exe");
        let backup = dir.join("old.bak");
        fs::write(&exe, b"invalid replacement").unwrap();
        fs::write(&backup, b"original test placeholder").unwrap();
        let restart = Restart {
            exe: exe.clone(),
            backup,
            tag: "v1.0.0".into(),
        };
        assert!(restart.launch().is_err());
        assert_eq!(fs::read(exe).unwrap(), b"original test placeholder");
    }
    #[test]
    fn only_pinned_release_assets() {
        let mut item = serde_json::json!({"tag_name":"v1.2.3","draft":false,"prerelease":false,
            "assets":[{"name":"SHA256SUMS.txt","size":85},{"name":"SIGHTX-1.2.3-x64.exe","size":5000000,"digest":format!("sha256:{}","a".repeat(64))}]});
        let read = |v: &serde_json::Value| select(v.to_string().as_bytes(), "v1.2.3", false);
        assert!(read(&item).is_ok());
        assert!(select(item.to_string().as_bytes(), "v1.2.4", false).is_err());
        assert!(select(item.to_string().as_bytes(), "v1.2.3", true).is_err());
        for key in ["draft", "prerelease"] {
            item[key] = true.into();
            assert!(read(&item).is_err());
            item[key] = false.into();
        }
        item["assets"][1]["digest"] = serde_json::Value::Null;
        assert!(read(&item).is_err());
        assert!(version("v1.2.3/../other").is_err());
        assert!(fetch("v0.8.0", |_| Ok(())).is_err());
    }
    #[test]
    fn damaged_or_truncated_exe_keeps_original() {
        let dir =
            PathBuf::from("target/test-profiles").join(format!("update-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("portable.exe");
        let staged = dir.join("download.part");
        fs::write(&exe, b"original").unwrap();
        let asset = Asset {
            name: String::new(),
            size: 1024,
            digest: Some(
                "sha256:cfd19c9e5ed38c15d1be3865e8be648f035d917398576820fa00e5ff0bbd3784".into(),
            ),
        };
        let mut data = vec![0; 1024];
        data[..2].copy_from_slice(b"MZ");
        verify(&data[..], &asset).unwrap();
        assert!(verify(&data[..1023], &asset).is_err());
        data[42] = 1;
        fs::write(&staged, data).unwrap();
        let p = Package {
            asset,
            exe: exe.clone(),
            staged: staged.clone(),
            tag: "v1.2.3".into(),
        };
        assert!(p.install().is_err());
        assert_eq!(fs::read(&exe).unwrap(), b"original");
        assert!(!staged.exists());
    }
}
