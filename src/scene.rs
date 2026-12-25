//! Made-up pages to cut things out of, for tests and demo films.

use crate::shape::Image;
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;

/// Lines of text on white: x, y, size, weight, words.
pub fn page(w: i32, h: i32, lines: &[(i32, i32, i32, i32, &str)]) -> Image {
    draw(w, h, |fill, text| {
        fill(0, 0, w, h, 0xFFFFFF);
        for (x, y, size, weight, s) in lines {
            text(*x, *y, w - 20, *size, *weight, 0x20262B, s);
        }
    })
}

type Fill<'a> = &'a dyn Fn(i32, i32, i32, i32, u32);
type Text<'a> = &'a dyn Fn(i32, i32, i32, i32, i32, u32, &str);

fn draw(w: i32, h: i32, f: impl FnOnce(Fill, Text)) -> Image {
    unsafe {
        let dc = CreateCompatibleDC(None);
        let info = bitmap_info(w, h);
        let mut bits = std::ptr::null_mut();
        let bmp = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0).expect("bitmap");
        let old = SelectObject(dc, bmp.into());
        let fill = |x0: i32, y0: i32, x1: i32, y1: i32, c: u32| {
            let b = CreateSolidBrush(COLORREF(c));
            FillRect(dc, &RECT { left: x0, top: y0, right: x1, bottom: y1 }, b);
            let _ = DeleteObject(b.into());
        };
        let text = |x: i32, y: i32, right: i32, size: i32, weight: i32, c: u32, s: &str| {
            let f = CreateFontW(
                -size, 0, 0, 0, weight, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, 0, w!("Segoe UI"),
            );
            let old = SelectObject(dc, f.into());
            SetTextColor(dc, COLORREF(c));
            SetBkMode(dc, TRANSPARENT);
            let mut u: Vec<u16> = s.encode_utf16().collect();
            let mut r = RECT { left: x, top: y, right, bottom: h };
            DrawTextW(dc, &mut u, &mut r, DT_WORDBREAK | DT_NOPREFIX);
            SelectObject(dc, old);
            let _ = DeleteObject(f.into());
        };
        f(&fill, &text);
        let _ = GdiFlush();
        let img = take(bits, w, h);
        SelectObject(dc, old);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(dc);
        img
    }
}

/// A plain recipe: what to do on the left, what you need on the right.
pub fn recipe(w: i32, h: i32) -> Image {
    draw(w, h, |fill, text| {
        // All greys, so it doesn't matter that GDI wants 0xBBGGRR.
        const INK: u32 = 0xEDEDED;
        const DIM: u32 = 0x9B9B9B;
        fill(0, 0, w, h, 0x181818);
        let mid = w * 58 / 100;
        text(60, 84, mid, 34, 600, INK, "White bean and lemon soup");
        text(60, 136, mid, 18, 400, DIM, "Serves 4, takes 45 minutes");
        let steps = [
            "Soften the onion in the olive oil over a low heat, about 10 minutes.",
            "Add the garlic, thyme and lemon peel. Stir for a minute.",
            "Pour in the beans and stock. Lower the heat, cover, and simmer for 25 minutes.",
            "Crush a third of the beans against the side of the pot, then season.",
        ];
        for (i, s) in steps.iter().enumerate() {
            let y = 266 + i as i32 * 98;
            text(60, y, 110, 21, 400, DIM, &(i + 1).to_string());
            text(96, y, mid, 21, 400, INK, s);
        }
        let need = [
            ("2 tins", "white beans"),
            ("1", "onion"),
            ("3 cloves", "garlic"),
            ("1", "lemon"),
            ("4 sprigs", "thyme"),
            ("800 ml", "vegetable stock"),
            ("3 tbsp", "olive oil"),
        ];
        let (x, y) = (w * 79 / 100 - 112, h * 44 / 100 - need.len() as i32 * 16);
        for (i, (much, what)) in need.iter().enumerate() {
            let y = y + i as i32 * 32;
            text(x, y, w, 18, 400, DIM, much);
            text(x + 92, y, w, 18, 400, INK, what);
        }
    })
}

pub fn bitmap_info(w: i32, h: i32) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    }
}

unsafe fn take(bits: *mut std::ffi::c_void, w: i32, h: i32) -> Image {
    let n = (w * h * 4) as usize;
    let mut px = std::slice::from_raw_parts(bits as *const u8, n).to_vec();
    px.chunks_mut(4).for_each(|p| p[3] = 255);
    Image { w: w as usize, h: h as usize, px }
}

/// A picture of part of the desktop, in physical pixels.
pub fn screenshot(x: i32, y: i32, w: i32, h: i32) -> Option<Image> {
    unsafe {
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let info = bitmap_info(w, h);
        let mut bits = std::ptr::null_mut();
        let img = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0).ok().and_then(|bmp| {
            let old = SelectObject(dc, bmp.into());
            let ok = BitBlt(dc, 0, 0, w, h, Some(screen), x, y, SRCCOPY | CAPTUREBLT).is_ok();
            let _ = GdiFlush();
            let img = ok.then(|| take(bits, w, h));
            SelectObject(dc, old);
            let _ = DeleteObject(bmp.into());
            img
        });
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        img
    }
}
