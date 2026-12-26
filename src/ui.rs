//! The settings window, and the same window the first time you start Peel.
//! It follows your light or dark theme, and has no colours of its own. Every change applies at once, so there is no Save button.

#[path = "ui_draw.rs"]
mod draw;

use crate::agent::{Access, Ask, Brand, Context, Model};
use crate::app;
use crate::config::Config;
use crate::face::{Cut, Pen, View};
use crate::input::{Slot, Trigger};
use crate::math::*;
use crate::scene;
use crate::shape::Image;
use crate::widget::{Button, Do, Kind, Live, Widget};
use draw::{mix_color, Align, Canvas, Draw, REGULAR, SEMIBOLD};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;
use windows::core::{w, BOOL, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Controls::Dialogs::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const W: f32 = 660.0;
/// Pages are drawn on something this tall, then cut to size.
const TALLEST: f32 = 640.0;
const LEFT: f32 = 24.0;
const WIDE: f32 = W - LEFT * 2.0;
/// Space inside the bordered groups.
const PAD: f32 = 16.0;
const ROW: f32 = 58.0;
/// How wide the list of providers is.
const LIST: f32 = 216.0;
const BODY: f32 = 14.0;
const SMALL: f32 = 12.5;
const COUNT: usize = Brand::COUNT;
const BRANDS: [Brand; COUNT] = Brand::ALL;
/// Both tabs are this tall, so the window stays the same size.
const GROUP: f32 = 448.0;
/// Eight settings fill the General tab.
const TALL_ROW: f32 = GROUP / 8.0;
/// One model in the list.
const LINE: f32 = 36.0;
/// Where the list of models starts and ends, under the tabs.
const MODELS_TOP: f32 = 64.0 + 68.0 + 12.0 + 32.0 + 8.0;
const MODELS_END: f32 = 64.0 + GROUP - 1.0;
/// For a 24 px box, like the logos.
const TICK_MARK: &str = "M 9 16.2 L 4.8 12 L 3.4 13.4 L 9 19 L 21 7 L 19.6 5.6 L 9 16.2 Z";
const TABS: [&str; 2] = ["General", "Providers"];

// From lobe-icons (MIT), with the arcs turned into curves.
const GROK: &str = "M 9.27 15.29 L 17.248 9.393 C 17.639 9.103 18.198 9.216 18.385 9.665 C 19.365 12.034 18.927 14.88 16.975 16.834 C 15.024 18.788 12.308 19.216 9.826 18.24 L 7.115 19.497 C 11.004 22.158 15.726 21.5 18.677 18.544 C 21.018 16.2 21.743 13.005 21.065 10.124 L 21.071 10.131 C 20.088 5.899 21.313 4.207 23.821 0.748 C 23.881 0.666 23.941 0.584 24 0.5 L 20.699 3.805 L 20.699 3.795 L 9.267 15.292 M 7.623 16.723 C 4.831 14.053 5.313 9.922 7.694 7.539 C 9.455 5.776 12.341 5.056 14.86 6.114 L 17.565 4.864 C 17.003 4.45 16.388 4.114 15.736 3.864 C 12.386 2.493 8.541 3.268 5.984 5.83 C 3.451 8.366 2.654 12.266 4.022 15.594 C 5.044 18.081 3.369 19.84 1.682 21.616 C 1.083 22.246 0.483 22.875 0 23.541 L 7.62 16.726";
const ANTIGRAVITY: &str = "M 21.751 22.607 C 23.091 23.612 25.101 22.942 23.259 21.099 C 17.73 15.74 18.904 1 12.037 1 C 5.17 1 6.342 15.74 0.815 21.1 C -1.195 23.109 0.982 23.611 2.322 22.606 C 7.514 19.089 7.179 12.892 12.037 12.892 C 16.894 12.892 16.559 19.089 21.751 22.607 Z";

const CLAUDE: &str = "M 4.709 15.955 L 9.429 13.308 L 9.509 13.078 L 9.429 12.95 L 9.2 12.95 L 8.41 12.902 L 5.712 12.829 L 3.373 12.732 L 1.107 12.61 L 0.536 12.489 L 0 11.784 L 0.055 11.432 L 0.535 11.111 L 1.221 11.171 L 2.741 11.274 L 5.019 11.432 L 6.671 11.529 L 9.12 11.784 L 9.509 11.784 L 9.564 11.627 L 9.43 11.529 L 9.327 11.432 L 6.969 9.836 L 4.417 8.148 L 3.081 7.176 L 2.357 6.685 L 1.993 6.223 L 1.835 5.215 L 2.491 4.493 L 3.372 4.553 L 3.597 4.614 L 4.49 5.3 L 6.398 6.776 L 8.889 8.609 L 9.254 8.913 L 9.399 8.81 L 9.418 8.737 L 9.254 8.463 L 7.899 6.017 L 6.453 3.527 L 5.809 2.495 L 5.639 1.876 C 5.574 1.638 5.539 1.393 5.535 1.147 L 6.283 0.134 L 6.696 0 L 7.692 0.134 L 8.112 0.498 L 8.732 1.912 L 9.734 4.141 L 11.289 7.171 L 11.745 8.069 L 11.988 8.901 L 12.079 9.156 L 12.237 9.156 L 12.237 9.01 L 12.365 7.304 L 12.602 5.209 L 12.832 2.514 L 12.912 1.754 L 13.288 0.844 L 14.035 0.352 L 14.619 0.632 L 15.099 1.317 L 15.032 1.761 L 14.746 3.612 L 14.187 6.515 L 13.823 8.457 L 14.035 8.457 L 14.278 8.215 L 15.263 6.909 L 16.915 4.845 L 17.645 4.025 L 18.495 3.121 L 19.042 2.69 L 20.075 2.69 L 20.835 3.819 L 20.495 4.985 L 19.431 6.332 L 18.55 7.474 L 17.286 9.174 L 16.496 10.534 L 16.569 10.644 L 16.757 10.624 L 19.613 10.018 L 21.156 9.738 L 22.997 9.423 L 23.83 9.811 L 23.921 10.206 L 23.593 11.013 L 21.624 11.499 L 19.315 11.961 L 15.876 12.774 L 15.834 12.804 L 15.883 12.865 L 17.432 13.011 L 18.094 13.047 L 19.716 13.047 L 22.736 13.272 L 23.526 13.794 L 24 14.432 L 23.921 14.917 L 22.706 15.537 L 21.066 15.148 L 17.237 14.238 L 15.925 13.909 L 15.743 13.909 L 15.743 14.019 L 16.836 15.087 L 18.842 16.897 L 21.351 19.227 L 21.478 19.805 L 21.156 20.26 L 20.816 20.211 L 18.611 18.554 L 17.76 17.807 L 15.834 16.187 L 15.706 16.187 L 15.706 16.357 L 16.15 17.006 L 18.495 20.527 L 18.617 21.607 L 18.447 21.96 L 17.839 22.173 L 17.171 22.051 L 15.797 20.126 L 14.382 17.959 L 13.239 16.016 L 13.099 16.096 L 12.425 23.35 L 12.109 23.72 L 11.38 24 L 10.773 23.539 L 10.451 22.792 L 10.773 21.316 L 11.162 19.392 L 11.477 17.862 L 11.763 15.962 L 11.933 15.33 L 11.921 15.288 L 11.781 15.306 L 10.347 17.273 L 8.167 20.218 L 6.441 22.063 L 6.027 22.227 L 5.31 21.857 L 5.377 21.195 L 5.778 20.606 L 8.166 17.57 L 9.606 15.688 L 10.536 14.602 L 10.53 14.444 L 10.475 14.444 L 4.132 18.56 L 3.002 18.706 L 2.515 18.25 L 2.576 17.504 L 2.807 17.261 L 4.715 15.949 L 4.709 15.955 Z";
const OPENAI: &str = "M 9.205 8.658 L 9.205 6.398 C 9.205 6.208 9.277 6.065 9.443 5.97 L 13.986 3.354 C 14.605 2.997 15.342 2.831 16.103 2.831 C 18.957 2.831 20.765 5.043 20.765 7.397 C 20.765 7.564 20.765 7.754 20.741 7.944 L 16.031 5.185 C 15.77 5.019 15.436 5.019 15.175 5.185 L 9.205 8.658 Z M 19.814 17.458 L 19.814 12.06 C 19.814 11.727 19.671 11.49 19.385 11.323 L 13.415 7.85 L 15.365 6.732 C 15.509 6.637 15.697 6.637 15.841 6.732 L 20.384 9.349 C 21.693 10.109 22.573 11.727 22.573 13.297 C 22.573 15.105 21.503 16.77 19.813 17.46 Z M 7.802 12.703 L 5.852 11.561 C 5.685 11.466 5.613 11.323 5.613 11.133 L 5.613 5.899 C 5.613 3.354 7.563 1.427 10.204 1.427 C 11.204 1.427 12.131 1.76 12.916 2.355 L 8.23 5.067 C 7.945 5.233 7.802 5.471 7.802 5.804 L 7.802 12.702 Z M 12 15.128 L 9.205 13.558 L 9.205 10.228 L 12 8.658 L 14.795 10.228 L 14.795 13.558 L 12 15.128 Z M 13.796 22.358 C 12.796 22.358 11.869 22.026 11.084 21.431 L 15.77 18.719 C 16.055 18.553 16.198 18.315 16.198 17.982 L 16.198 11.084 L 18.172 12.226 C 18.339 12.321 18.41 12.464 18.41 12.654 L 18.41 17.887 C 18.41 20.432 16.436 22.359 13.796 22.359 Z M 8.159 17.055 L 3.615 14.438 C 2.307 13.677 1.427 12.06 1.427 10.49 C 1.421 8.665 2.521 7.019 4.21 6.327 L 4.21 11.75 C 4.21 12.083 4.353 12.321 4.638 12.488 L 10.585 15.937 L 8.635 17.055 C 8.491 17.15 8.303 17.15 8.159 17.055 Z M 7.897 20.955 C 5.209 20.955 3.235 18.934 3.235 16.436 C 3.235 16.246 3.259 16.056 3.282 15.866 L 7.968 18.576 C 8.254 18.743 8.539 18.743 8.824 18.576 L 14.794 15.128 L 14.794 17.388 C 14.794 17.578 14.724 17.721 14.557 17.816 L 10.014 20.432 C 9.395 20.789 8.658 20.955 7.897 20.955 Z M 13.796 23.785 C 16.622 23.785 19.057 21.797 19.623 19.029 C 22.287 18.339 24 15.84 24 13.296 C 24 11.631 23.287 10.014 22.002 8.848 C 22.121 8.348 22.192 7.849 22.192 7.35 C 22.192 3.949 19.433 1.403 16.246 1.403 C 15.604 1.403 14.986 1.498 14.366 1.713 C 13.256 0.62 11.763 0.006 10.205 0 C 7.379 0 4.943 1.988 4.378 4.757 C 1.713 5.447 0 7.945 0 10.49 C 0 12.156 0.713 13.773 1.998 14.938 C 1.879 15.438 1.808 15.938 1.808 16.437 C 1.808 19.838 4.567 22.383 7.754 22.383 C 8.396 22.383 9.014 22.288 9.634 22.074 C 10.744 23.167 12.238 23.782 13.796 23.787 Z";
const META: &str = "M 6.897 4 C 8.812 4 10.413 4.932 12.327 7.376 L 12.609 7.003 C 12.799 6.757 12.992 6.519 13.189 6.293 L 13.502 5.943 C 14.588 4.788 15.792 4 17.225 4 C 18.498 4 19.694 4.557 20.716 5.516 L 20.934 5.729 C 22.664 7.494 23.851 10.439 23.987 13.755 L 23.998 14.147 L 24 14.397 C 24 15.898 23.72 17.156 23.182 18.097 L 23.042 18.327 L 22.934 18.48 C 22.633 18.9 22.27 19.238 21.848 19.489 L 21.583 19.631 L 21.496 19.671 C 21.397 19.715 21.296 19.754 21.194 19.789 C 20.765 19.931 20.316 20.001 19.864 19.997 C 19.34 19.997 18.868 19.93 18.426 19.782 C 17.812 19.578 17.263 19.222 16.7 18.666 L 16.473 18.431 C 15.72 17.619 14.939 16.455 13.98 14.845 L 12.55 12.435 L 12.006 11.54 L 10.24 14.67 L 9.897 15.262 C 7.597 19.156 6.227 20 4.356 20 C 3.146 20 2.151 19.58 1.42 18.818 L 1.252 18.634 C 0.768 18.061 0.415 17.323 0.209 16.445 L 0.142 16.125 C 0.065 15.7 0.019 15.269 0.006 14.837 L 0 14.468 C 0.002 13.723 0.06 12.978 0.174 12.238 L 0.274 11.665 C 0.572 10.135 1.102 8.707 1.81 7.508 L 2.019 7.168 C 3.196 5.338 4.808 4.115 6.634 4.008 L 6.897 4 Z M 6.864 6.615 L 6.663 6.625 C 5.833 6.708 5.057 7.298 4.411 8.202 L 4.273 8.401 L 4.263 8.419 C 3.593 9.436 3.078 10.797 2.807 12.264 L 2.803 12.286 C 2.666 13.03 2.597 13.784 2.596 14.54 L 2.598 14.728 C 2.602 14.908 2.615 15.088 2.638 15.268 L 2.681 15.559 C 2.773 16.062 2.938 16.467 3.167 16.767 L 3.284 16.904 C 3.587 17.227 3.982 17.396 4.454 17.396 C 5.554 17.396 6.25 16.72 8.15 13.755 L 10.325 10.355 L 10.779 9.654 L 10.64 9.456 C 9.11 7.3 8.084 6.616 6.864 6.616 Z M 17.06 6.063 L 16.884 6.07 C 16.249 6.118 15.661 6.429 15.064 7.003 L 14.868 7.201 C 14.429 7.663 13.981 8.265 13.501 9.008 L 13.767 9.406 C 13.947 9.68 14.129 9.966 14.317 10.264 L 14.61 10.739 L 16.006 13.074 L 16.701 14.188 C 17.284 15.114 17.731 15.788 18.109 16.27 L 18.322 16.532 C 18.604 16.858 18.851 17.072 19.099 17.205 L 19.201 17.255 C 19.428 17.355 19.658 17.393 19.919 17.393 C 20.095 17.395 20.269 17.37 20.437 17.32 C 20.775 17.216 21.047 17 21.25 16.683 L 21.345 16.52 L 21.422 16.358 C 21.616 15.899 21.712 15.298 21.712 14.573 L 21.706 14.124 C 21.626 11.253 20.768 8.752 19.506 7.326 L 19.33 7.137 C 18.66 6.454 17.886 6.063 17.06 6.063 Z";
const OPENCODE: &str = "M 16 6 L 8 6 L 8 18 L 16 18 L 16 6 Z M 20 22 L 4 22 L 4 2 L 20 2 L 20 22 Z";

fn logo(b: Brand) -> &'static str {
    match b {
        Brand::Antigravity => ANTIGRAVITY,
        Brand::Claude => CLAUDE,
        Brand::Codex => OPENAI,
        Brand::Grok => GROK,
        Brand::Muse => META,
        Brand::OpenCode => OPENCODE,
        Brand::Off => "",
    }
}

