//! Báo và cài bản mới từ GitHub. Chỉ hỏi số phiên bản mới nhất, không gửi gì về người dùng;
//! không bao giờ tự cài khi chưa được đồng ý.
use crate::{APP, error, notify_update, tray};
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};
use windows::Win32::Foundation::*;
use windows::Win32::Networking::WinHttp::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, w};

const HOST: PCWSTR = w!("github.com");
const RELEASES: &str = "/Tuanngo-02/chup-nhanh/releases";
const DAY: u32 = 24 * 60 * 60;
const MAX_SIZE: usize = 64 << 20;

#[cfg(not(debug_assertions))]
const KEY: PCWSTR = w!("Software\\ChupNhanh");
#[cfg(debug_assertions)]
const KEY: PCWSTR = w!("Software\\ChupNhanhDev");
const AUTO: PCWSTR = w!("AutoUpdate");
const LAST: PCWSTR = w!("LastUpdateCheck");

/// Luồng nền gửi về cửa sổ khay khi xong việc; kết quả nằm trong DONE.
pub const WM_UPDATE: u32 = WM_APP + 4;
static DONE: Mutex<Vec<Done>> = Mutex::new(Vec::new());

type Res<T> = Result<T, String>;

enum Done { Checked { manual: bool, latest: Res<Version> }, Downloaded(Res<PathBuf>) }

#[derive(Clone, Copy, PartialEq, PartialOrd, Debug)]
pub struct Version(u32, u32, u32);

impl Version {
    /// Chỉ nhận đúng dạng a.b.c, vì chuỗi này được ghép vào đường dẫn.
    fn parse(s: &str) -> Option<Self> {
        let mut it = s.split('.').map(|p| {
            let digits = !p.is_empty() && p.len() <= 6 && p.bytes().all(|b| b.is_ascii_digit());
            digits.then(|| p.parse().ok()).flatten()
        });
        let v = Self(it.next()??, it.next()??, it.next()??);
        it.next().is_none().then_some(v)
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

thread_local! {
    static PENDING: Cell<Option<Version>> = const { Cell::new(None) };
    static READY: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
    static BUSY: Cell<bool> = const { Cell::new(false) };
}

pub fn current() -> Version {
    // Bản debug giả làm bản cũ được, để thử phần cập nhật.
    #[cfg(debug_assertions)]
    if let Some(v) = std::env::var("CHUPNHANH_VERSION").ok().and_then(|v| Version::parse(&v)) {
        return v;
    }
    Version::parse(env!("CARGO_PKG_VERSION")).expect("phiên bản trong Cargo.toml phải có dạng a.b.c")
}

/// Bản mới đã tìm thấy, chờ người dùng đồng ý.
pub fn pending() -> Option<Version> { PENDING.get() }

pub fn busy() -> bool { BUSY.get() }

// ---- Cài đặt ----

fn read(name: PCWSTR) -> Option<u32> {
    let (mut v, mut n) = (0u32, 4u32);
    let r = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, KEY, name, RRF_RT_REG_DWORD, None, Some((&raw mut v).cast()), Some(&mut n))
    };
    r.is_ok().then_some(v)
}

fn write(name: PCWSTR, v: u32) -> bool {
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, KEY, name, REG_DWORD.0, Some((&raw const v).cast()), 4).is_ok() }
}

pub fn auto_enabled() -> bool { read(AUTO) != Some(0) }

pub fn toggle_auto() {
    if !write(AUTO, !auto_enabled() as u32) {
        error("Không lưu được cài đặt cập nhật.");
    }
}

fn now() -> u32 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as u32)
}

// ---- Luồng xử lý ----

fn in_background(work: impl FnOnce() -> Done + Send + 'static) {
    BUSY.set(true);
    let target = tray().0 as isize;
    std::thread::spawn(move || {
        let done = work();
        DONE.lock().unwrap().push(done);
        let _ = unsafe { PostMessageW(Some(HWND(target as _)), WM_UPDATE, WPARAM(0), LPARAM(0)) };
    });
}

/// Gọi định kỳ; mỗi ngày chỉ hỏi một lần. Mất mạng thì lần gọi sau thử lại.
pub fn auto_check() {
    let due = read(LAST).is_none_or(|t| now().abs_diff(t) >= DAY);
    if due && auto_enabled() && !BUSY.get() {
        check(false);
    }
}

pub fn check(manual: bool) {
    if !BUSY.get() {
        in_background(move || Done::Checked { manual, latest: latest() });
    }
}

