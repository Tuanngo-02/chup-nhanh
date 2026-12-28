//! Lớp vẽ mỏng trên GDI (bitmap) và GDI+ (nét khử răng cưa).
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use windows::Win32::Graphics::{Gdi::*, GdiPlus::*};
use windows::Win32::System::Com::IStream;
use windows::core::{GUID, HSTRING, PCWSTR, w};

pub type P = (f32, f32);

/// Chiều cao dòng của Segoe UI so với cỡ chữ.
pub const LINE_H: f32 = 1.33;

const PNG: GUID = GUID::from_u128(0x557cf406_1a04_11d3_9a73_0000f81ef32e);
const JPEG: GUID = GUID::from_u128(0x557cf401_1a04_11d3_9a73_0000f81ef32e);
const FORMAT_32BPP_RGB: i32 = 0x22009;

pub fn startup() {
    let input = GdiplusStartupInput { GdiplusVersion: 1, ..Default::default() };
    let mut token = 0;
    unsafe { GdiplusStartup(&mut token, &input, null_mut()) };
}

/// Bitmap 32-bit trong bộ nhớ, vẽ được bằng GDI lẫn truy cập điểm ảnh trực tiếp.
pub struct Surface {
    pub dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u32,
    pub w: i32,
    pub h: i32,
}

