//! The real thing: a see-through window over every screen, a thread that reads
//! the mouse and keyboard, a thread that draws, and a tray icon.

use crate::agent::{Agent, Ask, Brand};
use crate::audio::Audio;
use crate::bar;
use crate::catch;
use crate::config::Config;
use crate::film::save_png;
use crate::gfx::Gfx;
use crate::input::{Cmd, Ev, Replay, Router, Slot, Spots, Trigger};
use crate::math::*;
use crate::pointer::Pointer;
use crate::scene;
use crate::shape::Image;
use crate::widget;
use crate::sim::World;
use crate::stage::{Mode, Stage, Wish};
use crate::touchpad;
use crate::ui;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::Relaxed};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::{w, Result, BOOL, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

struct Hub {
    router: Mutex<Router>,
    tx: Sender<Cmd>,
}
static HUB: OnceLock<Hub> = OnceLock::new();
static WINDOW: AtomicIsize = AtomicIsize::new(0);
/// What the settings window shows and changes. The painter has its own copy.
static SETTINGS: Mutex<Option<Config>> = Mutex::new(None);
static AGENT: OnceLock<Agent> = OnceLock::new();

/// Marks input we sent ourselves, so we don't react to it.
const OURS: usize = 0x5045_454C;
const TRAY: u32 = WM_APP + 1;
const BOUND: u32 = WM_APP + 2;
pub const CLOSE_BAR: u32 = WM_APP + 3;
/// These two carry a boxed value in the second number.
const OPEN_BAR: u32 = WM_APP + 4;
const NOTICE: u32 = WM_APP + 5;
const TESTED: u32 = WM_APP + 6;
/// Also sent by a second copy of Peel, which then quits.
const OPEN_UI: u32 = WM_APP + 7;
const CUT: u32 = WM_APP + 8;

const MENU_UI: usize = 1;
const MENU_MUTE: usize = 2;
const MENU_BACK: usize = 3;
const MENU_CLEAR: usize = 4;
const MENU_QUIT: usize = 5;

pub fn window() -> HWND {
    HWND(WINDOW.load(Relaxed) as _)
}

pub fn send(cmd: Cmd) {
    if let Some(h) = HUB.get() {
        let _ = h.tx.send(cmd);
    }
}

pub fn settings() -> Config {
    SETTINGS.lock().unwrap().clone().unwrap_or_default()
}

pub fn set(c: Config) {
    crate::agent::set_own(&c.providers);
    if let (Some(a), Some(b)) = (AGENT.get(), c.agent) {
        a.brand(b);
    }
    *SETTINGS.lock().unwrap() = Some(c.clone());
    send(Cmd::Set(Box::new(c)));
}

/// Try one before it's the one you use.
pub fn try_agent(b: Brand, a: Ask) {
    if let Some(agent) = AGENT.get() {
        agent.brand(b);
        agent.ask(a);
    }
}

pub fn router<T>(f: impl FnOnce(&mut Router) -> T) -> T {
    f(&mut HUB.get().expect("started").router.lock().unwrap())
}

fn post<T>(msg: u32, what: T) {
    let p = Box::into_raw(Box::new(what));
    unsafe {
        if PostMessageW(Some(window()), msg, WPARAM(0), LPARAM(p as isize)).is_err() {
            drop(Box::from_raw(p));
        }
    }
}

/// Input that does nothing, sent by us.
pub fn nudge() {
    let mi = MOUSEINPUT { dwFlags: MOUSEEVENTF_MOVE, dwExtraInfo: OURS, ..Default::default() };
    unsafe { SendInput(&[INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi } }], size_of::<INPUT>() as i32) };
}

// ---- Input -----------------------------------------------------------------

/// Every key and mouse event comes through here. True = other apps don't see it.
pub fn feed(ev: Ev) -> bool {
    let Some(hub) = HUB.get() else { return false };
    let now = unsafe { windows::Win32::System::SystemInformation::GetTickCount64() };
    let (out, over) = {
        let mut r = hub.router.lock().unwrap();
        (r.handle(ev, now), r.over())
    };
    catch::follow(over);
    for c in out.cmds {
        let _ = hub.tx.send(c);
    }
    if !out.replay.is_empty() {
        replay(&out.replay);
    }
    out.swallow
}

fn replay(list: &[Replay]) {
    let mut inputs = Vec::new();
    for r in list {
        match *r {
            Replay::Key(scan, down) => {
                let mut flags = KEYEVENTF_SCANCODE;
                if scan & 0xE000 != 0 {
                    flags |= KEYEVENTF_EXTENDEDKEY;
                }
                if !down {
                    flags |= KEYEVENTF_KEYUP;
                }
                inputs.push(INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT { wScan: scan as u16 & 0xFF, dwFlags: flags, dwExtraInfo: OURS, ..Default::default() },
                    },
                });
            }
            Replay::Click(n) => {
                let (down, up, data) = match n {
                    3 => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, 0),
                    n => (MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, n as u32 - 3),
                };
                for f in [down, up] {
                    inputs.push(INPUT {
                        r#type: INPUT_MOUSE,
                        Anonymous: INPUT_0 {
                            mi: MOUSEINPUT { mouseData: data, dwFlags: f, dwExtraInfo: OURS, ..Default::default() },
                        },
                    });
                }
            }
        }
    }
    unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) };
}

