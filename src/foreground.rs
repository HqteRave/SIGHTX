use crate::gpu::Api;
use std::{
    io::{BufRead, BufReader, Read},
    os::windows::fs::MetadataExt,
    time::{Duration, Instant},
};
use windows_sys::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, GetLastError, ERROR_NO_MORE_FILES, HWND, INVALID_HANDLE_VALUE},
    System::Diagnostics::ToolHelp::*,
    UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId, IsIconic,
    },
};

#[derive(Default)]
struct Modules {
    dx: bool,
    vk: bool,
    gl: bool,
}
impl Modules {
    fn observe(&mut self, name: &str) {
        match name.to_ascii_lowercase().as_str() {
            "d3d12.dll" | "d3d12core.dll" => self.dx = true,
            "vulkan-1.dll" => self.vk = true,
            "opengl32.dll" => self.gl = true,
            _ => {}
        }
    }
    // A loader is evidence, not proof of presentation. Never guess between APIs.
    fn unique(&self) -> Option<Api> {
        match (self.dx, self.vk, self.gl) {
            (true, false, false) => Some(Api::Dx12),
            (false, true, false) => Some(Api::Vulkan),
            (false, false, true) => Some(Api::OpenGl),
            _ => None,
        }
    }
}
fn window_pid(hwnd: HWND) -> u32 {
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, &mut pid);
    }
    pid
}
// STALZONE does not expose its graphics modules. Match the game window
// using the public desktop title and process list, never the launcher's title.
fn stalzone_window(hwnd: HWND, pid: u32) -> bool {
    if pid == 0 || pid == std::process::id() {
        return false;
    }
    unsafe {
        let mut buf = [0u16; 128];
        let len = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        if len <= 0
            || !String::from_utf16_lossy(&buf[..len as usize])
                .trim()
                .eq_ignore_ascii_case("STALZONE")
        {
            return false;
        }
        let list = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if list == INVALID_HANDLE_VALUE {
            return false;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut found = Process32FirstW(list, &mut entry);
        let mut game = false;
        while found != 0 {
            if entry.th32ProcessID == pid {
                let n = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                game = String::from_utf16_lossy(&entry.szExeFile[..n])
                    .eq_ignore_ascii_case("stalzoner.exe");
                break;
            }
            found = Process32NextW(list, &mut entry);
        }
        CloseHandle(list);
        game
    }
}
// Compare NT file times so a previous launch cannot authorize this window.
fn started(pid: u32) -> Option<u64> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let [mut start, mut end, mut kernel, mut user] = std::mem::zeroed();
        let ok = GetProcessTimes(h, &mut start, &mut end, &mut kernel, &mut user);
        CloseHandle(h);
        (ok != 0).then_some(((start.dwHighDateTime as u64) << 32) | start.dwLowDateTime as u64)
    }
}

fn backend(name: &str) -> Option<Api> {
    match name.trim().to_ascii_lowercase().as_str() {
        "dx12" | "d3d12" => Some(Api::Dx12),
        "vulkan" => Some(Api::Vulkan),
        "gl" | "opengl" => Some(Api::OpenGl),
        _ => None,
    }
}

fn renderer(input: impl Read) -> Option<Api> {
    let mut detected = None;
    let mut line = Vec::new();
    let mut reader = BufReader::new(input.take(64 * 1024));
    while reader.read_until(b'\n', &mut line).ok()? > 0 {
        if let Ok(s) = std::str::from_utf8(&line) {
            let msg = s
                .split_once("] [main/INFO] ")
                .map(|(_, msg)| msg.trim_end())
                .unwrap_or("");
            if let Some(record) = msg.strip_prefix("Renderer ready in ") {
                let (_, name) = record.rsplit_once(" (")?;
                detected = backend(name.strip_suffix(')')?);
            } else if let Some(record) = msg.strip_prefix("GPU: ") {
                // Some builds log only the selected GPU. Ignore adapter candidates
                // and parenthesized parts of the device name such as Intel(R).
                detected = record.split(" (").skip(1).find_map(|fields| {
                    let (name, _) = fields.split_once(',')?;
                    backend(name)
                });
            }
        }
        line.clear();
    }
    detected
}