/// Filled in from the background, because asking takes a moment.
static VERSIONS: Mutex<[Option<String>; COUNT]> = Mutex::new([const { None }; COUNT]);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Seen {
    NotYet,
    Checking,
    Is(Access),
}
/// Are you signed in? Each one is asked when you look at it.
static SEEN: Mutex<[Seen; COUNT]> = Mutex::new([Seen::NotYet; COUNT]);

/// Being asked for their models right now.
static ASKING: Mutex<[bool; COUNT]> = Mutex::new([false; COUNT]);

/// The sticker number used for "does my agent work?".
pub const CHECK: u32 = u32::MAX;

// ---- Colours ----

#[derive(Clone, Copy)]
struct Theme {
    dark: bool,
    back: u32,
    /// Inside the bordered groups.
    card: u32,
    /// The provider you're looking at.
    picked: u32,
    ink: u32,
    ink_2: u32,
    off: u32,
    face: u32,
    face_hover: u32,
    line: u32,
    /// The empty part of sliders and switches.
    track: u32,
    accent: u32,
    on_accent: u32,
    red: u32,
}

impl Theme {
    fn new(dark: bool) -> Theme {
        if dark {
            Theme {
                dark,
                back: 0x0F0F0F,
                card: 0x151515,
                picked: 0x202020,
                ink: 0xF5F5F5,
                ink_2: 0xA0A0A0,
                off: 0x666666,
                face: 0x1F1F1F,
                face_hover: 0x292929,
                line: 0x2A2A2A,
                track: 0x3F3F3F,
                accent: 0xF5F5F5,
                on_accent: 0x141414,
                red: 0xFF99A4,
            }
        } else {
            Theme {
                dark,
                back: 0xF7F7F7,
                card: 0xFFFFFF,
                picked: 0xEFEFEF,
                ink: 0x171717,
                ink_2: 0x666666,
                off: 0xA0A0A0,
                face: 0xFFFFFF,
                face_hover: 0xF3F3F3,
                line: 0xE0E0E0,
                track: 0xC4C4C4,
                accent: 0x171717,
                on_accent: 0xFFFFFF,
                red: 0xC42B1C,
            }
        }
    }

