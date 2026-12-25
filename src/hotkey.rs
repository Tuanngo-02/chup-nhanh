//! Phím tắt để chụp: lưu, đăng ký với Windows và cửa sổ đổi phím.
use crate::gfx::{Gfx, Surface};
use crate::{app_icon, down};
use std::cell::{Cell, RefCell};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

const CLASS: PCWSTR = w!("ChupNhanhHotkey");
#[cfg(not(debug_assertions))]
const KEY: PCWSTR = w!("Software\\ChupNhanh");
#[cfg(debug_assertions)]
const KEY: PCWSTR = w!("Software\\ChupNhanhDev");
const VALUE: PCWSTR = w!("Hotkey");

const ID_MAIN: i32 = 1;
const ID_PRTSC: i32 = 2;
const PRTSC: u16 = VK_SNAPSHOT.0;
const W: i32 = 520;
const H: i32 = 190;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Hotkey { mods: u16, vk: u16 }

impl Hotkey {
    const DEFAULT: Hotkey = Hotkey { mods: (MOD_CONTROL.0 | MOD_ALT.0) as u16, vk: b'X' as u16 };

    /// Chữ và số phải đi kèm Ctrl hoặc Alt, nếu không sẽ chặn việc gõ bình thường.
    fn new(vk: u16, ctrl: bool, alt: bool, shift: bool) -> Result<Self, &'static str> {
        let typing = matches!(vk, 0x30..=0x39 | 0x41..=0x5a);
        if !typing && !matches!(vk, 0x70..=0x87) && vk != PRTSC {
            return Err("Hãy dùng chữ cái, chữ số, F1–F24 hoặc Print Screen.");
        }
        if typing && !ctrl && !alt {
            return Err("Chữ cái và chữ số cần đi kèm Ctrl hoặc Alt.");
        }
        let bit = |on: bool, m: HOT_KEY_MODIFIERS| if on { m.0 as u16 } else { 0 };
        Ok(Self { mods: bit(ctrl, MOD_CONTROL) | bit(alt, MOD_ALT) | bit(shift, MOD_SHIFT), vk })
    }

    fn pack(self) -> u32 { (self.mods as u32) << 16 | self.vk as u32 }

    fn unpack(v: u32) -> Option<Self> {
        let has = |m: HOT_KEY_MODIFIERS| v >> 16 & m.0 != 0;
        Self::new(v as u16, has(MOD_CONTROL), has(MOD_ALT), has(MOD_SHIFT)).ok()
    }

    pub fn name(self) -> String {
        let mut s = String::new();
        for (m, n) in [(MOD_CONTROL, "Ctrl+"), (MOD_ALT, "Alt+"), (MOD_SHIFT, "Shift+")] {
            if self.mods as u32 & m.0 != 0 {
                s += n;
            }
        }
        match self.vk {
            PRTSC => s += "Print Screen",
            f @ 0x70..=0x87 => s += &format!("F{}", f - 0x6f),
            c => s.push(c as u8 as char),
        }
        s
    }

    fn register(self, tray: HWND, id: i32) -> bool {
        let mods = HOT_KEY_MODIFIERS(self.mods as u32) | MOD_NOREPEAT;
        unsafe { RegisterHotKey(Some(tray), id, mods, self.vk as u32).is_ok() }
    }

    fn load() -> Self {
        let (mut v, mut n) = (0u32, 4u32);
        let r = unsafe {
            RegGetValueW(HKEY_CURRENT_USER, KEY, VALUE, RRF_RT_REG_DWORD, None, Some((&raw mut v).cast()), Some(&mut n))
        };
        r.is_ok().then(|| Self::unpack(v)).flatten().unwrap_or(Self::DEFAULT)
    }

    fn save(self) -> bool {
        let v = self.pack();
        unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, KEY, VALUE, REG_DWORD.0, Some((&raw const v).cast()), 4).is_ok() }
    }
}

thread_local! {
    static CURRENT: Cell<Hotkey> = const { Cell::new(Hotkey::DEFAULT) };
    static MAIN_OK: Cell<bool> = const { Cell::new(false) };
    static PRTSC_OK: Cell<bool> = const { Cell::new(false) };
    static TRAY: Cell<HWND> = const { Cell::new(HWND(std::ptr::null_mut())) };
    static DIALOG: Cell<Option<HWND>> = const { Cell::new(None) };
    static STATUS: RefCell<(String, Status)> = const { RefCell::new((String::new(), Status::Hint)) };
}

