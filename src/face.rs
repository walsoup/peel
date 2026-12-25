//! Draws what's printed on a sticker. The result is an ordinary picture, so
//! widgets bend, shine and roll up exactly like cutouts do.

use crate::agent::Line;
use crate::math::*;
use crate::scene::bitmap_info;
use crate::shape::{Image, Shape};
use crate::widget::{clock, days, Do, Kind, Live, Widget};
use std::cell::RefCell;
use std::sync::Arc;
use windows::core::{w, Result};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows_numerics::{Matrix3x2, Vector2};

pub const TOMATO: u32 = 0xE8472E;
pub const TOMATO_DARK: u32 = 0xB8301B;
pub const CREAM: u32 = 0xFFF7EA;
pub const NAVY: u32 = 0x23407F;
pub const INK: u32 = 0x1C2430;
pub const SOFT: u32 = 0x5D6673;
pub const PAPER: u32 = 0xFCFCFB;
pub const GRID: u32 = 0xE4E3DF;
pub const BLUE: u32 = 0x2A78D6;
pub const YELLOW: u32 = 0xFFD54A;
const GREY: u32 = 0xE9E7E1;

/// What a printed button does when pressed.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Toggle,
    Reset,
    Retry,
    Do(Do),
}

#[derive(Clone, Debug)]
pub struct Hot {
    /// Corners, relative to the sticker's centre.
    pub lo: V2,
    pub hi: V2,
    pub act: Act,
}

#[derive(Clone)]
pub struct Cut {
    pub shape: Arc<Shape>,
    pub face: Arc<Image>,
}