fn stalzone_api(pid: u32) -> Option<Api> {
    let start = started(pid)?;
    let path = std::path::PathBuf::from(std::env::var_os("APPDATA")?)
        .join(r"EXBO\runtime\stalcraft\logs\client.log");
    let file = std::fs::File::open(path).ok()?;
    let created = file.metadata().ok()?.creation_time();
    if created < start || created - start > 300 * 10_000_000 {
        return None;
    }
    renderer(file)
}
fn inspect(pid: u32) -> Option<Api> {
    if pid == 0 || pid == std::process::id() {
        return None;
    }
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, pid);
        if snapshot == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut entry: MODULEENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<MODULEENTRY32W>() as u32;
        let mut modules = Modules::default();
        let mut found = Module32FirstW(snapshot, &mut entry);
        while found != 0 {
            let end = entry
                .szModule
                .iter()
                .position(|&u| u == 0)
                .unwrap_or(entry.szModule.len());
            modules.observe(&String::from_utf16_lossy(&entry.szModule[..end]));
            found = Module32NextW(snapshot, &mut entry);
        }
        let complete = GetLastError() == ERROR_NO_MORE_FILES;
        CloseHandle(snapshot);
        if complete {
            modules.unique()
        } else {
            None
        }
    }
}
#[derive(Default)]
pub struct Foreground {
    hwnd: usize,
    stalzone: bool,
    pid: u32,
    checked: Option<Instant>,
    api: Option<Api>,
}
impl Foreground {
    pub fn matches(&mut self, api: Api) -> bool {
        let hwnd = unsafe { GetForegroundWindow() };
        if hwnd.is_null() || unsafe { IsIconic(hwnd) != 0 } {
            *self = Self::default();
            return false;
        }
        self.matches_window(hwnd, api)
    }
    fn matches_window(&mut self, hwnd: HWND, api: Api) -> bool {
        let pid = window_pid(hwnd);
        if pid == std::process::id() || pid == 0 {
            *self = Self::default();
            return false;
        }
        if self.pid != pid || self.hwnd != hwnd as usize {
            self.pid = pid;
            self.hwnd = hwnd as usize;
            self.checked = None;
            self.api = None;
            self.stalzone = false;
        }
        // STALZONE initializes its renderer once per launch. Retry during startup.
        if !(self.stalzone && self.api.is_some())
            && self
                .checked
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(2))
        {
            self.stalzone = stalzone_window(hwnd, pid);
            self.api = if self.stalzone {
                stalzone_api(pid)
            } else {
                inspect(pid)
            };
            self.checked = Some(Instant::now());
        }
        self.api == Some(api)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn live_stalzone_window() {
        let Ok(handle) = std::env::var("SIGHTX_TEST_GAME_HWND") else {
            return;
        };
        let hwnd = handle.parse::<usize>().unwrap() as HWND;
        let mut foreground = Foreground::default();
        let expected = stalzone_api(window_pid(hwnd)).expect("current renderer");
        for api in Api::ALL {
            assert_eq!(foreground.matches_window(hwnd, api), api == expected);
            assert!(foreground.stalzone);
        }
        assert!(!foreground.matches_window(std::ptr::null_mut(), Api::Dx12));
    }
    #[test]
    fn selected_gpu_without_ready_marker() {
        for (name, expected) in [
            ("Dx12", Some(Api::Dx12)),
            ("Vulkan", Some(Api::Vulkan)),
            ("Gl", Some(Api::OpenGl)),
            ("Dx11", None),
        ] {
            let log = format!("[time] [main/INFO] adapter candidate: GPU (Dx12, Cpu), supported: true\n[time] [main/INFO] GPU: Device (TM) ({name}, DiscreteGpu, driver 1.0 ), array layers 2048\r\n");
            assert_eq!(renderer(log.as_bytes()), expected);
        }
        assert_eq!(renderer(&b"[time] [main/INFO] GPU: Device (Dx12, Cpu)\n[time] [main/INFO] Renderer ready in 10ms (Vulkan)\n"[..]),Some(Api::Vulkan));
    }
    #[test]
    fn only_initialized_renderer_counts() {
        for (name, api) in [
            ("Dx12", Api::Dx12),
            ("Vulkan", Api::Vulkan),
            ("Gl", Api::OpenGl),
            ("OpenGL", Api::OpenGl),
        ] {
            let log=format!("[time] [main/INFO] adapter candidate: GPU (Dx12, DiscreteGpu)\n[time] [main/INFO] Renderer ready in 332.9203ms ({name})\r\n");
            assert_eq!(renderer(log.as_bytes()), Some(api));
        }
        assert_eq!(
            renderer(&b"DX12 shaders\n[time] [main/INFO] Renderer ready in 1ms (Other)\n"[..]),
            None
        );
        assert_eq!(renderer(&b"adapter candidate: (Vulkan)\n"[..]), None);
    }
    #[test]
    fn system_loaders() {
        use std::{
            io::{BufRead, BufReader},
            process::{Command, Stdio},
        };
        let Some(fixture) = std::env::var_os("SIGHTX_TEST_API_FIXTURE") else {
            return;
        };
        for (names, expected) in [
            ("d3d12.dll", Some(Api::Dx12)),
            ("vulkan-1.dll", Some(Api::Vulkan)),
            ("opengl32.dll", Some(Api::OpenGl)),
            ("d3d12.dll vulkan-1.dll", None),
            ("", None),
        ] {
            let mut child = Command::new(&fixture)
                .args(names.split_whitespace())
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            let mut ready = String::new();
            BufReader::new(child.stdout.take().unwrap())
                .read_line(&mut ready)
                .unwrap();
            let actual = inspect(child.id());
            drop(child.stdin.take());
            assert!(child.wait().unwrap().success());
            assert_eq!(ready.trim(), "ready");
            assert_eq!(actual, expected, "{names}");
        }
    }
    #[test]
    fn exclusive_api_selection() {
        for (name, api) in [
            ("D3D12.dll", Api::Dx12),
            ("vulkan-1.dll", Api::Vulkan),
            ("OPENGL32.DLL", Api::OpenGl),
        ] {
            let mut modules = Modules::default();
            modules.observe("dxgi.dll");
            assert_eq!(modules.unique(), None);
            modules.observe(name);
            assert_eq!(modules.unique(), Some(api));
            modules.observe(if api == Api::Vulkan {
                "d3d12.dll"
            } else {
                "vulkan-1.dll"
            });
            assert_eq!(modules.unique(), None);
        }
        assert_eq!(inspect(0), None);
    }
}