#[derive(Clone, Copy, PartialEq)]
enum Status { Hint, Error, Done }

pub fn current() -> Hotkey { CURRENT.get() }

/// Phím tắt chính có đang hoạt động không.
pub fn active() -> bool { MAIN_OK.get() }

pub fn init(tray: HWND) {
    TRAY.set(tray);
    CURRENT.set(Hotkey::load());
    register();
}

/// Đăng ký những phím chưa giữ được; Print Screen chỉ là phím phụ, lấy được thì dùng.
pub fn register() {
    if DIALOG.get().is_some() {
        return;
    }
    if !MAIN_OK.get() {
        MAIN_OK.set(CURRENT.get().register(TRAY.get(), ID_MAIN));
    }
    if !PRTSC_OK.get() {
        PRTSC_OK.set(Hotkey { mods: 0, vk: PRTSC }.register(TRAY.get(), ID_PRTSC));
    }
}

fn release() {
    for (id, ok) in [(ID_MAIN, &MAIN_OK), (ID_PRTSC, &PRTSC_OK)] {
        if ok.replace(false) {
            let _ = unsafe { UnregisterHotKey(Some(TRAY.get()), id) };
        }
    }
}

fn set_status(text: impl Into<String>, status: Status) {
    STATUS.set((text.into(), status));
}

/// Mở cửa sổ đổi phím.
pub fn open_dialog() -> windows::core::Result<()> {
    unsafe {
        if let Some(h) = DIALOG.get() {
            let _ = SetForegroundWindow(h);
            return Ok(());
        }
        let inst: HINSTANCE = GetModuleHandleW(None)?.into();
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(dialog_proc),
            hInstance: inst,
            lpszClassName: CLASS,
            hIcon: app_icon(),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        });
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let monitor = MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(monitor, &mut info);
        let (mut dpi, mut dy) = (96, 96);
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dy);

        let (style, ex) = (WS_POPUP | WS_CAPTION | WS_SYSMENU, WS_EX_TOPMOST | WS_EX_DLGMODALFRAME);
        let mut r = RECT { left: 0, top: 0, right: W * dpi as i32 / 96, bottom: H * dpi as i32 / 96 };
        AdjustWindowRectExForDpi(&mut r, style, false, ex, dpi)?;
        let (w, h, work) = (r.right - r.left, r.bottom - r.top, info.rcWork);
        let (x, y) = ((work.left + work.right - w) / 2, (work.top + work.bottom - h) / 2);

        // Nhả phím đang dùng để cửa sổ này nhận được chính phím đó.
        release();
        set_status("Nhấn tổ hợp phím bạn muốn dùng. Esc để hủy.", Status::Hint);
        let hwnd = match CreateWindowExW(ex, CLASS, w!("Đổi phím tắt chụp màn hình"), style, x, y, w, h, None, None, Some(inst), None) {
            Ok(h) => h,
            Err(e) => {
                register();
                return Err(e);
            }
        };
        DIALOG.set(Some(hwnd));
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        Ok(())
    }
}

fn choose(hwnd: HWND, vk: u16) {
    if MAIN_OK.get() {
        return; // đã chọn xong, cửa sổ đang chờ đóng
    }
    match Hotkey::new(vk, down(VK_CONTROL), down(VK_MENU), down(VK_SHIFT)) {
        Err(e) => set_status(e, Status::Error),
        Ok(k) if !k.register(TRAY.get(), ID_MAIN) => {
            set_status(format!("{} đang được ứng dụng khác dùng. Hãy chọn phím khác.", k.name()), Status::Error);
        }
        Ok(k) => {
            MAIN_OK.set(true);
            CURRENT.set(k);
            if k.save() {
                set_status("Đã đổi phím tắt.", Status::Done);
                unsafe { SetTimer(Some(hwnd), 1, 1200, None) };
            } else {
                set_status("Dùng được lần này, nhưng không lưu được cài đặt.", Status::Error);
            }
        }
    }
    let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
}