    /// What's picked in Windows Settings, under Personalisation.
    fn system() -> Theme {
        let mut light = 1u32;
        let mut n = 4u32;
        unsafe {
            let key = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
            let _ = RegGetValueW(HKEY_CURRENT_USER, key, w!("AppsUseLightTheme"), RRF_RT_REG_DWORD, None, Some(&mut light as *mut _ as _), Some(&mut n));
            Theme::new(light == 0)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Id {
    Tab(usize),
    /// Look at a provider.
    Pick(usize),
    /// Switch it on or off.
    Agent(usize),
    Test,
    /// Sign in, or get the program.
    Fix,
    /// Open the list of models.
    Models,
    /// Pick this line of it.
    Line(usize),
    /// Leave it.
    Back,
    /// Use your own program.
    Program,
    /// Let Peel find it again.
    Forget,
    Ask,
    Freely,
    Key(Slot),
    Volume,
    Edge,
    Calm,
    Boot,
    Next,
}

#[derive(Clone, Copy, Debug)]
struct Ctl {
    id: Id,
    lo: V2,
    hi: V2,
}

enum Test {
    No,
    Busy(Instant),
    Good(f32),
    Bad(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    General,
    Providers,
    /// The first start. The agent isn't switched on until you press Start.
    Hello,
    Try,
}

/// The list of models, while it's open.
struct Picker {
    typed: String,
    /// The line Enter picks.
    at: usize,
    scroll: f32,
    /// The list hasn't come yet, so we haven't gone to your model.
    lost: bool,
    /// When you last typed, for the blinking line.
    since: Instant,
}

#[derive(Clone, Debug, PartialEq)]
enum Choice {
    Usual,
    Model(Model),
    /// Not on the list, but you may know better.
    Typed(String),
}

struct Ui {
    window: HWND,
    canvas: Canvas,
    theme: Theme,
    scale: f32,
    tall: f32,
    cfg: Config,
    page: Page,
    /// Picked on the first page, but not switched on yet.
    choice: Brand,
    /// The provider on the right.
    shown: usize,
    there: [bool; COUNT],
    trigger: Trigger,
    bin: Trigger,
    binding: Option<Slot>,
    test: Test,
    tests: u32,
    /// You've cut out the practice text.
    cut: bool,
    boot: bool,
    picker: Option<Picker>,
    ctls: Vec<Ctl>,
    mouse: V2,
    hover: Option<Id>,
    down: Option<Id>,
    focus: Option<Id>,
    /// You're using the keyboard, so show where it is.
    keys: bool,
    eased: HashMap<(Id, u8), f32>,
    goals: HashMap<(Id, u8), f32>,
    last: Instant,
}

enum After {
    Nothing,
    Close,
    /// Ask where the program is. That window can't open while we hold ours.
    Browse,
}

thread_local! {
    static UI: RefCell<Option<Ui>> = const { RefCell::new(None) };
}

impl Ui {
    fn new(window: HWND, scale: f32, cfg: Config, setup: bool, (trigger, bin): (Trigger, Trigger)) -> Ui {
        Ui {
            window,
            canvas: Canvas::new().expect("Direct2D comes with Windows"),
            theme: Theme::system(),
            scale,
            tall: 100.0,
            choice: cfg.agent.unwrap_or_else(Brand::first_installed),
            cfg,
            page: if setup { Page::Hello } else { Page::General },
            shown: 0,
            there: BRANDS.map(|b| b.find().is_some()),
            trigger,
            bin,
            binding: None,
            test: Test::No,
            tests: 0,
            cut: false,
            boot: starts_with_windows(),
            picker: None,
            ctls: vec![],
            mouse: v2(-1.0, -1.0),
            hover: None,
            down: None,
            focus: None,
            keys: false,
            eased: HashMap::new(),
            goals: HashMap::new(),
            last: Instant::now(),
        }
        .start_on_yours()
    }

    fn start_on_yours(mut self) -> Ui {
        self.shown = BRANDS.iter().position(|&b| b == self.agent()).unwrap_or(0);
        self
    }

    fn agent(&self) -> Brand {
        if self.page == Page::Hello { self.choice } else { self.cfg.agent.unwrap_or(Brand::Off) }
    }

    fn calm(&self) -> bool {
        self.cfg.reduced_motion.unwrap_or_else(app::wants_calm)
    }

    fn draw(&mut self) -> Option<Image> {
        let mut ctls = vec![];
        let mut goals = HashMap::new();
        let mut tall = 0.0;
        let me = &*self;
        let img = me.canvas.render(v2(W, TALLEST), me.scale, |d| {
            let t = me.theme;
            d.fill_rect(v2(0.0, 0.0), v2(W, TALLEST), 0.0, t.back, 1.0);
            let mut p = Sheet { d, ui: me, t, y: 24.0, ctls: &mut ctls, goals: &mut goals };
            match me.page {
                Page::General => p.general(),
                Page::Providers => p.providers(),
                Page::Hello => p.hello(),
                Page::Try => p.practice(),
            }
            tall = p.y.ceil();
            if let (true, Some(c)) = (me.keys, ctls.iter().find(|c| Some(c.id) == me.focus)) {
                d.outer_ring(c.lo, c.hi - c.lo, 6.0, 1.0, 2.0, t.ink, 1.0);
            }
        });
        self.ctls = ctls;
        self.goals = goals;
        self.tall = tall;
        img.ok().map(|mut i| {
            i.h = ((tall * self.scale).round() as usize).min(i.h);
            i.px.truncate(i.w * i.h * 4);
            i
        })
    }

    /// Move everything a bit. True if something still has to move.
    fn step_time(&mut self) -> bool {
        let dt = self.last.elapsed().as_secs_f32().min(0.05);
        self.last = Instant::now();
        let calm = self.calm();
        let mut moving = false;
        for (k, &goal) in &self.goals {
            let at = self.eased.entry(*k).or_insert(goal);
            *at = if calm { goal } else { approach(*at, goal, 28.0, dt) };
            if (*at - goal).abs() < 0.01 {
                *at = goal;
            } else {
                moving = true;
            }
        }
        moving
    }

    // ---- Actions ----

    /// Ask the provider you're looking at if you're signed in. It only asks
    /// once, unless you've been away.
    fn check(&self, again: bool) {
        let i = self.shown;
        // No window means this is a test or a picture.
        if !self.there[i] || self.window.is_invalid() || self.page == Page::General {
            return;
        }
        {
            let mut seen = SEEN.lock().unwrap();
            // Once you're in, you stay in. Don't ask on every Alt+Tab.
            let known = matches!(seen[i], Seen::Is(Access::SignedIn | Access::Optional));
            if seen[i] == Seen::Checking || known || (seen[i] != Seen::NotYet && !again) {
                return;
            }
            seen[i] = Seen::Checking;
        }
        let window = self.window.0 as isize;
        std::thread::spawn(move || {
            let exe = BRANDS[i].find();
            let access = BRANDS[i].access();
            // You may have picked another program in the meantime.
            SEEN.lock().unwrap()[i] = if exe == BRANDS[i].find() { Seen::Is(access) } else { Seen::NotYet };
            let _ = unsafe { InvalidateRect(Some(HWND(window as _)), None, false) };
        });
    }

    // ---- Your own model and program ----

    fn choices(&self) -> Vec<Choice> {
        let Some(p) = &self.picker else { return vec![] };
        let typed = p.typed.trim();
        let words: Vec<String> = typed.to_lowercase().split_whitespace().map(String::from).collect();
        let all = BRANDS[self.shown].known_models().and_then(Result::ok).unwrap_or_default();
        let known = all.iter().any(|m| m.id == typed);
        let fits = |m: &Model| {
            let text = format!("{} {}", m.name, m.id).to_lowercase();
            words.iter().all(|w| text.contains(w))
        };
        let mut out = if typed.is_empty() { vec![Choice::Usual] } else { vec![] };
        out.extend(all.into_iter().filter(fits).map(Choice::Model));
        if !typed.is_empty() && !known {
            out.push(Choice::Typed(typed.into()));
        }
        out
    }

    fn open_picker(&mut self) {
        let i = self.shown;
        self.picker = Some(Picker { typed: String::new(), at: 0, scroll: 0.0, lost: true, since: Instant::now() });
        self.find_yours();
        if self.window.is_invalid() || std::mem::replace(&mut ASKING.lock().unwrap()[i], true) {
            return;
        }
        let window = self.window.0 as isize;
        std::thread::spawn(move || {
            BRANDS[i].list_models();
            ASKING.lock().unwrap()[i] = false;
            let _ = unsafe { InvalidateRect(Some(HWND(window as _)), None, false) };
        });
    }

    /// Start on the model you use, as soon as there's a list.
    fn find_yours(&mut self) {
        let b = BRANDS[self.shown];
        match &mut self.picker {
            Some(p) if p.lost && matches!(b.known_models(), Some(Ok(_))) => p.lost = false,
            _ => return,
        }
        let mine = self.cfg.own(b).model;
        let at = self.choices().iter().position(|c| matches!(c, Choice::Model(m) if Some(&m.id) == mine.as_ref()));
        self.point_at(at.unwrap_or(0));
        self.eased.remove(&(Id::Models, 4));
    }

    /// Move to a line, and scroll so you can see it.
    fn point_at(&mut self, at: usize) {
        let n = self.choices().len();
        if let Some(p) = &mut self.picker {
            p.at = at.min(n.saturating_sub(1));
            let y = p.at as f32 * LINE;
            p.scroll = p.scroll.clamp((y + LINE + 8.0 - (MODELS_END - MODELS_TOP)).max(0.0), y);
        }
        self.scroll(0.0);
    }

    fn scroll(&mut self, by: f32) {
        let most = (self.choices().len() as f32 * LINE + 8.0 - (MODELS_END - MODELS_TOP)).max(0.0);
        if let Some(p) = &mut self.picker {
            p.scroll = (p.scroll + by).clamp(0.0, most);
        }
    }

    fn typed(&mut self, f: impl FnOnce(&mut String)) {
        if let Some(p) = &mut self.picker {
            f(&mut p.typed);
            p.lost = false;
            p.typed = p.typed.chars().filter(|c| !c.is_control()).take(120).collect();
            p.since = Instant::now();
            p.scroll = 0.0;
        }
        self.point_at(0);
    }

    fn pick(&mut self, line: usize) {
        let Some(c) = self.choices().into_iter().nth(line) else { return };
        let b = BRANDS[self.shown];
        self.picker = None;
        // The last test was of another model.
        self.test = Test::No;
        self.change(|cfg| {
            cfg.change_own(b, |o| {
                o.model = match c {
                    Choice::Usual => None,
                    Choice::Model(m) => Some(m.id),
                    Choice::Typed(id) => Some(id),
                }
            })
        });
    }

    fn use_program(&mut self, path: Option<std::path::PathBuf>) {
        let (i, b) = (self.shown, BRANDS[self.shown]);
        if self.cfg.own(b).program == path {
            return;
        }
        self.test = Test::No;
        self.change(|c| c.change_own(b, |o| o.program = path));
        // Everything we knew was about the other one.
        b.forget_models();
        VERSIONS.lock().unwrap()[i] = None;
        SEEN.lock().unwrap()[i] = Seen::NotYet;
        look_again(self);
    }

    fn change(&mut self, f: impl FnOnce(&mut Config)) {
        let was = self.cfg.clone();
        f(&mut self.cfg);
        if self.cfg != was {
            app::set(self.cfg.clone());
        }
    }

    fn press(&mut self, id: Id) -> After {
        if matches!(id, Id::Tab(_) | Id::Pick(_) | Id::Agent(_) | Id::Back) {
            self.picker = None;
        }
        match id {
            Id::Back => {}
            Id::Models => {
                self.open_picker();
                self.focus = None;
            }
            Id::Line(n) => self.pick(n),
            Id::Program => return After::Browse,
            Id::Forget => self.use_program(None),
            Id::Tab(i) => {
                self.page = [Page::General, Page::Providers][i];
                self.check(false);
            }
            Id::Pick(i) => {
                self.shown = i;
                self.check(false);
            }
            Id::Fix => {
                let b = BRANDS[self.shown];
                if self.there[self.shown] {
                    b.sign_in();
                } else {
                    let site = Do::Open { url: b.site().into() };
                    std::thread::spawn(move || crate::act::run(&site));
                }
            }
            Id::Agent(i) => {
                if !self.there[i] {
                    return After::Nothing;
                }
                // Only one at a time. Switching it off leaves just stickers.
                let b = if self.agent() == BRANDS[i] { Brand::Off } else { BRANDS[i] };
                self.test = Test::No;
                self.choice = b;
                self.shown = i;
                self.check(false);
                if self.page != Page::Hello {
                    self.change(|c| c.agent = Some(b));
                }
            }
            Id::Test => {
                let b = self.agent();
                if b != BRANDS[self.shown] || matches!(self.test, Test::Busy(_)) {
                    return After::Nothing;
                }
                self.tests += 1;
                self.test = Test::Busy(Instant::now());
                let page = scene::page(720, 300, &[(40, 110, 30, 400, "Cover, and simmer for 25 minutes.")]);
                let path = (0..40).map(|i| v2(300.0, 128.0) + v2(280.0 * (i as f32 * 0.157).cos(), 50.0 * (i as f32 * 0.157).sin()));
                app::try_agent(
                    b,
                    Ask { id: CHECK, turn: self.tests, context: Context::new(Arc::new(page), path.collect()), words: vec![], before: vec![], current: None, ran: None, web: None },
                );
            }
            Id::Ask => self.change(|c| c.ask_first = !c.ask_first),
            Id::Freely => self.change(|c| c.run_freely = !c.run_freely),
            Id::Key(slot) => {
                self.binding = if self.binding == Some(slot) { None } else { Some(slot) };
                app::router(|r| match self.binding {
                    Some(slot) => r.bind_next(slot),
                    None => r.stop_binding(),
                });
            }
            Id::Calm => {
                let on = self.calm();
                self.change(|c| c.reduced_motion = Some(!on));
            }
            Id::Boot => {
                start_with_windows(!self.boot);
                self.boot = starts_with_windows();
            }
            Id::Volume | Id::Edge => {}
            Id::Next if self.page == Page::Hello => {
                let b = self.choice;
                self.change(|c| {
                    c.agent = Some(b);
                    c.setup_done = true;
                });
                self.page = Page::Try;
                self.focus = None;
            }
            Id::Next => return After::Close,
        }
        After::Nothing
    }

    fn slide(&mut self, id: Id, to: f32) {
        let to = to.clamp(0.0, 1.0);
        match id {
            Id::Volume => self.change(|c| {
                let v = (to * 20.0).round() / 20.0;
                c.muted = v == 0.0;
                // All the way down is off. Remember how loud it was, for the
                // "Mute sounds" in the tray menu.
                if v > 0.0 {
                    c.volume = v;
                }
            }),
            Id::Edge => self.change(|c| c.border = (2.0 + to * 14.0).round()),
            _ => {}
        }
    }

    fn slider(&self, id: Id) -> f32 {
        match id {
            Id::Volume if self.cfg.muted => 0.0,
            Id::Volume => self.cfg.volume,
            _ => ((self.cfg.border - 2.0) / 14.0).clamp(0.0, 1.0),
        }
    }

    fn at(&self, lp: LPARAM) -> V2 {
        v2(lp.0 as i16 as f32, (lp.0 >> 16) as i16 as f32) * (1.0 / self.scale)
    }

    fn under(&self, p: V2) -> Option<Id> {
        let on = |c: &&Ctl| p.x >= c.lo.x && p.y >= c.lo.y && p.x < c.hi.x && p.y < c.hi.y;
        self.ctls.iter().rev().find(on).map(|c| c.id)
    }

    fn drag(&mut self, p: V2) {
        if let Some(id @ (Id::Volume | Id::Edge)) = self.down {
            if let Some(c) = self.ctls.iter().find(|c| c.id == id) {
                let to = (p.x - c.lo.x - KNOB) / (c.hi.x - c.lo.x - KNOB * 2.0);
                self.slide(id, to);
            }
        }
    }

    fn move_focus(&mut self, by: i32) {
        if self.ctls.is_empty() {
            return;
        }
        let n = self.ctls.len() as i32;
        let at = self.ctls.iter().position(|c| Some(c.id) == self.focus);
        let to = at.map_or(if by > 0 { 0 } else { n - 1 }, |i| (i as i32 + by).rem_euclid(n));
        self.focus = Some(self.ctls[to as usize].id);
        self.keys = true;
    }
}

/// "The key under Esc (²)", "F10", "The back mouse button".
fn key_text(t: Trigger) -> String {
    let name = app::trigger_name(t);
    let mut c = name.chars();
    let name = c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str());
    match t {
        Trigger::Key(0x29) => format!("{name} ({})", app::key_name(t)),
        _ => name,
    }
}

// ---- The pages ----

const KNOB: f32 = 8.0;
const SWITCH: V2 = V2 { x: 36.0, y: 20.0 };
const SLIDER: f32 = 168.0;

/// Text that fits, without its middle: "C:\\…\\bin\\grok.exe".
fn short_path(path: &str, wide: impl Fn(&str) -> f32, room: f32) -> String {
    if wide(path) <= room {
        return path.into();
    }
    let parts: Vec<&str> = path.split('\\').collect();
    let short = |from: usize| format!("{}\\…\\{}", parts[0], parts[from..].join("\\"));
    (2..parts.len()).map(short).find(|s| wide(s) <= room).unwrap_or_else(|| parts[parts.len() - 1].into())
}

/// "Some provider / Some model", the way OpenCode writes it, in two parts.
fn split_name(m: &Model) -> (&str, &str) {
    m.name.split_once(" / ").map_or((m.name.as_str(), ""), |(who, what)| (what, who))
}

/// A page being laid out from top to bottom.
struct Sheet<'a, 'b> {
    d: &'a Draw<'b>,
    ui: &'a Ui,
    t: Theme,
    y: f32,
    ctls: &'a mut Vec<Ctl>,
    goals: &'a mut HashMap<(Id, u8), f32>,
}

impl Sheet<'_, '_> {
    fn general(&mut self) {
        self.tabs(0);
        let ui = self.ui;
        let top = self.y;
        self.group(GROUP);
        self.key(Slot::Cut);
        self.rule();
        self.key(Slot::Bin);
        self.rule();
        self.toggle(Id::Ask, "Ask me first", "Wait until I type what I want, instead of guessing.", ui.cfg.ask_first);
        self.rule();
        self.toggle(Id::Freely, "Run commands without asking", "Deleting, sending and other risky ones still wait for you.", ui.cfg.run_freely);
        self.rule();
        self.slider(Id::Edge, "White edge", "The line around every sticker.", &format!("{} px", ui.cfg.border.round() as i32));
        self.rule();
        let loud = if ui.cfg.muted { "Off".into() } else { format!("{}%", (ui.cfg.volume * 100.0).round() as i32) };
        self.slider(Id::Volume, "Sound", "Cutting, peeling and sticking.", &loud);
        self.rule();
        self.toggle(Id::Calm, "Less motion", "Stickers move without wobbling or bouncing.", ui.calm());
        self.rule();
        self.toggle(Id::Boot, "Start with Windows", "Peel waits in the tray until you hold the key.", ui.boot);
        self.y = top + GROUP + LEFT;
    }

    /// A list on the left, everything about the picked one on the right.
    fn providers(&mut self) {
        self.tabs(1);
        let (ui, d, t) = (self.ui, self.d, self.t);
        let (top, tall) = (self.y, GROUP);
        self.group(tall);
        for (i, b) in BRANDS.into_iter().enumerate() {
            let lo = v2(LEFT, top + ROW * i as f32);
            let h = self.hover(Id::Pick(i));
            let on = ui.shown == i;
            // The first one sits in the group's rounded corner.
            let fill = if on { t.picked } else { mix_color(t.card, t.picked, h * 0.5) };
            d.fill_rect(lo + v2(1.0, 1.0), v2(LIST - 1.0, ROW - 1.0), if i == 0 { 9.0 } else { 0.0 }, fill, 1.0);
            if i == 0 {
                d.fill_rect(lo + v2(1.0, 12.0), v2(LIST - 1.0, ROW - 12.0), 0.0, fill, 1.0);
                d.fill_rect(lo + v2(12.0, 1.0), v2(LIST - 12.0, ROW - 1.0), 0.0, fill, 1.0);
            }
            self.ctl(Id::Pick(i), lo, v2(LIST, ROW));
            self.provider(i, b, lo + v2(PAD, 0.0), LIST - PAD * 2.0);
            d.fill_rect(lo + v2(1.0, ROW - 0.5), v2(LIST - 1.0, 1.0), 0.0, t.line, 1.0);
        }
        d.fill_rect(v2(LEFT + LIST, top + 1.0), v2(1.0, tall - 2.0), 0.0, t.line, 1.0);

        let (b, there) = (BRANDS[ui.shown], ui.there[ui.shown]);
        let (x, wide) = (LEFT + LIST + 20.0, WIDE - LIST - 40.0);
        let on = there && ui.agent() == b;
        d.logo(logo(b), v2(x, top + 21.0), 26.0, if there { t.ink } else { t.off }, 1.0);
        d.text(b.name(), 16.0, SEMIBOLD, t.ink, v2(x + 40.0, top + 25.0), Align::Left, wide - 40.0);
        let mine = ui.cfg.own(b);
        let state = match (there, on) {
            (true, _) if ui.picker.is_some() => "Pick a model for your stickers.".into(),
            (false, _) if mine.program.is_some() => "The program you picked isn't there any more.".into(),
            (false, _) => "Not installed.".into(),
            (_, true) => "On. Turns what you circle into something useful.".into(),
            _ if ui.agent() == Brand::Off => "Off. Stickers are only pictures.".into(),
            _ => format!("Off. You're using {}.", ui.agent().name()),
        };
        d.text(&state, SMALL, REGULAR, t.ink_2, v2(x + 40.0, top + 45.0), Align::Left, wide - 40.0);
        let line = |y: f32| d.fill_rect(v2(LEFT + LIST + 1.0, y), v2(WIDE - LIST - 2.0, 1.0), 0.0, t.line, 1.0);
        line(top + 68.0);
        self.y = top + 68.0 + 12.0;
        if ui.picker.is_some() {
            self.button(Id::Back, "Back", v2(x + wide - 64.0, top + 18.0), 64.0, true, false);
            self.models(b, x, wide);
            self.y = top + tall + LEFT;
            return;
        }
        if let (false, Some(gone)) = (there, &mine.program) {
            self.words(&format!("Peel looked for {}", gone.display()), x, wide, SMALL, t.ink_2);
            self.button(Id::Program, "Choose program…", v2(x, self.y + 16.0), 140.0, true, false);
            self.button(Id::Forget, "Find it for me", v2(x + 148.0, self.y + 16.0), 120.0, true, false);
            self.y = top + tall + LEFT;
            return;
        }
        if !there {
            let how = format!("Install {} and sign in to it once. Peel looks for {}, and finds it when you come back to this window.", b.name(), b.exe());
            self.words(&how, x, wide, SMALL, t.ink_2);
            self.button(Id::Fix, "Open its website", v2(x, self.y + 16.0), 140.0, true, false);
            self.button(Id::Program, "Choose program…", v2(x + 148.0, self.y + 16.0), 140.0, true, false);
            self.y = top + tall + LEFT;
            return;
        }

        let seen = SEEN.lock().unwrap()[ui.shown];
        let out = seen == Seen::Is(Access::SignedOut);
        let account = match seen {
            Seen::NotYet | Seen::Checking => "Checking if you're signed in…".into(),
            Seen::Is(Access::SignedIn) => "You're signed in.".into(),
            Seen::Is(Access::SignedOut) => "You're not signed in, so it can't answer.".into(),
            Seen::Is(Access::HasKey) => "It has a key saved. Test it to see if the key still works.".into(),
            Seen::Is(Access::Optional) => "Its free models need no account.".into(),
            Seen::Is(Access::Unclear) => format!("{} didn't say if you're signed in. Test it to find out.", b.name()),
        };
        let more = matches!(seen, Seen::Is(a) if a != Access::SignedIn);
        let y = self.y;
        self.fact("Account", &account, x, if more { wide - 96.0 } else { wide });
        if more {
            self.y = self.y.max(y + 48.0);
            self.button(Id::Fix, "Sign in", v2(x + wide - 80.0, y + 2.0), 80.0, true, out);
        }
        line(self.y);
        self.y += 12.0;

        let y = self.y;
        let model = match (&mine.model, b.known_models()) {
            (None, _) => format!("Automatic. {}.", b.usual()),
            (Some(id), Some(Ok(all))) => all.iter().find(|m| &m.id == id).map_or(id.clone(), |m| split_name(m).0.into()),
            (Some(id), _) => id.clone(),
        };
        self.fact("Model", &model, x, wide - 92.0);
        self.button(Id::Models, "Change", v2(x + wide - 80.0, y + 2.0), 80.0, true, false);
        line(self.y);
        self.y += 12.0;

        let y = self.y;
        let own = mine.program.is_some();
        let room = wide - if own { 172.0 } else { 92.0 };
        let path = b.find().map_or(String::new(), |p| p.display().to_string());
        let path = short_path(&path, |s| ui.canvas.measure(s, SMALL, REGULAR, 4000.0, false).x, room);
        self.fact("Program", &path, x, room);
        self.button(Id::Program, "Change", v2(x + wide - 80.0, y + 2.0), 80.0, true, false);
        if own {
            self.button(Id::Forget, "Reset", v2(x + wide - 160.0, y + 2.0), 72.0, true, false);
        }
        line(self.y);
        self.y += 12.0;

        let sent = format!("What you type, and a picture of what you circle and what's around it. It goes to {} under your own account.", b.name());
        self.fact("What it gets", &sent, x, wide);
        line(self.y);
        self.y += 12.0;

        // It takes a while and can go wrong in long sentences, so it gets the rest.
        let y = self.y;
        d.text("Test", BODY, REGULAR, t.ink, v2(x, y + 9.0), Align::Left, wide);
        let (text, color) = match &ui.test {
            _ if !on => (format!("Switch {} on to test it.", b.name()), t.ink_2),
            Test::No => ("Sends it a made-up picture, to see if it answers.".to_string(), t.ink_2),
            Test::Busy(_) => (format!("Waiting for {}…", b.name()), t.ink_2),
            Test::Good(secs) => (format!("It works. That took {secs:.0} seconds."), t.ink),
            Test::Bad(why) => (why.clone(), t.red),
        };
        d.paragraph(&text, SMALL, REGULAR, color, v2(x, y + 21.0), wide - 92.0);
        debug_assert!(y + 21.0 + ui.canvas.measure(&text, SMALL, REGULAR, wide - 92.0, true).y < top + tall, "{} doesn't fit", b.name());
        self.button(Id::Test, "Test", v2(x + wide - 80.0, y + 2.0), 80.0, on && !matches!(ui.test, Test::Busy(_)), false);
        self.y = top + tall + LEFT;
    }

    /// Something to type in, and every model that matches.
    fn models(&mut self, b: Brand, x: f32, wide: f32) {
        let (ui, d, t) = (self.ui, self.d, self.t);
        let Some(p) = &ui.picker else { return };
        let lo = v2(x, self.y);
        d.fill_rect(lo, v2(wide, 32.0), 6.0, t.back, 1.0);
        d.stroke_rect(lo, v2(wide, 32.0), 6.0, 1.0, t.off, 1.0);
        let long = |s: &str| ui.canvas.measure(&format!("{s}."), BODY, REGULAR, 4000.0, false).x - ui.canvas.measure(".", BODY, REGULAR, 100.0, false).x;
        // Too long to fit: show the end, where you're typing.
        let mut shown = p.typed.as_str();
        while long(shown) > wide - 26.0 {
            shown = &shown[shown.chars().next().map_or(0, char::len_utf8)..];
        }
        if shown.is_empty() {
            d.text("Search, or type any model's name", BODY, REGULAR, t.off, lo + v2(14.0, 16.0), Align::Left, wide - 24.0);
        }
        d.text(shown, BODY, REGULAR, t.ink, lo + v2(12.0, 16.0), Align::Left, wide - 20.0);
        if p.since.elapsed().as_millis() / BLINK as u128 % 2 == 0 {
            let at = if shown.is_empty() { 0.0 } else { long(shown) };
            d.fill_rect(lo + v2(12.0 + at, 8.0), v2(1.0, 16.0), 0.0, t.ink, 1.0);
        }

        let (left, room) = (LEFT + LIST + 1.0, WIDE - LIST - 2.0);
        let (choices, mine) = (ui.choices(), ui.cfg.own(b).model);
        let scroll = self.ease_to(Id::Models, 4, p.scroll);
        let view = MODELS_END - MODELS_TOP;
        d.clip(v2(left, MODELS_TOP), v2(room, view), || {
            for (i, c) in choices.iter().enumerate() {
                let y = MODELS_TOP + i as f32 * LINE - scroll;
                if y + LINE < MODELS_TOP || y > MODELS_END {
                    continue;
                }
                let id = Id::Line(i);
                let h = self.hover(id);
                let fill = if i == p.at { t.picked } else { mix_color(t.card, t.picked, h * 0.5) };
                d.fill_rect(v2(x - 12.0, y + 1.0), v2(wide + 24.0, LINE - 2.0), 6.0, fill, 1.0);
                let usual = b.usual();
                let (name, note, used) = match c {
                    Choice::Usual => ("Automatic".to_string(), usual.as_str(), mine.is_none()),
                    Choice::Model(m) => (split_name(m).0.to_string(), split_name(m).1, mine.as_ref() == Some(&m.id)),
                    Choice::Typed(s) => (format!("Use “{s}”"), "", mine.as_ref() == Some(s)),
                };
                let end = if used { x + wide - 24.0 } else { x + wide };
                if used {
                    d.logo(TICK_MARK, v2(x + wide - 16.0, y + LINE * 0.5 - 8.0), 16.0, t.ink, 1.0);
                }
                // The name matters more than who runs it.
                let name_wide = ui.canvas.measure(&name, BODY, REGULAR, end - x, false).x;
                d.text(&name, BODY, REGULAR, t.ink, v2(x, y + LINE * 0.5), Align::Left, end - x);
                let left_over = end - x - name_wide - 16.0;
                if left_over > 40.0 {
                    d.text(note, SMALL, REGULAR, t.ink_2, v2(end, y + LINE * 0.5), Align::Right, left_over);
                }
                let (top, end) = (y.max(MODELS_TOP), (y + LINE).min(MODELS_END));
                if end > top {
                    self.ctl(id, v2(x - 12.0, top), v2(wide + 24.0, end - top));
                }
            }
        });
        let all = choices.len() as f32 * LINE + 8.0;
        if all > view {
            let long = (view * view / all).max(24.0);
            let at = MODELS_TOP + (view - long - 8.0) * scroll / (all - view);
            d.fill_rect(v2(W - LEFT - 6.0, at), v2(3.0, long), 1.5, t.track, 1.0);
        }
        let (what, color) = match b.known_models() {
            None => (format!("Asking {} which models it has. It can take 20 seconds.", b.name()), t.ink_2),
            Some(Err(why)) => (why, t.red),
            _ => return,
        };
        d.paragraph(&what, SMALL, REGULAR, color, v2(x, MODELS_TOP + all + 4.0), wide);
    }

    fn hello(&mut self) {
        self.words("Hold a key and circle anything on your screen. It peels off as a sticker.", LEFT, WIDE, 18.0, self.t.ink);
        self.y += 8.0;
        self.words("An AI app you already have can turn it into something useful, like a timer for a recipe. Pick one, or leave them off and just make stickers.", LEFT, WIDE, BODY, self.t.ink_2);
        self.y += 20.0;
        let (ui, top) = (self.ui, self.y);
        // The ones you have. If you have none, all of them, so you know what to get.
        let any = ui.there.contains(&true);
        let list: Vec<usize> = (0..COUNT).filter(|&i| ui.there[i] || !any).collect();
        let tall = ROW * (list.len() + 1) as f32;
        self.group(tall);
        for i in list {
            let b = BRANDS[i];
            self.provider(i, b, v2(LEFT + PAD, self.y), WIDE - PAD * 2.0);
            self.y += ROW;
            self.rule();
        }
        self.key(Slot::Cut);
        self.y = top + tall + 12.0;
        let what = match ui.agent() {
            Brand::Off => "Nothing leaves this PC.".to_string(),
            b if SEEN.lock().unwrap()[ui.shown] == Seen::Is(Access::SignedOut) => format!("You're not signed in to {}. You can do that in Peel's settings, under Providers.", b.name()),
            b => format!("{} gets a picture of what you circle and some of what's around it, under your own account.", b.name()),
        };
        self.d.text(&what, SMALL, REGULAR, self.t.ink_2, v2(LEFT, self.y + 9.0), Align::Left, WIDE);
        self.y += 34.0;
        self.go("Start");
    }

    fn practice(&mut self) {
        if self.ui.cut {
            let bin = match self.ui.bin {
                Trigger::Key(_) => app::key_name(self.ui.bin),
                t => app::trigger_name(t),
            };
            self.words(&format!("That's a sticker. Drag it around or throw it. Click it to type what you want done with it. Hold Ctrl and scroll to resize it. Press {} over it to throw it out.", bin), LEFT, WIDE, BODY, self.t.ink);
        } else {
            let how = format!("Try it on this. Hold {}, circle the line below with the left mouse button, then let go.", app::trigger_name(self.ui.trigger));
            self.words(&how, LEFT, WIDE, BODY, self.t.ink);
        }
        // Room around it, so the circle fits in the window.
        self.d.text("Boil the potatoes for 25 minutes", 22.0, SEMIBOLD, self.t.ink, v2(W * 0.5, 160.0), Align::Center, WIDE);
        self.y = 250.0;
        self.go("Close");
    }

    // ---- Parts ----

    fn tabs(&mut self, at: usize) {
        let (d, t, ui) = (self.d, self.t, self.ui);
        let mut x = LEFT;
        for (i, name) in TABS.into_iter().enumerate() {
            let id = Id::Tab(i);
            let wide = ui.canvas.measure(name, BODY, SEMIBOLD, 200.0, false).x;
            let h = self.hover(id);
            let ink = if i == at { t.ink } else { mix_color(t.ink_2, t.ink, h) };
            d.text(name, BODY, SEMIBOLD, ink, v2(x, 24.0), Align::Left, 200.0);
            self.ctl(id, v2(x - 8.0, 8.0), v2(wide + 16.0, 32.0));
            if i == at {
                // It slides over to the tab you press.
                let (from, long) = (self.ease_to(Id::Tab(0), 2, x), self.ease_to(Id::Tab(0), 3, wide));
                d.fill_rect(v2(0.0, 43.0), v2(W, 1.0), 0.0, t.line, 1.0);
                d.fill_rect(v2(from, 42.0), v2(long, 2.0), 0.0, t.ink, 1.0);
            }
            x += wide + 24.0;
        }
        d.text(crate::VERSION, SMALL, REGULAR, t.ink_2, v2(W - LEFT, 25.0), Align::Right, 100.0);
        self.y = 44.0 + 20.0;
    }

    /// The bordered box that rows sit in.
    fn group(&self, tall: f32) {
        let (lo, size) = (v2(LEFT, self.y), v2(WIDE, tall));
        self.d.fill_rect(lo, size, 10.0, self.t.card, 1.0);
        self.d.stroke_rect(lo, size, 10.0, 1.0, self.t.line, 1.0);
    }

    fn rule(&self) {
        self.d.fill_rect(v2(LEFT + 1.0, self.y.round() - 0.5), v2(WIDE - 2.0, 1.0), 0.0, self.t.line, 1.0);
    }

    fn words(&mut self, s: &str, x: f32, wide: f32, size: f32, color: u32) {
        self.d.paragraph(s, size, REGULAR, color, v2(x, self.y), wide);
        self.y += self.ui.canvas.measure(s, size, REGULAR, wide, true).y;
    }

    fn fact(&mut self, title: &str, text: &str, x: f32, wide: f32) {
        self.d.text(title, BODY, REGULAR, self.t.ink, v2(x, self.y + 9.0), Align::Left, wide);
        self.y += 21.0;
        self.words(text, x, wide, SMALL, self.t.ink_2);
        self.y += 12.0;
    }

    /// Logo, name, version and switch.
    fn provider(&mut self, i: usize, b: Brand, lo: V2, wide: f32) {
        let (d, t, ui) = (self.d, self.t, self.ui);
        let there = ui.there[i];
        let mid = lo.y + ROW * 0.5;
        d.logo(logo(b), v2(lo.x, mid - 10.0), 20.0, if there { t.ink } else { t.off }, 1.0);
        let room = wide - 32.0 - SWITCH.x - 8.0;
        d.text(b.name(), BODY, SEMIBOLD, if there { t.ink } else { t.ink_2 }, v2(lo.x + 32.0, mid - 9.0), Align::Left, room);
        let version = VERSIONS.lock().unwrap()[i].clone().unwrap_or_default();
        let state = match there {
            true => version.as_str(),
            false if ui.cfg.own(b).program.is_some() => "Program is gone",
            false => "Not installed",
        };
        d.text(state, SMALL, REGULAR, t.ink_2, v2(lo.x + 32.0, mid + 10.0), Align::Left, room);
        self.switch(Id::Agent(i), v2(lo.x + wide - SWITCH.x, mid - SWITCH.y * 0.5), ui.agent() == b, there);
    }

    /// Title and a short explanation on the left, for a control on the right.
    fn row(&mut self, title: &str, text: &str) -> f32 {
        let tall = if self.ui.page == Page::General { TALL_ROW } else { ROW };
        let mid = self.y + tall * 0.5;
        let room = WIDE - PAD * 2.0 - 240.0;
        self.d.text(title, BODY, REGULAR, self.t.ink, v2(LEFT + PAD, mid - 9.0), Align::Left, room);
        self.d.text(text, SMALL, REGULAR, self.t.ink_2, v2(LEFT + PAD, mid + 10.0), Align::Left, room + 60.0);
        self.y += tall;
        mid
    }

    fn key(&mut self, slot: Slot) {
        let on = self.ui.binding == Some(slot);
        let (title, what, now) = match slot {
            Slot::Cut => ("Cut key", "Hold it and circle something.", self.ui.trigger),
            Slot::Bin => ("Bin key", "Throws out the sticker you hold or point at.", self.ui.bin),
        };
        let mid = self.row(title, what);
        let text = if on { "Press a key or mouse button…".into() } else { key_text(now) };
        let lo = v2(W - LEFT - PAD - 212.0, mid - 16.0);
        self.button(Id::Key(slot), &text, lo, 212.0, true, false);
        if on {
            self.d.stroke_rect(lo, v2(212.0, 32.0), 6.0, 1.5, self.t.accent, 1.0);
        }
    }

    fn toggle(&mut self, id: Id, title: &str, text: &str, on: bool) {
        let mid = self.row(title, text);
        self.switch(id, v2(W - LEFT - PAD - SWITCH.x, mid - SWITCH.y * 0.5), on, true);
    }

    fn slider(&mut self, id: Id, title: &str, text: &str, reading: &str) {
        let (d, t) = (self.d, self.t);
        let mid = self.row(title, text);
        let h = self.hover(id);
        let left = W - LEFT - PAD - SLIDER;
        let at = lerp(left + KNOB, left + SLIDER - KNOB, self.ui.slider(id));
        d.fill_rect(v2(left, mid - 2.0), v2(SLIDER, 4.0), 2.0, t.track, 1.0);
        d.fill_rect(v2(left, mid - 2.0), v2(at - left, 4.0), 2.0, t.accent, 1.0);
        d.circle(v2(at, mid), KNOB - 1.0 + h, t.accent, 1.0);
        d.text(reading, SMALL, REGULAR, t.ink_2, v2(left - 12.0, mid), Align::Right, 60.0);
        self.ctl(id, v2(left, mid - 12.0), v2(SLIDER, 24.0));
    }

    /// The main button, at the bottom right.
    fn go(&mut self, label: &str) {
        self.button(Id::Next, label, v2(W - LEFT - 96.0, self.y), 96.0, true, true);
        self.y += 32.0 + LEFT;
    }

    // ---- Controls ----

    fn ease_to(&mut self, id: Id, slot: u8, goal: f32) -> f32 {
        self.goals.insert((id, slot), goal);
        self.ui.eased.get(&(id, slot)).copied().unwrap_or(goal)
    }

    fn hover(&mut self, id: Id) -> f32 {
        let on = self.ui.hover == Some(id) || self.ui.down == Some(id);
        self.ease_to(id, 0, on as u8 as f32)
    }

    fn ctl(&mut self, id: Id, lo: V2, size: V2) {
        self.ctls.push(Ctl { id, lo, hi: lo + size });
    }

    fn button(&mut self, id: Id, label: &str, lo: V2, wide: f32, on: bool, main: bool) {
        let (d, t) = (self.d, self.t);
        let size = v2(wide, 32.0);
        let h = if on { self.hover(id) } else { 0.0 };
        let down = on && self.ui.down == Some(id) && self.ui.hover == Some(id);
        let ink = if main {
            d.fill_rect(lo, size, 6.0, mix_color(t.accent, t.back, 0.1 * h + 0.1 * down as u8 as f32), 1.0);
            t.on_accent
        } else {
            d.fill_rect(lo, size, 6.0, if down { t.card } else { mix_color(t.face, t.face_hover, h) }, 1.0);
            d.stroke_rect(lo, size, 6.0, 1.0, if t.dark { 0x383838 } else { 0xD4D4D4 }, 1.0);
            if !on { t.off } else if down { t.ink_2 } else { t.ink }
        };
        d.text(label, BODY, REGULAR, ink, lo + size * 0.5, Align::Center, wide - 16.0);
        if on {
            self.ctl(id, lo, size);
        }
    }

    fn switch(&mut self, id: Id, lo: V2, on: bool, usable: bool) {
        let (d, t) = (self.d, self.t);
        let h = if usable { self.hover(id) } else { 0.0 };
        let p = self.ease_to(id, 1, on as u8 as f32);
        let fade = if usable { 1.0 } else { 0.4 };
        let track = mix_color(mix_color(t.track, t.ink_2, 0.3 * h), mix_color(t.accent, t.back, 0.1 * h), p);
        d.fill_rect(lo, SWITCH, SWITCH.y * 0.5, track, fade);
        // The knob stretches a little while you hold it down.
        let long = if usable && self.ui.down == Some(id) { 4.0 } else { 0.0 };
        let r = 8.0;
        let x = lerp(lo.x + 2.0, lo.x + SWITCH.x - 2.0 - r * 2.0 - long, p);
        let knob = mix_color(if t.dark { 0xD8D8D8 } else { 0xFFFFFF }, t.on_accent, p);
        d.fill_rect(v2(x, lo.y + 2.0), v2(r * 2.0 + long, r * 2.0), r, knob, fade);
        if usable {
            self.ctl(id, lo - v2(6.0, 6.0), SWITCH + v2(12.0, 12.0));
        }
    }
}

// ---- Start with Windows ----

const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");

fn starts_with_windows() -> bool {
    unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN, w!("Peel"), RRF_RT_REG_SZ, None, None, None).is_ok() }
}

fn start_with_windows(on: bool) {
    unsafe {
        if on {
            let Ok(exe) = std::env::current_exe() else { return };
            let text: Vec<u16> = format!("\"{}\"", exe.display()).encode_utf16().chain([0]).collect();
            let _ = RegSetKeyValueW(HKEY_CURRENT_USER, RUN, w!("Peel"), REG_SZ.0, Some(text.as_ptr() as _), text.len() as u32 * 2);
        } else {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, w!("Peel"));
        }
    }
}

