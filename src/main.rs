#![windows_subsystem = "windows"]
//! Chụp Nhanh: chạy nền ở khay hệ thống, bấm phím tắt để chụp và ghi chú.
mod cursor;
mod editor;
mod gfx;
mod hotkey;
mod update;

use editor::{Action, Cursor, Editor, Monitor, Prefs, Rect};
use gfx::{Image, Surface};
use std::cell::{Cell, RefCell};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::StructuredStorage::{CreateStreamOnHGlobal, GetHGlobalFromStream};
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::CF_DIB;
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Controls::Dialogs::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::Ime::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, HSTRING, PCWSTR, PWSTR, w};

const APP: PCWSTR = w!("Chụp Nhanh");
// Bản debug dùng tên riêng để chạy song song với bản đã cài.
#[cfg(not(debug_assertions))]
const TRAY_CLASS: PCWSTR = w!("ChupNhanhTray");
#[cfg(debug_assertions)]
const TRAY_CLASS: PCWSTR = w!("ChupNhanhTrayDev");
#[cfg(not(debug_assertions))]
const MUTEX: PCWSTR = w!("ChupNhanhMutex");
#[cfg(debug_assertions)]
const MUTEX: PCWSTR = w!("ChupNhanhMutexDev");
const OVERLAY_CLASS: PCWSTR = w!("ChupNhanhOverlay");
const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const RUN_NAME: PCWSTR = w!("ChupNhanh");

const WM_TRAY: u32 = WM_APP + 1;
const WM_CAPTURE: u32 = WM_APP + 2;
const WM_CHANGE_HOTKEY: u32 = WM_APP + 3;

const CMD_CAPTURE: usize = 1;
const CMD_AUTOSTART: usize = 2;
const CMD_EXIT: usize = 3;
const CMD_HOTKEY: usize = 4;
const CMD_UPDATE: usize = 5;
const CMD_AUTO_UPDATE: usize = 6;
const TIMER: usize = 1;
const TIMER_UPDATE: usize = 2;
const TIMER_INSTALL: usize = 3;

thread_local! {
    static EDITOR: RefCell<Option<Editor>> = const { RefCell::new(None) };
    static TRAY: Cell<HWND> = const { Cell::new(HWND(std::ptr::null_mut())) };
    static PREFS: Cell<Prefs> = const { Cell::new(Prefs::DEFAULT) };
    /// Thông báo đang hiện là về bản mới, bấm vào thì mở phần cập nhật.
    static UPDATE_BALLOON: Cell<bool> = const { Cell::new(false) };
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
}

fn main() {
    if let Err(e) = run() {
        error(&format!("Không khởi động được: {e}"));
    }
}

fn error(text: &str) {
    unsafe { MessageBoxW(None, &HSTRING::from(text), APP, MB_ICONERROR | MB_TOPMOST | MB_SETFOREGROUND) };
}

fn run() -> windows::core::Result<()> {
    unsafe {
        // Mở lần hai thì yêu cầu bản đang chạy chụp luôn.
        let _mutex = CreateMutexW(None, false, MUTEX)?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if let Ok(h) = FindWindowW(TRAY_CLASS, PCWSTR::null()) {
                let mut pid = 0;
                GetWindowThreadProcessId(h, Some(&mut pid));
                let _ = AllowSetForegroundWindow(pid);
                let _ = PostMessageW(Some(h), WM_CAPTURE, WPARAM(0), LPARAM(0));
            }
            return Ok(());
        }
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        gfx::startup();

        let inst: HINSTANCE = GetModuleHandleW(None)?.into();
        for (name, proc) in [(TRAY_CLASS, tray_proc as unsafe extern "system" fn(_, _, _, _) -> _), (OVERLAY_CLASS, overlay_proc)] {
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: inst,
                lpszClassName: name,
                hIcon: app_icon(),
                ..Default::default()
            });
        }
        let tray = CreateWindowExW(
            WS_EX_TOOLWINDOW, TRAY_CLASS, APP, WS_POPUP, 0, 0, 0, 0, None, None, Some(inst), None,
        )?;
        TRAY.set(tray);
        TASKBAR_CREATED.set(RegisterWindowMessageW(w!("TaskbarCreated")));

        hotkey::init(tray);
        notify(NIM_ADD, None);
        let name = hotkey::current().name();
        if !hotkey::active() {
            let text = format!("{name} đang bị ứng dụng khác giữ. Nhấp phải vào biểu tượng này, chọn Đổi phím tắt.");
            notify(NIM_MODIFY, Some(&text));
        } else if std::env::args().any(|a| a == "--updated") {
            notify(NIM_MODIFY, Some(&format!("Đã cập nhật lên bản {}.", update::current())));
        } else if !std::env::args().any(|a| a == "--tray") {
            notify(NIM_MODIFY, Some(&format!("Đang chạy ở khay hệ thống. Bấm {name} để chụp.")));
        }

        update::clean_up();
        // Lần đầu sau 30 giây để không làm chậm lúc mở máy.
        SetTimer(Some(tray), TIMER_UPDATE, 30_000, None);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        Ok(())
    }
}

