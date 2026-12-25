//! A tiny see-through window that sits under the pointer while it's over a
//! sticker. Windows sends a touchpad's scrolling and pinching only to the window
//! under the pointer, and tells nobody else, so there has to be one of ours.

use crate::input::Ev;
use crate::math::*;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicI64, AtomicIsize, Ordering::Relaxed};
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::WindowsAndMessaging::*;

/// How far it reaches from the pointer.
const REACH: i32 = 6;
const HIDDEN: i64 = i64::MIN;

static WINDOW: AtomicIsize = AtomicIsize::new(0);
/// Where its middle is, or `HIDDEN`.
static PLACE: AtomicI64 = AtomicI64::new(HIDDEN);

fn window() -> HWND {
    HWND(WINDOW.load(Relaxed) as _)
}

/// On its own thread, so scrolling never waits for anything else.
pub fn start() {
    std::thread::spawn(|| unsafe {
        let module: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
        let class = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: module,
            lpszClassName: w!("PeelCatch"),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
            ..Default::default()
        };
        RegisterClassW(&class);
        let ex = WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
        let size = REACH * 2 + 1;
        let Ok(h) = CreateWindowExW(ex, w!("PeelCatch"), None, WS_POPUP, 0, 0, size, size, None, None, Some(module), None) else {
            return;
        };
        // One step from invisible. At zero, some input would fall through.
        let _ = SetLayeredWindowAttributes(h, COLORREF(0), 1, LWA_ALPHA);
        WINDOW.store(h.0 as isize, Relaxed);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            DispatchMessageW(&msg);
        }
    });
}

/// The pointer is over a sticker here, or over none.
pub fn follow(at: Option<V2>) {
    let h = window();
    if h.is_invalid() {
        return;
    }
    unsafe {
        // The text box and the tray menu go on top of stickers.
        let at = at.map(|p| POINT { x: p.x as i32, y: p.y as i32 }).filter(|p| !crate::app::on_our_window(*p));
        let was = PLACE.load(Relaxed);
        let how = SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
        match at {
            None if was != HIDDEN => {
                PLACE.store(HIDDEN, Relaxed);
                let _ = SetWindowPos(h, None, 0, 0, 0, 0, how | SWP_NOMOVE | SWP_NOZORDER | SWP_HIDEWINDOW);
            }
            Some(p) => {
                let (x, y) = ((was >> 32) as i32, was as i32);
                if was != HIDDEN && (p.x - x).abs() < REACH / 2 && (p.y - y).abs() < REACH / 2 {
                    return;
                }
                PLACE.store((p.x as i64) << 32 | p.y as u32 as i64, Relaxed);
                // Only goes to the top when it appears, so whatever opens later stays above it.
                let more = if was == HIDDEN { SWP_SHOWWINDOW } else { SWP_NOZORDER };
                let _ = SetWindowPos(h, Some(HWND_TOPMOST), p.x - REACH, p.y - REACH, 0, 0, how | more);
            }
            None => {}
        }
    }
}

/// The wheel turned, or fingers moved on the touchpad. True if it was for a sticker.
pub fn wheel(step: i32, ctrl: bool, at: V2) -> bool {
    static SUM: AtomicI32 = AtomicI32::new(0);
    static WHEN: AtomicI64 = AtomicI64::new(0);
    static DONE: AtomicBool = AtomicBool::new(false);
    let now = unsafe { GetTickCount64() } as i64;
    let gap = now - WHEN.swap(now, Relaxed);
    let old = SUM.load(Relaxed);
    let turned = old.signum() * step.signum() < 0;
    if gap > 120 || turned {
        DONE.store(false, Relaxed);
    }
    // Touchpads send lots of small steps. Add them up.
    let sum = if gap > 250 || turned { step } else { old + step };
    SUM.store(sum % 120, Relaxed);
    let mut by = sum / 120;
    if by != 0 && step % 120 != 0 {
        // They also keep going after you let go. One swipe is one idea.
        by = if DONE.swap(true, Relaxed) { 0 } else { by.signum() };
    }
    crate::app::feed(Ev::Wheel { by, raw: step as f32 / 120.0, ctrl, at })
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
            let at = POINT { x: lp.0 as i16 as i32, y: (lp.0 >> 16) as i16 as i32 };
            let step = (wp.0 >> 16) as i16 as i32;
            // A pinch says Ctrl is down here, even though you aren't holding it.
            let ctrl = wp.0 & 0x8 != 0;
            if msg == WM_MOUSEHWHEEL || !wheel(step, ctrl, v2(at.x as f32, at.y as f32)) {
                if let Some(page) = beneath(hwnd, at) {
                    let _ = PostMessageW(Some(page), msg, wp, lp);
                }
            }
            LRESULT(0)
        }
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

/// What you'd be scrolling if there were no sticker.
unsafe fn beneath(me: HWND, at: POINT) -> Option<HWND> {
    let mut next = GetWindow(me, GW_HWNDNEXT).ok();
    while let Some(h) = next {
        let (mut r, mut owner, mut cloaked) = (RECT::default(), 0, 0u32);
        let _ = GetWindowRect(h, &mut r);
        GetWindowThreadProcessId(h, Some(&mut owner));
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut _ as _, 4);
        let through = GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT.0 != 0;
        let class = crate::app::class_of(h);
        let ours = owner == GetCurrentProcessId() && class != "PeelSettings" && class != "PeelPage";
        if IsWindowVisible(h).as_bool() && PtInRect(&r, at).as_bool() && cloaked == 0 && !through && !ours {
            let mut inner = h;
            loop {
                let mut p = at;
                let _ = ScreenToClient(inner, &mut p);
                let child = ChildWindowFromPointEx(inner, p, CWP_SKIPINVISIBLE | CWP_SKIPDISABLED | CWP_SKIPTRANSPARENT);
                if child.is_invalid() || child == inner {
                    return Some(inner);
                }
                inner = child;
            }
        }
        next = GetWindow(h, GW_HWNDNEXT).ok();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hides_nothing_when_there_is_no_window() {
        follow(Some(v2(1.0, 1.0)));
        assert_eq!(PLACE.load(Relaxed), HIDDEN);
    }
}