unsafe extern "system" fn on_key(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code >= 0 {
        let k = &*(lp.0 as *const KBDLLHOOKSTRUCT);
        let typed_text = k.vkCode == VK_PACKET.0 as u32 || k.scanCode == 0;
        if k.dwExtraInfo != OURS && !typed_text {
            let ext = k.flags.0 & LLKHF_EXTENDED.0 != 0;
            let scan = (k.scanCode & 0xFF) | if ext { 0xE000 } else { 0 };
            let down = matches!(wp.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            let held = |vk: VIRTUAL_KEY| GetAsyncKeyState(vk.0 as i32) < 0;
            let mods = [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN].into_iter().any(held);
            if feed(Ev::Key { scan, down, mods }) {
                return LRESULT(1);
            }
        }
    }
    CallNextHookEx(None, code, wp, lp)
}

unsafe extern "system" fn on_mouse(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code >= 0 {
        let m = &*(lp.0 as *const MSLLHOOKSTRUCT);
        if m.dwExtraInfo != OURS {
            let at = v2(m.pt.x as f32, m.pt.y as f32);
            let x = 3 + (m.mouseData >> 16) as u8;
            let b = |n, down| Some(Ev::Button { n, down, at });
            let ev = match wp.0 as u32 {
                WM_MOUSEMOVE => Some(Ev::Move(at)),
                WM_LBUTTONDOWN => b(1, true),
                WM_LBUTTONUP => b(1, false),
                WM_RBUTTONDOWN => b(2, true),
                WM_RBUTTONUP => b(2, false),
                WM_MBUTTONDOWN => b(3, true),
                WM_MBUTTONUP => b(3, false),
                WM_XBUTTONDOWN if x <= 5 => b(x, true),
                WM_XBUTTONUP if x <= 5 => b(x, false),
                _ => None,
            };
            // The tray menu and the text box can open on top of a sticker.
            let wheel = wp.0 as u32 == WM_MOUSEWHEEL;
            let starts = wheel || matches!(ev, Some(Ev::Button { down: true, .. }));
            if starts && on_our_window(m.pt) {
                return CallNextHookEx(None, code, wp, lp);
            }
            // A mouse's wheel comes through here. A touchpad's usually doesn't, see catch.rs.
            let turned = || catch::wheel((m.mouseData >> 16) as i16 as i32, GetAsyncKeyState(VK_CONTROL.0 as i32) < 0, at);
            if ev.is_some_and(feed) || wheel && turned() {
                return LRESULT(1);
            }
        }
    }
    CallNextHookEx(None, code, wp, lp)
}

/// The sticker window itself lets everything through, so it never counts.
pub unsafe fn on_our_window(at: POINT) -> bool {
    let mut owner = 0;
    let w = WindowFromPoint(at);
    GetWindowThreadProcessId(w, Some(&mut owner));
    // The settings window is an ordinary one. You can cut from it, and stickers
    // go on top of it.
    owner == GetCurrentProcessId() && !matches!(class_of(w).as_str(), "PeelSettings" | "PeelCatch" | "PeelPage")
}

pub unsafe fn class_of(w: HWND) -> String {
    let mut class = [0u16; 64];
    let n = GetClassNameW(w, &mut class) as usize;
    String::from_utf16_lossy(&class[..n])
}

unsafe extern "system" fn on_touch(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_INPUT {
        static DOWN: AtomicBool = AtomicBool::new(false);
        if let Some(down) = touchpad::read(lp) {
            let mut p = POINT::default();
            if DOWN.swap(down, Relaxed) != down && GetCursorPos(&mut p).is_ok() {
                feed(Ev::Touch { down, at: v2(p.x as f32, p.y as f32) });
            }
        }
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

/// Hooks get their own thread, so slow drawing can never make the mouse lag.
fn listen() {
    std::thread::spawn(|| unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
        let module = GetModuleHandleW(None).unwrap();
        let k = SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), Some(module.into()), 0);
        let m = SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), Some(module.into()), 0);
        if k.is_err() || m.is_err() {
            fatal("Peel couldn't listen to the keyboard and mouse.");
        }
        // Without a touchpad this just never hears anything.
        let class = WNDCLASSW { lpfnWndProc: Some(on_touch), hInstance: module.into(), lpszClassName: w!("PeelTouch"), ..Default::default() };
        RegisterClassW(&class);
        if let Ok(ear) = CreateWindowExW(WINDOW_EX_STYLE(0), w!("PeelTouch"), None, WS_POPUP, 0, 0, 0, 0, Some(HWND_MESSAGE), None, Some(module.into()), None) {
            touchpad::listen(ear);
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            DispatchMessageW(&msg);
        }
    });
}

// ---- Screens ---------------------------------------------------------------

struct Desk {
    origin: V2,
    size: V2,
    screens: Vec<(V2, V2)>,
}

fn desk() -> Desk {
    unsafe extern "system" fn each(_: HMONITOR, _: HDC, r: *mut RECT, out: LPARAM) -> BOOL {
        let r = *r;
        let list = &mut *(out.0 as *mut Vec<(V2, V2)>);
        list.push((v2(r.left as f32, r.top as f32), v2(r.right as f32, r.bottom as f32)));
        true.into()
    }
    unsafe {
        let mut screens = Vec::new();
        let _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut screens as *mut _ as isize));
        let m = |i| GetSystemMetrics(i) as f32;
        Desk {
            origin: v2(m(SM_XVIRTUALSCREEN), m(SM_YVIRTUALSCREEN)),
            size: v2(m(SM_CXVIRTUALSCREEN), m(SM_CYVIRTUALSCREEN)),
            screens,
        }
    }
}