fn app_icon() -> HICON {
    unsafe {
        let inst = GetModuleHandleW(None).ok().map(HINSTANCE::from);
        LoadIconW(inst, PCWSTR(1 as _)).unwrap_or_default()
    }
}

// ---- Khay hệ thống ----

fn copy_wide(dst: &mut [u16], s: &str) {
    let n = dst.len() - 1;
    for (d, u) in dst[..n].iter_mut().zip(s.encode_utf16()) {
        *d = u;
    }
}

fn notify(op: NOTIFY_ICON_MESSAGE, balloon: Option<&str>) {
    let mut d = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: TRAY.get(),
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: WM_TRAY,
        hIcon: app_icon(),
        ..Default::default()
    };
    let tip = if hotkey::active() { format!("Chụp Nhanh ({})", hotkey::current().name()) } else { "Chụp Nhanh: bấm để chụp".into() };
    copy_wide(&mut d.szTip, &tip);
    if let Some(text) = balloon {
        UPDATE_BALLOON.set(false);
        d.uFlags |= NIF_INFO;
        copy_wide(&mut d.szInfoTitle, "Chụp Nhanh");
        copy_wide(&mut d.szInfo, text);
    }
    let _ = unsafe { Shell_NotifyIconW(op, &d) };
}

fn notify_update(text: &str) {
    notify(NIM_MODIFY, Some(text));
    UPDATE_BALLOON.set(true);
}

fn tray() -> HWND {
    TRAY.get()
}

fn refresh_tray() {
    notify(NIM_MODIFY, None);
}

fn autostart_enabled() -> bool {
    unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_NAME, RRF_RT_REG_SZ, None, None, None).is_ok() }
}

fn toggle_autostart() {
    unsafe {
        let result = if autostart_enabled() {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_NAME)
        } else {
            let exe = std::env::current_exe().unwrap_or_default();
            let cmd = HSTRING::from(format!("\"{}\" --tray", exe.display()));
            let bytes = (cmd.len() as u32 + 1) * 2;
            RegSetKeyValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_NAME, REG_SZ.0, Some(cmd.as_ptr().cast()), bytes)
        };
        if result.is_err() {
            error("Không thay đổi được cài đặt khởi động cùng Windows.");
        }
    }
}