pub struct View<'a> {
    pub cut: &'a Cut,
    pub widget: &'a Widget,
    pub live: Live,
    pub now: f64,
    /// Small enough to sit on another sticker.
    pub compact: bool,
    pub pressed: Option<usize>,
    /// Shown on a button for a moment instead of its label.
    pub toast: Option<(usize, &'a str)>,
    /// Which guess this is, and out of how many.
    pub dots: (usize, usize),
    /// Something went wrong. Shown under the cutout with a retry button.
    pub trouble: Option<&'a str>,
    /// Show the conversation, scrolled up this far from the end.
    pub talk: Option<(&'a [Line], f32)>,
    pub scale: f32,
    pub border: f32,
}

pub struct Look {
    pub shape: Shape,
    pub face: Image,
    /// Where the centre is, measured from the centre of the cutout.
    pub shift: V2,
    pub hot: Vec<Hot>,
    /// How far up the conversation goes from here.
    pub room: f32,
}

/// The sticker with an empty label on it. Scrolling prints on the same one again.
struct Blank {
    cut: Arc<Shape>,
    size: V2,
    color: u32,
    shape: Shape,
    shift: V2,
    at: V2,
    density: f32,
    under: Image,
}

pub struct Pen {
    blank: RefCell<Option<Blank>>,
    d2d: ID2D1Factory,
    write: IDWriteFactory,
    target: ID2D1DCRenderTarget,
    round: ID2D1StrokeStyle,
}

pub const BOLD: i32 = 700;
pub const SEMI: i32 = 600;
pub const BOOK: i32 = 400;
/// Not a weight: use the typewriter font.
const MONO: i32 = 1;

impl Pen {
    pub fn new() -> Result<Pen> {
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let target = d2d.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                // Small and rare, so the processor does it without waking the GPU twice.
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            })?;
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let round = d2d.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    miterLimit: 1.0,
                    ..Default::default()
                },
                None,
            )?;
            Ok(Pen { blank: RefCell::new(None), d2d, write: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?, target, round })
        }
    }

    fn layout(&self, s: &str, size: f32, weight: i32, max: f32, wrap: bool) -> Result<IDWriteTextLayout> {
        unsafe {
            let f = self.write.CreateTextFormat(
                if weight == MONO { w!("Consolas") } else { w!("Bahnschrift") },
                None,
                DWRITE_FONT_WEIGHT(if weight == MONO { BOOK } else { weight }),
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!("en-us"),
            )?;
            if !wrap {
                f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                let dots = self.write.CreateEllipsisTrimmingSign(&f)?;
                let t = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() };
                f.SetTrimming(&t, &dots)?;
            }
            let u: Vec<u16> = s.encode_utf16().collect();
            self.write.CreateTextLayout(&u, &f, max, 4000.0)
        }
    }

    pub fn measure(&self, s: &str, size: f32, weight: i32, max: f32, wrap: bool) -> V2 {
        let mut m = DWRITE_TEXT_METRICS::default();
        match self.layout(s, size, weight, max, wrap) {
            Ok(l) if unsafe { l.GetMetrics(&mut m) }.is_ok() => v2(m.width.min(max), m.height),
            _ => v2(0.0, 0.0),
        }
    }

    /// Paint a picture of `size` pixels at `density` times that resolution.
    /// Coordinates inside are at 100% scaling, with 0,0 in the middle.
    pub fn paint(&self, size: (usize, usize), density: f32, scale: f32, under: Option<Image>, f: impl FnOnce(&Brush)) -> Result<Image> {
        let (w, h) = ((size.0 as f32 * density) as usize, (size.1 as f32 * density) as usize);
        unsafe {
            let dc = CreateCompatibleDC(None);
            let info = bitmap_info(w as i32, h as i32);
            let mut bits = std::ptr::null_mut();
            let bmp = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0);
            let done = bmp.and_then(|bmp| {
                let old = SelectObject(dc, bmp.into());
                let px = std::slice::from_raw_parts_mut(bits as *mut u8, w * h * 4);
                if let Some(u) = under {
                    px.copy_from_slice(&u.px);
                }
                let r = (|| {
                    self.target.BindDC(dc, &RECT { left: 0, top: 0, right: w as i32, bottom: h as i32 })?;
                    self.target.BeginDraw();
                    let k = density * scale;
                    let m = Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: w as f32 * 0.5, M32: h as f32 * 0.5 };
                    self.target.SetTransform(&m);
                    f(&Brush { pen: self });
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

    pub fn look(&self, v: &View) -> Look {
        let made = match (&v.widget.kind, v.trouble) {
            _ if v.talk.is_some() => self.strip(v, "", if v.trouble.is_some() { GREY } else { YELLOW }),
            (_, Some(why)) => self.strip(v, why, GREY),
            (Kind::Cutout, _) if v.widget.buttons.is_empty() => Ok(Look {
                shape: (*v.cut.shape).clone(),
                face: (*v.cut.face).clone(),
                shift: v2(0.0, 0.0),
                hot: vec![],
                room: 0.0,
            }),
            (Kind::Cutout, _) => self.strip(v, "", YELLOW),
            (Kind::Note { text }, _) => self.strip(v, text, YELLOW),
            (Kind::Lookup { query }, _) => self.strip(v, &format!("Searching the web for “{query}”"), YELLOW),
            (Kind::Timer { title, secs }, _) if v.compact => self.chip(v, title, Some(*secs)),
            (Kind::Countdown { title, .. }, _) if v.compact => self.chip(v, title, None),
            (Kind::Timer { title, secs }, _) => self.timer(v, title, *secs),
            (Kind::Countdown { title, at }, _) => self.countdown(v, title, &at.show()),
            (Kind::List { title, items }, _) => self.list(v, title, items),
            (Kind::Command { why, command }, _) => self.command(v, why, command),
            (Kind::Chart { title, line, labels, values, unit }, _) => self.chart(v, title, *line, labels, values, unit),
        };
        made.unwrap_or_else(|e| {
            // Out of memory, most likely. The plain cutout always works.
            eprintln!("peel: couldn't draw that: {e}");
            Look { shape: (*v.cut.shape).clone(), face: (*v.cut.face).clone(), shift: v2(0.0, 0.0), hot: vec![], room: 0.0 }
        })
    }

    /// A card or a disc with a drawn face.
    fn card(&self, v: &View, size: V2, r: f32, f: impl FnOnce(&Brush)) -> Result<Look> {
        let k = v.scale;
        let shape = Shape::rounded(size * k, r * k, v.border);
        let face = self.paint((shape.w, shape.h), 2.0, k, None, f)?;
        Ok(Look { shape, face, shift: v2(0.0, 0.0), hot: vec![], room: 0.0 })
    }

    fn timer(&self, v: &View, title: &str, secs: f64) -> Result<Look> {
        let left = v.live.left(v.now);
        let done = matches!(v.live, Live::Done { .. });
        let paused = matches!(v.live, Live::Paused { .. });
        let (toggle, reset) = (v2(-23.0, 54.0), v2(23.0, 54.0));
        let mut look = self.card(v, v2(224.0, 224.0), 112.0, |b| {
            b.fill(TOMATO);
            b.ring(v2(0.0, 0.0), 96.0, 9.0, 1.0, TOMATO_DARK, 1.0);
            b.ring(v2(0.0, 0.0), 96.0, 9.0, (left / secs) as f32, CREAM, if paused { 0.55 } else { 1.0 });
            b.text(title, 15.0, SEMI, CREAM, v2(0.0, -47.0), 0.0, 128.0);
            let t = if done { "Done!".into() } else { clock(left) };
            b.text(&t, if t.len() > 5 { 42.0 } else { 58.0 }, BOLD, CREAM, v2(0.0, -2.0), 0.0, 176.0);
            for (i, c) in [(0, toggle), (1, reset)] {
                if i == 0 && done {
                    continue;
                }
                let on = v.pressed == Some(i);
                let c = if done { v2(0.0, c.y) } else { c };
                b.disc(c, if on { 15.5 } else { 17.0 }, if on { INK } else { TOMATO_DARK }, 1.0);
                match (i, paused) {
                    (0, false) => {
                        b.bar(c + v2(-4.5, 0.0), v2(4.0, 13.0), 1.0, CREAM);
                        b.bar(c + v2(4.5, 0.0), v2(4.0, 13.0), 1.0, CREAM);
                    }
                    (0, true) => b.poly(&[c + v2(-4.5, -7.5), c + v2(8.0, 0.0), c + v2(-4.5, 7.5)], CREAM),
                    _ => {
                        // Most of a circle, then an arrow head.
                        b.arc(c, 7.0, 0.9, 5.5, 2.4, CREAM, 1.0);
                        b.poly(&[c + v2(1.4, -10.2), c + v2(8.6, -6.4), c + v2(1.6, -2.4)], CREAM);
                    }
                }
            }
            b.dots(v2(0.0, 81.0), v.dots, CREAM);
        })?;
        let hot = |c: V2, act| Hot { lo: (c - v2(22.0, 22.0)) * v.scale, hi: (c + v2(22.0, 22.0)) * v.scale, act };
        // The index is what `pressed` counts, so keep both even when done.
        look.hot = if done {
            vec![Hot { lo: v2(0.0, 0.0), hi: v2(0.0, 0.0), act: Act::Toggle }, hot(v2(0.0, 54.0), Act::Reset)]
        } else {
            vec![hot(toggle, Act::Toggle), hot(reset, Act::Reset)]
        };
        Ok(look)
    }

    /// The small version, for sticking on a cutout.
    fn chip(&self, v: &View, title: &str, secs: Option<f64>) -> Result<Look> {
        let left = v.live.left(v.now);
        let done = matches!(v.live, Live::Done { .. });
        let paused = matches!(v.live, Live::Paused { .. });
        let t = match secs {
            _ if done => "Done!".into(),
            Some(_) => clock(left),
            None if left > 172_800.0 => format!("{} days", days(left).0),
            None => days(left).0,
        };
        // Wide enough for the longest it'll get, so it doesn't twitch.
        let wide = self.measure(&"0".repeat(t.chars().count()), 25.0, BOLD, 300.0, false).x;
        let name = self.measure(title, 12.0, SEMI, 130.0, false).x;
        let inner = wide.max(name).max(62.0);
        let size = v2(inner + 66.0, 52.0);
        let mut look = self.card(v, size, 26.0, |b| {
            b.fill(if secs.is_some() { TOMATO } else { NAVY });
            let c = v2(-size.x * 0.5 + 27.0, 0.0);
            if let Some(secs) = secs {
                b.ring(c, 14.0, 4.5, 1.0, TOMATO_DARK, 1.0);
                b.ring(c, 14.0, 4.5, (left / secs) as f32, CREAM, if paused { 0.55 } else { 1.0 });
                if paused {
                    b.poly(&[c + v2(-3.0, -5.0), c + v2(5.0, 0.0), c + v2(-3.0, 5.0)], CREAM);
                } else if !done {
                    b.bar(c + v2(-3.0, 0.0), v2(2.6, 9.0), 0.8, CREAM);
                    b.bar(c + v2(3.0, 0.0), v2(2.6, 9.0), 0.8, CREAM);
                }
            } else {
                b.ring(c, 13.0, 3.0, 1.0, CREAM, 1.0);
                b.line(&[c + v2(0.0, -7.0), c, c + v2(5.0, 3.0)], 2.4, CREAM);
            }
            let x = c.x + 23.0 + inner * 0.5;
            let named = !title.is_empty();
            b.text(&t, 25.0, BOLD, CREAM, v2(x, if named { -6.5 } else { 0.0 }), 0.0, 200.0);
            if named {
                b.text(title, 12.0, SEMI, CREAM, v2(x, 13.0), 0.0, inner + 6.0);
            }
        })?;
        if secs.is_some() && !done {
            let c = v2(-size.x * 0.5 + 27.0, 0.0);
            look.hot = vec![Hot { lo: (c - v2(26.0, 26.0)) * v.scale, hi: (c + v2(20.0, 26.0)) * v.scale, act: Act::Toggle }];
        }
        Ok(look)
    }

    fn countdown(&self, v: &View, title: &str, date: &str) -> Result<Look> {
        let (big, small) = days(v.live.left(v.now));
        let row = self.row(v, 210.0);
        let size = v2(250.0f32.max(row.wide + 32.0), 186.0 + if row.pills.is_empty() { 0.0 } else { 44.0 });
        let top = -size.y * 0.5;
        let mut look = self.card(v, size, 18.0, |b| {
            b.fill(CREAM);
            b.bar(v2(0.0, top - 28.0), v2(size.x + 160.0, 152.0), 0.0, NAVY);
            // Holes, like it was torn off a calendar.
            for x in [-1.0, 1.0] {
                b.disc(v2(x * (size.x * 0.5 - 24.0), top + 24.0), 6.0, 0x17305F, 1.0);
            }
            b.text(if title.is_empty() { "Countdown" } else { title }, 17.0, SEMI, CREAM, v2(0.0, top + 24.0), 0.0, size.x - 84.0);
            b.text(&big, if big.len() > 6 { 50.0 } else { 62.0 }, BOLD, INK, v2(0.0, top + 90.0), 0.0, size.x - 24.0);
            b.text(&small, 15.0, SEMI, SOFT, v2(0.0, top + 130.0), 0.0, size.x - 24.0);
            b.text(date, 14.0, BOOK, SOFT, v2(0.0, top + 154.0), 0.0, size.x - 24.0);
            b.dots(v2(0.0, size.y * 0.5 - 9.0), v.dots, SOFT);
            row.draw(b, v, size.y * 0.5 - 34.0);
        })?;
        look.hot = row.hot(v, v2(0.0, size.y * 0.5 - 34.0));
        Ok(look)
    }

    fn list(&self, v: &View, title: &str, items: &[String]) -> Result<Look> {
        const ROW: f32 = 25.0;
        const MOST: usize = 24;
        let shown = &items[..items.len().min(MOST)];
        let cols = if shown.len() > 9 { 2 } else { 1 };
        let rows = shown.len().div_ceil(cols);
        let wide = |c: usize| {
            let part = shown.iter().skip(c * rows).take(rows);
            part.map(|s| self.measure(s, 14.5, BOOK, 300.0, false).x).fold(60.0, f32::max) + 4.0
        };
        let widths: Vec<f32> = (0..cols).map(wide).collect();
        let row = self.row(v, 320.0);
        let head = self.measure(title, 17.0, SEMI, 300.0, false).x + 90.0;
        let inner = (widths.iter().sum::<f32>() + 26.0 * (cols - 1) as f32).max(head).max(row.wide);
        let more = items.len() - shown.len();
        let size = v2(inner + 44.0, 50.0 + rows as f32 * ROW + if more > 0 { 22.0 } else { 0.0 } + 56.0);
        let (left, top) = (-inner * 0.5, -size.y * 0.5);
        let mut look = self.card(v, size, 18.0, |b| {
            b.fill(PAPER);
            b.text(title, 17.0, SEMI, INK, v2(left, top + 26.0), -1.0, inner - 60.0);
            let n = items.len().to_string();
            let at = inner * 0.5 - if v.dots.1 > 1 { v.dots.1 as f32 * 9.0 + 8.0 } else { 0.0 };
            b.text(&n, 14.0, SEMI, SOFT, v2(at - self.measure(&n, 14.0, SEMI, 50.0, false).x, top + 26.0), -1.0, 50.0);
            b.dots(v2(inner * 0.5 - v.dots.1 as f32 * 4.5, top + 26.0), v.dots, SOFT);
            let mut x = left;
            for (c, w) in widths.iter().enumerate() {
                for (r, s) in shown.iter().skip(c * rows).take(rows).enumerate() {
                    let y = top + 50.0 + (r as f32 + 0.5) * ROW;
                    b.text(s, 14.5, BOOK, INK, v2(x, y), -1.0, *w);
                }
                x += w + 26.0;
            }
            for r in 0..=rows {
                let y = top + 50.0 + r as f32 * ROW;
                b.line(&[v2(left, y), v2(-left, y)], 1.0, GRID);
            }
            if more > 0 {
                b.text(&format!("and {more} more"), 13.0, SEMI, SOFT, v2(left, size.y * 0.5 - 66.0), -1.0, inner);
            }
            row.draw(b, v, size.y * 0.5 - 30.0);
        })?;
        look.hot = row.hot(v, v2(0.0, size.y * 0.5 - 30.0));
        Ok(look)
    }

    /// You need to be able to read all of it before you press Run.
    fn command(&self, v: &View, why: &str, command: &str) -> Result<Look> {
        let row = self.row(v, 320.0);
        let code = self.measure(command, 15.5, MONO, 380.0, true);
        let title = if why.is_empty() { "Run this?" } else { why };
        let head = self.measure(title, 16.0, SEMI, 380.0, true);
        let inner = code.x.max(head.x).max(row.wide).max(230.0) + 24.0;
        let size = v2(inner + 32.0, head.y + code.y + 126.0);
        let (left, top) = (-inner * 0.5, -size.y * 0.5);
        let mut look = self.card(v, size, 18.0, |b| {
            b.fill(YELLOW);
            b.words(title, 16.0, SEMI, INK, v2(left + 4.0, top + 16.0), 380.0);
            let y = top + 26.0 + head.y;
            b.bar(v2(0.0, y + code.y * 0.5 + 11.0), v2(inner, code.y + 22.0), 9.0, INK);
            b.words(command, 15.5, MONO, CREAM, v2(left + 12.0, y + 11.0), 380.0);
            b.text("Runs on this PC. The agent sees what it prints.", 12.5, SEMI, 0x6B5410, v2(0.0, y + code.y + 35.0), 0.0, inner);
            row.draw(b, v, size.y * 0.5 - 28.0);
        })?;
        look.hot = row.hot(v, v2(0.0, size.y * 0.5 - 28.0));
        Ok(look)
    }

    fn chart(&self, v: &View, title: &str, line: bool, labels: &[String], values: &[f64], unit: &str) -> Result<Look> {
        let row = self.row(v, 320.0);
        let n = values.len();
        let size = v2((n as f32 * 44.0 + 44.0).clamp(300.0, 460.0), 236.0 + if row.pills.is_empty() { 0.0 } else { 44.0 });
        let (left, right) = (-size.x * 0.5 + 22.0, size.x * 0.5 - 22.0);
        let top = -size.y * 0.5 + 72.0;
        let bottom = top + 116.0;
        let hi = values.iter().copied().fold(0.0, f64::max);
        let lo = values.iter().copied().fold(0.0, f64::min);
        // Bars must start at zero. A line may zoom in, since only its slope counts.
        let (lo, hi) = if line {
            let (a, b) = values.iter().fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
            let room = ((b - a) * 0.12).max(b.abs() * 0.01).max(1e-9);
            (a - room, b + room)
        } else if lo == hi {
            (0.0, 1.0)
        } else {
            (lo, hi)
        };
        let y = |x: f64| bottom - ((x - lo) / (hi - lo)) as f32 * (bottom - top);
        let slot = (right - left) / n as f32;
        let x = |i: usize| left + slot * (i as f32 + 0.5);
        let most = (0..n).max_by(|a, b| values[*a].total_cmp(&values[*b])).unwrap_or(0);
        let texts: Vec<String> = values.iter().map(|v| amount(*v, unit)).collect();
        let fits = texts.iter().all(|t| self.measure(t, 13.0, SEMI, 200.0, false).x < slot - 4.0);
        let every = if n <= 8 { 1 } else { n.div_ceil(6) };
        let mut look = self.card(v, size, 18.0, |b| {
            b.fill(PAPER);
            b.text(title, 17.0, SEMI, INK, v2(left, -size.y * 0.5 + 26.0), -1.0, right - left - 50.0);
            b.dots(v2(right - v.dots.1 as f32 * 5.0, -size.y * 0.5 + 26.0), v.dots, SOFT);
            let base = if line { bottom } else { y(0.0) };
            if !line {
                for i in 0..n {
                    let (a, c) = (y(values[i]), base);
                    let wide = (slot * 0.62).min(24.0);
                    if (a - c).abs() > 0.5 {
                        b.column(x(i), a, c, wide, BLUE);
                    }
                    if fits || i == most {
                        let up = if values[i] < 0.0 { 11.0 } else { -11.0 };
                        b.text(&texts[i], 13.0, SEMI, INK, v2(x(i), a + up), 0.0, 90.0);
                    }
                }
            }
            b.line(&[v2(left, base), v2(right, base)], 1.0, GRID);
            if line {
                let pts: Vec<V2> = (0..n).map(|i| v2(x(i), y(values[i]))).collect();
                b.wash(&pts, bottom, BLUE);
                b.line(&pts, 2.0, BLUE);
                // Name the highest and the last. The rest is in the shape.
                let far = n - 1 - most > (60.0 / slot) as usize;
                for i in if most != n - 1 && far { vec![most, n - 1] } else { vec![n - 1] } {
                    b.disc(pts[i], 6.5, PAPER, 1.0);
                    b.disc(pts[i], 4.5, BLUE, 1.0);
                    let w = self.measure(&texts[i], 13.0, SEMI, 90.0, false).x * 0.5;
                    let tx = pts[i].x.clamp(left + w, right - w + 8.0);
                    b.text(&texts[i], 13.0, SEMI, INK, v2(tx, pts[i].y - 15.0), 0.0, 90.0);
                }
            }
            for i in (0..n).step_by(every) {
                b.text(&labels[i], 12.0, BOOK, SOFT, v2(x(i), bottom + 16.0), 0.0, slot * every as f32 - 6.0);
            }
            row.draw(b, v, size.y * 0.5 - 32.0);
        })?;
        look.hot = row.hot(v, v2(0.0, size.y * 0.5 - 32.0));
        Ok(look)
    }

    /// The cutout with a label stuck along the bottom.
    fn strip(&self, v: &View, text: &str, color: u32) -> Result<Look> {
        let k = v.scale;
        let base = &v.cut.shape;
        let printed = base.w as f32 / k - (base.border / k + crate::shape::PAD / k) * 2.0;
        let retry = [crate::widget::Button { label: "Try again".into(), act: Do::Copy { text: String::new() } }];
        let buttons: &[_] = if v.trouble.is_some() { &retry } else { &v.widget.buttons };
        let max = printed.clamp(210.0, 440.0) - 32.0;
        let row = self.row_of(buttons, v, 400.0);
        let quiet = if color == GREY { SOFT } else { 0x6B5410 };
        // How each message looks, and how far down it starts.
        let style = |l: &Line| if l.you { (14.5, quiet) } else { (17.0, INK) };
        let (mut long, mut last) = (0.0, 0.0);
        let mut lines = vec![];
        for (n, l) in v.talk.map_or(&[][..], |t| t.0).iter().enumerate() {
            if n > 0 {
                long += if l.you { 14.0 } else { 3.0 };
            }
            if l.you {
                last = long;
            }
            lines.push((l, long));
            long += self.measure(&l.text, style(l).0, SEMI, max - 8.0, true).y;
        }
        // Always enough for the last question and its answer.
        let view = long.min((long - last).clamp(150.0, 260.0));
        let room = long - view;
        let back = v.talk.map_or(0.0, |t| t.1.clamp(0.0, room));
        let talks = !lines.is_empty();
        let words = if talks { v2(max, view) } else if text.is_empty() { v2(0.0, 0.0) } else { self.measure(text, 17.0, SEMI, max, true) };
        let gap = if words.y == 0.0 || row.pills.is_empty() { 0.0 } else { 9.0 };
        let tall = words.y + gap + if row.pills.is_empty() { 0.0 } else { 32.0 };
        let size = v2(words.x.max(row.wide).max(60.0) + 32.0, tall + 22.0);

        let mut blank = self.blank.borrow_mut();
        if !blank.as_ref().is_some_and(|b| Arc::ptr_eq(&b.cut, base) && b.size == size && b.color == color) {
            let (shape, shift, at) = base.with_strip(size * k, 13.0 * k);
            // Sharp text needs double resolution, but a huge cutout doesn't get to
            // use a hundred megabytes for it.
            let density = if shape.w * shape.h > 1_400_000 { 1.0 } else { 2.0 };
            let under = self.under(v.cut, &shape, shift, density, color);
            *blank = Some(Blank { cut: base.clone(), size, color, shape, shift, at, density, under });
        }
        let Blank { shape, shift, at, density, under, .. } = blank.as_ref().unwrap();
        let (shape, shift, at, density, under) = (shape.clone(), *shift, *at, *density, under.clone());
        let mid = (at - shift) * (1.0 / k);
        let rows = mid.y + size.y * 0.5 - 11.0 - 16.0;
        let face = self.paint((shape.w, shape.h), density, k, Some(under), |b| {
            if !text.is_empty() {
                b.words(text, 17.0, SEMI, INK, v2(mid.x - words.x * 0.5, mid.y - size.y * 0.5 + 11.0), max);
            }
            if talks {
                let (left, top) = (mid.x - max * 0.5, mid.y - size.y * 0.5 + 11.0);
                b.within(v2(left - 4.0, top), v2(left + max + 4.0, top + view), || {
                    for (l, y) in &lines {
                        let (size, color) = style(l);
                        b.words(&l.text, size, SEMI, color, v2(left, top + y - room + back), max - 8.0);
                    }
                    // It fades out where there's more.
                    for i in 0..18 {
                        let (d, a) = (i as f32 + 0.5, 1.0 - i as f32 / 18.0);
                        if back < room {
                            b.veil(v2(mid.x, top + d), v2(max + 8.0, 1.0), color, a);
                        }
                        if back > 0.0 {
                            b.veil(v2(mid.x, top + view - d), v2(max + 8.0, 1.0), color, a);
                        }
                    }
                });
                if room > 0.0 {
                    let tall = (view * view / long).max(20.0);
                    let y = top + (view - tall) * (1.0 - back / room) + tall * 0.5;
                    b.veil(v2(mid.x + size.x * 0.5 - 8.0, y), v2(3.0, tall), quiet, 0.45);
                }
            }
            b.shift(v2(mid.x, 0.0), |b| row.draw(b, v, rows));
        })?;
        let mut hot = row.hot(v, v2(mid.x, rows));
        if v.trouble.is_some() {
            hot.iter_mut().for_each(|h| h.act = Act::Retry);
        }
        Ok(Look { shape, face, shift, hot, room })
    }

    /// The cutout's own picture, with colour where the label is.
    fn under(&self, cut: &Cut, shape: &Shape, shift: V2, density: f32, color: u32) -> Image {
        let (w, h) = ((shape.w as f32 * density) as usize, (shape.h as f32 * density) as usize);
        let mut px = vec![255u8; w * h * 4];
        let rgb = [color as u8, (color >> 8) as u8, (color >> 16) as u8];
        let (from, half) = (&cut.face, cut.shape.half());
        let inv = 1.0 / density;
        for y in 0..h {
            for x in 0..w {
                // Relative to the cutout's centre.
                let p = v2((x as f32 + 0.5) * inv, (y as f32 + 0.5) * inv) - shape.half() + shift;
                let i = (y * w + x) * 4;
                let q = p + half;
                let on_cut = q.x >= 0.0 && q.y >= 0.0 && q.x < cut.shape.w as f32 && q.y < cut.shape.h as f32;
                // The label is tucked behind the cutout, so they meet along the
                // line you drew.
                let label = if on_cut { (cut.shape.at(p) * density + 0.5).clamp(0.0, 1.0) } else { 1.0 };
                if label >= 1.0 {
                    px[i..i + 3].copy_from_slice(&rgb);
                } else {
                    let j = (q.y as usize * from.w + q.x as usize) * 4;
                    for c in 0..3 {
                        px[i + c] = lerp(from.px[j + c] as f32, rgb[c] as f32, label) as u8;
                    }
                }
            }
        }
        Image { w, h, px }
    }

    fn row(&self, v: &View, max: f32) -> Row {
        self.row_of(&v.widget.buttons, v, max)
    }

    fn row_of(&self, buttons: &[crate::widget::Button], v: &View, max: f32) -> Row {
        const GAP: f32 = 8.0;
        let each = (max - GAP * (buttons.len().max(1) - 1) as f32) / buttons.len().max(1) as f32;
        let mut x = 0.0;
        let mut pills = vec![];
        for (i, b) in buttons.iter().enumerate() {
            // Size it for its own label. A toast has to fit in that.
            let wide = (self.measure(&b.label, 14.0, SEMI, 400.0, false).x + 28.0).clamp(84.0, each.max(84.0));
            let label = match v.toast {
                Some((n, t)) if n == i => t.to_string(),
                _ => b.label.clone(),
            };
            pills.push((x + wide * 0.5, wide, label, Act::Do(b.act.clone())));
            x += wide + GAP;
        }
        let wide = (x - GAP).max(0.0);
        pills.iter_mut().for_each(|p| p.0 -= wide * 0.5);
        Row { pills, wide }
    }
}

/// Buttons side by side.
struct Row {
    /// Middle, width, label, what it does.
    pills: Vec<(f32, f32, String, Act)>,
    wide: f32,
}

impl Row {
    fn draw(&self, b: &Brush, v: &View, y: f32) {
        for (i, (x, wide, label, _)) in self.pills.iter().enumerate() {
            let on = v.pressed == Some(i);
            let size = if on { v2(wide - 4.0, 28.0) } else { v2(*wide, 32.0) };
            b.bar(v2(*x, y), size, 16.0, if on { SOFT } else { INK });
            b.text(label, 14.0, SEMI, CREAM, v2(*x, y), 0.0, wide - 20.0);
        }
    }

    fn hot(&self, v: &View, at: V2) -> Vec<Hot> {
        let hot = |(x, wide, _, act): &(f32, f32, String, Act)| {
            let (c, h) = (at + v2(*x, 0.0), v2(wide * 0.5 + 3.0, 20.0));
            Hot { lo: (c - h) * v.scale, hi: (c + h) * v.scale, act: act.clone() }
        };
        self.pills.iter().map(hot).collect()
    }
}

/// 1234.5 with "€" is "1,235 €".
fn amount(x: f64, unit: &str) -> String {
    let a = x.abs();
    let (n, tail) = match a {
        a if a >= 1e9 => (x / 1e9, "B"),
        a if a >= 1e6 => (x / 1e6, "M"),
        a if a >= 1e5 => (x / 1e3, "K"),
        _ => (x, ""),
    };
    let places = if n.abs() >= 100.0 { 0 } else if n.abs() >= 10.0 { 1 } else { 2 };
    let s = format!("{n:.places$}");
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.') } else { &s };
    let (sign, digits) = s.strip_prefix('-').map_or(("", s), |d| ("-", d));
    let (whole, rest) = digits.split_once('.').map_or((digits, String::new()), |(a, b)| (a, format!(".{b}")));
    let whole = if whole.len() > 3 { format!("{},{}", &whole[..whole.len() - 3], &whole[whole.len() - 3..]) } else { whole.into() };
    let n = format!("{sign}{whole}{rest}{tail}");
    match unit {
        "" => n,
        "$" | "£" => format!("{sign}{unit}{}", &n[sign.len()..]),
        "%" | "°" => n + unit,
        u if u.chars().count() == 1 => format!("{n} {u}"),
        // Longer units are for the title, not for every bar.
        _ => n,
    }
}

/// Drawing calls that can fail only if the whole picture fails, which EndDraw
/// reports.
pub struct Brush<'a> {
    pen: &'a Pen,
}

fn at(p: V2) -> Vector2 {
    Vector2 { X: p.x, Y: p.y }
}

impl Brush<'_> {
    pub fn color(&self, c: u32, a: f32) -> Option<ID2D1SolidColorBrush> {
        let f = |s: u32| (c >> s & 255) as f32 / 255.0;
        unsafe { self.pen.target.CreateSolidColorBrush(&D2D1_COLOR_F { r: f(16), g: f(8), b: f(0), a }, None).ok() }
    }

    pub fn fill(&self, c: u32) {
        self.bar(v2(0.0, 0.0), v2(9000.0, 9000.0), 0.0, c);
    }

    /// A see-through box, by its middle.
    fn veil(&self, c: V2, size: V2, color: u32, a: f32) {
        let r = D2D_RECT_F { left: c.x - size.x * 0.5, top: c.y - size.y * 0.5, right: c.x + size.x * 0.5, bottom: c.y + size.y * 0.5 };
        if let Some(b) = self.color(color, a) {
            unsafe { self.pen.target.FillRectangle(&r, &b) };
        }
    }

    /// Nothing drawn in `f` gets outside these corners.
    fn within(&self, lo: V2, hi: V2, f: impl FnOnce()) {
        let r = D2D_RECT_F { left: lo.x, top: lo.y, right: hi.x, bottom: hi.y };
        unsafe { self.pen.target.PushAxisAlignedClip(&r, D2D1_ANTIALIAS_MODE_ALIASED) };
        f();
        unsafe { self.pen.target.PopAxisAlignedClip() };
    }

    pub fn shift(&self, by: V2, f: impl FnOnce(&Brush)) {
        unsafe {
            let mut m = Matrix3x2::identity();
            self.pen.target.GetTransform(&mut m);
            let moved = Matrix3x2 { M31: m.M31 + by.x * m.M11, M32: m.M32 + by.y * m.M22, ..m };
            self.pen.target.SetTransform(&moved);
            f(self);
            self.pen.target.SetTransform(&m);
        }
    }

    pub fn bar(&self, c: V2, size: V2, r: f32, color: u32) {
        self.pane(c, size, r, color, 1.0);
    }

    pub fn pane(&self, c: V2, size: V2, r: f32, color: u32, a: f32) {
        let Some(b) = self.color(color, a) else { return };
        let (a, z) = (c - size * 0.5, c + size * 0.5);
        let rect = D2D_RECT_F { left: a.x, top: a.y, right: z.x, bottom: z.y };
        unsafe { self.pen.target.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect, radiusX: r, radiusY: r }, &b) };
    }

    pub fn disc(&self, c: V2, r: f32, color: u32, a: f32) {
        let Some(b) = self.color(color, a) else { return };
        unsafe { self.pen.target.FillEllipse(&D2D1_ELLIPSE { point: at(c), radiusX: r, radiusY: r }, &b) };
    }

    /// `part` of a circle, from the top, clockwise.
    pub fn ring(&self, c: V2, r: f32, width: f32, part: f32, color: u32, a: f32) {
        if part >= 0.9995 {
            let Some(b) = self.color(color, a) else { return };
            let e = D2D1_ELLIPSE { point: at(c), radiusX: r, radiusY: r };
            unsafe { self.pen.target.DrawEllipse(&e, &b, width, None) };
        } else if part > 0.0005 {
            self.arc(c, r, 0.0, part * std::f32::consts::TAU, width, color, a);
        }
    }

    /// Angles in radians, clockwise from the top.
    #[allow(clippy::too_many_arguments)]
    pub fn arc(&self, c: V2, r: f32, from: f32, sweep: f32, width: f32, color: u32, a: f32) {
        let on = |t: f32| c + v2(0.0, -r).rot(t);
        self.path(on(from), false, |s| unsafe {
            s.AddArc(&D2D1_ARC_SEGMENT {
                point: at(on(from + sweep)),
                size: D2D_SIZE_F { width: r, height: r },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: if sweep > std::f32::consts::PI { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
            })
        }, color, a, Some(width));
    }

    /// Filled when `width` is None.
    pub fn path(&self, from: V2, closed: bool, f: impl FnOnce(&ID2D1GeometrySink), color: u32, a: f32, width: Option<f32>) {
        let Some(b) = self.color(color, a) else { return };
        let _ = (|| unsafe {
            let g = self.pen.d2d.CreatePathGeometry()?;
            let s = g.Open()?;
            s.BeginFigure(at(from), if width.is_none() { D2D1_FIGURE_BEGIN_FILLED } else { D2D1_FIGURE_BEGIN_HOLLOW });
            f(&s);
            s.EndFigure(if closed { D2D1_FIGURE_END_CLOSED } else { D2D1_FIGURE_END_OPEN });
            s.Close()?;
            match width {
                Some(w) => self.pen.target.DrawGeometry(&g, &b, w, &self.pen.round),
                None => self.pen.target.FillGeometry(&g, &b, None),
            }
            Result::Ok(())
        })();
    }

    pub fn line(&self, p: &[V2], width: f32, color: u32) {
        let rest = |s: &ID2D1GeometrySink| p[1..].iter().for_each(|q| unsafe { s.AddLine(at(*q)) });
        self.path(p[0], false, rest, color, 1.0, Some(width));
    }

    pub fn poly(&self, p: &[V2], color: u32) {
        let rest = |s: &ID2D1GeometrySink| p[1..].iter().for_each(|q| unsafe { s.AddLine(at(*q)) });
        self.path(p[0], true, rest, color, 1.0, None);
    }

    /// The faint fill under a line.
    pub fn wash(&self, p: &[V2], bottom: f32, color: u32) {
        let rest = |s: &ID2D1GeometrySink| unsafe {
            p.iter().for_each(|q| s.AddLine(at(*q)));
            s.AddLine(at(v2(p[p.len() - 1].x, bottom)));
        };
        self.path(v2(p[0].x, bottom), true, rest, color, 0.10, None);
    }

    /// A chart bar: round at the value, square where it starts.
    pub fn column(&self, x: f32, value: f32, base: f32, wide: f32, color: u32) {
        let r = 4.0f32.min((value - base).abs()).min(wide * 0.5);
        let (l, z) = (x - wide * 0.5, x + wide * 0.5);
        let d = if value < base { 1.0 } else { -1.0 };
        let turn = |p: V2| D2D1_ARC_SEGMENT {
            point: at(p),
            size: D2D_SIZE_F { width: r, height: r },
            rotationAngle: 0.0,
            sweepDirection: if d > 0.0 { D2D1_SWEEP_DIRECTION_CLOCKWISE } else { D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE },
            arcSize: D2D1_ARC_SIZE_SMALL,
        };
        self.path(v2(l, base), true, |s| unsafe {
            s.AddLine(at(v2(l, value + r * d)));
            s.AddArc(&turn(v2(l + r, value)));
            s.AddLine(at(v2(z - r, value)));
            s.AddArc(&turn(v2(z, value + r * d)));
            s.AddLine(at(v2(z, base)));
        }, color, 1.0, None);
    }

    /// One line. `side` is -1 to start at the point, 0 to be centred on it.
    #[allow(clippy::too_many_arguments)]
    pub fn text(&self, s: &str, size: f32, weight: i32, color: u32, p: V2, side: f32, max: f32) {
        if s.is_empty() || max < 4.0 {
            return;
        }
        let (Some(b), Ok(l)) = (self.color(color, 1.0), self.pen.layout(s, size, weight, max, false)) else { return };
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe {
            if l.GetMetrics(&mut m).is_err() {
                return;
            }
            let x = if side < 0.0 { p.x } else { p.x - m.width.min(max) * 0.5 };
            let o = at(v2(x, p.y - m.height * 0.5 + size * 0.03));
            self.pen.target.DrawTextLayout(o, &l, &b, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
        }
    }

    /// Several lines, from the top left.
    pub fn words(&self, s: &str, size: f32, weight: i32, color: u32, p: V2, max: f32) {
        if let (Some(b), Ok(l)) = (self.color(color, 1.0), self.pen.layout(s, size, weight, max, true)) {
            unsafe { self.pen.target.DrawTextLayout(at(p), &l, &b, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT) };
        }
    }

    /// One dot per guess, the current one solid.
    pub fn dots(&self, c: V2, (on, n): (usize, usize), color: u32) {
        if n < 2 {
            return;
        }
        for i in 0..n {
            let x = (i as f32 - (n - 1) as f32 * 0.5) * 9.0;
            self.disc(c + v2(x, 0.0), 2.5, color, if i == on { 1.0 } else { 0.35 });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts() {
        for (x, u, want) in [(1234.6, "€", "1,235 €"), (12.0, "%", "12%"), (3.14159, "", "3.14"), (-1500.0, "$", "-$1,500"),
            (2_400_000.0, "", "2.4M"), (0.0, "", "0"), (120.0, "km", "120"), (150_000.0, "", "150K"), (100.0, "", "100")] {
            assert_eq!(amount(x, u), want);
        }
    }
}
