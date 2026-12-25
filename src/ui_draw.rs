//! Direct2D + DirectWrite drawing primitives for the settings window.

use crate::math::*;
use crate::scene::bitmap_info;
use crate::shape::Image;
use windows::core::{w, PCWSTR, Result};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows_numerics::{Matrix3x2, Vector2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

pub const REGULAR: i32 = 400;
pub const SEMIBOLD: i32 = 600;

pub struct Canvas {
    d2d: ID2D1Factory,
    write: IDWriteFactory,
    target: ID2D1DCRenderTarget,
    font: Vec<u16>,
}

fn wide_z(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn pick_font(write: &IDWriteFactory, candidates: &[&str]) -> Vec<u16> {
    unsafe {
        let mut coll: Option<IDWriteFontCollection> = None;
        if write.GetSystemFontCollection(&mut coll, false).is_ok() {
            if let Some(c) = coll {
                for name in candidates {
                    let wname = wide_z(name);
                    let mut idx = 0u32;
                    let mut exists = windows::core::BOOL(0);
                    if c.FindFamilyName(PCWSTR(wname.as_ptr()), &mut idx, &mut exists).is_ok() && exists.as_bool() {
                        return wname;
                    }
                }
            }
        }
    }
    wide_z(*candidates.last().unwrap_or(&"Segoe UI"))
}

impl Canvas {
    pub fn new() -> Result<Canvas> {
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let target = d2d.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            })?;
            target.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let write: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let font = pick_font(&write, &["Segoe UI Variable Text", "Segoe UI Variable", "Segoe UI"]);
            Ok(Canvas { d2d, write, target, font })
        }
    }

    fn layout(&self, s: &str, size: f32, weight: i32, max_w: f32, wrap: bool) -> Result<IDWriteTextLayout> {
        unsafe {
            let f = self.write.CreateTextFormat(
                PCWSTR(self.font.as_ptr()),
                None,
                DWRITE_FONT_WEIGHT(weight),
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!("en-us"),
            )?;
            if !wrap {
                f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                let dots = self.write.CreateEllipsisTrimmingSign(&f)?;
                let t = DWRITE_TRIMMING {
                    granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                    ..Default::default()
                };
                f.SetTrimming(&t, &dots)?;
            }
            let u: Vec<u16> = s.encode_utf16().collect();
            self.write.CreateTextLayout(&u, &f, max_w.max(1.0), 4000.0)
        }
    }

    pub fn measure(&self, s: &str, size: f32, weight: i32, max_w: f32, wrap: bool) -> V2 {
        let mut m = DWRITE_TEXT_METRICS::default();
        match self.layout(s, size, weight, max_w, wrap) {
            Ok(l) if unsafe { l.GetMetrics(&mut m) }.is_ok() => v2(m.width.min(max_w), m.height),
            _ => v2(0.0, 0.0),
        }
    }

    pub fn render(&self, logical: V2, scale: f32, f: impl FnOnce(&Draw)) -> Result<Image> {
        let w = (logical.x * scale).round().max(1.0) as usize;
        let h = (logical.y * scale).round().max(1.0) as usize;
        unsafe {
            let dc = CreateCompatibleDC(None);
            let info = bitmap_info(w as i32, h as i32);
            let mut bits = std::ptr::null_mut();
            let bmp = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0);
            let done = bmp.and_then(|bmp| {
                let old = SelectObject(dc, bmp.into());
                let px = std::slice::from_raw_parts_mut(bits as *mut u8, w * h * 4);
                let r = (|| {
                    self.target.BindDC(dc, &RECT { left: 0, top: 0, right: w as i32, bottom: h as i32 })?;
                    self.target.BeginDraw();
                    let m = Matrix3x2 { M11: scale, M12: 0.0, M21: 0.0, M22: scale, M31: 0.0, M32: 0.0 };
                    self.target.SetTransform(&m);
                    f(&Draw { canvas: self });
                    self.target.EndDraw(None, None)?;
                    let _ = GdiFlush();
                    Ok(Image { w, h, px: px.to_vec() })
                })();
                SelectObject(dc, old);
                let _ = DeleteObject(bmp.into());
                r
            });
            let _ = DeleteDC(dc);
            done
        }
    }
}

pub fn color_f(c: u32, a: f32) -> D2D1_COLOR_F {
    let f = |s: u32| (c >> s & 255) as f32 / 255.0;
    D2D1_COLOR_F { r: f(16), g: f(8), b: f(0), a: a.clamp(0.0, 1.0) }
}

pub fn mix_color(a: u32, b: u32, t: f32) -> u32 {
    let t = t.clamp(0.0, 1.0);
    let f = |s: u32| (lerp((a >> s & 255) as f32, (b >> s & 255) as f32, t).round().clamp(0.0, 255.0) as u32) << s;
    f(16) | f(8) | f(0)
}

fn pt(p: V2) -> Vector2 {
    Vector2 { X: p.x, Y: p.y }
}

fn rect_f(lo: V2, size: V2) -> D2D_RECT_F {
    D2D_RECT_F { left: lo.x, top: lo.y, right: lo.x + size.x, bottom: lo.y + size.y }
}

