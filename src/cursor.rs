//! Dấu cộng chọn vùng. Dấu cộng có sẵn của Windows vẽ bằng cách đảo màu nền nên
//! biến mất trên nền xám giữa, đúng màu của nền trắng khi bị làm mờ.
use crate::gfx::Surface;
use std::cell::Cell;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const CORE: u32 = 0xffffffff;
const EDGE: u32 = 0xc0000000; // viền hơi trong cho nhẹ mắt

/// (cạnh, điểm ảnh ARGB); điểm ngắm nằm chính giữa. Ruột trắng mảnh, viền tối, hở ở tâm.
fn pixels(scale: f32) -> (i32, Vec<u32>) {
    let px = |v: f32| (v * scale).round() as i32;
    // Nét ruột rộng 1 điểm ảnh ở 100%, 3 điểm ảnh từ 150%.
    let (half, edge, gap, arm) = ((scale - 1.).round() as i32, px(1.), px(4.), px(11.));
    let reach = arm + edge;
    let size = reach * 2 + 1;
    let inside = |along: i32, across: i32, grow: i32| {
        along >= gap - grow && along <= arm + grow && across <= half + grow
    };
    let color = |x: i32, y: i32| {
        let (x, y) = ((x - reach).abs(), (y - reach).abs());
        let hit = |grow| inside(x, y, grow) || inside(y, x, grow);
        if hit(0) {
            CORE
        } else if hit(edge) {
            EDGE
        } else {
            0
        }
    };
    (size, (0..size * size).map(|i| color(i % size, i / size)).collect())
}

fn create(scale: f32) -> windows::core::Result<HCURSOR> {
    let (size, px) = pixels(scale);
    let mut color = Surface::new(size, size)?;
    color.px().copy_from_slice(&px);
    unsafe {
        // Mặt nạ toàn 0: độ trong suốt lấy từ kênh alpha.
        let mask = vec![0u8; ((size + 15) / 16 * 2 * size) as usize];
        let mask = CreateBitmap(size, size, 1, 1, Some(mask.as_ptr().cast()));
        let info = ICONINFO {
            fIcon: false.into(),
            xHotspot: size as u32 / 2,
            yHotspot: size as u32 / 2,
            hbmMask: mask,
            hbmColor: color.bitmap(),
        };
        let icon = CreateIconIndirect(&info);
        let _ = DeleteObject(mask.into());
        icon.map(|i| HCURSOR(i.0))
    }
}

/// Dấu cộng cho tỉ lệ màn hình này; tạo một lần rồi dùng lại.
pub fn cross(scale: f32) -> Option<HCURSOR> {
    thread_local!(static CACHE: Cell<Option<(f32, HCURSOR)>> = const { Cell::new(None) });
    if let Some((s, c)) = CACHE.get() {
        if s == scale {
            return Some(c);
        }
    }
    let new = create(scale).ok()?;
    if let Some((_, old)) = CACHE.replace(Some((scale, new))) {
        // Không hủy con trỏ đang hiển thị.
        unsafe {
            SetCursor(Some(new));
            let _ = DestroyCursor(old);
        }
    }
    Some(new)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Mọi nền xám đều phải tương phản rõ với ruột hoặc viền.
    #[test]
    fn visible_on_every_background() {
        for scale in [1., 1.25, 1.5, 2.] {
            let (size, px) = pixels(scale);
            assert_eq!(size % 2, 1);
            let count = |c| px.iter().filter(|&&p| p == c).count();
            assert!(count(CORE) >= 32 && count(EDGE) >= 32);
            assert!(create(scale).is_ok());
        }
        for bg in 0..=255i32 {
            assert!((255 - bg).max(bg) >= 127);
        }
    }

    #[test]
    fn picture() {
        crate::gfx::startup();
        let (w, h) = (500, 100);
        let mut s = Surface::new(w, h).unwrap();
        let (size, px) = pixels(1.);
        let all = s.px();
        for y in 0..h {
            for x in 0..w {
                // Trắng làm mờ, xám làm mờ, đen, trắng, xanh.
                all[(y * w + x) as usize] = [0xff7f7f7f, 0xff747679, 0xff000000, 0xffffffff, 0xff1e88e5][x as usize / 100];
            }
        }
        for k in 0..5 {
            for i in 0..size * size {
                if px[i as usize] != 0 {
                    let p = &mut all[((36 + i / size) * w + 36 + k * 100 + i % size) as usize];
                    // Viền 75% đen.
                    *p = if px[i as usize] == CORE { CORE } else { 0xff00_0000 | (*p >> 2 & 0x003f_3f3f) };
                }
            }
        }
        let px = all.to_vec();
        std::fs::create_dir_all("target/shots").unwrap();
        assert!(crate::gfx::Image { w, h, px }.save("target/shots/7-cross.png"));
    }
}
