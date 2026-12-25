//! Decides what each key press and mouse event means, and whether other apps
//! still get to see it. No Windows calls in here, so all of it is testable.

use crate::config::Config;
use crate::math::*;
use crate::shape::Shape;
use crate::widget::Widget;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};

/// What you hold to start cutting.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Trigger {
    /// A physical key, so it stays in the same place on every keyboard layout.
    Key(u32),
    /// 3 = middle, 4 = back, 5 = forward.
    Mouse(u8),
}

/// The two keys you can choose.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Slot {
    Cut,
    Bin,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Cmd {
    Arm(bool),
    CutStart(V2),
    CutEnd,
    CutCancel,
    Move(V2),
    Grab(u32, V2),
    Release,
    /// Throw a sticker away.
    Bin(u32),
    /// Mouse wheel over a sticker: look at its next or previous guess.
    Flick(u32, i32),
    /// Scrolled over it: how far, and whole steps down.
    Scroll(u32, f32, i32),
    /// Make it bigger or smaller, by this many notches, around this point.
    Resize(u32, f32, V2),
    /// You typed something for a sticker.
    Say(u32, String),
    /// The agent answered: sticker, which question, what it said.
    Answer(u32, u32, Result<Vec<Widget>, String>),
    /// A printed button did its thing. Show this on it for a moment.
    Did(u32, usize, String),
    /// A command finished: sticker, which question it was for, what it printed.
    Ran(u32, u32, String, String),
    /// New settings, except the trigger.
    Set(Box<Config>),
    Bound(Slot, Trigger),
    Hide(bool),
    ScreenChanged,
    Clear,
    BringBack,
    Quit,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ev {
    Key { scan: u32, down: bool, mods: bool },
    Move(V2),
    /// 1 = left, 2 = right, 3 = middle, 4 = back, 5 = forward.
    Button { n: u8, down: bool, at: V2 },
    /// A finger on the touchpad, straight from the touchpad itself.
    Touch { down: bool, at: V2 },
    /// 1 = away from you, -1 = towards you.
    /// `raw` is the same before rounding, and `ctrl` means you're holding Ctrl.
    Wheel { by: i32, raw: f32, ctrl: bool, at: V2 },
}

/// Events we swallowed but want other apps to get after all.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Replay {
    Key(u32, bool),
    Click(u8),
}

#[derive(Default, Debug, PartialEq)]
pub struct Out {
    pub swallow: bool,
    pub cmds: Vec<Cmd>,
    pub replay: Vec<Replay>,
}

/// Where the stickers are right now, shared with the render thread.
#[derive(Clone)]
pub struct Spot {
    pub id: u32,
    pub pos: V2,
    pub angle: f32,
    pub shape: Arc<Shape>,
    /// How big it is. 1 is the size it was cut at.
    pub zoom: f32,
    /// Has other guesses to look at.
    pub flicks: bool,
}
pub type Spots = Arc<Mutex<Vec<Spot>>>;

#[derive(PartialEq, Debug)]
enum Mode {
    Idle,
    /// Trigger is down. `used` once it cut something, so it won't type.
    Armed { used: bool },
    Cutting,
    Dragging,
    /// Waiting for the user to pick a new key.
    Binding(Slot),
}

pub struct Router {
    pub trigger: Trigger,
    /// Throws away the sticker you're holding or pointing at.
    pub bin: Trigger,
    pub hidden: bool,
    mode: Mode,
    armed_at: V2,
    armed_ms: u64,
    held: bool,
    eat_up: [bool; 6],
    eat_key_up: Option<u32>,
    spots: Spots,
    /// Where the mouse is, and the sticker it's dragging.
    at: V2,
    drag: u32,
    touched_ms: u64,
    touched_at: V2,
    tapped_ms: Option<u64>,
    /// A finger is drawing, not a mouse button.
    by_touch: bool,
}

const ESC: u32 = 0x01;
/// Holding the key longer than this means you changed your mind, not a tap.
const TAP_MS: u64 = 350;
/// The longest a touch can last to be a tap, and the longest wait between a tap
/// and the touch that draws.
const TOUCH_MS: u64 = 300;