fn rrect(lo: V2, size: V2, r: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT { rect: rect_f(lo, size), radiusX: r, radiusY: r }
}

pub struct Draw<'a> {
    pub canvas: &'a Canvas,
}

impl Draw<'_> {
    fn solid(&self, c: u32, a: f32) -> Option<ID2D1SolidColorBrush> {
        unsafe { self.canvas.target.CreateSolidColorBrush(&color_f(c, a), None).ok() }
    }

    /// Draw only inside this box.
    pub fn clip(&self, lo: V2, size: V2, f: impl FnOnce()) {
        unsafe {
            self.canvas.target.PushAxisAlignedClip(&rect_f(lo, size), D2D1_ANTIALIAS_MODE_ALIASED);
            f();
            self.canvas.target.PopAxisAlignedClip();
        }
    }

    pub fn fill_rect(&self, lo: V2, size: V2, r: f32, color: u32, a: f32) {
        if a <= 0.001 {
            return;
        }
        let Some(b) = self.solid(color, a) else { return };
        unsafe { self.canvas.target.FillRoundedRectangle(&rrect(lo, size, r), &b) };
    }

    pub fn stroke_rect(&self, lo: V2, size: V2, r: f32, width: f32, color: u32, a: f32) {
        if a <= 0.001 {
            return;
        }
        let Some(b) = self.solid(color, a) else { return };
        let h = width * 0.5;
        let rr = rrect(lo + v2(h, h), size - v2(width, width), (r - h).max(0.0));
        unsafe { self.canvas.target.DrawRoundedRectangle(&rr, &b, width, None) };
    }

    pub fn outer_ring(&self, lo: V2, size: V2, r: f32, outset: f32, width: f32, color: u32, a: f32) {
        if a <= 0.001 {
            return;
        }
        let Some(b) = self.solid(color, a) else { return };
        let rr = rrect(lo - v2(outset, outset), size + v2(outset * 2.0, outset * 2.0), r + outset);
        unsafe { self.canvas.target.DrawRoundedRectangle(&rr, &b, width, None) };
    }

    pub fn circle(&self, c: V2, r: f32, color: u32, a: f32) {
        if a <= 0.001 || r <= 0.0 {
            return;
        }
        let Some(b) = self.solid(color, a) else { return };
        unsafe { self.canvas.target.FillEllipse(&D2D1_ELLIPSE { point: pt(c), radiusX: r, radiusY: r }, &b) };
    }

    #[allow(clippy::too_many_arguments)]
    pub fn text(&self, s: &str, size: f32, weight: i32, color: u32, pos: V2, align: Align, max_w: f32) {
        if s.is_empty() || max_w < 4.0 {
            return;
        }
        let (Some(b), Ok(l)) = (self.solid(color, 1.0), self.canvas.layout(s, size, weight, max_w, false)) else { return };
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe {
            if l.GetMetrics(&mut m).is_err() {
                return;
            }
            let w = m.width.min(max_w);
            let x = match align {
                Align::Left => pos.x,
                Align::Center => pos.x - w * 0.5,
                Align::Right => pos.x - w,
            };
            let o = pt(v2(x, pos.y - m.height * 0.5));
            self.canvas.target.DrawTextLayout(o, &l, &b, D2D1_DRAW_TEXT_OPTIONS_NONE);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn paragraph(&self, s: &str, size: f32, weight: i32, color: u32, pos: V2, max_w: f32) {
        if s.is_empty() || max_w < 4.0 {
            return;
        }
        let (Some(b), Ok(l)) = (self.solid(color, 1.0), self.canvas.layout(s, size, weight, max_w, true)) else { return };
        unsafe {
            self.canvas.target.DrawTextLayout(pt(pos), &l, &b, D2D1_DRAW_TEXT_OPTIONS_NONE);
        }
    }

    /// A filled outline made of absolute M, L, C and Z, drawn for a 24 px box.
    pub fn logo(&self, outline: &str, lo: V2, size: f32, color: u32, a: f32) {
        let k = size / 24.0;
        let draw = || -> Result<()> {
            unsafe {
                let shape = self.canvas.d2d.CreatePathGeometry()?;
                let sink = shape.Open()?;
                sink.SetFillMode(D2D1_FILL_MODE_ALTERNATE);
                let mut words = outline.split(' ');
                let mut open = false;
                while let Some(what) = words.next() {
                    let mut p = || {
                        let mut n = || words.next().and_then(|w| w.parse::<f32>().ok()).unwrap_or(0.0);
                        pt(lo + v2(n(), n()) * k)
                    };
                    match what {
                        "M" => {
                            if open {
                                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                            }
                            sink.BeginFigure(p(), D2D1_FIGURE_BEGIN_FILLED);
                            open = true;
                        }
                        "L" => sink.AddLine(p()),
                        "C" => sink.AddBezier(&D2D1_BEZIER_SEGMENT { point1: p(), point2: p(), point3: p() }),
                        _ => {}
                    }
                }
                if open {
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                }
                sink.Close()?;
                if let Some(b) = self.solid(color, a) {
                    self.canvas.target.FillGeometry(&shape, &b, None);
                }
                Ok(())
            }
        };
        let _ = draw();
    }
}
