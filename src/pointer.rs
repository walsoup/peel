//! Windows moves its own mouse pointer ahead of anything an app can draw, so a
//! sticker under it always trails a little. While something follows the mouse we
//! hide the real pointer and draw it ourselves, in the same frame as the sticker.

use crate::math::*;
use crate::scene::bitmap_info;
use crate::shape::Image;
use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Magnification::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Hides the real pointer. Dropping it, or Peel closing in any way, brings it back.
#[derive(Default)]
pub struct Pointer {
    ready: Option<bool>,
    hidden: bool,
}

impl Pointer {
    pub fn hide(&mut self, on: bool) {
        if on == self.hidden {
            return;
        }
        unsafe {
            if !*self.ready.get_or_insert_with(|| MagInitialize().as_bool()) {
                return;
            }
            if MagShowSystemCursor(!on).as_bool() {
                self.hidden = on;
            }
        }
    }
}

impl Drop for Pointer {
    fn drop(&mut self) {
        self.hide(false);
        if self.ready == Some(true) {
            let _ = unsafe { MagUninitialize() };
        }
    }
}

/// Your normal arrow, whichever one you use, and where its tip is.
pub fn arrow() -> Option<(Image, V2)> {
    unsafe {
        let cursor = LoadCursorW(None, IDC_ARROW).ok()?;
        let mut info = ICONINFO::default();
        GetIconInfo(cursor.into(), &mut info).ok()?;
        let mut b = BITMAP::default();
        GetObjectW(info.hbmMask.into(), size_of::<BITMAP>() as i32, Some(&mut b as *mut _ as _));
        // Without a colour picture, the mask holds two pictures.
        let own = v2(b.bmWidth as f32, if info.hbmColor.is_invalid() { b.bmHeight / 2 } else { b.bmHeight } as f32);
        let _ = DeleteObject(info.hbmMask.into());
        let _ = DeleteObject(info.hbmColor.into());
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let (mut dpi, mut dpi_y) = (96, 96);
        let _ = GetDpiForMonitor(MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST), MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y);
        let size = (base_size() * dpi as f32 / 96.0).round();
        let n = size as i32;
        // Drawn on black and on white, the difference is how see-through it is.
        let on = |back: u8| {
            let dc = CreateCompatibleDC(None);
            let mut bits = std::ptr::null_mut();
            let bmp = CreateDIBSection(Some(dc), &bitmap_info(n, n), DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
            let old = SelectObject(dc, bmp.into());
            let px = std::slice::from_raw_parts_mut(bits as *mut u8, (n * n * 4) as usize);
            px.fill(back);
            let _ = DrawIconEx(dc, 0, 0, cursor.into(), n, n, 0, None, DI_NORMAL);
            let _ = GdiFlush();
            let out = px.to_vec();
            SelectObject(dc, old);
            let _ = DeleteObject(bmp.into());
            let _ = DeleteDC(dc);
            Some(out)
        };
        let (mut px, white) = (on(0)?, on(255)?);
        for (b, w) in px.chunks_mut(4).zip(white.chunks(4)) {
            b[3] = 255 - w[1].saturating_sub(b[1]);
        }
        let tip = v2(info.xHotspot as f32 * size / own.x, info.yHotspot as f32 * size / own.y);
        Some((Image { w: n as usize, h: n as usize, px }, tip))
    }
}

/// The size you picked in the Windows mouse settings.
fn base_size() -> f32 {
    use windows::core::w;
    use windows::Win32::System::Registry::*;
    let (mut size, mut n) = (32u32, 4u32);
    unsafe {
        let _ = RegGetValueW(HKEY_CURRENT_USER, w!("Control Panel\\Cursors"), w!("CursorBaseSize"), RRF_RT_REG_DWORD, None, Some(&mut size as *mut _ as _), Some(&mut n));
    }
    size.clamp(16, 512) as f32
}