impl Router {
    pub fn new(trigger: Trigger, bin: Trigger, spots: Spots) -> Self {
        Router {
            trigger,
            bin,
            hidden: false,
            mode: Mode::Idle,
            armed_at: v2(0.0, 0.0),
            armed_ms: 0,
            held: false,
            eat_up: [false; 6],
            eat_key_up: None,
            spots,
            at: v2(0.0, 0.0),
            drag: 0,
            touched_ms: 0,
            touched_at: v2(0.0, 0.0),
            tapped_ms: None,
            by_touch: false,
        }
    }

    pub fn binding(&self) -> bool {
        matches!(self.mode, Mode::Binding(_))
    }

    pub fn stop_binding(&mut self) {
        if self.binding() {
            self.mode = Mode::Idle;
        }
    }

    pub fn bind_next(&mut self, slot: Slot) {
        self.mode = Mode::Binding(slot);
    }

    /// Where the pointer is, if it's over a sticker and you aren't busy.
    pub fn over(&self) -> Option<V2> {
        (self.mode == Mode::Idle && !self.hidden && self.under(self.at).is_some()).then_some(self.at)
    }

    fn under(&self, at: V2) -> Option<u32> {
        if self.hidden {
            return None;
        }
        let spots = self.spots.lock().unwrap();
        spots.iter().rev().find(|s| s.shape.hit((at - s.pos).rot(-s.angle) * (1.0 / s.zoom))).map(|s| s.id)
    }

    fn bind(&mut self, slot: Slot, to: Trigger, out: &mut Out) {
        self.mode = Mode::Idle;
        // One key can't do both.
        let (mine, other) = match slot {
            Slot::Cut => (&mut self.trigger, self.bin),
            Slot::Bin => (&mut self.bin, self.trigger),
        };
        if to != other {
            *mine = to;
        }
        out.cmds.push(Cmd::Bound(slot, *mine));
    }

    /// The bin key went down. False if there's nothing here to throw away.
    fn bin_it(&mut self, out: &mut Out) -> bool {
        let id = match self.mode {
            Mode::Dragging => Some(self.drag),
            Mode::Idle => self.under(self.at),
            _ => None,
        };
        let Some(id) = id else { return false };
        if self.mode == Mode::Dragging {
            self.mode = if self.held { Mode::Armed { used: true } } else { Mode::Idle };
        }
        out.swallow = true;
        out.cmds.push(Cmd::Bin(id));
        true
    }

    /// Windows ignores taps while you hold a key down, because you seem to be
    /// typing. So tap-and-drag is worked out here, while the cut key is held.
    fn touch(&mut self, down: bool, at: V2, now: u64, out: &mut Out) {
        if down {
            self.touched_ms = now;
            self.touched_at = at;
            let tapped = self.tapped_ms.take().is_some_and(|t| now.saturating_sub(t) < TOUCH_MS);
            if !tapped || !matches!(self.trigger, Trigger::Key(_)) {
                return;
            }
            if let Mode::Armed { .. } = self.mode {
                self.mode = Mode::Cutting;
                self.by_touch = true;
                out.cmds.push(Cmd::CutStart(at));
            } else if self.mode == Mode::Cutting {
                self.by_touch = true;
            }
        } else if self.by_touch {
            self.by_touch = false;
            if self.mode == Mode::Cutting {
                self.mode = if self.held { Mode::Armed { used: true } } else { Mode::Idle };
                out.cmds.push(Cmd::CutEnd);
            }
        } else if now.saturating_sub(self.touched_ms) < TOUCH_MS && (at - self.touched_at).len() < 8.0 {
            self.tapped_ms = Some(now);
        }
    }