/// Xử lý kết quả từ luồng nền, trên luồng giao diện.
pub fn on_done() {
    let Some(done) = DONE.lock().unwrap().pop() else { return };
    BUSY.set(false);
    match done {
        Done::Checked { manual, latest: Ok(v) } => {
            write(LAST, now());
            PENDING.set((v > current()).then_some(v));
            match (pending(), manual) {
                (Some(_), true) => offer(),
                (Some(v), false) => notify_update(&format!("Đã có bản {v}. Bấm vào đây để cập nhật.")),
                (None, true) => info(&format!("Bạn đang dùng bản mới nhất ({}).", current())),
                (None, false) => {}
            }
        }
        Done::Checked { manual: true, latest: Err(e) } => error(&format!("Không kiểm tra được bản mới.\n{e}")),
        Done::Checked { .. } => {}
        Done::Downloaded(Ok(path)) => READY.set(Some(path)),
        Done::Downloaded(Err(e)) => error(&format!("Không tải được bản mới.\n{e}")),
    }
}

fn info(text: &str) {
    unsafe { MessageBoxW(None, &HSTRING::from(text), APP, MB_ICONINFORMATION | MB_TOPMOST | MB_SETFOREGROUND) };
}

/// Hỏi người dùng rồi mới tải và cài.
pub fn offer() {
    let Some(v) = pending() else { return };
    if BUSY.replace(true) {
        return;
    }
    let installed = std::env::current_exe().is_ok_and(|e| e.with_file_name("unins000.exe").exists());
    let text = if installed {
        format!("Đã có Chụp Nhanh {v} (bạn đang dùng {}).\n\nTải và cài ngay? Ứng dụng sẽ tự mở lại sau vài giây.", current())
    } else {
        format!("Đã có Chụp Nhanh {v} (bạn đang dùng {}).\n\nBản Portable cần tải tay. Mở trang tải về?", current())
    };
    let style = MB_YESNO | MB_ICONQUESTION | MB_TOPMOST | MB_SETFOREGROUND;
    let yes = unsafe { MessageBoxW(None, &HSTRING::from(text), w!("Cập nhật Chụp Nhanh"), style) } == IDYES;
    BUSY.set(false);
    if yes && installed {
        in_background(move || Done::Downloaded(download(v)));
    } else if yes {
        let url = HSTRING::from(format!("https://github.com{RELEASES}/latest"));
        unsafe { ShellExecuteW(None, w!("open"), &url, None, None, SW_SHOWNORMAL) };
    }
}

pub fn ready() -> bool { READY.with_borrow(|r| r.is_some()) }

/// Chạy bộ cài đã tải. Trả về true thì ứng dụng cần thoát để file được thay.
pub fn install() -> bool {
    let Some(path) = READY.take() else { return false };
    match std::process::Command::new(&path).args(["/SILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/update=1"]).spawn() {
        Ok(_) => true,
        Err(e) => {
            error(&format!("Không chạy được bộ cài.\n{e}"));
            false
        }
    }
}

// ---- Mạng ----

struct Handle(*mut c_void);