unsafe fn show_menu(hwnd: HWND) {
    unsafe {
        hotkey::register();
        let Ok(menu) = CreatePopupMenu() else { return };
        let key = if hotkey::active() { hotkey::current().name() } else { "phím đang bị chiếm".into() };
        let label = HSTRING::from(format!("Chụp màn hình\t{key}"));
        let check = if autostart_enabled() { MF_CHECKED } else { MF_UNCHECKED };
        let _ = AppendMenuW(menu, MF_STRING, CMD_CAPTURE, &label);
        let _ = AppendMenuW(menu, MF_STRING, CMD_HOTKEY, w!("Đổi phím tắt…"));
        let _ = AppendMenuW(menu, MF_STRING | check, CMD_AUTOSTART, w!("Khởi động cùng Windows"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let label = match update::pending() {
            _ if update::busy() => "Đang cập nhật…".into(),
            Some(v) => format!("Cập nhật lên {v}…"),
            None => format!("Kiểm tra cập nhật (đang dùng {})", update::current()),
        };
        let state = if update::busy() { MF_GRAYED } else { MF_ENABLED };
        let _ = AppendMenuW(menu, MF_STRING | state, CMD_UPDATE, &HSTRING::from(label));
        let check = if update::auto_enabled() { MF_CHECKED } else { MF_UNCHECKED };
        let _ = AppendMenuW(menu, MF_STRING | check, CMD_AUTO_UPDATE, w!("Tự báo khi có bản mới"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, CMD_EXIT, w!("Thoát"));
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let _ = SetForegroundWindow(hwnd); // để menu tự đóng khi bấm ra ngoài
        let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, None, hwnd, None);
        let _ = DestroyMenu(menu);
        match cmd.0 as usize {
            // Chờ menu mờ hẳn để không lọt vào ảnh.
            CMD_CAPTURE => {
                SetTimer(Some(hwnd), TIMER, 250, None);
            }
            CMD_HOTKEY => change_hotkey(),
            CMD_UPDATE if update::pending().is_some() => update::offer(),
            CMD_UPDATE => update::check(true),
            CMD_AUTO_UPDATE => update::toggle_auto(),
            CMD_AUTOSTART => toggle_autostart(),
            CMD_EXIT => {
                let _ = DestroyWindow(hwnd);
            }
            _ => {}
        }
    }
}

fn change_hotkey() {
    if let Err(e) = hotkey::open_dialog() {
        error(&format!("Không mở được cửa sổ đổi phím: {e}"));
    }
}

unsafe extern "system" fn tray_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_HOTKEY | WM_CAPTURE => capture(),
            WM_CHANGE_HOTKEY => change_hotkey(),
            WM_TIMER if wp.0 == TIMER_UPDATE => {
                SetTimer(Some(hwnd), TIMER_UPDATE, 60 * 60 * 1000, None);
                update::auto_check();
            }
            WM_TIMER if wp.0 == TIMER_INSTALL => {
                // Đang chụp dở thì chờ xong mới cài.
                if EDITOR.with_borrow(|e| e.is_none()) {
                    let _ = KillTimer(Some(hwnd), TIMER_INSTALL);
                    if update::install() {
                        let _ = DestroyWindow(hwnd);
                    }
                }
            }
            update::WM_UPDATE => {
                update::on_done();
                if update::ready() {
                    SetTimer(Some(hwnd), TIMER_INSTALL, 500, None);
                }
            }
            WM_TIMER => {
                let _ = KillTimer(Some(hwnd), TIMER);
                capture();
            }
            WM_TRAY => match lp.0 as u32 {
                WM_LBUTTONUP => capture(),
                WM_RBUTTONUP => show_menu(hwnd),
                NIN_BALLOONUSERCLICK if UPDATE_BALLOON.replace(false) => update::offer(),
                _ => {}
            },
            WM_CLOSE | WM_DESTROY => {
                notify(NIM_DELETE, None);
                PostQuitMessage(0);
            }
            WM_ENDSESSION if wp.0 != 0 => {
                notify(NIM_DELETE, None);
                PostQuitMessage(0);
            }
            m if m != 0 && m == TASKBAR_CREATED.get() => notify(NIM_ADD, None),
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        }
        LRESULT(0)
    }
}

// ---- Chụp ----

unsafe extern "system" fn add_monitor(h: HMONITOR, _: HDC, _: *mut RECT, out: LPARAM) -> BOOL {
    unsafe {
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if GetMonitorInfoW(h, &mut info).as_bool() {
            let (mut dx, mut dy) = (96, 96);
            let _ = GetDpiForMonitor(h, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
            let r = info.rcMonitor;
            let rect = Rect { l: r.left, t: r.top, r: r.right, b: r.bottom };
            (*(out.0 as *mut Vec<Monitor>)).push(Monitor { rect, scale: dx as f32 / 96. });
        }
        true.into()
    }
}

fn capture() {
    if EDITOR.with_borrow(|e| e.is_some()) {
        return;
    }
    if let Err(e) = unsafe { open_overlay() } {
        EDITOR.set(None);
        error(&format!("Không chụp được màn hình: {e}"));
    }
}

unsafe fn open_overlay() -> windows::core::Result<()> {
    unsafe {
        let (x, y) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN));
        let (w, h) = (GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN));

        let shot = Surface::new(w, h)?;
        let screen = GetDC(None);
        let copied = BitBlt(shot.dc, 0, 0, w, h, Some(screen), x, y, SRCCOPY);
        ReleaseDC(None, screen);
        copied?;

        let mut mons: Vec<Monitor> = vec![];
        let _ = EnumDisplayMonitors(None, None, Some(add_monitor), LPARAM(&raw mut mons as isize));
        for m in &mut mons {
            let r = m.rect;
            m.rect = Rect { l: r.l - x, t: r.t - y, r: r.r - x, b: r.b - y };
        }
        if mons.is_empty() {
            mons.push(Monitor { rect: Rect { l: 0, t: 0, r: w, b: h }, scale: 1. });
        }

        let mut editor = Editor::new(shot, mons, PREFS.get())?;
        editor.paint();
        EDITOR.set(Some(editor));

        let inst: HINSTANCE = GetModuleHandleW(None)?.into();
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW, OVERLAY_CLASS, APP, WS_POPUP, x, y, w, h, None, None, Some(inst), None,
        )?;
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        let _ = SetFocus(Some(hwnd));
        let _ = UpdateWindow(hwnd);
        SetTimer(Some(hwnd), TIMER, 500, None);
        Ok(())
    }
}