pub fn wants_calm() -> bool {
    let mut on = BOOL(1);
    unsafe {
        let _ = SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(&mut on as *mut _ as _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
    }
    !on.as_bool()
}

/// Is something else filling a whole screen, like a game or a video?
fn something_fullscreen() -> bool {
    unsafe {
        let top = GetForegroundWindow();
        if top.is_invalid() || top == window() || top == GetShellWindow() {
            return false;
        }
        let mut class = [0u16; 64];
        let n = GetClassNameW(top, &mut class) as usize;
        let class = String::from_utf16_lossy(&class[..n]);
        if matches!(class.as_str(), "WorkerW" | "Progman" | "XamlExplorerHostIslandWindow" | "ForegroundStaging" | "MultitaskingViewFrame") {
            return false;
        }
        let mut r = RECT::default();
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let mon = MonitorFromWindow(top, MONITOR_DEFAULTTONEAREST);
        if GetWindowRect(top, &mut r).is_err() || !GetMonitorInfoW(mon, &mut mi).as_bool() {
            return false;
        }
        let m = mi.rcMonitor;
        // A maximised window spills past the edges but still has a title bar.
        let framed = GetWindowLongW(top, GWL_STYLE) as u32 & WS_CAPTION.0 == WS_CAPTION.0;
        !framed && r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom
    }
}

// ---- Drawing thread --------------------------------------------------------

#[derive(Default, Debug)]
pub struct Stats {
    frames: u32,
    slow: u32,
    worst_ms: f32,
    total_ms: f32,
    /// Seconds from reading the mouse to the picture being on the screen.
    lags: Vec<f32>,
}

struct Painter {
    rx: Receiver<Cmd>,
    spots: Spots,
    cfg: Config,
    agent: Agent,
    testing: bool,
    /// Use the real agent even in a rehearsal.
    ask: bool,
}

impl Painter {
    fn run(self) -> Stats {
        let Painter { rx, spots, mut cfg, agent, testing, ask } = self;
        let mut stats = Stats::default();
        let calm = cfg.reduced_motion.unwrap_or_else(wants_calm);
        let mut d = desk();
        let t = Instant::now();
        let mut gfx = open_gfx(&d);
        if testing {
            println!("graphics ready in {} ms", t.elapsed().as_millis());
        }
        let scale = unsafe { GetDpiForSystem() } as f32 / 96.0;
        let world = World { calm, screens: d.screens.clone() };
        let mut stage = Stage::new(d.origin, d.size, world, cfg.border, scale);
        let mode = |c: &Config| match c.agent {
            None | Some(Brand::Off) => Mode::Off,
            _ if c.ask_first => Mode::AskFirst,
            _ => Mode::Guess,
        };
        stage.mode = mode(&cfg);
        stage.freely = cfg.run_freely;
        if stage.mode != Mode::Off && ask {
            agent.warm();
        }
        let mut audio = Audio::new(cfg.volume, cfg.muted || testing);
        let (mut shown, mut hidden) = (false, false);
        let mut last = Instant::now();
        let start = Instant::now();
        let mut pointer = Pointer::default();

        loop {
            // Nothing moving: sleep until something happens.
            let mut first = None;
            if stage.at_rest() {
                let due = stage.next_change();
                let quiet = audio.idle();
                let nap = match (due, quiet) {
                    (None, true) => None,
                    (None, false) => Some(0.25),
                    (Some(t), true) => Some(t - (widget::now() - stage.now)),
                    (Some(t), false) => Some((t - (widget::now() - stage.now)).min(0.25)),
                };
                let got = match nap {
                    None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
                    // An hour at a time, in case the clock is changed.
                    Some(t) => rx.recv_timeout(Duration::from_secs_f64(t.clamp(0.0, 3600.0))),
                };
                first = match got {
                    Ok(c) => Some(c),
                    Err(RecvTimeoutError::Disconnected) => return stats,
                    Err(RecvTimeoutError::Timeout) => {
                        if due.is_none_or(|t| widget::now() - stage.now < t) {
                            continue;
                        }
                        None
                    }
                };
                last = Instant::now() - Duration::from_millis(8);
            } else {
                gfx.wait();
            }

            stage.now = widget::now();
            let read = crate::gfx::ticks();
            for cmd in first.into_iter().chain(rx.try_iter()) {
                match cmd {
                    Cmd::Quit => return stats,
                    Cmd::Arm(_) | Cmd::CutStart(_) | Cmd::CutEnd => {
                        let t = Instant::now();
                        if let Cmd::Arm(true) = cmd {
                            if stage.mode != Mode::Off && ask {
                                agent.warm();
                            }
                            let mut p = POINT::default();
                            let _ = unsafe { GetCursorPos(&mut p) };
                            stage.command(Cmd::Move(v2(p.x as f32, p.y as f32)), &mut || None);
                        }
                        let name = format!("{cmd:?}");
                        let had = stage.stickers.len();
                        stage.command(cmd, &mut || shoot(&d));
                        if stage.stickers.len() > had {
                            unsafe {
                                let _ = PostMessageW(Some(window()), CUT, WPARAM(0), LPARAM(0));
                            }
                        }
                        if testing {
                            println!("{name} took {:.1} ms", t.elapsed().as_secs_f32() * 1000.0);
                        }
                    }
                    Cmd::Bound(slot, t) => {
                        match slot {
                            Slot::Cut => cfg.trigger = t,
                            Slot::Bin => cfg.bin = t,
                        }
                        if !testing {
                            cfg.save();
                        }
                        unsafe {
                            let _ = PostMessageW(Some(window()), BOUND, WPARAM(0), LPARAM(0));
                        }
                    }
                    Cmd::Set(c) => {
                        cfg = Config { trigger: cfg.trigger, bin: cfg.bin, ..*c };
                        if !testing {
                            cfg.save();
                        }
                        audio.muted = cfg.muted || testing;
                        audio.volume(cfg.volume);
                        stage.border = cfg.border * stage.scale;
                        stage.world.calm = cfg.reduced_motion.unwrap_or_else(wants_calm);
                        stage.mode = mode(&cfg);
                        stage.freely = cfg.run_freely;
                        if stage.mode != Mode::Off && ask {
                            agent.warm();
                        }
                    }
                    Cmd::Hide(h) => hidden = h,
                    Cmd::ScreenChanged => {
                        d = desk();
                        gfx = open_gfx(&d);
                        stage.origin = d.origin;
                        stage.size = d.size;
                        stage.world.screens = d.screens.clone();
                        for s in &mut stage.stickers {
                            s.keep_on_screen(&stage.world);
                        }
                    }
                    _ => stage.command(cmd, &mut || None),
                }
            }

            let now = Instant::now();
            let dt = (now - last).as_secs_f32();
            last = now;
            stage.update(dt, widget::now());
            for wish in stage.wishes.drain(..) {
                match wish {
                    // The rehearsal plays the agent's part itself.
                    Wish::Ask(a) if ask => agent.ask(a),
                    Wish::Ask(_) => {}
                    Wish::Drop(id) => agent.drop_it(id),
                    Wish::Do { id, button, act } => {
                        std::thread::spawn(move || send(Cmd::Did(id, button, crate::act::run(&act))));
                    }
                    Wish::Run { id, turn, command } => {
                        std::thread::spawn(move || {
                            let output = crate::act::shell(&command);
                            send(Cmd::Ran(id, turn, command, output));
                        });
                    }
                    Wish::Type { id, lo, hi, last } => post(OPEN_BAR, (id, lo, hi, last)),
                    Wish::StopTyping => unsafe {
                        let _ = PostMessageW(Some(window()), CLOSE_BAR, WPARAM(0), LPARAM(0));
                    },
                    Wish::Tell(s) => post(NOTICE, s),
                }
            }
            *spots.lock().unwrap() = stage.spots();
            // One may have come to the pointer, instead of the other way round.
            catch::follow(router(|r| r.over()));
            audio.frame(&stage.fx, stage.peel_speed());
            stage.fx.clear();

            let want = !hidden && !(stage.is_empty() && stage.at_rest());
            let marks = stage.marks();
            let t0 = Instant::now();
            if let Err(e) = gfx.draw(&stage.stickers, &marks, (now - start).as_secs_f32()) {
                // The graphics driver restarted. Start over with a new device.
                eprintln!("peel: graphics reset: {e}");
                std::thread::sleep(Duration::from_millis(400));
                gfx = open_gfx(&d);
                continue;
            }
            let ms = t0.elapsed().as_secs_f32() * 1000.0;
            if testing {
                stats.lags.extend(gfx.lag(read).filter(|l| *l < 0.1));
            } else {
                pointer.hide(marks.pointer.is_some() && want);
            }
            stats.frames += 1;
            stats.total_ms += ms;
            stats.worst_ms = stats.worst_ms.max(ms);
            stats.slow += (dt > 0.025 && stats.frames > 1) as u32;
            if want != shown {
                shown = want;
                show(want);
            }
        }
    }
}

fn shoot(d: &Desk) -> Option<Image> {
    scene::screenshot(d.origin.x as i32, d.origin.y as i32, d.size.x as i32, d.size.y as i32)
}

fn open_gfx(d: &Desk) -> Gfx {
    for _ in 0..20 {
        match Gfx::new(Some(window()), d.origin, (d.size.x as u32, d.size.y as u32)) {
            Ok(g) => return g,
            Err(e) => eprintln!("peel: graphics: {e}"),
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    fatal("Peel couldn't start your graphics card.")
}

fn show(on: bool) {
    unsafe {
        if on {
            let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_ASYNCWINDOWPOS;
            let _ = SetWindowPos(window(), Some(HWND_TOPMOST), 0, 0, 0, 0, flags);
        } else {
            let _ = ShowWindowAsync(window(), SW_HIDE);
        }
    }
}

// ---- Window and tray -------------------------------------------------------

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn fatal(msg: &str) -> ! {
    unsafe { MessageBoxW(None, PCWSTR(wide(msg).as_ptr()), w!("Peel"), MB_ICONERROR) };
    std::process::exit(1)
}

pub fn trigger_name(t: Trigger) -> String {
    match t {
        Trigger::Key(0x29) => "the key under Esc".into(),
        Trigger::Mouse(3) => "the middle mouse button".into(),
        Trigger::Mouse(4) => "the back mouse button".into(),
        Trigger::Mouse(_) => "the forward mouse button".into(),
        Trigger::Key(_) => key_name(t),
    }
}

/// What's printed on the key.
pub fn key_name(t: Trigger) -> String {
    let Trigger::Key(scan) = t else { return String::new() };
    // Windows shouts it, in your language.
    if scan == 1 {
        return "Esc".into();
    }
    let ext = if scan & 0xE000 != 0 { 1 << 24 } else { 0 };
    let mut buf = [0u16; 64];
    let n = unsafe { GetKeyNameTextW((((scan & 0xFF) << 16) | ext) as i32, &mut buf) };
    if n > 0 { String::from_utf16_lossy(&buf[..n as usize]) } else { format!("key {scan}") }
}

/// A sticker with its corner turned up.
pub fn icon() -> HICON {
    const N: usize = 32;
    let mut px = vec![0u8; N * N * 4];
    for y in 0..N {
        for x in 0..N {
            let p = v2(x as f32 - 15.5, y as f32 - 15.5);
            let fold = p.x + p.y;
            let d = p.len();
            let edge = (15.5 - d).clamp(0.0, 1.0);
            let (c, a) = if fold > 13.0 {
                // The bit that has peeled away shows its back.
                let q = v2(13.0 - p.y, 13.0 - p.x);
                (([214.0, 226.0, 232.0]), if q.len() < 15.0 && fold < 22.0 { 0.0 } else { 0.0 })
            } else if fold > 5.0 && v2(13.0 - p.y, 13.0 - p.x).len() < 15.5 {
                ([205.0, 220.0, 228.0], edge)
            } else if d > 12.5 {
                ([252.0, 252.0, 252.0], edge)
            } else {
                ([64.0, 92.0, 240.0], edge)
            };
            let i = (y * N + x) * 4;
            for k in 0..3 {
                px[i + k] = c[k] as u8;
            }
            px[i + 3] = (a * 255.0) as u8;
        }
    }
    let mask = vec![0u8; N * N / 8];
    unsafe { CreateIcon(None, N as i32, N as i32, 1, 32, mask.as_ptr(), px.as_ptr()).unwrap_or_default() }
}

fn tray(what: NOTIFY_ICON_MESSAGE, note: Option<&str>) {
    unsafe {
        let mut d = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: window(),
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: TRAY,
            ..Default::default()
        };
        static ICON: OnceLock<isize> = OnceLock::new();
        d.hIcon = HICON(*ICON.get_or_init(|| icon().0 as isize) as _);
        let put = |to: &mut [u16], s: &str| {
            for (a, b) in to.iter_mut().zip(wide(s)) {
                *a = b;
            }
        };
        put(&mut d.szTip, &format!("Peel {}", crate::VERSION));
        if let Some(n) = note {
            d.uFlags |= NIF_INFO;
            put(&mut d.szInfoTitle, "Peel");
            put(&mut d.szInfo, n);
        }
        let _ = Shell_NotifyIconW(what, &d);
    }
}

pub fn hint(t: Trigger) -> String {
    match t {
        Trigger::Mouse(_) => format!("Hold {} and circle anything.", trigger_name(t)),
        _ => format!("Hold {} and circle anything with the mouse.", trigger_name(t)),
    }
}

fn menu(hwnd: HWND) {
    unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        let add = |id: usize, text: &str, flags| {
            let _ = AppendMenuW(m, flags, id, PCWSTR(wide(text).as_ptr()));
        };
        add(0, &hint(router(|r| r.trigger)), MF_STRING | MF_GRAYED);
        add(0, "", MF_SEPARATOR);
        add(MENU_UI, "Settings", MF_STRING);
        add(MENU_MUTE, "Mute sounds", if settings().muted { MF_CHECKED } else { MF_STRING });
        add(0, "", MF_SEPARATOR);
        add(MENU_BACK, "Bring back the last one", MF_STRING);
        add(MENU_CLEAR, "Bin all stickers", MF_STRING);
        add(0, "", MF_SEPARATOR);
        add(MENU_QUIT, "Quit", MF_STRING);
        let _ = SetMenuDefaultItem(m, MENU_UI as u32, 0);
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let _ = SetForegroundWindow(hwnd);
        let pick = TrackPopupMenu(m, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, p.x, p.y, None, hwnd, None);
        let _ = DestroyMenu(m);
        match pick.0 as usize {
            MENU_UI => open_ui(),
            MENU_MUTE => {
                let mut c = settings();
                c.muted = !c.muted;
                set(c);
                ui::refresh();
            }
            MENU_BACK => send(Cmd::BringBack),
            MENU_CLEAR => send(Cmd::Clear),
            MENU_QUIT => {
                let _ = DestroyWindow(hwnd);
            }
            _ => {}
        }
    }
}

fn open_ui() {
    ui::open(!settings().setup_done);
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    static TASKBAR: OnceLock<u32> = OnceLock::new();
    match msg {
        TRAY if lp.0 as u32 == WM_RBUTTONUP => menu(hwnd),
        TRAY if lp.0 as u32 == WM_LBUTTONUP => open_ui(),
        OPEN_UI if wp.0 == 1 => ui::open(true),
        OPEN_UI => open_ui(),
        CUT => ui::cut_something(),
        TESTED => {
            let a = *Box::from_raw(lp.0 as *mut crate::agent::Answer);
            ui::tested(a.turn, a.result);
        }
        OPEN_BAR => {
            let (id, lo, hi, last) = *Box::from_raw(lp.0 as *mut (u32, V2, V2, Option<String>));
            bar::open(id, lo, hi, last);
        }
        CLOSE_BAR if wp.0 == 0 => bar::close(false),
        CLOSE_BAR => bar::close_if(wp.0),
        NOTICE => tray(NIM_MODIFY, Some(&Box::from_raw(lp.0 as *mut String))),
        BOUND => ui::bound(router(|r| (r.trigger, r.bin))),
        WM_TIMER => {
            let full = something_fullscreen();
            let hub = HUB.get().unwrap();
            let mut r = hub.router.lock().unwrap();
            if r.hidden != full {
                r.hidden = full;
                drop(r);
                send(Cmd::Hide(full));
            }
        }
        WM_DISPLAYCHANGE => {
            let d = desk();
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                d.origin.x as i32,
                d.origin.y as i32,
                d.size.x as i32,
                d.size.y as i32,
                SWP_NOACTIVATE,
            );
            send(Cmd::ScreenChanged);
        }
        WM_DESTROY => {
            tray(NIM_DELETE, None);
            PostQuitMessage(0);
        }
        // Explorer restarted, so the tray lost our icon.
        m if m == *TASKBAR.get_or_init(|| RegisterWindowMessageW(w!("TaskbarCreated"))) => tray(NIM_ADD, None),
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    LRESULT(0)
}

/// `test` runs a scripted demo over a fake page instead of listening to you.
pub fn run(test: Option<String>) -> Result<()> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _once = CreateMutexW(None, false, if test.is_some() { w!("Local\\PeelRehearsal") } else { w!("Local\\PeelStickers") })?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            // Opening it again means you're looking for it.
            if let (true, Ok(w)) = (test.is_none(), FindWindowW(w!("Peel"), None)) {
                let mut owner = 0;
                GetWindowThreadProcessId(w, Some(&mut owner));
                let _ = AllowSetForegroundWindow(owner);
                let _ = PostMessageW(Some(w), OPEN_UI, WPARAM(0), LPARAM(0));
            }
            return Ok(());
        }
        let cfg = if test.is_some() {
            Config { agent: Some(Brand::Antigravity), setup_done: true, ..Default::default() }
        } else {
            Config::load()
        };
        *SETTINGS.lock().unwrap() = Some(cfg.clone());
        let spots = Spots::default();
        let (tx, rx) = channel();
        let router = Mutex::new(Router::new(cfg.trigger, cfg.bin, spots.clone()));
        let _ = HUB.set(Hub { router, tx });

        let module = GetModuleHandleW(None)?;
        let class = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: module.into(), lpszClassName: w!("Peel"), ..Default::default() };
        RegisterClassW(&class);
        let d = desk();
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP,
            w!("Peel"),
            w!("Peel"),
            WS_POPUP,
            d.origin.x as i32,
            d.origin.y as i32,
            d.size.x as i32,
            d.size.y as i32,
            None,
            None,
            Some(module.into()),
            None,
        )?;
        WINDOW.store(hwnd.0 as isize, Relaxed);

        catch::start();
        let testing = test.is_some();
        // "real": a page that covers the whole screen, and the real agent.
        let real = std::env::args().nth(3).is_some_and(|a| a == "real");
        let ask = !testing || real;
        let agent = Agent::start(cfg.agent.unwrap_or(Brand::Off), |a| {
            if a.id == ui::CHECK { post(TESTED, a) } else { send(Cmd::Answer(a.id, a.turn, a.result)) }
        });
        let _ = AGENT.set(agent.clone());
        let new_here = !cfg.setup_done;
        let painter = std::thread::Builder::new()
            .name("painter".into())
            .spawn(move || Painter { rx, spots, cfg, agent, testing, ask }.run())
            .unwrap();
        if let Some(dir) = test {
            rehearse(dir, real);
        } else {
            tray(NIM_ADD, None);
            if new_here {
                ui::open(true);
            }
            SetTimer(Some(hwnd), 1, 700, None);
            listen();
        }

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        send(Cmd::Quit);
        if let Ok(stats) = painter.join() {
            if testing {
                let mut lags = stats.lags.clone();
                lags.sort_by(f32::total_cmp);
                if let Some(worst) = lags.get(lags.len() * 95 / 100) {
                    println!("mouse to screen: {:.1} ms usually, {:.1} ms at worst (95%)", lags[lags.len() / 2] * 1000.0, worst * 1000.0);
                }
                println!(
                    "{} frames, {:.2} ms average draw, {:.1} ms worst, {} late",
                    stats.frames,
                    stats.total_ms / stats.frames.max(1) as f32,
                    stats.worst_ms,
                    stats.slow
                );
            }
        }
        Ok(())
    }
}