// ---- The window ----

const TICK: usize = 1;
/// The line where you type is on this long, then off.
const BLINK: u32 = 530;
const STYLE: WINDOW_STYLE = WINDOW_STYLE(WS_CAPTION.0 | WS_SYSMENU.0 | WS_MINIMIZEBOX.0);

/// How big the whole window is for a page this tall.
fn outer(tall: f32, dpi: u32) -> (i32, i32) {
    let k = dpi as f32 / 96.0;
    let mut r = RECT { left: 0, top: 0, right: (W * k).round() as i32, bottom: (tall * k).round() as i32 };
    let _ = unsafe { AdjustWindowRectExForDpi(&mut r, STYLE, false, WINDOW_EX_STYLE(0), dpi) };
    (r.right - r.left, r.bottom - r.top)
}

/// Give the title bar the same colour as the window.
fn dress(window: HWND, t: Theme) {
    let dark = BOOL(t.dark as i32);
    let back = COLORREF(t.back.swap_bytes() >> 8);
    unsafe {
        let _ = DwmSetWindowAttribute(window, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as _, 4);
        let _ = DwmSetWindowAttribute(window, DWMWA_CAPTION_COLOR, &back as *const _ as _, 4);
    }
}

/// Show the window, or bring it to the front. Only from the thread that has the
/// message loop.
pub fn open(setup: bool) {
    if let Some(w) = window() {
        unsafe {
            if IsIconic(w).as_bool() {
                let _ = ShowWindow(w, SW_RESTORE);
            }
            let _ = SetForegroundWindow(w);
        }
        return;
    }
    unsafe {
        let module: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
        let class = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: module,
            lpszClassName: w!("PeelSettings"),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hIcon: app::icon(),
            ..Default::default()
        };
        RegisterClassW(&class);
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let monitor = MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(monitor, &mut info);
        let (mut dpi, mut dpi_y) = (96, 96);
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y);
        let mut ui = Ui::new(HWND::default(), dpi as f32 / 96.0, app::settings(), setup, app::router(|r| (r.trigger, r.bin)));
        ui.draw();
        let (w, h) = outer(ui.tall, dpi);
        let a = info.rcWork;
        let (x, y) = ((a.left + a.right - w) / 2, ((a.top + a.bottom - h) / 2).max(a.top));
        let name = if setup { w!("Peel") } else { w!("Peel settings") };
        let Ok(window) = CreateWindowExW(WINDOW_EX_STYLE(0), w!("PeelSettings"), name, STYLE, x, y, w, h, None, None, Some(module), None) else {
            return;
        };
        dress(window, ui.theme);
        ui.window = window;
        UI.with(|u| *u.borrow_mut() = Some(ui));
        let _ = ShowWindow(window, SW_SHOW);
        let _ = SetForegroundWindow(window);
    }
}