/// Gọi vào editor; trả về None nếu đang bận (thông điệp lồng nhau) hoặc đã đóng.
fn with_editor<T>(f: impl FnOnce(&mut Editor) -> T) -> Option<T> {
    EDITOR.with(|e| e.try_borrow_mut().ok()?.as_mut().map(f))
}

fn act(hwnd: HWND, f: impl FnOnce(&mut Editor) -> Action) {
    let Some(action) = with_editor(f) else { return };
    match action {
        Action::None => {}
        Action::Redraw => redraw(hwnd),
        Action::Close => close(hwnd),
        Action::Copy => {
            if let Some(img) = with_editor(Editor::result).flatten() {
                close(hwnd);
                if copy_image(&img).is_err() {
                    error("Không sao chép được: bộ nhớ tạm đang bị ứng dụng khác giữ. Hãy thử lại.");
                }
            }
        }
        Action::Save => {
            if let Some(img) = with_editor(Editor::result).flatten() {
                if let Some(path) = ask_path(hwnd) {
                    if img.save(&path) {
                        close(hwnd);
                    } else {
                        error(&format!("Không lưu được file:\n{path}"));
                    }
                }
                redraw(hwnd);
            }
        }
    }
}

fn redraw(hwnd: HWND) {
    if with_editor(Editor::paint).is_some() {
        let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
        place_ime(hwnd);
    }
}

fn close(hwnd: HWND) {
    if let Some(e) = EDITOR.take() {
        PREFS.set(e.prefs);
    }
    let _ = unsafe { DestroyWindow(hwnd) };
}

/// Đưa khung gõ của IME về đúng chỗ đang nhập chữ.
fn place_ime(hwnd: HWND) {
    if let Some((x, y)) = with_editor(|e| e.caret_pos()).flatten() {
        unsafe {
            let ctx = ImmGetContext(hwnd);
            let form = COMPOSITIONFORM {
                dwStyle: CFS_POINT,
                ptCurrentPos: POINT { x: x as i32, y: y as i32 },
                ..Default::default()
            };
            let _ = ImmSetCompositionWindow(ctx, &form);
            let _ = ImmReleaseContext(hwnd, ctx);
        }
    }
}

fn down(key: VIRTUAL_KEY) -> bool {
    unsafe { GetKeyState(key.0 as i32) < 0 }
}

unsafe extern "system" fn overlay_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let pos = || ((lp.0 & 0xffff) as i16 as f32, (lp.0 >> 16 & 0xffff) as i16 as f32);
    unsafe {
        match msg {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut ps);
                with_editor(|e| {
                    let r = ps.rcPaint;
                    let (w, h) = (r.right - r.left, r.bottom - r.top);
                    let _ = BitBlt(dc, r.left, r.top, w, h, Some(e.frame.dc), r.left, r.top, SRCCOPY);
                });
                let _ = EndPaint(hwnd, &ps);
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_LBUTTONDOWN => {
                SetCapture(hwnd);
                act(hwnd, |e| e.mouse_down(pos()));
            }
            WM_MOUSEMOVE => act(hwnd, |e| e.mouse_move(pos(), down(VK_SHIFT))),
            WM_LBUTTONUP => {
                let _ = ReleaseCapture();
                act(hwnd, |e| e.mouse_up(pos()));
            }
            WM_MOUSEWHEEL => act(hwnd, |e| e.wheel((wp.0 >> 16) as u16 as i16 as f32 / WHEEL_DELTA as f32)),
            WM_RBUTTONUP => act(hwnd, Editor::right_click),
            WM_KEYDOWN => act(hwnd, |e| e.key(wp.0 as u16, down(VK_CONTROL), down(VK_SHIFT))),
            WM_CHAR if wp.0 != 10 => act(hwnd, |e| e.char(wp.0 as u16)),
            WM_TIMER => act(hwnd, Editor::blink),
            WM_SETCURSOR => {
                let (kind, scale) = with_editor(|e| (e.cursor(), e.mouse_scale())).unwrap_or((Cursor::Arrow, 1.));
                if kind == Cursor::Cross
                    && let Some(c) = cursor::cross(scale)
                {
                    SetCursor(Some(c));
                    return LRESULT(1);
                }
                let id = match kind {
                    Cursor::Arrow => IDC_ARROW,
                    Cursor::Cross => IDC_CROSS,
                    Cursor::Move => IDC_SIZEALL,
                    Cursor::Nwse => IDC_SIZENWSE,
                    Cursor::Nesw => IDC_SIZENESW,
                    Cursor::Ns => IDC_SIZENS,
                    Cursor::We => IDC_SIZEWE,
                    Cursor::Text => IDC_IBEAM,
                };
                SetCursor(LoadCursorW(None, id).ok());
                return LRESULT(1);
            }
            WM_CLOSE => close(hwnd),
            WM_DPICHANGED => {} // tọa độ luôn là điểm ảnh thật, không cần co giãn
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        }
        LRESULT(0)
    }
}