// ---- Self test -------------------------------------------------------------

static PAGE: OnceLock<Image> = OnceLock::new();

/// Shows a fake page for a few seconds and cuts a sticker out of it for real,
/// feeding made-up input to the same function the hooks call. Your own mouse
/// and keyboard are left alone.
/// Circle a step of the made-up recipe and let the real agent answer. The page
/// covers everything, so nothing of yours is in the picture it gets.
fn rehearse_real(dir: String) {
    let nap = |ms| std::thread::sleep(Duration::from_millis(ms));
    let _ = std::fs::create_dir_all(&dir);
    let snap = |name: &str| {
        if let Some(i) = scene::screenshot(0, 0, 1280, 720) {
            save_png(&i, &std::path::Path::new(&dir).join(name));
        }
    };
    nap(4000);
    let on = |t: f32| {
        let a = t * std::f32::consts::TAU;
        v2(420.0 + 338.0 * a.cos(), 492.0 + 46.0 * a.sin())
    };
    feed(Ev::Key { scan: 0x29, down: true, mods: false });
    nap(150);
    feed(Ev::Button { n: 1, down: true, at: on(0.0) });
    for i in 1..=60 {
        feed(Ev::Move(on(i as f32 / 60.0)));
        nap(8);
    }
    feed(Ev::Button { n: 1, down: false, at: on(1.0) });
    feed(Ev::Key { scan: 0x29, down: false, mods: false });
    for i in 1..=8 {
        nap(1000);
        snap(&format!("real-{i}.png"));
    }
}