impl Handle {
    fn new(h: *mut c_void) -> Res<Self> {
        if h.is_null() { Err(windows::core::Error::from_thread().message()) } else { Ok(Self(h)) }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

/// Phản hồi HTTPS; thứ tự trường quyết định thứ tự đóng.
struct Response { request: Handle, _connect: Handle, _session: Handle }

impl Response {
    fn get(path: &str, redirects: bool) -> Res<Self> {
        let text = |e: windows::core::Error| e.message();
        unsafe {
            let none = PCWSTR::null();
            let session = Handle::new(WinHttpOpen(w!("ChupNhanh"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, none, none, 0))?;
            WinHttpSetTimeouts(session.0, 10_000, 10_000, 15_000, 30_000).map_err(text)?;
            let connect = Handle::new(WinHttpConnect(session.0, HOST, 443, 0))?;
            let path = HSTRING::from(path);
            let request =
                Handle::new(WinHttpOpenRequest(connect.0, w!("GET"), &path, none, none, null(), WINHTTP_FLAG_SECURE))?;
            if !redirects {
                let off = WINHTTP_DISABLE_REDIRECTS.to_ne_bytes();
                WinHttpSetOption(Some(request.0), WINHTTP_OPTION_DISABLE_FEATURE, Some(&off)).map_err(text)?;
            }
            WinHttpSendRequest(request.0, None, None, 0, 0, 0).map_err(text)?;
            WinHttpReceiveResponse(request.0, null_mut()).map_err(text)?;
            Ok(Self { request, _connect: connect, _session: session })
        }
    }

    fn number(&self, query: u32) -> Option<u32> {
        let (mut v, mut n) = (0u32, 4u32);
        let level = query | WINHTTP_QUERY_FLAG_NUMBER;
        let out = Some((&raw mut v).cast());
        unsafe { WinHttpQueryHeaders(self.request.0, level, PCWSTR::null(), out, &mut n, null_mut()) }.ok()?;
        Some(v)
    }

    fn location(&self) -> Option<String> {
        let mut buf = [0u16; 1024];
        let mut n = size_of_val(&buf) as u32;
        let out = Some(buf.as_mut_ptr().cast());
        unsafe { WinHttpQueryHeaders(self.request.0, WINHTTP_QUERY_LOCATION, PCWSTR::null(), out, &mut n, null_mut()) }.ok()?;
        String::from_utf16(&buf[..n as usize / 2]).ok()
    }

    fn body(&self) -> Res<Vec<u8>> {
        let (mut all, mut buf) = (vec![], vec![0u8; 64 << 10]);
        loop {
            let mut n = 0;
            unsafe { WinHttpReadData(self.request.0, buf.as_mut_ptr().cast(), buf.len() as u32, &mut n) }
                .map_err(|e| e.message())?;
            if n == 0 {
                return Ok(all);
            }
            all.extend_from_slice(&buf[..n as usize]);
            if all.len() > MAX_SIZE {
                return Err("File tải về lớn bất thường.".into());
            }
        }
    }
}

/// Trang "latest" chuyển hướng tới .../releases/tag/vX.Y.Z, đủ để biết phiên bản mới nhất.
fn latest() -> Res<Version> {
    let to = Response::get(&format!("{RELEASES}/latest"), false)?.location();
    tag_version(&to.unwrap_or_default()).ok_or_else(|| "GitHub trả lời không như mong đợi.".into())
}

fn tag_version(location: &str) -> Option<Version> {
    Version::parse(location.rsplit_once("/releases/tag/v")?.1)
}

fn download(v: Version) -> Res<PathBuf> {
    save(v, &std::env::temp_dir().join("ChupNhanh-Update"))
}

fn save(v: Version, dir: &Path) -> Res<PathBuf> {
    let name = format!("ChupNhanh-Setup-{v}.exe");
    let r = Response::get(&format!("{RELEASES}/download/v{v}/{name}"), true)?;
    match r.number(WINHTTP_QUERY_STATUS_CODE) {
        Some(200) => {}
        code => return Err(format!("GitHub trả về mã {}.", code.unwrap_or(0))),
    }
    let size = r.number(WINHTTP_QUERY_CONTENT_LENGTH);
    let body = r.body()?;
    if size != Some(body.len() as u32) || !body.starts_with(b"MZ") {
        return Err("File tải về không đầy đủ, hãy thử lại.".into());
    }
    let path = dir.join(name);
    (|| {
        std::fs::create_dir_all(dir)?;
        let mut f = std::fs::File::create(&path)?;
        f.write_all(&body)?;
        f.sync_all()
    })()
    .map_err(|e: std::io::Error| e.to_string())?;
    Ok(path)
}

/// Xóa bộ cài đã dùng xong ở lần cập nhật trước.
pub fn clean_up() {
    let dir = std::env::temp_dir().join("ChupNhanh-Update");
    let _ = std::fs::remove_file(dir.join(format!("ChupNhanh-Setup-{}.exe", current())));
    let _ = std::fs::remove_dir(dir); // chỉ xóa được khi trống
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        let v = |s| Version::parse(s);
        assert_eq!(v("1.2.0"), Some(Version(1, 2, 0)));
        assert!(v("1.10.0") > v("1.9.9") && v("2.0.0") > v("1.99.99"));
        for bad in ["", "1.2", "1.2.3.4", "1.2.x", "1..2", "+1.2.3", "1.2.3/../x", "1.2.-3", "1.2.3-beta"] {
            assert_eq!(v(bad), None, "{bad}");
        }
        assert_eq!(tag_version("https://github.com/a/b/releases/tag/v1.2.3"), Some(Version(1, 2, 3)));
        assert_eq!(tag_version("https://github.com/login"), None);
    }

    /// Cần mạng: cargo test -- --ignored network
    #[test]
    #[ignore = "cần mạng"]
    fn network() {
        let v = latest().unwrap();
        println!("mới nhất: {v}");
        assert!(v >= Version(1, 1, 0));
        let dir = Path::new("target/update-test");
        println!("đã tải: {}", save(v, dir).unwrap().display());
        println!("bản không tồn tại: {}", save(Version(0, 0, 1), dir).unwrap_err());
    }
}