// ---- Kết quả ----

fn copy_image(img: &Image) -> windows::core::Result<()> {
    unsafe {
        // DIB: hàng dưới cùng nằm trước.
        let header = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: img.w,
            biHeight: img.h,
            biPlanes: 1,
            biBitCount: 32,
            biSizeImage: img.px.len() as u32 * 4,
            ..Default::default()
        };
        let dib = GlobalAlloc(GMEM_MOVEABLE, size_of_val(&header) + img.px.len() * 4)?;
        let p = GlobalLock(dib).cast::<u8>();
        if p.is_null() {
            return Err(windows::core::Error::from_thread());
        }
        p.cast::<BITMAPINFOHEADER>().write_unaligned(header);
        let dst = p.add(size_of_val(&header)).cast::<u32>();
        let w = img.w as usize;
        for (i, row) in img.px.chunks_exact(w).rev().enumerate() {
            std::ptr::copy_nonoverlapping(row.as_ptr(), dst.add(i * w), w);
        }
        let _ = GlobalUnlock(dib);

        // PNG: cho trình duyệt và ứng dụng chat đọc nhanh hơn.
        let stream = CreateStreamOnHGlobal(HGLOBAL::default(), false)?;
        let png = img.write_png(&stream).then(|| GetHGlobalFromStream(&stream).ok()).flatten();

        let mut opened = OpenClipboard(Some(TRAY.get()));
        for _ in 0..20 {
            if opened.is_ok() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
            opened = OpenClipboard(Some(TRAY.get()));
        }
        if let Err(e) = opened {
            let _ = GlobalFree(Some(dib));
            return Err(e);
        }
        let _ = EmptyClipboard();
        if let Some(png) = png {
            let _ = SetClipboardData(RegisterClipboardFormatW(w!("PNG")), Some(HANDLE(png.0)));
        }
        let result = SetClipboardData(CF_DIB.0 as u32, Some(HANDLE(dib.0)));
        let _ = CloseClipboard();
        result.map(|_| ())
    }
}

fn ask_path(owner: HWND) -> Option<String> {
    unsafe {
        let t = GetLocalTime();
        let mut buf = [0u16; 1024];
        let name = format!(
            "ChupNhanh_{:04}{:02}{:02}_{:02}{:02}{:02}.png",
            t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
        );
        copy_wide(&mut buf, &name);
        let mut ofn = OPENFILENAMEW {
            lStructSize: size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: owner,
            lpstrFilter: w!("Ảnh PNG\0*.png\0Ảnh JPEG\0*.jpg\0"),
            lpstrFile: PWSTR(buf.as_mut_ptr()),
            nMaxFile: buf.len() as u32,
            lpstrDefExt: w!("png"),
            Flags: OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_EXPLORER,
            ..Default::default()
        };
        if !GetSaveFileNameW(&mut ofn).as_bool() {
            return None;
        }
        let len = buf.iter().position(|&u| u == 0)?;
        let mut path = String::from_utf16_lossy(&buf[..len]);
        let lower = path.to_lowercase();
        if ofn.nFilterIndex == 2 && lower.ends_with(".png") {
            // Chọn loại JPEG nhưng tên mặc định vẫn đuôi .png.
            path.truncate(path.len() - 4);
            path.push_str(".jpg");
        }
        Some(path)
    }
}