/// See which providers are installed, and which versions, without holding up the window.
fn look_again(ui: &mut Ui) {
    ui.there = BRANDS.map(|b| b.find().is_some());
    ui.check(true);
    let window = ui.window.0 as isize;
    std::thread::spawn(move || {
        for (i, b) in BRANDS.into_iter().enumerate() {
            let v = b.version();
            let mut all = VERSIONS.lock().unwrap();
            if all[i] != v {
                all[i] = v;
                let _ = unsafe { InvalidateRect(Some(HWND(window as _)), None, false) };
            }
        }
    });
}

pub fn window() -> Option<HWND> {
    UI.with(|u| u.borrow().as_ref().map(|u| u.window))
}

/// The answer to "Test".
pub fn tested(turn: u32, result: Result<Vec<Widget>, String>) {
    with(|u| {
        if let (Test::Busy(t), true) = (&u.test, turn == u.tests) {
            u.test = match result {
                Ok(_) => Test::Good(t.elapsed().as_secs_f32()),
                Err(why) => Test::Bad(why),
            };
        }
    });
}

/// You picked a new key.
pub fn bound((cut, bin): (Trigger, Trigger)) {
    with(|u| {
        u.trigger = cut;
        u.bin = bin;
        u.binding = None;
    });
}

pub fn cut_something() {
    with(|u| u.cut |= u.page == Page::Try);
}

