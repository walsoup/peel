//! The little box you type in to tell a sticker what to be. A real Windows text
//! field, so every keyboard, language and paste shortcut works.

use crate::input::Cmd;
use crate::math::*;
use std::cell::RefCell;
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

struct Bar {
    window: HWND,
    field: HWND,
    font: HFONT,
    /// What you said to this sticker last.
    last: Option<String>,
    /// The field's own message handler, which ours sits in front of.
    inner: isize,
    id: u32,
    /// The app you were in, to go back to.
    before: HWND,
    scale: f32,
}

thread_local! {
    static BAR: RefCell<Option<Bar>> = const { RefCell::new(None) };
}

const EM_SETMARGINS: u32 = 0xD3;
const HINT: &str = "Tell it what to do, then Enter";

/// Open it next to a sticker that covers `lo` to `hi`. Only from the thread
/// with the message loop.
pub fn open(id: u32, lo: V2, hi: V2, last: Option<String>) {
    close(false);
    unsafe {
        let mid = POINT { x: ((lo.x + hi.x) * 0.5) as i32, y: ((lo.y + hi.y) * 0.5) as i32 };
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromPoint(mid, MONITOR_DEFAULTTONEAREST), &mut info);
        let area = info.rcWork;
        let k = windows::Win32::UI::HiDpi::GetDpiForSystem() as f32 / 96.0;
        let px = |x: f32| (x * k) as i32;
        let (w, h, gap) = (px(340.0), px(46.0), px(12.0));
        let x = (mid.x - w / 2).clamp(area.left + gap, (area.right - w - gap).max(area.left + gap));
        let below = hi.y as i32 + gap;
        let y = if below + h + gap <= area.bottom { below } else { (lo.y as i32 - gap - h).max(area.top + gap) };
        let module: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
        let class = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: module,
            lpszClassName: w!("PeelBar"),
            hbrBackground: HBRUSH(GetStockObject(WHITE_BRUSH).0),
            hCursor: LoadCursorW(None, IDC_IBEAM).unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassW(&class);
        let ex = WS_EX_TOPMOST | WS_EX_TOOLWINDOW;
        let Ok(window) = CreateWindowExW(ex, w!("PeelBar"), w!("Peel"), WS_POPUP | WS_CLIPCHILDREN, x, y, w, h, None, None, Some(module), None) else {
            return;
        };
        let round = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(window, DWMWA_WINDOW_CORNER_PREFERENCE, &round as *const _ as _, 4);
        let font = CreateFontW(
            -px(16.0), 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0,
            w!("Segoe UI"),
        );
        let tall = px(22.0);
        let style = WS_CHILD | WS_VISIBLE | WINDOW_STYLE(ES_AUTOHSCROLL as u32);
        let Ok(field) = CreateWindowExW(
            WINDOW_EX_STYLE(0), w!("EDIT"), w!(""), style, px(16.0), (h - tall) / 2, w - px(32.0), tall, Some(window), None, Some(module), None,
        ) else {
            let _ = DestroyWindow(window);
            return;
        };
        SendMessageW(field, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(0)));
        SendMessageW(field, EM_SETMARGINS, Some(WPARAM(3)), Some(LPARAM(0)));
        SendMessageW(field, 0x00C5, Some(WPARAM(400)), Some(LPARAM(0))); // EM_SETLIMITTEXT
        let inner = SetWindowLongPtrW(field, GWLP_WNDPROC, field_proc as *const () as isize);
        let before = GetForegroundWindow();
        BAR.with(|b| *b.borrow_mut() = Some(Bar { window, field, font, last, inner, id, before, scale: k }));
        let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
        // Windows only lets the app that got the last input take the keyboard.
        // The click was ours, but the hook ate it, so send a nudge that goes nowhere.
        crate::app::nudge();
        let _ = SetForegroundWindow(window);
        let _ = SetFocus(Some(field));
    }
}