    pub fn handle(&mut self, ev: Ev, now_ms: u64) -> Out {
        let mut out = Out::default();
        if let Ev::Move(p) | Ev::Button { at: p, .. } | Ev::Touch { at: p, .. } = ev {
            self.at = p;
        }
        match ev {
            Ev::Key { scan, down, mods } => self.key(scan, down, mods, now_ms, &mut out),
            Ev::Move(p) => match self.mode {
                Mode::Armed { used: false } if matches!(self.trigger, Trigger::Mouse(_)) => {
                    if (p - self.armed_at).len() > 6.0 {
                        self.mode = Mode::Cutting;
                        out.cmds.extend([Cmd::CutStart(self.armed_at), Cmd::Move(p)]);
                    }
                }
                Mode::Armed { .. } | Mode::Cutting | Mode::Dragging => out.cmds.push(Cmd::Move(p)),
                _ => {}
            },
            // Like zooming a page.
            Ev::Wheel { raw, ctrl: true, at, .. } if self.mode == Mode::Idle => {
                if let Some(id) = self.under(at) {
                    out.swallow = true;
                    out.cmds.push(Cmd::Resize(id, raw, at));
                }
            }
            // It's already in your hand, so there's nothing else to scroll.
            Ev::Wheel { raw, at, .. } if self.mode == Mode::Dragging => {
                out.swallow = true;
                out.cmds.push(Cmd::Resize(self.drag, raw, at));
            }
            Ev::Wheel { by, raw, at, .. } => {
                // Stickers with nothing to scroll or flick through let the page scroll.
                let mine = |id: &u32| self.spots.lock().unwrap().iter().any(|s| s.id == *id && s.flicks);
                match self.mode {
                    Mode::Idle => {
                        if let Some(id) = self.under(at).filter(mine) {
                            out.swallow = true;
                            out.cmds.push(Cmd::Scroll(id, raw, -by));
                        }
                    }
                    // Scrolling would move the page out from under the frozen one.
                    Mode::Cutting | Mode::Armed { .. } => out.swallow = true,
                    _ => {}
                }
            }
            Ev::Button { n, down, at } => self.button(n, down, at, now_ms, &mut out),
            Ev::Touch { down, at } => self.touch(down, at, now_ms, &mut out),
        }
        out
    }

    fn key(&mut self, scan: u32, down: bool, mods: bool, now: u64, out: &mut Out) {
        if let Mode::Binding(slot) = self.mode {
            out.swallow = true;
            if down {
                self.eat_key_up = Some(scan);
                self.mode = Mode::Idle;
                // Esc backs out, but it's a fine key for the bin.
                if scan != ESC || slot == Slot::Bin {
                    self.bind(slot, Trigger::Key(scan), out);
                }
            }
            return;
        }
        if self.eat_key_up == Some(scan) {
            // Its repeats are ours too, until it's let go.
            if !down {
                self.eat_key_up = None;
            }
            out.swallow = true;
            return;
        }
        if down && !mods && self.bin == Trigger::Key(scan) && self.bin_it(out) {
            self.eat_key_up = Some(scan);
            return;
        }
        if self.trigger == Trigger::Key(scan) {
            match (down, self.held) {
                // Key repeat while held.
                (true, true) => out.swallow = true,
                (true, false) => {
                    // Ctrl+key, Shift+key and friends belong to other apps.
                    if self.mode == Mode::Idle && !mods && !self.hidden {
                        self.held = true;
                        self.armed_ms = now;
                        self.mode = Mode::Armed { used: false };
                        out.swallow = true;
                        out.cmds.push(Cmd::Arm(true));
                    }
                }
                (false, true) => {
                    self.held = false;
                    out.swallow = true;
                    if let Mode::Armed { used } = self.mode {
                        self.mode = Mode::Idle;
                        if !used && now.saturating_sub(self.armed_ms) < TAP_MS {
                            // Just a tap: type the character it normally types.
                            out.replay.extend([Replay::Key(scan, true), Replay::Key(scan, false)]);
                        }
                    }
                    // Mid-cut or mid-drag, the mouse button decides when to stop.
                    out.cmds.push(Cmd::Arm(false));
                }
                (false, false) => {}
            }
            return;
        }
        if !down {
            return;
        }
        if scan == ESC && self.mode == Mode::Cutting {
            self.mode = if self.held { Mode::Armed { used: true } } else { Mode::Idle };
            out.swallow = true;
            self.eat_key_up = Some(ESC);
            self.by_touch = false;
            out.cmds.push(Cmd::CutCancel);
        } else if self.held && self.mode == (Mode::Armed { used: false }) {
            // Fast typing: the next key came before the trigger was let go.
            // Send both again, in the order they were pressed.
            self.mode = Mode::Armed { used: true };
            out.swallow = true;
            out.replay.extend([
                Replay::Key(self.key_scan(), true),
                Replay::Key(self.key_scan(), false),
                Replay::Key(scan, true),
            ]);
            out.cmds.push(Cmd::Arm(false));
        }
    }

    fn key_scan(&self) -> u32 {
        match self.trigger {
            Trigger::Key(s) => s,
            Trigger::Mouse(_) => 0,
        }
    }