/// Something changed from the tray menu.
pub fn refresh() {
    with(|u| u.cfg = app::settings());
}

fn with<T>(f: impl FnOnce(&mut Ui) -> T) -> Option<T> {
    UI.with(|u| {
        u.borrow_mut().as_mut().map(|u| {
            let r = f(u);
            unsafe {
                let _ = InvalidateRect(Some(u.window), None, false);
            }
            r
        })
    })
}

fn finish(a: Option<After>, hwnd: HWND) {
    match a {
        Some(After::Close) => {
            let _ = unsafe { DestroyWindow(hwnd) };
        }
        Some(After::Browse) => {
            if let Some(path) = browse(hwnd) {
                with(|u| u.use_program(Some(path)));
            }
        }
        _ => {}
    }
}

/// The normal Windows "Open" window, for programs only. A script can't be given
/// arguments safely, so it has to be an .exe.
fn browse(hwnd: HWND) -> Option<std::path::PathBuf> {
    let (title, from) = with(|u| {
        let b = BRANDS[u.shown];
        let folder = b.find().and_then(|p| Some(p.parent()?.display().to_string())).unwrap_or_default();
        (format!("Choose the program for {}", b.name()), folder)
    })?;
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (title, from, filter) = (wide(&title), wide(&from), wide("Programs (*.exe)\0*.exe\0"));
    let mut file = vec![0u16; 4096];
    let mut ask = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: hwnd,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(file.as_mut_ptr()),
        nMaxFile: file.len() as u32,
        lpstrInitialDir: if from.len() > 1 { PCWSTR(from.as_ptr()) } else { PCWSTR::null() },
        lpstrTitle: PCWSTR(title.as_ptr()),
        Flags: OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_HIDEREADONLY | OFN_NOCHANGEDIR | OFN_DONTADDTORECENT,
        ..Default::default()
    };
    if !unsafe { GetOpenFileNameW(&mut ask) }.as_bool() {
        return None;
    }
    let n = file.iter().position(|&c| c == 0)?;
    let path = std::path::PathBuf::from(String::from_utf16(&file[..n]).ok()?);
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")).then_some(path)
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            let tall = UI.with(|u| {
                let mut u = u.try_borrow_mut().ok()?;
                let u = u.as_mut()?;
                u.find_yours();
                let img = u.draw()?;
                let (w, h) = (img.w as i32, img.h as i32);
                let info = scene::bitmap_info(w, h);
                StretchDIBits(dc, 0, 0, w, h, 0, 0, w, h, Some(img.px.as_ptr() as _), &info, DIB_RGB_COLORS, SRCCOPY);
                let moving = u.step_time();
                // The list moves under a mouse that stays still.
                let over = if u.picker.is_some() && u.down.is_none() { u.under(u.mouse) } else { u.hover };
                if moving || std::mem::replace(&mut u.hover, over) != over {
                    SetTimer(Some(hwnd), TICK, 15, None);
                } else if u.picker.is_some() {
                    SetTimer(Some(hwnd), TICK, BLINK, None);
                } else if u.binding.is_some() {
                    SetTimer(Some(hwnd), TICK, 80, None);
                }
                Some(u.tall)
            });
            let _ = EndPaint(hwnd, &ps);
            // Another page can be taller or shorter.
            if let Some(tall) = tall {
                let (w, h) = outer(tall, GetDpiForWindow(hwnd));
                let mut r = RECT::default();
                let _ = GetWindowRect(hwnd, &mut r);
                if r.bottom - r.top != h && !IsIconic(hwnd).as_bool() {
                    let _ = SetWindowPos(hwnd, None, 0, 0, w, h, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
            }
        }
        // You may have been away to install something.
        WM_ACTIVATE if wp.0 & 0xFFFF != 0 => {
            with(look_again);
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_SETTINGCHANGE => {
            // You switched between light and dark.
            if let Some(t) = with(|u| {
                u.theme = Theme::system();
                u.theme
            }) {
                dress(hwnd, t);
            }
        }
        WM_TIMER => {
            let _ = KillTimer(Some(hwnd), TICK);
            with(|u| {
                if u.binding.is_some() && !app::router(|r| r.binding()) {
                    u.binding = None;
                }
            });
        }
        WM_MOUSEMOVE => {
            let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
            let _ = TrackMouseEvent(&mut t);
            let news = UI.with(|u| u.borrow().as_ref().is_some_and(|u| u.down.is_some() || u.under(u.at(lp)) != u.hover));
            if news {
                with(|u| {
                    let p = u.at(lp);
                    u.hover = u.under(p);
                    u.mouse = p;
                    u.last = Instant::now();
                    u.drag(p);
                });
            }
        }
        // WM_MOUSELEAVE
        0x02A3 => {
            with(|u| {
                u.hover = None;
                u.mouse = v2(-1.0, -1.0);
            });
        }
        WM_LBUTTONDOWN => {
            SetCapture(hwnd);
            with(|u| {
                let p = u.at(lp);
                u.hover = u.under(p);
                u.down = u.hover;
                u.focus = u.down;
                u.keys = false;
                u.drag(p);
            });
        }
        WM_LBUTTONUP => {
            let _ = ReleaseCapture();
            let a = with(|u| match u.down.take() {
                Some(id) if u.under(u.at(lp)) == Some(id) => u.press(id),
                _ => After::Nothing,
            });
            finish(a, hwnd);
        }
        WM_CAPTURECHANGED => {
            // Something else took the mouse, like Alt+Tab. That isn't a click.
            if lp.0 != 0 {
                with(|u| u.down = None);
            }
        }
        WM_MOUSEWHEEL => {
            with(|u| {
                u.last = Instant::now();
                u.scroll((wp.0 >> 16) as i16 as f32 / -120.0 * LINE * 3.0);
            });
        }
        WM_CHAR => {
            // Backspace, Enter and the like are below 32, and are handled as keys.
            let c = wp.0 as u32;
            if c >= 32 && c != 127 && UI.with(|u| u.borrow().as_ref().is_some_and(|u| u.picker.is_some())) {
                // Characters like 𝕏 come in two halves. No model needs one.
                if let Some(c) = char::from_u32(c) {
                    with(|u| u.typed(|s| s.push(c)));
                }
            }
        }
        WM_KEYDOWN => {
            let back = GetKeyState(VK_SHIFT.0 as i32) < 0;
            let a = with(|u| {
                let slider = u.focus.filter(|f| matches!(f, Id::Volume | Id::Edge));
                let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
                u.last = Instant::now();
                if let (Some(at), false) = (u.picker.as_ref().map(|p| p.at), ctrl && wp.0 as u16 == VK_TAB.0) {
                    let n = u.choices().len().max(1);
                    u.keys = false;
                    match VIRTUAL_KEY(wp.0 as u16) {
                        VK_ESCAPE => u.picker = None,
                        VK_RETURN => u.pick(at),
                        VK_UP => u.point_at((at + n - 1) % n),
                        VK_DOWN => u.point_at((at + 1) % n),
                        VK_TAB => u.point_at(if back { (at + n - 1) % n } else { (at + 1) % n }),
                        VK_PRIOR => u.point_at(at.saturating_sub(7)),
                        VK_NEXT => u.point_at(at + 7),
                        VK_BACK if ctrl => u.typed(String::clear),
                        VK_BACK => u.typed(|s| {
                            s.pop();
                        }),
                        VK_V if ctrl => {
                            if let Some(text) = crate::act::paste() {
                                u.typed(|s| s.push_str(&text));
                            }
                        }
                        _ => {}
                    }
                    return After::Nothing;
                }
                match (VIRTUAL_KEY(wp.0 as u16), slider) {
                    (VK_TAB, _) if ctrl => match u.page {
                        Page::General => return u.press(Id::Tab(1)),
                        Page::Providers => return u.press(Id::Tab(0)),
                        _ => {}
                    },
                    (VK_TAB, _) => u.move_focus(if back { -1 } else { 1 }),
                    (VK_HOME, Some(id)) => u.slide(id, 0.0),
                    (VK_END, Some(id)) => u.slide(id, 1.0),
                    (k @ (VK_LEFT | VK_DOWN | VK_RIGHT | VK_UP), Some(id)) => {
                        let by = if id == Id::Volume { 0.05 } else { 1.0 / 14.0 };
                        let to = u.slider(id) + if matches!(k, VK_LEFT | VK_DOWN) { -by } else { by };
                        u.slide(id, to);
                    }
                    (VK_LEFT | VK_UP, _) => u.move_focus(-1),
                    (VK_RIGHT | VK_DOWN, _) => u.move_focus(1),
                    (VK_SPACE | VK_RETURN, _) if u.keys && u.focus.is_some() => return u.press(u.focus.unwrap()),
                    (VK_RETURN, _) if matches!(u.page, Page::Hello | Page::Try) => return u.press(Id::Next),
                    (VK_ESCAPE, _) if u.binding.is_some() => {
                        u.binding = None;
                        app::router(|r| r.stop_binding());
                    }
                    (VK_ESCAPE, _) if u.page != Page::Hello => return After::Close,
                    _ => {}
                }
                After::Nothing
            });
            finish(a, hwnd);
        }
        WM_DPICHANGED => {
            let r = *(lp.0 as *const RECT);
            with(|u| u.scale = (wp.0 & 0xFFFF) as f32 / 96.0);
            let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
        }
        WM_DESTROY => {
            app::router(|r| r.stop_binding());
            UI.with(|u| u.borrow_mut().take());
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    LRESULT(0)
}

// ---- Pictures of every page (`peel --ui DIR`) ----

pub fn pictures(dir: &str) {
    let _ = std::fs::create_dir_all(dir);
    let make = |dark: bool, scale: f32, setup: bool| {
        let cfg = Config { agent: Some(Brand::Grok), ..Default::default() };
        let mut ui = Ui::new(HWND::default(), scale, cfg, setup, (Trigger::Key(0x29), Trigger::Key(1)));
        ui.theme = Theme::new(dark);
        ui.there = [true, false, false, true, true, true];
        *SEEN.lock().unwrap() = [Seen::Is(Access::SignedIn); COUNT];
        *VERSIONS.lock().unwrap() = ["1.6.4", "", "", "1.0.116", "1.5.1", "2.6.6"].map(|v| Some(v.to_string()));
        ui.boot = true;
        ui
    };
    let save = |ui: &mut Ui, name: &str| {
        let img = ui.draw().expect("drawing the window");
        crate::film::save_png(&img, &std::path::Path::new(dir).join(format!("{name}.png")));
    };
    for (dark, tone) in [(true, "dark"), (false, "light")] {
        let mut ui = make(dark, 1.0, true);
        save(&mut ui, &format!("1-hello-{tone}"));
        ui.page = Page::Try;
        save(&mut ui, &format!("2-try-{tone}"));
        ui.cut = true;
        save(&mut ui, &format!("3-cut-{tone}"));
        ui.page = Page::General;
        save(&mut ui, &format!("4-general-{tone}"));
        ui.page = Page::Providers;
        ui.shown = 3;
        save(&mut ui, &format!("5-providers-{tone}"));
        ui.test = Test::Bad("Grok won't start. Does it work on its own?".into());
        save(&mut ui, &format!("6-failed-{tone}"));
        for (name, access) in [("out", Access::SignedOut), ("key", Access::HasKey), ("optional", Access::Optional)] {
            ui.shown = 5;
            SEEN.lock().unwrap()[5] = Seen::Is(access);
            save(&mut ui, &format!("6-{name}-{tone}"));
        }
        SEEN.lock().unwrap()[5] = Seen::Is(Access::Optional);
        let m = |id: &str, name: &str| Model { id: id.into(), name: name.into() };
        let long = (1..=60).map(|i| m(&format!("lab/model-{i}"), &format!("Some Token Lab (Global) / Model V{i} Flash {}", "Instruct ".repeat(i % 4))));
        Brand::OpenCode.learn(Ok(long.collect()));
        Brand::Grok.learn(Ok(vec![m("grok-4.7", "Grok 4.7"), m("grok-4.7-build-fast", "Grok 4.7 Fast"), m("grok-4.6", "Grok 4.6"), m("grok-4.5", "Grok 4.5")]));
        ui.cfg.change_own(Brand::OpenCode, |o| o.model = Some("lab/model-30".into()));
        ui.test = Test::No;
        ui.open_picker();
        save(&mut ui, &format!("6-models-long-{tone}"));
        ui.shown = 3;
        ui.open_picker();
        save(&mut ui, &format!("6-models-{tone}"));
        ui.typed(|s| s.push_str("fast"));
        save(&mut ui, &format!("6-models-search-{tone}"));
        ui.shown = 4;
        ui.open_picker();
        save(&mut ui, &format!("6-models-asking-{tone}"));
        ui.picker = None;
        ui.shown = 3;
        ui.cfg.change_own(Brand::Grok, |o| {
            o.model = Some("grok-4.7-build-fast".into());
            o.program = Some("D:\\tools\\ai\\old versions\\grok-1.0.98\\grok.exe".into());
        });
        save(&mut ui, &format!("6-own-{tone}"));
        ui.there[3] = false;
        save(&mut ui, &format!("6-gone-{tone}"));
        ui.there[3] = true;
        ui.shown = 1;
        ui.keys = true;
        ui.focus = Some(Id::Agent(3));
        save(&mut ui, &format!("7-missing-{tone}"));
        ui.page = Page::General;
        ui.binding = Some(Slot::Bin);
        ui.cfg.muted = true;
        ui.cfg.ask_first = true;
        ui.cfg.run_freely = true;
        ui.focus = Some(Id::Edge);
        save(&mut ui, &format!("8-states-{tone}"));
    }
    save(&mut make(true, 1.5, false), "9-general-150");

    // Some stickers with a lot on them.
    let pen = Pen::new().expect("Direct2D");
    let list = |n: usize| Kind::List { title: "Models".into(), items: (1..=n).map(|i| format!("some-provider/model-{i}")).collect() };
    let run = Kind::Command { why: "List the models opencode can use".into(), command: "opencode models".into() };
    let long = Kind::Command {
        why: "Find the ten biggest files in Downloads".into(),
        command: "Get-ChildItem $HOME\\Downloads -Recurse -File | Sort-Object Length -Descending | Select-Object -First 10 Name, Length".into(),
    };
    let page = scene::recipe(1280, 720);
    let ring: Vec<V2> = (0..80).map(|i| v2(400.0, 300.0) + v2(180.0 * (i as f32 * 0.0785).cos(), 90.0 * (i as f32 * 0.0785).sin())).collect();
    let (shape, face, _) = crate::shape::cut(&page, &ring, 7.0).expect("a cutout");
    let cut = Cut { shape: Arc::new(shape), face: Arc::new(face) };
    for (name, kind) in [("5-list", list(6)), ("5-long-list", list(40)), ("6-command", run), ("6-long-command", long)] {
        let label = |s: &str| Button { label: s.into(), act: Do::Copy { text: s.into() } };
        let buttons = if name.starts_with('5') { vec![label("Copy list")] } else { vec![label("Run"), label("Copy")] };
        let widget = Widget { kind, buttons };
        let look = pen.look(&View { cut: &cut, widget: &widget, live: Live::None, now: 0.0, compact: false, pressed: None, toast: None, dots: (0, 1), trouble: None, talk: None, scale: 1.0, border: 7.0 });
        crate::film::save_png(&look.face, &std::path::Path::new(dir).join(format!("{name}.png")));
    }

    // A note under a wobbly cutout, on black, with a thin and a thick edge.
    let page = scene::page(900, 300, &[(170, 120, 26, 400, "Hand drawn lines are never straight")]);
    let page = Image { px: page.px.iter().map(|c| 255 - c).collect(), ..page };
    let ring: Vec<V2> = (0..120)
        .map(|i| i as f32 / 120.0 * std::f32::consts::TAU)
        .map(|a| v2(400.0 + 270.0 * a.cos(), 135.0 + 40.0 * a.sin() + 7.0 * (a * 7.0).sin()))
        .collect();
    for border in [2.0, 7.0, 14.0] {
        let (shape, face, _) = crate::shape::cut(&page, &ring, border).expect("a cutout");
        let cut = Cut { shape: Arc::new(shape), face: Arc::new(face) };
        let widget = Widget { kind: Kind::Note { text: "This label has to meet the line you drew, without gaps or steps.".into() }, buttons: vec![] };
        let t = Instant::now();
        let look = pen.look(&View { cut: &cut, widget: &widget, live: Live::None, now: 0.0, compact: false, pressed: None, toast: None, dots: (0, 1), trouble: None, talk: None, scale: 1.0, border });
        println!("note with a {border} px edge: {:.0} ms", t.elapsed().as_secs_f32() * 1000.0);
        let mut img = look.face;
        let k = img.w as f32 / look.shape.w as f32;
        for (i, px) in img.px.chunks_mut(4).enumerate() {
            let p = v2(((i % img.w) as f32 + 0.5) / k, ((i / img.w) as f32 + 0.5) / k) - look.shape.half();
            let d = look.shape.at(p);
            if d > border {
                px[..3].copy_from_slice(&[90, 90, 90]);
            } else if d > 0.0 {
                px[..3].copy_from_slice(&[255, 255, 255]);
            }
        }
        crate::film::save_png(&img, &std::path::Path::new(dir).join(format!("7-note-{border}.png")));
    }
    let mut ui = make(true, 1.0, false);
    let t = Instant::now();
    for _ in 0..50 {
        ui.draw();
    }
    println!("settings window: {:.1} ms a frame", t.elapsed().as_secs_f32() * 20.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_ui(setup: bool, scale: f32) -> Ui {
        let cfg = Config { reduced_motion: Some(false), ..Default::default() };
        let mut ui = Ui::new(HWND::default(), scale, cfg, setup, (Trigger::Key(0x29), Trigger::Key(1)));
        ui.there = [false; COUNT];
        ui.there[0] = true;
        ui
    }

    #[test]
    fn nothing_is_switched_on_before_start() {
        let mut ui = test_ui(true, 1.0);
        ui.choice = Brand::Antigravity;
        ui.press(Id::Agent(0));
        assert_eq!((ui.choice, ui.cfg.agent), (Brand::Off, None));
        // Not installed.
        ui.press(Id::Agent(1));
        assert_eq!((ui.choice, ui.cfg.agent), (Brand::Off, None));
    }

    #[test]
    fn every_page_fits() {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let mut ui = test_ui(true, scale);
            for page in [Page::General, Page::Providers, Page::Hello, Page::Try] {
                ui.page = page;
                let img = ui.draw().expect("a picture");
                assert_eq!((img.w, img.h), ((W * scale).round() as usize, (ui.tall * scale).round() as usize));
                assert!(ui.tall < TALLEST);
                assert!(ui.ctls.iter().all(|c| c.hi.x <= W - LEFT + 0.5 && c.hi.y < ui.tall), "{page:?}");
            }
        }
    }

    #[test]
    fn tab_goes_round_and_skips_what_isnt_installed() {
        let mut ui = test_ui(false, 1.0);
        ui.page = Page::Providers;
        ui.draw();
        assert!(!ui.ctls.iter().any(|c| c.id == Id::Agent(1)));
        ui.move_focus(1);
        let first = ui.focus;
        for _ in 0..ui.ctls.len() {
            ui.move_focus(1);
        }
        assert_eq!(ui.focus, first);
    }

    #[test]
    fn picking_a_model() {
        let mut ui = test_ui(false, 1.0);
        ui.page = Page::Providers;
        ui.shown = 1;
        ui.there[1] = true;
        let names = ["Lab / Big One", "Lab / Big Two", "Other / Small One"];
        Brand::Claude.learn(Ok(names.iter().map(|n| Model { id: n.to_lowercase().replace(" / ", "/").replace(' ', "-"), name: n.to_string() }).collect()));
        ui.open_picker();
        assert_eq!(ui.choices().len(), 4);
        ui.typed(|s| s.push_str("ONE big"));
        ui.draw();
        assert_eq!(ui.ctls.iter().filter(|c| matches!(c.id, Id::Line(_))).count(), 2);
        ui.press(Id::Line(0));
        assert!(ui.picker.is_none());
        assert_eq!(ui.cfg.own(Brand::Claude).model.as_deref(), Some("lab/big-one"));
        // One that isn't on the list.
        ui.open_picker();
        assert_eq!(ui.picker.as_ref().unwrap().at, 1, "starts on yours");
        ui.typed(|s| s.push_str(" secret-model "));
        assert_eq!(ui.choices(), [Choice::Typed("secret-model".into())]);
        ui.press(Id::Line(0));
        assert_eq!(ui.cfg.own(Brand::Claude).model.as_deref(), Some("secret-model"));
        // And back.
        ui.open_picker();
        ui.press(Id::Line(0));
        assert!(ui.cfg.providers.is_empty());
    }

    #[test]
    fn a_long_list_scrolls_and_stays_inside() {
        let mut ui = test_ui(false, 1.0);
        ui.page = Page::Providers;
        ui.shown = 4;
        ui.there[4] = true;
        ui.cfg.reduced_motion = Some(true);
        Brand::Muse.learn(Ok((0..100).map(|i| Model { id: format!("m{i}"), name: format!("M{i}") }).collect()));
        ui.open_picker();
        for (to, want) in [(0, 0), (100, 100), (500, 100), (3, 3)] {
            ui.point_at(to);
            ui.draw();
            ui.step_time();
            ui.draw();
            let c = ui.ctls.iter().find(|c| c.id == Id::Line(want)).expect("you can see it");
            assert!(c.hi.y - c.lo.y == LINE, "{c:?} is cut off");
            assert!(ui.ctls.iter().filter(|c| matches!(c.id, Id::Line(_))).all(|c| c.lo.y >= MODELS_TOP && c.hi.y <= MODELS_END));
        }
        ui.scroll(-1e6);
        assert_eq!(ui.picker.as_ref().unwrap().scroll, 0.0);
    }

    #[test]
    fn paths_lose_their_middle() {
        let wide = |s: &str| s.chars().count() as f32;
        let p = "C:\\Users\\someone\\AppData\\Local\\agy\\bin\\agy.exe";
        assert_eq!(short_path(p, wide, 100.0), p);
        assert_eq!(short_path(p, wide, 24.0), "C:\\…\\agy\\bin\\agy.exe");
        assert_eq!(short_path(p, wide, 3.0), "agy.exe");
    }

    #[test]
    fn less_motion_means_none() {
        let mut ui = test_ui(false, 1.0);
        ui.cfg.reduced_motion = Some(true);
        ui.draw();
        ui.step_time();
        ui.hover = Some(Id::Boot);
        ui.draw();
        assert!(!ui.step_time());
    }
}