impl Surface {
    pub fn new(w: i32, h: i32) -> windows::core::Result<Self> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            let mut bits: *mut c_void = null_mut();
            let bmp = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
            let dc = CreateCompatibleDC(None);
            let old = SelectObject(dc, bmp.into());
            Result::Ok(Self { dc, bmp, old, bits: bits.cast(), w, h })
        }
    }

    pub fn bitmap(&self) -> HBITMAP {
        self.bmp
    }

    pub fn px(&mut self) -> &mut [u32] {
        unsafe {
            let _ = GdiFlush();
            std::slice::from_raw_parts_mut(self.bits, (self.w * self.h) as usize)
        }
    }

    pub fn blit(&self, src: HDC, x: i32, y: i32, w: i32, h: i32) {
        let _ = unsafe { BitBlt(self.dc, x, y, w, h, Some(src), x, y, SRCCOPY) };
    }

    /// Làm mờ thành ô vuông; mỗi ô là màu trung bình nên không khôi phục lại được chữ.
    pub fn mosaic(&mut self, (l, t, r, b): (i32, i32, i32, i32), block: i32) {
        let (w, h) = (self.w, self.h);
        let (l, t, r, b) = (l.max(0), t.max(0), r.min(w), b.min(h));
        let px = self.px();
        let mut y = t;
        while y < b {
            let y2 = (y + block).min(b);
            let mut x = l;
            while x < r {
                let x2 = (x + block).min(r);
                let mut sum = [0u32; 3];
                for yy in y..y2 {
                    for &p in &px[(yy * w + x) as usize..(yy * w + x2) as usize] {
                        sum[0] += p >> 16 & 255;
                        sum[1] += p >> 8 & 255;
                        sum[2] += p & 255;
                    }
                }
                let n = ((x2 - x) * (y2 - y)) as u32;
                let avg = 0xff00_0000 | (sum[0] / n) << 16 | (sum[1] / n) << 8 | sum[2] / n;
                for yy in y..y2 {
                    px[(yy * w + x) as usize..(yy * w + x2) as usize].fill(avg);
                }
                x = x2;
            }
            y = y2;
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bmp.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

/// Bộ vẽ GDI+ gắn với một DC; màu dạng 0xAARRGGBB.
pub struct Gfx(*mut GpGraphics);

impl Gfx {
    pub fn new(dc: HDC) -> Self {
        let mut g = null_mut();
        unsafe {
            GdipCreateFromHDC(dc, &mut g);
            GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
            GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
            GdipSetTextRenderingHint(g, TextRenderingHintAntiAlias);
        }
        Self(g)
    }

    pub fn clip(&self, x: i32, y: i32, w: i32, h: i32) {
        unsafe { GdipSetClipRectI(self.0, x, y, w, h, CombineModeReplace) };
    }

    fn pen(&self, color: u32, width: f32, f: impl FnOnce(*mut GpPen)) {
        let mut pen = null_mut();
        unsafe {
            GdipCreatePen1(color, width, UnitPixel, &mut pen);
            GdipSetPenLineCap197819(pen, LineCapRound, LineCapRound, DashCapFlat);
            GdipSetPenLineJoin(pen, LineJoinRound);
            f(pen);
            GdipDeletePen(pen);
        }
    }

    fn brush(&self, color: u32, f: impl FnOnce(*mut GpBrush)) {
        let mut brush = null_mut();
        unsafe {
            GdipCreateSolidFill(color, &mut brush);
            f(brush.cast());
            GdipDeleteBrush(brush.cast());
        }
    }

    pub fn lines(&self, pts: &[P], color: u32, width: f32) {
        if let [first, rest @ ..] = pts
            && rest.iter().all(|p| p == first)
        {
            return self.disc(*first, width / 2., color);
        }
        let v = points(pts);
        self.pen(color, width, |p| unsafe {
            GdipDrawLines(self.0, p, v.as_ptr(), v.len() as i32);
        });
    }

    pub fn fill_poly(&self, pts: &[P], color: u32) {
        let v = points(pts);
        self.brush(color, |b| unsafe {
            GdipFillPolygon(self.0, b, v.as_ptr(), v.len() as i32, FillModeAlternate);
        });
    }

    pub fn rect(&self, x: f32, y: f32, w: f32, h: f32, color: u32, width: f32) {
        // Góc vuông, giống khung trong ảnh mẫu.
        let mut pen = null_mut();
        unsafe {
            GdipCreatePen1(color, width, UnitPixel, &mut pen);
            GdipDrawRectangle(self.0, pen, x, y, w, h);
            GdipDeletePen(pen);
        }
    }

    pub fn fill_rect(&self, x: f32, y: f32, w: f32, h: f32, color: u32) {
        self.brush(color, |b| unsafe {
            GdipFillRectangle(self.0, b, x, y, w, h);
        });
    }

    pub fn ellipse(&self, x: f32, y: f32, w: f32, h: f32, color: u32, width: f32) {
        self.pen(color, width, |p| unsafe {
            GdipDrawEllipse(self.0, p, x, y, w, h);
        });
    }

    pub fn disc(&self, (x, y): P, r: f32, color: u32) {
        self.brush(color, |b| unsafe {
            GdipFillEllipse(self.0, b, x - r, y - r, r * 2., r * 2.);
        });
    }

    pub fn arrow(&self, a: P, b: P, color: u32, width: f32) {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len = dx.hypot(dy);
        if len < 1. {
            return;
        }
        let (ux, uy) = (dx / len, dy / len);
        let head = (width * 4. + 3.).min(len);
        let half = head * 0.52;
        let base = (b.0 - ux * head, b.1 - uy * head);
        self.lines(&[a, (base.0 + ux * head * 0.3, base.1 + uy * head * 0.3)], color, width);
        self.fill_poly(
            &[b, (base.0 - uy * half, base.1 + ux * half), (base.0 + uy * half, base.1 - ux * half)],
            color,
        );
    }

    /// Vẽ một dòng chữ, (x, y) là góc trên bên trái.
    pub fn text(&self, s: &[u16], x: f32, y: f32, px: f32, bold: bool, color: u32) {
        if s.is_empty() {
            return;
        }
        let rect = RectF { X: x, Y: y, Width: 0., Height: 0. };
        with_font(px, bold, |font, fmt| {
            self.brush(color, |b| unsafe {
                GdipDrawString(self.0, PCWSTR(s.as_ptr()), s.len() as i32, font, &rect, fmt, b);
            })
        });
    }

    pub fn text_center(&self, s: &str, (cx, cy): P, px: f32, bold: bool, color: u32) {
        let s: Vec<u16> = s.encode_utf16().collect();
        let w = text_width(&s, px, bold);
        self.text(&s, cx - w / 2., cy - px * LINE_H / 2., px, bold, color);
    }

    fn width(&self, s: &[u16], px: f32, bold: bool) -> f32 {
        let (rect, mut out) = (RectF::default(), RectF::default());
        with_font(px, bold, |font, fmt| unsafe {
            GdipMeasureString(
                self.0, PCWSTR(s.as_ptr()), s.len() as i32, font, &rect, fmt, &mut out, null_mut(), null_mut(),
            );
        });
        out.Width
    }
}

impl Drop for Gfx {
    fn drop(&mut self) {
        unsafe { GdipDeleteGraphics(self.0) };
    }
}

fn points(pts: &[P]) -> Vec<PointF> {
    pts.iter().map(|p| PointF { X: p.0, Y: p.1 }).collect()
}

fn with_font(px: f32, bold: bool, f: impl FnOnce(*const GpFont, *const GpStringFormat)) {
    // MeasureTrailingSpaces | NoWrap | NoClip | NoFitBlackBox
    const FLAGS: i32 = 0x800 | 0x1000 | 0x4000 | 0x4;
    unsafe {
        let (mut fam, mut font, mut generic, mut fmt) = (null_mut(), null_mut(), null_mut(), null_mut());
        GdipCreateFontFamilyFromName(w!("Segoe UI"), null_mut(), &mut fam);
        GdipCreateFont(fam, px, bold as i32, UnitPixel, &mut font);
        GdipStringFormatGetGenericTypographic(&mut generic);
        GdipCloneStringFormat(generic, &mut fmt);
        GdipSetStringFormatFlags(fmt, FLAGS);
        f(font, fmt);
        GdipDeleteStringFormat(fmt);
        GdipDeleteFont(font);
        GdipDeleteFontFamily(fam);
    }
}

pub fn text_width(s: &[u16], px: f32, bold: bool) -> f32 {
    if s.is_empty() {
        return 0.;
    }
    unsafe {
        let dc = CreateCompatibleDC(None);
        let w = Gfx::new(dc).width(s, px, bold);
        let _ = DeleteDC(dc);
        w
    }
}

/// Ảnh kết quả, hàng trên cùng nằm trước.
pub struct Image {
    pub w: i32,
    pub h: i32,
    pub px: Vec<u32>,
}

impl Image {
    fn with_bitmap(&self, f: impl FnOnce(*mut GpImage) -> Status) -> bool {
        unsafe {
            let mut bmp = null_mut();
            GdipCreateBitmapFromScan0(
                self.w, self.h, self.w * 4, FORMAT_32BPP_RGB, Some(self.px.as_ptr().cast()), &mut bmp,
            );
            let ok = !bmp.is_null() && f(bmp.cast()) == Ok;
            GdipDisposeImage(bmp.cast());
            ok
        }
    }

    pub fn save(&self, path: &str) -> bool {
        let lower = path.to_lowercase();
        let jpeg = lower.ends_with(".jpg") || lower.ends_with(".jpeg");
        let path = HSTRING::from(path);
        let mut quality = 92u32;
        let params = EncoderParameters {
            Count: 1,
            Parameter: [EncoderParameter {
                Guid: EncoderQuality,
                NumberOfValues: 1,
                Type: 4, // EncoderParameterValueTypeLong
                Value: (&raw mut quality).cast(),
            }],
        };
        self.with_bitmap(|b| unsafe {
            if jpeg {
                GdipSaveImageToFile(b, &path, &JPEG, &params)
            } else {
                GdipSaveImageToFile(b, &path, &PNG, null())
            }
        })
    }

    pub fn write_png(&self, stream: &IStream) -> bool {
        self.with_bitmap(|b| unsafe { GdipSaveImageToStream(b, stream, &PNG, null()) })
    }
}
