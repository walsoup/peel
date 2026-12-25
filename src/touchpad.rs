//! Feels for a finger on the touchpad. Windows doesn't turn taps into clicks
//! while you hold a key down, so tap-and-drag has to come from here.

use std::cell::RefCell;
use std::collections::HashMap;
use windows::Win32::Devices::HumanInterfaceDevice::*;
use windows::Win32::Foundation::*;
use windows::Win32::UI::Input::*;

const DIGITIZER: u16 = 0x0D;
const TOUCHPAD: u16 = 0x05;
const TIP: u16 = 0x42;

thread_local! {
    /// What each touchpad's reports look like.
    static KINDS: RefCell<HashMap<isize, Vec<u64>>> = RefCell::new(HashMap::new());
}

/// Have `window` told about every touch, whichever app is in front.
pub fn listen(window: HWND) -> bool {
    let d = RAWINPUTDEVICE { usUsagePage: DIGITIZER, usUsage: TOUCHPAD, dwFlags: RIDEV_INPUTSINK, hwndTarget: window };
    unsafe { RegisterRawInputDevices(&[d], size_of::<RAWINPUTDEVICE>() as u32).is_ok() }
}

/// Is a finger down, according to this WM_INPUT message?
pub fn read(lp: LPARAM) -> Option<bool> {
    let from = HRAWINPUT(lp.0 as _);
    let head = size_of::<RAWINPUTHEADER>() as u32;
    unsafe {
        let mut n = 0;
        GetRawInputData(from, RID_INPUT, None, &mut n, head);
        if (n as usize) < size_of::<RAWINPUTHEADER>() + 8 || n > 65_536 {
            return None;
        }
        // Made of u64s so it's lined up properly.
        let mut buf = vec![0u64; (n as usize).div_ceil(8)];
        if GetRawInputData(from, RID_INPUT, Some(buf.as_mut_ptr() as _), &mut n, head) == u32::MAX {
            return None;
        }
        let bytes = std::slice::from_raw_parts_mut(buf.as_mut_ptr() as *mut u8, n as usize);
        let header = std::ptr::read_unaligned(bytes.as_ptr() as *const RAWINPUTHEADER);
        if header.dwType != RIM_TYPEHID.0 {
            return None;
        }
        let body = &mut bytes[size_of::<RAWINPUTHEADER>()..];
        let size = u32::from_ne_bytes(body[0..4].try_into().ok()?) as usize;
        let count = u32::from_ne_bytes(body[4..8].try_into().ok()?) as usize;
        if size == 0 || count == 0 || body.len() < 8 + size * count {
            return None;
        }
        // The last one is the newest.
        let report = &mut body[8 + size * (count - 1)..][..size];
        KINDS.with(|k| {
            let mut k = k.borrow_mut();
            let kind = k.entry(header.hDevice.0 as isize).or_insert_with(|| kind(header.hDevice));
            if kind.is_empty() {
                return None;
            }
            let mut found = [0u16; 32];
            let mut n = found.len() as u32;
            let ok = HidP_GetUsages(HidP_Input, DIGITIZER, None, found.as_mut_ptr(), &mut n, PHIDP_PREPARSED_DATA(kind.as_mut_ptr() as _), report);
            (ok == HIDP_STATUS_SUCCESS).then(|| found[..n as usize].contains(&TIP))
        })
    }
}

fn kind(device: HANDLE) -> Vec<u64> {
    unsafe {
        let mut n = 0;
        GetRawInputDeviceInfoW(Some(device), RIDI_PREPARSEDDATA, None, &mut n);
        let mut out = vec![0u64; (n as usize).div_ceil(8)];
        if GetRawInputDeviceInfoW(Some(device), RIDI_PREPARSEDDATA, Some(out.as_mut_ptr() as _), &mut n) == u32::MAX {
            out.clear();
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::core::w;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::*;

    /// Prints every touch for half a minute.
    /// `cargo test -- --ignored feel_it --nocapture`
    #[test]
    #[ignore]
    fn feel_it() {
        unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            thread_local!(static WAS: RefCell<(u32, Option<bool>)> = const { RefCell::new((0, None)) });
            if m == WM_INPUT {
                let now = read(l);
                WAS.with(|x| {
                    let mut x = x.borrow_mut();
                    x.0 += 1;
                    if now != x.1 {
                        println!("{} report {}: {now:?}", GetMessageTime(), x.0);
                        x.1 = now;
                    }
                });
            }
            DefWindowProcW(h, m, w, l)
        }
        unsafe {
            let module = GetModuleHandleW(None).unwrap();
            let c = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: module.into(), lpszClassName: w!("PeelFeel"), ..Default::default() };
            RegisterClassW(&c);
            let h = CreateWindowExW(WINDOW_EX_STYLE(0), w!("PeelFeel"), None, WS_POPUP, 0, 0, 0, 0, Some(HWND_MESSAGE), None, Some(module.into()), None).unwrap();
            println!("listening: {}", listen(h));
            SetTimer(Some(h), 1, 30_000, None);
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).as_bool() && m.message != WM_TIMER {
                DispatchMessageW(&m);
            }
        }
    }
}
