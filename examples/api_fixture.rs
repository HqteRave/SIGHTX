#[link(name = "kernel32")]
extern "system" {
    fn LoadLibraryExW(path: *const u16, file: usize, flags: u32) -> usize;
}
fn main() {
    for dll in std::env::args().skip(1) {
        let name: Vec<u16> = dll.encode_utf16().chain([0]).collect();
        assert_ne!(unsafe { LoadLibraryExW(name.as_ptr(), 0, 0x800) }, 0);
    }
    println!("ready");
    let _ = std::io::stdin().read_line(&mut String::new());
}