/// `back`: return to the app you were in.
pub fn close(back: bool) {
    // Take it out first: destroying the window sends messages that look here.
    if let Some(b) = BAR.with(|b| b.borrow_mut().take()) {
        unsafe {
            if back && !b.before.is_invalid() {
                let _ = SetForegroundWindow(b.before);
            }
            let _ = DestroyWindow(b.window);
            let _ = DeleteObject(b.font.into());
        }
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_SETFOCUS => {
            let field = BAR.with(|b| b.borrow().as_ref().map(|b| b.field));
            if field.is_some() {
                let _ = SetFocus(field);
            }
            LRESULT(0)
        }
        // You clicked somewhere else.
        WM_ACTIVATE if wp.0 & 0xFFFF == 0 => {
            let _ = PostMessageW(Some(crate::app::window()), crate::app::CLOSE_BAR, WPARAM(hwnd.0 as usize), LPARAM(0));
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

/// Close it if it's still the same one.
pub fn close_if(window: usize) {
    if BAR.with(|b| b.borrow().as_ref().is_some_and(|b| b.window.0 as usize == window)) {
        close(false);
    }
}

unsafe extern "system" fn field_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let Some((inner, id, font, k)) = BAR.with(|b| b.borrow().as_ref().map(|b| (b.inner, b.id, b.font, b.scale))) else {
        return DefWindowProcW(hwnd, msg, wp, lp);
    };
    let next = |msg, wp, lp| {
        let f: WNDPROC = std::mem::transmute::<isize, WNDPROC>(inner);
        CallWindowProcW(f, hwnd, msg, wp, lp)
    };
    match msg {
        WM_KEYDOWN if wp.0 == VK_RETURN.0 as usize => {
            let mut buf = [0u16; 512];
            let n = GetWindowTextW(hwnd, &mut buf) as usize;
            let text = String::from_utf16_lossy(&buf[..n]).trim().to_string();
            close(true);
            if !text.is_empty() {
                crate::app::send(Cmd::Say(id, text));
            }
            LRESULT(0)
        }
        WM_KEYDOWN if wp.0 == VK_ESCAPE.0 as usize => {
            close(true);
            LRESULT(0)
        }
        // Like in a terminal: what you said last, to change and send again.
        WM_KEYDOWN if wp.0 == VK_UP.0 as usize && GetWindowTextLengthW(hwnd) == 0 => {
            let last = BAR.with(|b| b.borrow().as_ref().and_then(|b| b.last.clone()));
            if let Some(t) = last {
                let _ = SetWindowTextW(hwnd, &windows::core::HSTRING::from(t));
                SendMessageW(hwnd, 0x00B1, Some(WPARAM(9999)), Some(LPARAM(9999))); // EM_SETSEL
                let _ = InvalidateRect(Some(hwnd), None, true);
            }
            LRESULT(0)
        }
        // These would beep, or type a box.
        WM_CHAR if matches!(wp.0, 13 | 27 | 127) => LRESULT(0),
        WM_CHAR | WM_PASTE | WM_KEYDOWN | WM_CLEAR => {
            let r = next(msg, wp, lp);
            let _ = InvalidateRect(Some(hwnd), None, true);
            r
        }
        WM_PAINT => {
            let r = next(msg, wp, lp);
            if GetWindowTextLengthW(hwnd) == 0 {
                let dc = GetDC(Some(hwnd));
                let old = SelectObject(dc, font.into());
                SetTextColor(dc, COLORREF(0x8A827C));
                SetBkMode(dc, TRANSPARENT);
                let mut area = RECT::default();
                let _ = GetClientRect(hwnd, &mut area);
                area.left += (2.0 * k) as i32;
                let mut u: Vec<u16> = HINT.encode_utf16().collect();
                DrawTextW(dc, &mut u, &mut area, DT_SINGLELINE | DT_LEFT | DT_TOP | DT_NOPREFIX);
                SelectObject(dc, old);
                ReleaseDC(Some(hwnd), dc);
            }
            r
        }
        _ => next(msg, wp, lp),
    }
}