#[allow(non_snake_case)]
fn rehearse(dir: String, real: bool) {
    unsafe extern "system" fn page_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        if msg == WM_PAINT {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            let img = PAGE.get().unwrap();
            let (w, h) = (img.w as i32, img.h as i32);
            let info = scene::bitmap_info(w, h);
            StretchDIBits(dc, 0, 0, w, h, 0, 0, w, h, Some(img.px.as_ptr() as _), &info, DIB_RGB_COLORS, SRCCOPY);
            let _ = EndPaint(hwnd, &ps);
            return LRESULT(0);
        }
        if msg == WM_MOUSEWHEEL {
            println!("the page scrolls by {}", (wp.0 >> 16) as i16);
        }
        DefWindowProcW(hwnd, msg, wp, lp)
    }
    let (x, y, W, H) = if real { unsafe { (0, 0, GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) } } else { (200, 150, 1100, 700) };
    let page = unsafe {
        let _ = PAGE.set(scene::recipe(W, H));
        let module = GetModuleHandleW(None).unwrap();
        let c = WNDCLASSW { lpfnWndProc: Some(page_proc), hInstance: module.into(), lpszClassName: w!("PeelPage"), ..Default::default() };
        RegisterClassW(&c);
        let ex = WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
        let h = CreateWindowExW(ex, w!("PeelPage"), w!(""), WS_POPUP, x, y, W, H, None, None, Some(module.into()), None).unwrap();
        let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
        h.0 as isize
    };
    if real {
        std::thread::spawn(move || {
            rehearse_real(dir);
            unsafe {
                let _ = PostMessageW(Some(HWND(page as _)), WM_CLOSE, WPARAM(0), LPARAM(0));
                let _ = PostMessageW(Some(window()), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        });
        return;
    }
    std::thread::spawn(move || {
        let nap = |ms| std::thread::sleep(Duration::from_millis(ms));
        let snap = |name: &str| {
            if let Some(i) = scene::screenshot(200, 150, W, H) {
                save_png(&i, &std::path::Path::new(&dir).join(name));
            }
        };
        let _ = std::fs::create_dir_all(&dir);
        // Graphics take about a second to start.
        nap(2000);
        let c = v2(200.0 + 869.0, 150.0 + 308.0);
        let on = |t: f32| c + v2(165.0, 0.0).rot(t * std::f32::consts::TAU);
        assert!(feed(Ev::Key { scan: 0x29, down: true, mods: false }));
        nap(150);
        assert!(feed(Ev::Button { n: 1, down: true, at: on(0.0) }));
        for i in 1..=60 {
            feed(Ev::Move(on(i as f32 / 60.0 * 0.99)));
            nap(12);
            if i == 45 {
                snap("live-1-cutting.png");
            }
        }
        assert!(feed(Ev::Button { n: 1, down: false, at: on(1.0) }));
        feed(Ev::Key { scan: 0x29, down: false, mods: false });
        nap(130);
        snap("live-2-hop.png");
        nap(300);
        let mut at = c;
        let mut go = |to: V2, n: i32| {
            let from = at;
            for i in 1..=n {
                at = from + (to - from) * (i as f32 / n as f32);
                feed(Ev::Move(at));
                nap(8);
            }
        };
        assert!(feed(Ev::Button { n: 1, down: true, at: c }), "couldn't pick it up");
        go(v2(700.0, 480.0), 50);
        snap("live-3-held.png");
        assert!(feed(Ev::Button { n: 1, down: false, at: v2(700.0, 480.0) }));
        nap(1800);
        snap("live-4-stuck.png");
        let resize = |on: V2| {
            // Nobody listens in here, so this only works if it reaches the window
            // under the pointer. That's all a touchpad gives us.
            let mut home = POINT::default();
            unsafe {
                let _ = GetCursorPos(&mut home);
                let _ = SetCursorPos(on.x as i32, on.y as i32);
            }
            feed(Ev::Move(on));
            nap(100);
            let catcher = unsafe { WindowFromPoint(POINT { x: on.x as i32, y: on.y as i32 }) };
            assert_eq!(unsafe { class_of(catcher) }, "PeelCatch", "something else is under the pointer");
            // A real turn of the wheel, with nothing to flick through: for the page.
            let turn = INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 { mi: MOUSEINPUT { mouseData: 40, dwFlags: MOUSEEVENTF_WHEEL, ..Default::default() } },
            };
            unsafe { SendInput(&[turn], size_of::<INPUT>() as i32) };
            nap(200);
            for (n, by) in [(1, -0.4), (2, -0.4), (3, 0.5)] {
                for _ in 0..15 {
                    let step = (by * 120.0) as i16 as u16 as usize;
                    let place = LPARAM((on.y as isize) << 16 | on.x as isize);
                    let _ = unsafe { PostMessageW(Some(catcher), WM_MOUSEWHEEL, WPARAM(step << 16 | 8), place) };
                    nap(16);
                }
                nap(700);
                snap(&format!("live-c-size-{n}.png"));
            }
            unsafe {
                let _ = SetCursorPos(home.x, home.y);
            }
        };
        let close = || unsafe {
            let _ = PostMessageW(Some(HWND(page as _)), WM_CLOSE, WPARAM(0), LPARAM(0));
            let _ = PostMessageW(Some(window()), WM_CLOSE, WPARAM(0), LPARAM(0));
        };
        // Only this much, for a quick look: `peel --rehearse DIR size`.
        if std::env::args().nth(3).as_deref() == Some("size") {
            resize(v2(700.0, 440.0));
            println!("live run ok");
            return close();
        }
        // The agent's part, played by us.
        let json = r#"{"options":[{"kind":"timer","title":"Simmer","seconds":1500},{"kind":"note","text":"Looks good"}]}"#;
        send(Cmd::Answer(1, 1, widget::Widget::read_all(json).ok_or_else(String::new)));
        nap(1200);
        snap("live-5-timer.png");
        // A plain click opens the text box, with the keyboard in it.
        let on = v2(700.0, 440.0);
        assert!(feed(Ev::Button { n: 1, down: true, at: on }), "click missed the timer");
        nap(60);
        feed(Ev::Button { n: 1, down: false, at: on });
        nap(400);
        unsafe {
            let bar = FindWindowW(w!("PeelBar"), None).expect("no text box");
            println!("text box has the keyboard: {}", GetForegroundWindow() == bar);
            snap("live-6-box.png");
            let field = GetWindow(bar, GW_CHILD).unwrap();
            SendMessageW(field, WM_SETTEXT, None, Some(LPARAM(w!("ten minutes less").0 as isize)));
            nap(150);
            snap("live-7-typed.png");
            let _ = PostMessageW(Some(field), WM_KEYDOWN, WPARAM(VK_RETURN.0 as usize), LPARAM(0));
            nap(500);
            assert!(FindWindowW(w!("PeelBar"), None).is_err(), "text box stayed open");
        }
        snap("live-8-thinking.png");
        send(Cmd::Answer(1, 2, widget::Widget::read_all(r#"{"options":[{"kind":"timer","title":"Simmer","seconds":900}]}"#).ok_or_else(String::new)));
        nap(1000);
        snap("live-9-steered.png");
        // The conversation is on the note itself.
        send(Cmd::Say(1, "what goes with this?".into()));
        nap(300);
        snap("live-b-talk-thinking.png");
        send(Cmd::Answer(1, 3, widget::Widget::read_all(r#"{"options":[{"kind":"note","text":"Crusty bread to mop up the sauce, and a green salad."}]}"#).ok_or_else(String::new)));
        nap(1000);
        snap("live-b-talk.png");
        resize(on);
        feed(Ev::Move(on));
        assert!(feed(Ev::Key { scan: 1, down: true, mods: false }), "Esc missed the sticker");
        feed(Ev::Key { scan: 1, down: false, mods: false });
        for i in 1..=3 {
            nap(50);
            snap(&format!("live-a-rolling-{i}.png"));
        }
        nap(900);
        snap("live-a-binned.png");
        // The settings window, with real messages. Nothing here is saved.
        unsafe {
            let _ = PostMessageW(Some(window()), OPEN_UI, WPARAM(0), LPARAM(0));
            nap(700);
            let w = FindWindowW(w!("PeelSettings"), None).expect("no settings window");
            let k = GetDpiForWindow(w) as f32 / 96.0;
            let snap = |w: HWND, name: &str| {
                let mut r = RECT::default();
                let _ = GetWindowRect(w, &mut r);
                if let Some(i) = scene::screenshot(r.left, r.top, r.right - r.left, r.bottom - r.top) {
                    save_png(&i, &std::path::Path::new(&dir).join(name));
                }
            };
            let post = |w: HWND, msg: u32, x: f32, y: f32| {
                let at = ((y * k) as isize) << 16 | (x * k) as isize;
                let _ = PostMessageW(Some(w), msg, WPARAM(1), LPARAM(at));
                nap(16);
            };
            let click = |w: HWND, x: f32, y: f32| {
                post(w, WM_MOUSEMOVE, x, y);
                post(w, WM_LBUTTONDOWN, x, y);
                post(w, WM_LBUTTONUP, x, y);
                nap(400);
            };
            let _ = SetWindowPos(w, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
            snap(w, "ui-1.png");
            click(w, 602.0, 224.0);
            assert!(settings().ask_first, "ask first");
            click(w, 454.0, 352.0);
            assert!(settings().muted, "sound off");
            post(w, WM_LBUTTONDOWN, 460.0, 352.0);
            for i in 0..20 {
                post(w, WM_MOUSEMOVE, 460.0 + i as f32 * 6.0, 352.0);
            }
            post(w, WM_LBUTTONUP, 574.0, 352.0);
            assert!(!settings().muted && settings().volume > 0.55, "volume");
            click(w, 514.0, 96.0);
            assert!(router(|r| r.binding()), "listening for a key");
            snap(w, "ui-2-listening.png");
            feed(Ev::Key { scan: 0x44, down: true, mods: false });
            feed(Ev::Key { scan: 0x44, down: false, mods: false });
            nap(400);
            assert!(router(|r| r.trigger) == Trigger::Key(0x44), "new key");
            snap(w, "ui-3-f10.png");
            click(w, 131.0, 24.0);
            assert!(settings().agent == Some(Brand::Antigravity));
            click(w, 206.0, 93.0);
            assert!(settings().agent == Some(Brand::Off), "provider off");
            click(w, 206.0, 93.0);
            assert!(settings().agent == Some(Brand::Antigravity), "provider on");
            nap(8000);
            snap(w, "ui-3-providers.png");
            // Pick another model by typing part of its name.
            click(w, 576.0, 224.0);
            nap(15000);
            snap(w, "ui-3-models.png");
            for c in "neon low".chars() {
                let _ = PostMessageW(Some(w), WM_CHAR, WPARAM(c as usize), LPARAM(0));
            }
            nap(400);
            snap(w, "ui-3-search.png");
            let _ = PostMessageW(Some(w), WM_KEYDOWN, WPARAM(VK_RETURN.0 as usize), LPARAM(0));
            nap(400);
            snap(w, "ui-3-picked.png");
            let picked = settings().own(Brand::Antigravity).model;
            assert!(picked.as_ref().is_some_and(|m| m.contains("neon") && m.contains("low")), "picked {picked:?}");
            let _ = PostMessageW(Some(w), WM_KEYDOWN, WPARAM(VK_ESCAPE.0 as usize), LPARAM(0));
            nap(300);
            assert!(FindWindowW(w!("PeelSettings"), None).is_err(), "Esc didn't close it");
            // And as it looks the first time.
            let _ = PostMessageW(Some(window()), OPEN_UI, WPARAM(1), LPARAM(0));
            nap(700);
            let w = FindWindowW(w!("PeelSettings"), None).expect("no setup window");
            let _ = SetWindowPos(w, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
            let (snap, click) = (|name: &str| snap(w, name), |x: f32, y: f32| click(w, x, y));
            snap("ui-4-setup.png");
            click(602.0, 142.0);
            assert!(settings().agent == Some(Brand::Antigravity), "changed before Start");
            let rows = Brand::ALL.iter().filter(|b| b.find().is_some()).count();
            click(588.0, 233.0 + 58.0 * rows as f32);
            assert!(settings().agent == Some(Brand::Off), "Start");
            snap("ui-5-try.png");
            // Cut the practice text, right over the window.
            let mut o = POINT::default();
            let _ = ClientToScreen(w, &mut o);
            let on = |t: f32| v2(o.x as f32, o.y as f32) + (v2(330.0, 160.0) + v2(200.0 * (t * 6.2832).cos(), 42.0 * (t * 6.2832).sin())) * k;
            feed(Ev::Key { scan: 0x44, down: true, mods: false });
            nap(150);
            // The way a touchpad does it: tap, then touch and drag.
            for down in [true, false, true] {
                feed(Ev::Touch { down, at: on(0.0) });
                nap(80);
            }
            for i in 1..=40 {
                feed(Ev::Move(on(i as f32 / 40.0)));
                nap(8);
            }
            feed(Ev::Touch { down: false, at: on(1.0) });
            feed(Ev::Key { scan: 0x44, down: false, mods: false });
            nap(900);
            snap("ui-6-cut.png");
            click(588.0, 266.0);
            assert!(FindWindowW(w!("PeelSettings"), None).is_err(), "Close didn't close it");
        }
        println!("live run ok");
        close();
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::Spot;
    use crate::shape::Shape;

    /// A touchpad only tells the window under the pointer. Needs a real desktop,
    /// but shows nothing: `cargo test -- --ignored touchpads_reach_stickers`
    #[test]
    #[ignore]
    fn touchpads_reach_stickers() {
        let (at, spots, (tx, rx)) = (v2(300.0, 300.0), Spots::default(), channel());
        let shape = std::sync::Arc::new(Shape::rounded(v2(200.0, 200.0), 20.0, 7.0));
        spots.lock().unwrap().push(Spot { id: 7, pos: at, angle: 0.0, shape, zoom: 1.0, flicks: true });
        let cfg = Config::default();
        assert!(HUB.set(Hub { router: Mutex::new(Router::new(cfg.trigger, cfg.bin, spots)), tx }).is_ok());
        catch::start();
        let nap = || std::thread::sleep(Duration::from_millis(200));
        nap();
        let under = |p: V2| unsafe { WindowFromPoint(POINT { x: p.x as i32, y: p.y as i32 }) };
        feed(Ev::Move(at));
        nap();
        let w = under(at);
        assert_eq!(unsafe { class_of(w) }, "PeelCatch");
        let turn = |step: i16, keys: usize| unsafe {
            let place = LPARAM((at.y as isize) << 16 | at.x as isize);
            let _ = PostMessageW(Some(w), WM_MOUSEWHEEL, WPARAM((step as u16 as usize) << 16 | keys), place);
            nap();
            rx.try_iter().collect::<Vec<_>>()
        };
        assert_eq!(turn(-30, 8), [Cmd::Resize(7, -0.25, at)]);
        assert_eq!(turn(30, 0), [Cmd::Scroll(7, 0.25, 0)]);
        feed(Ev::Move(v2(700.0, 300.0)));
        nap();
        assert_ne!(unsafe { class_of(under(at)) }, "PeelCatch");
    }
}