fn paint(dc: HDC, w: i32, h: i32) {
    let k = w as f32 / W as f32;
    let g = Gfx::new(dc);
    let cx = w as f32 / 2.;
    g.fill_rect(0., 0., w as f32, h as f32, 0xffffffff);
    g.text_center("Phím tắt hiện tại", (cx, 28. * k), 14. * k, false, 0xff666666);
    g.fill_rect(60. * k, 50. * k, w as f32 - 120. * k, 56. * k, 0xffeaf3fd);
    g.text_center(&CURRENT.get().name(), (cx, 78. * k), 26. * k, true, 0xff1565c0);
    STATUS.with_borrow(|(text, status)| {
        let color = match status {
            Status::Hint => 0xff222222,
            Status::Error => 0xffc62828,
            Status::Done => 0xff2e7d32,
        };
        g.text_center(text, (cx, 134. * k), 14. * k, false, color);
    });
    let note = "Bấm mà không thấy phản hồi: phím đó đã bị ứng dụng khác giữ.";
    g.text_center(note, (cx, 162. * k), 12. * k, false, 0xff777777);
}

unsafe extern "system" fn dialog_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let vk = VIRTUAL_KEY(wp.0 as u16);
    unsafe {
        match msg {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut ps);
                let mut r = RECT::default();
                let _ = GetClientRect(hwnd, &mut r);
                if let Ok(s) = Surface::new(r.right, r.bottom) {
                    paint(s.dc, r.right, r.bottom);
                    let _ = BitBlt(dc, 0, 0, r.right, r.bottom, Some(s.dc), 0, 0, SRCCOPY);
                }
                let _ = EndPaint(hwnd, &ps);
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_KEYDOWN if vk == VK_ESCAPE => {
                let _ = DestroyWindow(hwnd);
            }
            // Alt+F4 vẫn đóng cửa sổ như thường lệ.
            WM_SYSKEYDOWN if vk == VK_F4 && !down(VK_CONTROL) => return DefWindowProcW(hwnd, msg, wp, lp),
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let modifier = matches!(vk, VK_CONTROL | VK_MENU | VK_SHIFT | VK_LWIN | VK_RWIN | VK_CAPITAL);
                if !modifier && vk != VK_SNAPSHOT && !down(VK_LWIN) && !down(VK_RWIN) {
                    choose(hwnd, vk.0);
                }
            }
            // Windows chỉ báo Print Screen lúc nhả phím.
            WM_KEYUP | WM_SYSKEYUP if vk == VK_SNAPSHOT => choose(hwnd, vk.0),
            WM_SYSCHAR => {}
            WM_TIMER => {
                let _ = DestroyWindow(hwnd);
            }
            WM_DESTROY => {
                DIALOG.set(None);
                register();
                crate::refresh_tray();
            }
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        }
        LRESULT(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_names_and_storage() {
        assert_eq!(Hotkey::DEFAULT.name(), "Ctrl+Alt+X");
        assert_eq!(Hotkey::new(b'X' as u16, true, true, false), Ok(Hotkey::DEFAULT));
        assert!(Hotkey::new(b'X' as u16, false, false, true).is_err());
        assert!(Hotkey::new(VK_SPACE.0, true, false, false).is_err());
        assert_eq!(Hotkey::new(VK_F8.0, false, false, false).unwrap().name(), "F8");
        let k = Hotkey::new(PRTSC, true, false, true).unwrap();
        assert_eq!(k.name(), "Ctrl+Shift+Print Screen");
        assert_eq!(Hotkey::unpack(k.pack()), Some(k));
        assert_eq!(Hotkey::unpack(0), None);
        assert_eq!(Hotkey::unpack(b'A' as u32), None);
    }

    #[test]
    fn dialog_picture() {
        crate::gfx::startup();
        std::fs::create_dir_all("target/shots").unwrap();
        set_status("Ctrl+Shift+Print Screen đang được ứng dụng khác dùng. Hãy chọn phím khác.", Status::Error);
        let mut s = Surface::new(W, H).unwrap();
        paint(s.dc, W, H);
        let px = s.px().iter().map(|p| p | 0xff00_0000).collect();
        assert!(crate::gfx::Image { w: W, h: H, px }.save("target/shots/5-hotkey.png"));
    }
}
