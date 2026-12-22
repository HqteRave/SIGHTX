use std::io;
use winreg::{enums::*, RegKey};
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
fn command() -> io::Result<String> {
    Ok(format!("\"{}\"", std::env::current_exe()?.display()))
}
pub fn enabled() -> io::Result<bool> {
    read_at(RUN)
}
fn read_at(path: &str) -> io::Result<bool> {
    let user = RegKey::predef(HKEY_CURRENT_USER);
    let value: io::Result<String> = user.open_subkey(path).and_then(|k| k.get_value("SIGHTX"));
    match value {
        Ok(s) => Ok(s.eq_ignore_ascii_case(&command()?)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}
pub fn set(on: bool) -> io::Result<()> {
    write_at(RUN, on)
}
fn write_at(path: &str, on: bool) -> io::Result<()> {
    let user = RegKey::predef(HKEY_CURRENT_USER);
    if on {
        let (k, _) = user.create_subkey(path)?;
        k.set_value("SIGHTX", &command()?)?
    } else if read_at(path)? {
        user.open_subkey_with_flags(path, KEY_SET_VALUE)?
            .delete_value("SIGHTX")?
    }
    if read_at(path)? != on {
        return Err(io::Error::other("Startup state mismatch"));
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn startup_roundtrip_in_isolated_key() {
        let path = format!(
            r"Software\SIGHTX-Test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        assert!(!read_at(&path).unwrap());
        write_at(&path, true).unwrap();
        let user = RegKey::predef(HKEY_CURRENT_USER);
        let actual: String = user
            .open_subkey(&path)
            .unwrap()
            .get_value("SIGHTX")
            .unwrap();
        assert_eq!(actual, command().unwrap());
        write_at(&path, false).unwrap();
        assert!(!read_at(&path).unwrap());
        user.delete_subkey(&path).unwrap();
    }
}