    fn button(&mut self, n: u8, down: bool, at: V2, now: u64, out: &mut Out) {
        let slot = n as usize;
        if let (Mode::Binding(what), true) = (&self.mode, down && n >= 3) {
            self.bind(*what, Trigger::Mouse(n), out);
            self.eat_up[slot] = true;
            out.swallow = true;
            return;
        }
        if !down {
            out.swallow = std::mem::take(&mut self.eat_up[slot]);
            let is_trigger = self.trigger == Trigger::Mouse(n);
            match self.mode {
                // The end of the tap that started this. The finger decides.
                Mode::Cutting if self.by_touch => {}
                Mode::Cutting if n == 1 || is_trigger => {
                    self.mode = if self.held { Mode::Armed { used: true } } else { Mode::Idle };
                    out.cmds.push(Cmd::CutEnd);
                    if is_trigger {
                        out.cmds.push(Cmd::Arm(false));
                    }
                }
                Mode::Dragging if n == 1 => {
                    self.mode = if self.held { Mode::Armed { used: true } } else { Mode::Idle };
                    out.cmds.push(Cmd::Release);
                }
                Mode::Armed { .. } if is_trigger => {
                    self.mode = Mode::Idle;
                    out.cmds.push(Cmd::Arm(false));
                    if now.saturating_sub(self.armed_ms) < TAP_MS {
                        out.replay.push(Replay::Click(n));
                    }
                }
                _ => {}
            }
            return;
        }

        if self.bin == Trigger::Mouse(n) && self.bin_it(out) {
            self.eat_up[slot] = true;
            return;
        }
        if self.trigger == Trigger::Mouse(n) && self.mode == Mode::Idle && !self.hidden {
            self.mode = Mode::Armed { used: false };
            self.armed_at = at;
            self.armed_ms = now;
            self.eat_up[slot] = true;
            out.swallow = true;
            out.cmds.push(Cmd::Arm(true));
            return;
        }
        match (n, &self.mode) {
            (1, Mode::Armed { .. }) => {
                self.mode = Mode::Cutting;
                self.eat_up[1] = true;
                out.swallow = true;
                out.cmds.push(Cmd::CutStart(at));
            }
            (1, Mode::Idle) => {
                if let Some(id) = self.under(at) {
                    self.mode = Mode::Dragging;
                    self.drag = id;
                    self.eat_up[1] = true;
                    out.swallow = true;
                    out.cmds.push(Cmd::Grab(id, at));
                }
            }
            (2, Mode::Idle) => {
                if let Some(id) = self.under(at) {
                    self.eat_up[2] = true;
                    out.swallow = true;
                    out.cmds.push(Cmd::Bin(id));
                }
            }
            // Other buttons do nothing while your hands are full.
            (_, Mode::Cutting | Mode::Dragging) => {
                self.eat_up[slot] = true;
                out.swallow = true;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const T: u32 = 0x29;

    fn router() -> Router {
        Router::new(Trigger::Key(T), Trigger::Key(ESC), Default::default())
    }
    fn with_sticker() -> Router {
        let img = crate::shape::Image { w: 300, h: 300, px: vec![0; 300 * 300 * 4] };
        let path: Vec<V2> = (0..60).map(|i| v2(150.0, 150.0) + v2(50.0, 0.0).rot(i as f32 * 0.1047)).collect();
        let (shape, _, pos) = crate::shape::cut(&img, &path, 8.0).unwrap();
        let spot = Spot { id: 7, pos, angle: 0.0, shape: Arc::new(shape), zoom: 1.0, flicks: true };
        Router::new(Trigger::Key(T), Trigger::Key(ESC), Arc::new(Mutex::new(vec![spot])))
    }
    fn key(scan: u32, down: bool) -> Ev {
        Ev::Key { scan, down, mods: false }
    }
    fn btn(n: u8, down: bool, x: f32, y: f32) -> Ev {
        Ev::Button { n, down, at: v2(x, y) }
    }

    #[test]
    fn tapping_the_key_still_types_it() {
        let mut r = router();
        assert!(r.handle(key(T, true), 0).swallow);
        let up = r.handle(key(T, false), 80);
        assert!(up.swallow);
        assert_eq!(up.replay, [Replay::Key(T, true), Replay::Key(T, false)]);
    }

    #[test]
    fn holding_without_cutting_types_nothing() {
        let mut r = router();
        r.handle(key(T, true), 0);
        assert!(r.handle(key(T, false), 900).replay.is_empty());
    }

    #[test]
    fn fast_typing_keeps_its_order() {
        let mut r = router();
        r.handle(key(T, true), 0);
        let a = r.handle(key(0x1E, true), 40);
        assert!(a.swallow);
        assert_eq!(a.replay, [Replay::Key(T, true), Replay::Key(T, false), Replay::Key(0x1E, true)]);
        assert!(!r.handle(key(0x1E, false), 60).swallow);
        assert!(r.handle(key(T, false), 80).replay.is_empty());
    }

    #[test]
    fn shortcuts_pass_through() {
        let mut r = router();
        assert_eq!(r.handle(Ev::Key { scan: T, down: true, mods: true }, 0), Out::default());
        assert_eq!(r.handle(key(T, false), 10), Out::default());
    }

    #[test]
    fn cut_then_let_go_of_key_first() {
        let mut r = router();
        r.handle(key(T, true), 0);
        assert_eq!(r.handle(btn(1, true, 5.0, 5.0), 10).cmds, [Cmd::CutStart(v2(5.0, 5.0))]);
        assert_eq!(r.handle(key(T, false), 20).cmds, [Cmd::Arm(false)]);
        assert_eq!(r.handle(Ev::Move(v2(9.0, 9.0)), 30).cmds, [Cmd::Move(v2(9.0, 9.0))]);
        let up = r.handle(btn(1, false, 9.0, 9.0), 40);
        assert!(up.swallow);
        assert_eq!(up.cmds, [Cmd::CutEnd]);
        assert_eq!(r.mode, Mode::Idle);
    }

    #[test]
    fn escape_cancels_and_its_release_is_ours() {
        let mut r = router();
        r.handle(key(T, true), 0);
        r.handle(btn(1, true, 5.0, 5.0), 10);
        assert_eq!(r.handle(key(ESC, true), 20).cmds, [Cmd::CutCancel]);
        assert!(r.handle(key(ESC, false), 25).swallow);
        assert!(r.handle(btn(1, false, 5.0, 5.0), 30).swallow);
        assert!(r.handle(key(T, false), 900).replay.is_empty());
        assert!(!r.handle(key(ESC, true), 950).swallow);
    }

    #[test]
    fn clicks_only_land_on_stickers() {
        let mut r = with_sticker();
        assert_eq!(r.handle(btn(1, true, 10.0, 10.0), 0), Out::default());
        assert!(!r.handle(btn(1, false, 10.0, 10.0), 0).swallow);
        assert_eq!(r.handle(btn(1, true, 150.0, 150.0), 0).cmds, [Cmd::Grab(7, v2(150.0, 150.0))]);
        assert_eq!(r.handle(btn(1, false, 200.0, 150.0), 0).cmds, [Cmd::Release]);
        assert_eq!(r.handle(btn(2, true, 150.0, 150.0), 0).cmds, [Cmd::Bin(7)]);
        r.hidden = true;
        assert!(!r.handle(btn(1, true, 150.0, 150.0), 0).swallow);
    }

    #[test]
    fn the_wheel_belongs_to_the_page_unless_theres_something_to_flick() {
        let mut r = with_sticker();
        let wheel = |x| Ev::Wheel { by: -1, raw: -1.0, ctrl: false, at: v2(x, 150.0) };
        assert_eq!(r.handle(wheel(10.0), 0), Out::default());
        assert_eq!(r.handle(wheel(150.0), 0).cmds, [Cmd::Scroll(7, -1.0, 1)]);
        r.spots.lock().unwrap()[0].flicks = false;
        assert_eq!(r.handle(wheel(150.0), 0), Out::default());
        // With Ctrl it resizes, in steps as small as a touchpad's.
        let zoom = |x| Ev::Wheel { by: 0, raw: -0.1, ctrl: true, at: v2(x, 150.0) };
        assert_eq!(r.handle(zoom(10.0), 0), Out::default());
        let o = r.handle(zoom(150.0), 0);
        assert!(o.swallow && o.cmds == [Cmd::Resize(7, -0.1, v2(150.0, 150.0))]);
    }

    #[test]
    fn side_button_cuts_by_itself_and_still_clicks() {
        let mut r = Router::new(Trigger::Mouse(4), Trigger::Key(ESC), Default::default());
        r.handle(btn(4, true, 0.0, 0.0), 0);
        assert_eq!(r.handle(btn(4, false, 0.0, 0.0), 50).replay, [Replay::Click(4)]);
        r.handle(btn(4, true, 0.0, 0.0), 100);
        let mv = r.handle(Ev::Move(v2(20.0, 0.0)), 110);
        assert_eq!(mv.cmds[0], Cmd::CutStart(v2(0.0, 0.0)));
        assert_eq!(r.handle(btn(4, false, 20.0, 0.0), 900).cmds, [Cmd::CutEnd, Cmd::Arm(false)]);
    }

    #[test]
    fn rebinding() {
        let mut r = router();
        r.bind_next(Slot::Cut);
        assert_eq!(r.handle(key(0x3A, true), 0).cmds, [Cmd::Bound(Slot::Cut, Trigger::Key(0x3A))]);
        assert!(r.handle(key(0x3A, false), 5).swallow);
        assert_eq!(r.handle(key(0x3A, true), 10).cmds, [Cmd::Arm(true)]);
    }

    #[test]
    fn esc_bins_only_what_you_point_at() {
        let mut r = with_sticker();
        r.handle(Ev::Move(v2(10.0, 10.0)), 0);
        assert_eq!(r.handle(key(ESC, true), 0), Out::default());
        assert!(!r.handle(key(ESC, false), 0).swallow);
        r.handle(Ev::Move(v2(150.0, 150.0)), 0);
        assert_eq!(r.handle(key(ESC, true), 0).cmds, [Cmd::Bin(7)]);
        // Holding it down doesn't leak into the app below.
        r.spots.lock().unwrap().clear();
        assert_eq!(r.handle(key(ESC, true), 0), Out { swallow: true, ..Out::default() });
        assert!(r.handle(key(ESC, false), 0).swallow);
        assert!(!r.handle(key(ESC, true), 0).swallow);
    }

    #[test]
    fn esc_bins_what_you_hold() {
        let mut r = with_sticker();
        r.handle(btn(1, true, 150.0, 150.0), 0);
        assert_eq!(r.handle(key(ESC, true), 0).cmds, [Cmd::Bin(7)]);
        let up = r.handle(btn(1, false, 150.0, 150.0), 0);
        assert!(up.swallow && up.cmds.is_empty());
    }

    #[test]
    fn one_key_cant_do_both() {
        let mut r = router();
        r.bind_next(Slot::Bin);
        assert_eq!(r.handle(key(T, true), 0).cmds, [Cmd::Bound(Slot::Bin, Trigger::Key(ESC))]);
        r.handle(key(T, false), 0);
        r.bind_next(Slot::Bin);
        assert_eq!(r.handle(key(0x53, true), 0).cmds, [Cmd::Bound(Slot::Bin, Trigger::Key(0x53))]);
    }

    #[test]
    fn tap_and_drag_on_a_touchpad() {
        let at = v2(5.0, 5.0);
        let touch = |down| Ev::Touch { down, at };
        // With and without Windows sending the clicks as well.
        for clicks in [false, true] {
            let mut r = router();
            r.handle(key(T, true), 0);
            assert!(r.handle(touch(true), 1000).cmds.is_empty());
            assert!(r.handle(touch(false), 1080).cmds.is_empty());
            assert_eq!(r.handle(touch(true), 1200).cmds, [Cmd::CutStart(at)]);
            if clicks {
                assert_eq!(r.handle(btn(1, true, 5.0, 5.0), 1210), Out { swallow: true, ..Out::default() });
                assert_eq!(r.handle(btn(1, false, 5.0, 5.0), 1220), Out { swallow: true, ..Out::default() });
            }
            assert_eq!(r.handle(Ev::Move(v2(9.0, 9.0)), 1300).cmds.len(), 1);
            assert_eq!(r.handle(touch(false), 2500).cmds, [Cmd::CutEnd]);
            assert_eq!(r.mode, Mode::Armed { used: true });
        }
        // Moving the pointer around first draws nothing.
        let mut r = router();
        r.handle(key(T, true), 0);
        for (down, t) in [(true, 100), (false, 900), (true, 1000), (false, 1700)] {
            assert!(r.handle(touch(down), t).cmds.is_empty());
        }
    }
}
