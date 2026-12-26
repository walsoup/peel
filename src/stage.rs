//! Everything on screen, and what each command does to it. Knows nothing about
//! windows, so the live app and the test renderer both run exactly this.

use crate::act::risky;
use crate::agent::{Ask, Context, Line};
use crate::face::{Act, Cut, Hot, Pen, View};
use crate::gfx::{Marks, Page};
use crate::input::{Cmd, Spot};
use crate::math::*;
use crate::shape::{self, Image};
use crate::sim::{Fx, Phase, Sticker, World};
use crate::widget::{Button, clock, days, Do, Kind, Live, Widget};
use std::collections::HashMap;
use std::sync::Arc;

/// What happens right after you cut something out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    /// The agent guesses what you want.
    Guess,
    /// It asks you first.
    AskFirst,
    /// No agent, just stickers.
    Off,
}

/// Things the stage wants done that it can't do itself.
pub enum Wish {
    Ask(Ask),
    /// Nobody needs an answer for this one any more.
    Drop(u32),
    /// You pressed a printed button.
    Do { id: u32, button: usize, act: Do },
    /// You pressed Run, or let it run them without asking.
    Run { id: u32, turn: u32, command: String },
    /// Open the text box for a sticker that covers this area.
    Type { id: u32, lo: V2, hi: V2, last: Option<String> },
    StopTyping,
    Tell(String),
}

/// Everything about a sticker that isn't physics.
#[derive(Clone)]
struct Item {
    cut: Cut,
    context: Arc<Context>,
    /// Where the sticker's centre is, measured from the cutout's.
    base: V2,
    options: Vec<Widget>,
    lives: Vec<Live>,
    pick: usize,
    words: Vec<String>,
    /// Everything said about it so far, except the last answer.
    talk: Vec<Line>,
    /// The last answer, if it isn't what's on the sticker.
    said: Option<String>,
    /// It hasn't answered yet.
    waiting: bool,
    /// How far up you've scrolled in it, where that's easing to, and the most there is.
    back: f32,
    goal: f32,
    room: f32,
    /// You scrolled up to it from something that isn't a note.
    open: bool,
    turn: u32,
    ran: Option<(String, String)>,
    /// How many commands have run by themselves since you last said something.
    alone: u32,
    /// What's being looked up on the web for it.
    looking: Option<String>,
    trouble: Option<String>,
    hot: Vec<Hot>,
    /// What the clock on it says now.
    says: String,
    pressed: Option<usize>,
    toast: Option<(usize, String, f64)>,
    /// The sticker it's stuck on, and where.
    on: Option<(u32, V2)>,
    next_ring: f64,
}

impl Item {
    fn widget(&self) -> &Widget {
        &self.options[self.pick]
    }
    fn live(&self) -> Live {
        self.lives[self.pick]
    }
    fn is_clock(&self) -> bool {
        matches!(self.widget().kind, Kind::Timer { .. } | Kind::Countdown { .. })
    }
    /// The conversation, to read. Empty until you've said something, since until
    /// then all there is to read is on the sticker.
    fn read(&self) -> Vec<Line> {
        let mut talk = self.talk.clone();
        if !talk.is_empty() {
            talk.push(self.reply().unwrap_or(Line::new(false, "Thinking…")));
        }
        talk
    }
    /// Is the conversation what's on the label now? A note is the end of it.
    fn talks(&self) -> bool {
        let note = matches!(self.widget().kind, Kind::Note { .. } | Kind::Lookup { .. }) || self.trouble.is_some() || (self.waiting && *self.widget() == Widget::plain());
        !self.talk.is_empty() && self.pick == 0 && self.on.is_none() && (note || self.open)
    }
    /// The last answer, in words.
    fn reply(&self) -> Option<Line> {
        let mut links = vec![];
        let text = match (&self.said, &self.trouble) {
            _ if self.waiting => return None,
            (Some(s), _) | (_, Some(s)) => s.clone(),
            // Nobody asked for anything, and nothing came.
            _ if self.talk.is_empty() && *self.widget() == Widget::plain() => return None,
            _ => {
                links = self.widget().links();
                self.widget().in_words()
            }
        };
        Some(Line { you: false, text, links })
    }
    #[cfg(test)]
    fn ringing(&self) -> bool {
        matches!(self.live(), Live::Done { quiet: false, .. })
    }
    fn reading(&self, now: f64) -> String {
        let left = self.live().left(now);
        match self.widget().kind {
            Kind::Timer { .. } => clock(left),
            Kind::Countdown { .. } => {
                let (a, b) = days(left);
                a + &b
            }
            _ => String::new(),
        }
    }
    /// Seconds until it needs drawing again.
    fn next_change(&self, now: f64) -> f64 {
        let tick = match self.live() {
            Live::Running { end } => {
                let left = (end - now).max(0.0);
                let step = if matches!(self.widget().kind, Kind::Countdown { .. }) && left > 3601.0 { 60.0 } else { 1.0 };
                left % step + 0.03
            }
            Live::Done { quiet: false, .. } => self.next_ring - now,
            _ => f64::MAX,
        };
        self.toast.as_ref().map_or(tick, |(_, _, until)| tick.min(until - now)).max(0.005)
    }
}

/// The button is down on a sticker, but you haven't moved yet. It could still
/// turn out to be a click.
struct Press {
    id: u32,
    at: V2,
    age: f32,
}

pub struct Stage {
    pub world: World,
    pub stickers: Vec<Sticker>,
    pub origin: V2,
    pub size: V2,
    pub border: f32,
    pub scale: f32,
    pub armed: bool,
    pub mode: Mode,
    /// Run what the agent suggests without a press, unless it looks risky.
    pub freely: bool,
    /// Seconds since 1970. Set it before anything else happens.
    pub now: f64,
    items: HashMap<u32, Item>,
    pen: Pen,
    glow: f32,
    cursor: V2,
    /// The line being drawn, in screenshot coordinates.
    cut: Option<Vec<V2>>,
    /// The screen as it was when you pressed the key. Shown frozen, and cut from.
    pub page: Option<Arc<Image>>,
    /// Where the key was pressed and how long ago, for the ripple.
    wave: (V2, f32),
    /// The finished line fading out, and its age.
    fade: Option<(Vec<V2>, f32)>,
    clock: f32,
    press: Option<Press>,
    held: Option<u32>,
    binned: Option<(Sticker, Item)>,
    next_id: u32,
    pub fx: Vec<Fx>,
    pub wishes: Vec<Wish>,
}

/// Seconds the line takes to become the sticker's edge.
const FADE: f32 = 0.2;
const MAX_STICKERS: usize = 60;
/// This many commands in a row may run by themselves.
const ALONE: u32 = 3;
/// Rings this many times, then waits quietly.
const RINGS: f64 = 30.0;
const RING_EVERY: f64 = 1.7;

impl Stage {
    pub fn new(origin: V2, size: V2, world: World, border: f32, scale: f32) -> Stage {
        Stage {
            world,
            stickers: vec![],
            origin,
            size,
            border: border * scale,
            scale,
            armed: false,
            mode: Mode::Off,
            freely: false,
            now: 0.0,
            items: HashMap::new(),
            pen: Pen::new().expect("Direct2D comes with Windows"),
            glow: 0.0,
            cursor: V2::default(),
            cut: None,
            page: None,
            wave: (V2::default(), 9.0),
            fade: None,
            clock: 0.0,
            press: None,
            held: None,
            binned: None,
            next_id: 1,
            fx: vec![],
            wishes: vec![],
        }
    }

    /// `shoot` takes a screenshot of the whole desktop.
    pub fn command(&mut self, cmd: Cmd, shoot: &mut dyn FnMut() -> Option<Image>) {
        match cmd {
            Cmd::Arm(on) => {
                self.armed = on;
                if on {
                    self.page = shoot().map(Arc::new);
                    self.wave = (self.cursor, 0.0);
                }
            }
            Cmd::CutStart(p) => {
                self.cursor = p;
                if self.page.is_none() {
                    self.page = shoot().map(Arc::new);
                }
                if self.page.is_some() {
                    self.cut = Some(vec![p - self.origin]);
                }
            }
            Cmd::Move(p) => {
                self.cursor = p;
                if self.press.as_ref().is_some_and(|d| (d.at - p).len() > 4.0 * self.scale) {
                    self.pick_up();
                }
                if let Some(id) = self.held {
                    self.with(id, |s| s.drag(p));
                } else if let Some(path) = &mut self.cut {
                    let q = p - self.origin;
                    if (*path.last().unwrap() - q).len() >= 1.5 {
                        path.push(q);
                    }
                }
            }
            Cmd::CutEnd => self.finish_cut(),
            Cmd::CutCancel => {
                self.cut = None;
                self.press = None;
                self.let_go();
            }
            Cmd::Grab(id, at) => self.press_down(id, at),
            Cmd::Release => match self.press.take() {
                Some(d) => self.click(d),
                None => self.let_go(),
            },
            Cmd::Flick(id, by) => self.flick(id, by),
            Cmd::Scroll(id, by, steps) => self.scroll(id, by, steps),
            Cmd::Resize(id, by, at) => {
                // What's stuck on a sticker changes size with it.
                let id = self.items.get(&id).and_then(|i| i.on).map_or(id, |(parent, _)| parent);
                self.with(id, |s| s.resize(by, at));
            }
            Cmd::Say(id, words) => {
                if let Some(i) = self.items.get_mut(&id) {
                    i.talk.extend(i.reply());
                    i.talk.push(Line::new(true, words.clone()));
                    i.words.push(words);
                    i.ran = None;
                    i.alone = 0;
                    self.ask(id);
                }
            }
            Cmd::Answer(id, turn, result) => {
                self.answer(id, turn, result);
            }
            Cmd::Ran(id, turn, command, output) => {
                if let Some(i) = self.items.get_mut(&id).filter(|i| i.turn == turn) {
                    i.talk.push(Line::new(false, format!("Ran {command}")));
                    i.ran = Some((command, output));
                    self.ask(id);
                }
            }
            Cmd::Did(id, button, text) => {
                let until = self.now + 1.6;
                if let Some(i) = self.items.get_mut(&id) {
                    i.toast = Some((button, text, until));
                    self.redraw(id, false);
                }
            }
            Cmd::Bin(id) => {
                self.keep(id);
                self.held = self.held.filter(|h| *h != id);
                self.press = self.press.take().filter(|p| p.id != id);
                self.with(id, |s| {
                    s.mounted = false;
                    s.bin();
                });
                if let Some(i) = self.items.get_mut(&id) {
                    i.on = None;
                }
                self.fx.push(Fx::Bin);
                self.wishes.push(Wish::StopTyping);
            }
            Cmd::Clear => {
                for s in &mut self.stickers {
                    s.mounted = false;
                    s.bin();
                }
                self.items.values_mut().for_each(|i| i.on = None);
                if !self.stickers.is_empty() {
                    self.fx.push(Fx::Bin);
                }
                self.wishes.push(Wish::StopTyping);
            }
            Cmd::BringBack => {
                if let Some((mut s, item)) = self.binned.take() {
                    self.next_id += 1;
                    s.id = self.next_id;
                    // Come back lying flat, wherever it was last seen.
                    let lo = self.origin + v2(80.0, 80.0);
                    let hi = self.origin + self.size - v2(80.0, 80.0);
                    s.pos = v2(s.pos.x.clamp(lo.x, hi.x), s.pos.y.clamp(lo.y, hi.y));
                    let id = s.id;
                    self.stickers.push(s);
                    self.items.insert(id, item);
                    self.redraw(id, true);
                    self.fx.push(Fx::Stick(0.6));
                }
            }
            _ => {}
        }
    }

    fn with(&mut self, id: u32, f: impl FnOnce(&mut Sticker)) {
        if let Some(s) = self.stickers.iter_mut().find(|s| s.id == id) {
            f(s);
        }
    }

    fn sticker(&self, id: u32) -> Option<&Sticker> {
        self.stickers.iter().find(|s| s.id == id)
    }

    /// Remember a flat copy, in case binning it was a mistake.
    fn keep(&mut self, id: u32) {
        let (Some(s), Some(i)) = (self.sticker(id), self.items.get(&id)) else { return };
        let (mut s, mut i) = (s.clone(), i.clone());
        s.unroll();
        s.unmount();
        s.busy = false;
        i.on = None;
        i.pressed = None;
        self.binned = Some((s, i));
    }

    // ---- Hands ----

    fn press_down(&mut self, id: u32, at: V2) {
        let Some(s) = self.sticker(id).filter(|s| s.phase != Phase::Tossed) else { return };
        let p = s.to_local(at);
        let still = s.phase == Phase::Stuck;
        self.cursor = at;
        self.press = Some(Press { id, at, age: 0.0 });
        let Some(i) = self.items.get_mut(&id) else { return };
        let on = |h: &Hot| p.x >= h.lo.x && p.y >= h.lo.y && p.x < h.hi.x && p.y < h.hi.y;
        i.pressed = i.hot.iter().position(on);
        if i.pressed.is_some() {
            self.fx.push(Fx::Press);
            self.redraw(id, false);
        } else if still {
            // It answers your finger before you've even moved.
            self.with(id, |s| s.hop(0.25));
        }
    }

    /// It wasn't a click: this is a drag.
    fn pick_up(&mut self) {
        let Some(Press { id, at, .. }) = self.press.take() else { return };
        if let Some(i) = self.items.get_mut(&id) {
            if i.pressed.take().is_some() {
                self.redraw(id, false);
            }
        }
        self.detach(id);
        // It comes to the front, with everything that's stuck on it.
        let on_it = |s: &Sticker| s.id == id || self.items.get(&s.id).is_some_and(|i| i.on.is_some_and(|(p, _)| p == id));
        let (mut front, back): (Vec<_>, Vec<_>) = std::mem::take(&mut self.stickers).into_iter().partition(on_it);
        front.sort_by_key(|s| s.id != id);
        self.stickers = back;
        self.stickers.extend(front);
        self.held = Some(id);
        let cursor = self.cursor;
        self.with(id, |s| {
            s.grab(at);
            s.drag(cursor);
        });
        self.wishes.push(Wish::StopTyping);
    }

    fn click(&mut self, d: Press) {
        let now = self.now;
        let Some(i) = self.items.get_mut(&d.id) else { return };
        let at = i.pick;
        if let Some(n) = i.pressed.take() {
            let act = i.hot.get(n).map(|h| h.act.clone());
            match act {
                Some(Act::Toggle) => i.lives[at].toggle(now),
                Some(Act::Reset) => i.lives[at] = Live::start(&i.options[at], now),
                Some(Act::Retry) => return self.ask(d.id),
                Some(Act::Do(Do::Run { command })) => {
                    // Once is enough.
                    if self.stickers.iter().any(|s| s.id == d.id && s.busy) {
                        return self.redraw(d.id, false);
                    }
                    i.toast = Some((n, "Running…".into(), now + 90.0));
                    self.wishes.push(Wish::Run { id: d.id, turn: i.turn, command });
                    self.with(d.id, |s| s.busy = true);
                }
                Some(Act::Do(act)) => self.wishes.push(Wish::Do { id: d.id, button: n, act }),
                None => {}
            }
            return self.redraw(d.id, false);
        }
        if let Live::Done { quiet: quiet @ false, .. } = &mut i.lives[at] {
            // First things first: make it stop.
            *quiet = true;
            return;
        }
        if self.mode != Mode::Off {
            self.type_at(d.id);
        }
    }

    fn type_at(&mut self, id: u32) {
        if let Some(s) = self.sticker(id) {
            let (lo, hi) = s.corners();
            let last = self.items.get(&id).and_then(|i| i.words.last().cloned());
            self.wishes.push(Wish::Type { id, lo, hi, last });
        }
    }

    fn let_go(&mut self) {
        if let Some(id) = self.held.take() {
            self.with(id, |s| s.release());
            if self.sticker(id).is_some_and(|s| s.phase == Phase::Tossed) {
                self.keep(id);
            }
        }
    }

    fn finish_cut(&mut self) {
        let (Some(path), Some(page)) = (self.cut.take(), self.page.clone()) else { return };
        let mut line: Vec<V2> = path.iter().map(|p| *p + self.origin).collect();
        let Some((shape, face, at)) = shape::cut(&page, &path, self.border) else {
            // Nothing there. The line just fades where it is.
            self.fade = Some((line, 0.0));
            return;
        };
        line.push(line[0]);
        self.fade = Some((line, 0.0));
        let id = self.next_id;
        self.next_id += 1;
        let cut = Cut { shape: Arc::new(shape), face: Arc::new(face) };
        self.stickers.push(Sticker::new(id, cut.shape.clone(), cut.face.clone(), at + self.origin));
        self.items.insert(id, Item {
            cut,
            context: Context::new(page, path),
            base: v2(0.0, 0.0),
            options: vec![Widget::plain()],
            lives: vec![Live::None],
            pick: 0,
            words: vec![],
            talk: vec![],
            said: None,
            waiting: false,
            back: 0.0,
            goal: 0.0,
            room: 0.0,
            open: false,
            turn: 0,
            ran: None,
            alone: 0,
            looking: None,
            trouble: None,
            hot: vec![],
            says: String::new(),
            pressed: None,
            toast: None,
            on: None,
            next_ring: 0.0,
        });
        self.fx.push(Fx::Snip);
        self.armed = false;
        match self.mode {
            Mode::Guess => self.ask(id),
            Mode::AskFirst => self.type_at(id),
            Mode::Off => {}
        }
        if self.stickers.len() > MAX_STICKERS {
            self.stickers[0].bin();
        }
    }

    // ---- The agent ----

    fn ask(&mut self, id: u32) {
        let Some(i) = self.items.get_mut(&id) else { return };
        i.turn += 1;
        i.looking = None;
        i.said = None;
        i.waiting = true;
        let you = i.talk.iter().rposition(|l| l.you).unwrap_or(0);
        let before = i.talk[..you].to_vec();
        let current = (i.options.len() > 1).then(|| i.widget().describe());
        let ask = Ask { id, turn: i.turn, context: i.context.clone(), words: i.words.clone(), before, current, ran: i.ran.clone(), web: None };
        let was = i.trouble.take();
        self.wishes.push(Wish::Ask(ask));
        self.with(id, |s| {
            s.busy = true;
            s.glint();
        });
        // Your question goes on the note right away.
        let i = self.items.get_mut(&id).unwrap();
        i.goal = 0.0;
        if was.is_some() || i.talks() {
            self.redraw(id, true);
        }
    }

    fn answer(&mut self, id: u32, turn: u32, result: Result<Vec<Widget>, String>) {
        let now = self.now;
        let Some(i) = self.items.get_mut(&id).filter(|i| i.turn == turn) else { return };
        let mut news = true;
        // Only your own words can lead to a command or a search, never
        // something it read on your screen or on the web.
        let looked = i.looking.take();
        let asked = !i.words.is_empty() && looked.is_none();
        let mut result = result.map(|mut all| {
            all.retain(|w| !matches!(w.kind, Kind::Command { .. } | Kind::Lookup { .. }) || asked);
            all
        });
        if let Some(q) = looked {
            let mut all = result.unwrap_or_else(|_| {
                vec![Widget { kind: Kind::Note { text: "Couldn't look that up from here.".into() }, buttons: vec![] }, Widget::plain()]
            });
            if all[0].buttons.len() < 2 && all[0] != Widget::plain() {
                all[0].buttons.push(Button::google(&q));
            }
            result = Ok(all);
        }
        if let Ok(all) = &mut result {
            if let Some(n) = all.iter().position(|w| matches!(w.kind, Kind::Lookup { .. })) {
                // The answer takes its place in a moment.
                let w = all.swap_remove(n);
                let Kind::Lookup { query } = &w.kind else { unreachable!() };
                i.looking = Some(query.clone());
                let ask = Ask { id, turn, context: i.context.clone(), words: i.words.clone(), before: vec![], current: None, ran: None, web: i.looking.clone() };
                self.wishes.push(Wish::Ask(ask));
                *all = vec![w, Widget::plain()];
            }
        }
        // It's on the sticker while it runs, so you can still see what it did.
        let run = match &result {
            Ok(all) if self.freely && i.alone < ALONE => match &all[0].kind {
                Kind::Command { command, .. } if !risky(command) => Some(command.clone()),
                _ => None,
            },
            _ => None,
        };
        let more = i.looking.is_some() || run.is_some();
        i.waiting = i.looking.is_some();
        match result {
            Ok(options) => {
                news = options[0] != Widget::plain();
                i.lives = options.iter().enumerate().map(|(n, w)| if n == 0 { Live::start(w, now) } else { Live::None }).collect();
                i.options = options;
                i.pick = 0;
                (i.back, i.goal, i.open) = (0.0, 0.0, false);
                i.toast = None;
                i.pressed = None;
            }
            Err(why) if i.widget().is_cutout() => i.trouble = Some(why),
            // A running timer isn't replaced by an error message.
            Err(why) => {
                i.said = Some(why.clone());
                self.wishes.push(Wish::Tell(why));
                news = false;
            }
        }
        if let Some(command) = run {
            i.alone += 1;
            i.toast = Some((0, "Running…".into(), now + 90.0));
            self.wishes.push(Wish::Run { id, turn, command });
        }
        let good = i.trouble.is_none();
        self.changed(id);
        self.with(id, |s| {
            s.busy = more;
            s.glint();
            if news && !more {
                s.hop(if good { 1.0 } else { 0.4 });
            }
        });
        if news && good && !more {
            self.fx.push(Fx::Ready);
        }
    }

    /// Everything on a sticker is in one line: what was said before, the answer,
    /// its other ideas, and the plain picture.
    fn scroll(&mut self, id: u32, by: f32, steps: i32) {
        let Some(i) = self.items.get_mut(&id) else { return };
        if i.talk.is_empty() {
            if steps != 0 {
                self.flick(id, steps);
            }
            return;
        }
        if i.talks() && (by > 0.0 || i.goal > 0.0) {
            i.goal = (i.goal + by * 70.0).clamp(0.0, i.room);
        } else if steps < 0 && i.pick == 0 {
            i.open = true;
            self.changed(id);
        } else if steps > 0 && i.open && i.pick == 0 {
            i.open = false;
            self.changed(id);
        } else if steps != 0 && (0..i.options.len() as i32).contains(&(i.pick as i32 + steps.signum())) {
            self.flick(id, steps.signum());
        }
    }

    /// Look at another guess.
    fn flick(&mut self, id: u32, by: i32) {
        let now = self.now;
        let Some(i) = self.items.get_mut(&id).filter(|i| i.options.len() > 1) else { return };
        i.pick = (i.pick as i32 + by).rem_euclid(i.options.len() as i32) as usize;
        if i.lives[i.pick] == Live::None {
            i.lives[i.pick] = Live::start(&i.options[i.pick], now);
        }
        i.toast = None;
        i.pressed = None;
        i.trouble = None;
        i.said = None;
        self.fx.push(Fx::Press);
        self.changed(id);
        self.with(id, |s| s.hop(0.3));
    }

    /// It's a different widget now, so things stuck together may not fit.
    fn changed(&mut self, id: u32) {
        let Some(i) = self.items.get(&id) else { return };
        if !i.is_clock() {
            self.detach(id);
        }
        if !self.items[&id].widget().is_cutout() {
            self.riders(id).into_iter().for_each(|r| self.detach(r));
        }
        self.redraw(id, true);
    }

    /// Print it again. `morph` when the outline may have changed too.
    fn redraw(&mut self, id: u32, morph: bool) {
        let now = self.now;
        let Some(i) = self.items.get_mut(&id) else { return };
        i.says = i.reading(now);
        let talk = if i.talks() { i.read() } else { vec![] };
        // The buttons on a card go with the card, not with the conversation.
        let bare = Widget::plain();
        let look = self.pen.look(&View {
            cut: &i.cut,
            widget: if i.open && !talk.is_empty() { &bare } else { i.widget() },
            live: i.live(),
            now,
            compact: i.on.is_some(),
            pressed: i.pressed,
            toast: i.toast.as_ref().map(|(n, t, _)| (*n, t.as_str())),
            dots: (i.pick, i.options.len()),
            trouble: i.trouble.as_deref(),
            talk: (!talk.is_empty()).then_some((&talk[..], i.back)),
            scale: self.scale,
            border: self.border,
        });
        let by = look.shift - i.base;
        i.base = look.shift;
        i.hot = look.hot;
        i.room = look.room;
        let Some(s) = self.stickers.iter_mut().find(|s| s.id == id) else { return };
        let same = by == v2(0.0, 0.0) && look.shape.w == s.shape.w && look.shape.h == s.shape.h;
        if morph || !same {
            s.become_(Arc::new(look.shape), Arc::new(look.face), by);
            for r in self.riders(id) {
                if let Some((_, at)) = self.items.get_mut(&r).and_then(|i| i.on.as_mut()) {
                    *at = *at - by;
                }
            }
        } else {
            s.face = Arc::new(look.face);
        }
    }

    // ---- Stickers on stickers ----

    fn riders(&self, id: u32) -> Vec<u32> {
        self.items.iter().filter(|(_, i)| i.on.is_some_and(|(p, _)| p == id)).map(|(r, _)| *r).collect()
    }

    fn detach(&mut self, id: u32) {
        let Some(i) = self.items.get_mut(&id) else { return };
        if i.on.take().is_some() {
            self.with(id, |s| s.unmount());
            self.redraw(id, true);
        }
    }

    /// A clock that lands on a cutout becomes part of it.
    fn landed(&mut self, id: u32) {
        if !self.items.get(&id).is_some_and(|i| i.is_clock()) {
            return;
        }
        let Some(me) = self.sticker(id) else { return };
        let below = self.stickers.iter().rev().skip_while(|s| s.id != id).skip(1);
        let under = below
            .filter(|s| s.phase == Phase::Stuck && !s.mounted && s.shape.hit(s.to_local(me.pos)))
            .find(|s| self.items.get(&s.id).is_some_and(|i| i.widget().is_cutout()));
        let Some((parent, at)) = under.map(|s| (s.id, s.to_local(me.pos))) else { return };
        self.items.get_mut(&id).unwrap().on = Some((parent, at));
        // Right on top of it, under anything else that was above both.
        let me = self.stickers.iter().position(|s| s.id == id).unwrap();
        let mut s = self.stickers.remove(me);
        s.mounted = true;
        let to = self.stickers.iter().position(|s| s.id == parent).unwrap() + 1;
        self.stickers.insert(to, s);
        self.redraw(id, true);
        self.with(parent, |s| s.squash.v += 8.0);
    }

    // ---- Time ----

    pub fn update(&mut self, dt: f32, now: f64) {
        self.now = now;
        // Quick on, gentle off.
        let on = self.armed || self.cut.is_some();
        self.glow = approach(self.glow, on as u8 as f32, if on { 38.0 } else { 13.0 }, dt);
        if !on && self.glow < 0.004 {
            self.glow = 0.0;
            self.page = None;
        }
        self.wave.1 += dt;
        self.clock += dt;
        if let Some((_, t)) = &mut self.fade {
            *t += dt;
            if *t > FADE {
                self.fade = None;
            }
        }
        if let Some(d) = &mut self.press {
            d.age += dt;
            let on_button = self.items.get(&d.id).is_some_and(|i| i.pressed.is_some());
            if d.age > 0.22 && !on_button {
                self.pick_up();
            }
        }
        self.tick_clocks();
        let calm = self.world.calm;
        let mut moved = vec![];
        for (id, i) in self.items.iter_mut().filter(|(_, i)| i.back != i.goal) {
            i.back = approach(i.back, i.goal, 22.0, dt);
            if calm || (i.back - i.goal).abs() < 0.4 {
                i.back = i.goal;
            }
            moved.push(*id);
        }
        moved.into_iter().for_each(|id| self.redraw(id, false));
        let mut landed = vec![];
        for s in &mut self.stickers {
            let flying = s.phase == Phase::Flying;
            s.update(dt, &self.world, &mut self.fx);
            if flying && s.phase == Phase::Stuck {
                landed.push(s.id);
            }
        }
        landed.into_iter().for_each(|id| self.landed(id));
        for n in 0..self.stickers.len() {
            let on = self.items.get(&self.stickers[n].id).and_then(|i| i.on);
            if let Some((parent, at)) = on {
                if let Some(p) = self.sticker(parent).cloned() {
                    self.stickers[n].ride(&p, at);
                }
            }
        }
        for s in self.stickers.iter().filter(|s| s.dead) {
            self.items.remove(&s.id);
            self.wishes.push(Wish::Drop(s.id));
        }
        self.stickers.retain(|s| !s.dead);
    }

    fn tick_clocks(&mut self) {
        let now = self.now;
        let mut stale = vec![];
        for (id, i) in &mut self.items {
            let at = i.pick;
            // Clocks you flicked away from keep time, and still tell you.
            for (n, l) in i.lives.iter_mut().enumerate() {
                if matches!(*l, Live::Running { end } if end <= now) {
                    *l = Live::Done { since: now, quiet: n != at };
                    if n == at {
                        i.next_ring = now;
                    }
                }
            }
            if let Live::Done { since, quiet } = &mut i.lives[at] {
                if !*quiet && now >= i.next_ring {
                    *quiet = now - *since > RINGS * RING_EVERY;
                    i.next_ring = now + RING_EVERY;
                    self.fx.push(Fx::Chime);
                    if let Some(s) = self.stickers.iter_mut().find(|s| s.id == *id) {
                        let k = if self.world.calm { 0.0 } else if s.angle > 0.0 { -1.0 } else { 1.0 };
                        s.wiggle(k);
                    }
                    stale.push(*id);
                }
            }
            if i.toast.as_ref().is_some_and(|t| t.2 <= now) {
                i.toast = None;
                stale.push(*id);
            } else if i.reading(now) != i.says {
                stale.push(*id);
            }
        }
        stale.into_iter().for_each(|id| self.redraw(id, false));
    }

    /// Seconds until something changes by itself, if anything will.
    pub fn next_change(&self) -> Option<f64> {
        self.items.values().map(|i| i.next_change(self.now)).min_by(f64::total_cmp).filter(|t| *t < 1e9)
    }

    #[cfg(test)]
    fn ringing(&self) -> bool {
        self.items.values().any(|i| i.ringing())
    }

    pub fn marks(&self) -> Marks {
        let mut m = Marks { time: self.clock, ..Default::default() };
        let k = self.scale;
        // As wide as the white edge it turns into.
        let wide = self.border + 1.5 * k;
        if self.glow > 0.0 {
            let age = if self.world.calm { 9.0 } else { self.wave.1 };
            m.page = Some(Page { image: self.page.clone(), wave: self.wave.0, age, glow: self.glow, scale: k });
        }
        if let Some(path) = &self.cut {
            let mut line: Vec<V2> = path.iter().map(|p| *p + self.origin).collect();
            line.push(self.cursor);
            m.ink(&line, wide, 1.0);
        } else if self.armed {
            m.ink(&[self.cursor, self.cursor], wide, self.glow);
        }
        if let Some((line, t)) = &self.fade {
            m.ink(line, wide, 1.0 - smoothstep(0.0, FADE, *t));
        }
        if self.follows() {
            m.pointer = Some(self.cursor);
        }
        m
    }

    /// Something is stuck to the mouse pointer.
    fn follows(&self) -> bool {
        self.armed || self.cut.is_some() || self.held.is_some()
    }

    pub fn at_rest(&self) -> bool {
        self.glow == 0.0
            && !self.armed
            && self.cut.is_none()
            && self.fade.is_none()
            && self.held.is_none()
            && self.press.is_none()
            && self.stickers.iter().all(|s| s.at_rest())
            && self.items.values().all(|i| i.back == i.goal)
    }

    pub fn peel_speed(&self) -> f32 {
        self.stickers.iter().map(|s| s.peel_speed()).fold(0.0, f32::max)
    }

    pub fn spots(&self) -> Vec<Spot> {
        self.stickers
            .iter()
            .filter(|s| s.phase != Phase::Tossed)
            .map(|s| Spot {
                id: s.id,
                pos: s.pos,
                angle: s.angle,
                zoom: s.zoom,
                shape: s.shape.clone(),
                flicks: self.items.get(&s.id).is_some_and(|i| i.options.len() > 1 || !i.talk.is_empty()),
            })
            .collect()
    }

    pub fn is_empty(&self) -> bool {
        self.stickers.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stage() -> Stage {
        let size = v2(800.0, 600.0);
        let world = World { calm: false, screens: vec![(v2(-100.0, 0.0), v2(700.0, 600.0))] };
        // An origin that isn't zero, like a second screen on the left.
        Stage::new(v2(-100.0, 0.0), size, world, 7.0, 1.0)
    }
    fn shot() -> Option<Image> {
        Some(Image { w: 800, h: 600, px: vec![90; 800 * 600 * 4] })
    }
    fn draw_loop(s: &mut Stage, c: V2, turns: f32) {
        s.command(Cmd::CutStart(c + v2(60.0, 0.0)), &mut shot);
        for i in 1..=(turns * 80.0) as usize {
            s.command(Cmd::Move(c + v2(60.0, 0.0).rot(i as f32 / 80.0 * std::f32::consts::TAU)), &mut shot);
        }
    }
    fn run(s: &mut Stage, secs: f32) {
        for _ in 0..(secs * 60.0) as usize {
            s.update(1.0 / 60.0, s.now + 1.0 / 60.0);
        }
    }

    #[test]
    fn circle_let_go_then_drag() {
        let mut s = stage();
        let c = v2(200.0, 300.0);
        s.command(Cmd::Arm(true), &mut shot);
        draw_loop(&mut s, c, 1.1);
        assert!(s.is_empty(), "cut before you let go");
        s.command(Cmd::CutEnd, &mut shot);
        assert!((s.stickers[0].pos - c).len() < 3.0, "{:?}", s.stickers[0].pos);
        s.command(Cmd::Arm(false), &mut shot);
        run(&mut s, 0.1);
        s.command(Cmd::Grab(1, c), &mut shot);
        for i in 0..40 {
            s.command(Cmd::Move(v2(200.0 + i as f32 * 8.0, 300.0)), &mut shot);
            s.update(1.0 / 60.0, s.now + 1.0 / 60.0);
        }
        assert_eq!(s.stickers[0].phase, Phase::Held);
        s.command(Cmd::Release, &mut shot);
        run(&mut s, 3.0);
        assert!(s.at_rest() && s.page.is_none());
        assert!(s.stickers[0].pos.x > 400.0);
    }

    #[test]
    fn letting_go_early_closes_the_loop_and_escape_cancels() {
        let mut s = stage();
        draw_loop(&mut s, v2(200.0, 300.0), 0.8);
        s.command(Cmd::CutEnd, &mut shot);
        assert_eq!(s.stickers.len(), 1);
        draw_loop(&mut s, v2(200.0, 300.0), 0.8);
        s.command(Cmd::CutCancel, &mut shot);
        s.command(Cmd::CutEnd, &mut shot);
        assert_eq!(s.stickers.len(), 1);
    }

    #[test]
    fn commands_need_your_words_and_your_press() {
        let mut s = stage();
        s.mode = Mode::Guess;
        let id = cut_at(&mut s, v2(200.0, 300.0));
        let offer = || Widget::read_all(r#"{"options":[{"kind":"command","why":"Lists models","command":"opencode models"}]}"#).unwrap();
        s.command(Cmd::Answer(id, 1, Ok(offer())), &mut shot);
        assert!(s.items[&id].options == [Widget::plain()], "you never asked for anything");
        s.command(Cmd::Say(id, "what models do I have".into()), &mut shot);
        s.wishes.clear();
        s.command(Cmd::Answer(id, 2, Ok(offer())), &mut shot);
        run(&mut s, 1.0);
        assert!(!s.wishes.iter().any(|w| matches!(w, Wish::Run { .. })), "it ran without you");
        let run_button = s.items[&id].hot[0].clone();
        let at = s.stickers[0].pos + (run_button.lo + run_button.hi) * 0.5;
        click(&mut s, id, at);
        click(&mut s, id, at);
        let runs = s.wishes.iter().filter(|w| matches!(w, Wish::Run { command, .. } if command == "opencode models")).count();
        assert_eq!(runs, 1);
        s.wishes.clear();
        s.command(Cmd::Ran(id, 2, "opencode models".into(), "a\nb".into()), &mut shot);
        assert!(matches!(&s.wishes[0], Wish::Ask(a) if a.ran.as_ref().unwrap().1 == "a\nb"));
    }

    #[test]
    fn commands_can_run_without_asking() {
        let mut s = stage();
        (s.mode, s.freely) = (Mode::Guess, true);
        let id = cut_at(&mut s, v2(200.0, 300.0));
        // Runs whatever is offered, and says if it did.
        let offer = |s: &mut Stage, c: &str| {
            s.wishes.clear();
            let turn = s.items[&id].turn;
            let w = Widget::read(&serde_json::json!({"kind": "command", "why": "x", "command": c})).unwrap();
            s.command(Cmd::Answer(id, turn, Ok(vec![w, Widget::plain()])), &mut shot);
            let ran = s.wishes.iter().any(|w| matches!(w, Wish::Run { command, .. } if command == c));
            assert_eq!(s.sticker(id).unwrap().busy, ran);
            if ran {
                s.command(Cmd::Ran(id, turn, c.into(), "ok".into()), &mut shot);
            }
            ran
        };
        assert!(!offer(&mut s, "opencode models"), "you never asked for anything");
        s.command(Cmd::Say(id, "what models do I have".into()), &mut shot);
        assert!(!offer(&mut s, "Remove-Item a.txt"), "deleting waits for you");
        for _ in 0..ALONE {
            assert!(offer(&mut s, "opencode models"));
        }
        assert!(!offer(&mut s, "opencode models"), "it kept going");
        s.command(Cmd::Say(id, "again".into()), &mut shot);
        assert!(offer(&mut s, "opencode models"));
    }

    #[test]
    fn a_plain_click_makes_nothing() {
        let mut s = stage();
        s.command(Cmd::CutStart(v2(50.0, 50.0)), &mut shot);
        s.command(Cmd::CutEnd, &mut shot);
        run(&mut s, 1.0);
        assert!(s.is_empty() && s.at_rest());
    }

    #[test]
    fn binned_stickers_come_back() {
        let mut s = stage();
        draw_loop(&mut s, v2(200.0, 300.0), 0.9);
        s.command(Cmd::CutEnd, &mut shot);
        run(&mut s, 2.0);
        let id = s.stickers[0].id;
        s.command(Cmd::Bin(id), &mut shot);
        assert!(s.spots().is_empty());
        run(&mut s, 3.0);
        assert!(s.is_empty());
        s.command(Cmd::BringBack, &mut shot);
        run(&mut s, 2.0);
        assert!(s.stickers.len() == 1 && s.at_rest());
        s.command(Cmd::BringBack, &mut shot);
        assert_eq!(s.stickers.len(), 1);
    }

    fn timer(secs: f64) -> Widget {
        Widget { kind: Kind::Timer { title: "Simmer".into(), secs }, buttons: vec![] }
    }
    fn cut_at(s: &mut Stage, c: V2) -> u32 {
        draw_loop(s, c, 1.0);
        s.command(Cmd::CutEnd, &mut shot);
        run(s, 0.1);
        s.stickers.last().unwrap().id
    }
    fn drag(s: &mut Stage, from: V2, to: V2) {
        let id = s.spots().iter().rev().find(|p| p.shape.hit(from - p.pos)).unwrap().id;
        s.command(Cmd::Grab(id, from), &mut shot);
        for i in 1..=30 {
            s.command(Cmd::Move(from + (to - from) * (i as f32 / 30.0)), &mut shot);
            run(s, 0.02);
        }
        run(s, 0.4);
        s.command(Cmd::Release, &mut shot);
        run(s, 2.5);
    }
    fn click(s: &mut Stage, id: u32, at: V2) {
        s.command(Cmd::Grab(id, at), &mut shot);
        run(s, 0.05);
        s.command(Cmd::Release, &mut shot);
        run(s, 0.05);
    }

    #[test]
    fn cut_guess_steer_and_flick() {
        let mut s = stage();
        s.mode = Mode::Guess;
        let c = v2(200.0, 300.0);
        let id = cut_at(&mut s, c);
        let Some(Wish::Ask(a)) = s.wishes.pop() else { panic!("didn't ask") };
        assert!(a.id == id && a.words.is_empty() && a.current.is_none() && !s.at_rest());
        // You say something before it answers. The first answer is now too late.
        s.command(Cmd::Say(id, "ten minutes".into()), &mut shot);
        let Some(Wish::Ask(b)) = s.wishes.pop() else { panic!("didn't ask again") };
        s.command(Cmd::Answer(id, a.turn, Ok(vec![timer(60.0), Widget::plain()])), &mut shot);
        assert!(s.stickers[0].busy);
        s.command(Cmd::Answer(id, b.turn, Ok(vec![timer(600.0), Widget::plain()])), &mut shot);
        run(&mut s, 3.0);
        assert!(s.at_rest() && s.items[&id].says == "9:57", "{}", s.items[&id].says);
        assert!((s.stickers[0].pos - c).len() < 3.0);
        assert!(s.next_change().unwrap() < 1.1);
        s.command(Cmd::Flick(id, 1), &mut shot);
        run(&mut s, 2.0);
        assert!(s.items[&id].widget().is_cutout() && s.next_change().is_none());
        // The clock kept going while you looked at something else.
        s.command(Cmd::Flick(id, 1), &mut shot);
        assert_eq!(s.items[&id].says, "9:55");
    }

    #[test]
    fn clicks_are_not_drags() {
        let mut s = stage();
        s.mode = Mode::Guess;
        let c = v2(200.0, 300.0);
        let id = cut_at(&mut s, c);
        s.command(Cmd::Answer(id, 1, Ok(vec![timer(600.0)])), &mut shot);
        run(&mut s, 2.0);
        s.wishes.clear();
        // Pause is at the bottom left of the dial.
        let at = s.stickers[0].pos;
        click(&mut s, id, at + v2(-23.0, 54.0));
        assert!(matches!(s.items[&id].live(), Live::Paused { .. }) && s.wishes.is_empty());
        run(&mut s, 5.0);
        let at = s.stickers[0].pos;
        click(&mut s, id, at + v2(23.0, 54.0));
        run(&mut s, 0.5);
        assert!(s.items[&id].live().left(s.now) > 598.0, "didn't start over");
        // Anywhere else means you want to say something.
        let at = s.stickers[0].pos;
        click(&mut s, id, at);
        assert!(matches!(s.wishes.pop(), Some(Wish::Type { .. })));
        run(&mut s, 2.0);
        assert!((s.stickers[0].pos - c).len() < 3.0 && s.stickers[0].phase == Phase::Stuck);
    }

    #[test]
    fn a_finished_timer_rings_until_you_touch_it() {
        let mut s = stage();
        s.mode = Mode::Guess;
        let id = cut_at(&mut s, v2(200.0, 300.0));
        s.command(Cmd::Answer(id, 1, Ok(vec![timer(2.0)])), &mut shot);
        s.fx.clear();
        run(&mut s, 6.0);
        assert!(s.ringing() && s.fx.iter().filter(|f| **f == Fx::Chime).count() >= 2);
        s.wishes.clear();
        let at = s.stickers[0].pos;
        click(&mut s, id, at);
        assert!(!s.ringing() && s.wishes.is_empty());
        run(&mut s, 2.0);
        assert!(s.at_rest() && s.next_change().is_none());
    }

    #[test]
    fn a_timer_dropped_on_a_cutout_becomes_part_of_it() {
        let mut s = stage();
        s.mode = Mode::Guess;
        let page = cut_at(&mut s, v2(100.0, 200.0));
        s.command(Cmd::Answer(page, 1, Ok(vec![Widget::plain()])), &mut shot);
        let clock = cut_at(&mut s, v2(450.0, 400.0));
        s.command(Cmd::Answer(clock, 1, Ok(vec![timer(600.0), Widget::plain()])), &mut shot);
        run(&mut s, 1.0);
        drag(&mut s, v2(450.0, 400.0), v2(110.0, 210.0));
        assert_eq!(s.items[&clock].on.map(|o| o.0), Some(page));
        assert!(s.at_rest());
        // Now they move as one.
        let gap = s.sticker(clock).unwrap().pos - s.sticker(page).unwrap().pos;
        drag(&mut s, v2(100.0, 150.0), v2(400.0, 300.0));
        let (a, b) = (s.sticker(page).unwrap(), s.sticker(clock).unwrap());
        assert!(a.pos.x > 350.0 && (b.pos - a.pos - gap).len() < 6.0, "{:?} {:?}", a.pos, b.pos);
        // Pull it off again and it's a full size timer.
        let small = b.shape.h;
        let at = b.pos;
        drag(&mut s, at + v2(20.0, 0.0), v2(100.0, 420.0));
        assert!(s.items[&clock].on.is_none() && s.sticker(clock).unwrap().shape.h > small * 2);
        // Stuck on again, it goes in the bin with the page.
        let to = a_pos(&s, page);
        drag(&mut s, v2(100.0, 420.0), to);
        s.command(Cmd::Bin(page), &mut shot);
        run(&mut s, 3.0);
        assert!(s.is_empty() && s.items.is_empty());
    }
    #[test]
    fn scrolling_up_goes_back_and_down_goes_on() {
        let mut s = stage();
        s.mode = Mode::Guess;
        let id = cut_at(&mut s, v2(200.0, 300.0));
        let note = |t: &str| Widget { kind: Kind::Note { text: t.into() }, buttons: vec![] };
        s.command(Cmd::Answer(id, 1, Ok(vec![timer(600.0), Widget::plain()])), &mut shot);
        assert!(!s.items[&id].talks());
        for (n, q) in ["why ten minutes?", "and with the lid on?", "what if it burns?", "so what do I eat?"].iter().enumerate() {
            s.command(Cmd::Say(id, q.to_string()), &mut shot);
            // The timer stays while it thinks. A note shows your question.
            assert_eq!(s.items[&id].talks(), n > 0);
            s.command(Cmd::Answer(id, n as u32 + 2, Ok(vec![note("Because the recipe says so, more or less"), Widget::plain()])), &mut shot);
        }
        run(&mut s, 1.0);
        let i = &s.items[&id];
        assert!(i.talks() && i.room > 50.0 && i.back == 0.0 && s.at_rest(), "{}", i.room);
        let size = s.stickers[0].shape.w;
        for _ in 0..40 {
            s.command(Cmd::Scroll(id, 0.5, 0), &mut shot);
        }
        assert!(!s.at_rest());
        let t = std::time::Instant::now();
        s.redraw(id, false);
        println!("scrolling draws in {:?}", t.elapsed());
        run(&mut s, 1.0);
        let i = &s.items[&id];
        assert!(i.back == i.room && s.at_rest() && s.stickers[0].shape.w == size);
        // Down again. The next idea waits until you're at the end.
        s.command(Cmd::Scroll(id, -1.0, 1), &mut shot);
        assert_eq!(s.items[&id].pick, 0);
        s.command(Cmd::Scroll(id, -90.0, 1), &mut shot);
        s.command(Cmd::Scroll(id, -1.0, 1), &mut shot);
        s.command(Cmd::Scroll(id, -1.0, 1), &mut shot);
        assert_eq!(s.items[&id].pick, 1);
        s.command(Cmd::Scroll(id, 1.0, -1), &mut shot);
        assert!(s.items[&id].pick == 0 && s.items[&id].talks());
        // Behind a timer it's one scroll up, without the timer's buttons.
        s.command(Cmd::Say(id, "ten minutes then".into()), &mut shot);
        s.command(Cmd::Answer(id, 6, Ok(vec![timer(600.0)])), &mut shot);
        assert!(!s.items[&id].talks() && s.items[&id].hot.len() == 2);
        s.command(Cmd::Scroll(id, 1.0, -1), &mut shot);
        assert!(s.items[&id].talks() && s.items[&id].hot.is_empty());
        s.command(Cmd::Scroll(id, -1.0, 1), &mut shot);
        assert!(!s.items[&id].talks() && s.items[&id].is_clock());
    }

    #[test]
    fn you_can_read_the_whole_conversation() {
        let mut s = stage();
        s.mode = Mode::Guess;
        let id = cut_at(&mut s, v2(200.0, 300.0));
        s.command(Cmd::Answer(id, 1, Ok(vec![timer(600.0)])), &mut shot);
        assert!(s.items[&id].read().is_empty(), "it's all on the sticker");
        s.command(Cmd::Say(id, "five more".into()), &mut shot);
        let lines = |s: &Stage| s.items[&id].read().iter().map(|l| (l.you, l.text.clone())).collect::<Vec<_>>();
        let l = lines(&s);
        assert!(l.len() == 3 && l[0].1.contains("10:00") && l[1] == (true, "five more".into()) && l[2].1.starts_with("Think"), "{l:?}");
        s.command(Cmd::Answer(id, 2, Ok(vec![timer(900.0)])), &mut shot);
        assert!(lines(&s)[2].1.contains("15:00"));
        // A failure is part of it, and doesn't hide what came before.
        s.command(Cmd::Say(id, "sing".into()), &mut shot);
        s.command(Cmd::Answer(id, 3, Err("Can't sing.".into())), &mut shot);
        let l = lines(&s);
        assert!(l.len() == 5 && l[2].1.contains("15:00") && l[4] == (false, "Can't sing.".into()), "{l:?}");
        // The agent gets what came before your last message, once.
        s.command(Cmd::Say(id, "then hum".into()), &mut shot);
        let Some(Wish::Ask(a)) = s.wishes.pop() else { panic!() };
        assert!(a.before.len() == 5 && a.words.last().unwrap() == "then hum");
    }

    #[test]
    fn a_small_sticker_still_works() {
        let mut s = stage();
        s.mode = Mode::Guess;
        let id = cut_at(&mut s, v2(200.0, 300.0));
        s.command(Cmd::Answer(id, 1, Ok(vec![timer(600.0)])), &mut shot);
        run(&mut s, 1.0);
        let at = s.stickers[0].pos + v2(20.0, 5.0);
        let on = s.stickers[0].to_local(at);
        s.command(Cmd::Resize(id, -5.0, at), &mut shot);
        run(&mut s, 2.0);
        let k = s.stickers[0].zoom;
        assert!(s.at_rest() && k < 0.7, "{k}");
        assert!((s.stickers[0].to_local(at) - on).len() < 0.1, "slid away from the pointer");
        let spots = s.spots();
        assert!(spots[0].zoom == k);
        // Carried, it stays small.
        drag(&mut s, at, v2(500.0, 350.0));
        assert_eq!(s.stickers[0].zoom, k);
        // Never too small to grab.
        s.command(Cmd::Resize(id, -100.0, v2(500.0, 350.0)), &mut shot);
        run(&mut s, 2.0);
        let one = &s.stickers[0];
        assert!(one.shape.w.max(one.shape.h) as f32 * one.zoom > 43.0 && s.at_rest());
        s.command(Cmd::Resize(id, 100.0, v2(500.0, 350.0)), &mut shot);
        run(&mut s, 2.0);
        assert!(s.stickers[0].zoom == 2.0 && s.at_rest());
    }

    fn a_pos(s: &Stage, id: u32) -> V2 {
        s.sticker(id).unwrap().pos
    }

    #[test]
    fn trouble_can_be_retried_and_never_eats_a_timer() {
        let mut s = stage();
        s.mode = Mode::Guess;
        let c = v2(200.0, 300.0);
        let id = cut_at(&mut s, c);
        let before = s.stickers[0].pos;
        s.command(Cmd::Answer(id, 1, Err("Grok took too long.".into())), &mut shot);
        run(&mut s, 2.0);
        assert_eq!(s.items[&id].hot.len(), 1);
        let h = s.items[&id].hot[0].clone();
        s.wishes.clear();
        let at = s.stickers[0].pos + (h.lo + h.hi) * 0.5;
        click(&mut s, id, at);
        assert!(matches!(s.wishes.pop(), Some(Wish::Ask(_))));
        run(&mut s, 1.0);
        assert!((s.stickers[0].pos - before).len() < 0.5, "crept away: {:?}", s.stickers[0].pos);
        s.command(Cmd::Answer(id, 2, Ok(vec![timer(600.0)])), &mut shot);
        s.command(Cmd::Say(id, "x".into()), &mut shot);
        s.command(Cmd::Answer(id, 3, Err("no".into())), &mut shot);
        assert!(s.items[&id].is_clock() && matches!(s.wishes.pop(), Some(Wish::Tell(_))));
    }

    #[test]
    fn a_question_the_picture_cant_answer_is_looked_up() {
        let look = |q: &str| Widget { kind: Kind::Lookup { query: q.into() }, buttons: vec![] };
        let note = |t: &str| Widget { kind: Kind::Note { text: t.into() }, buttons: vec![] };
        let mut s = stage();
        s.mode = Mode::Guess;
        let id = cut_at(&mut s, v2(200.0, 300.0));
        // Nobody asked, so nothing is searched for.
        let turn = s.items[&id].turn;
        s.wishes.clear();
        s.command(Cmd::Answer(id, turn, Ok(vec![look("secret"), Widget::plain()])), &mut shot);
        assert!(s.wishes.is_empty() && s.items[&id].options == [Widget::plain()]);

        for good in [true, false] {
            s.command(Cmd::Say(id, "where can i get this".into()), &mut shot);
            let turn = s.items[&id].turn;
            s.wishes.clear();
            s.command(Cmd::Answer(id, turn, Ok(vec![look("blue mug"), Widget::plain()])), &mut shot);
            let Some(Wish::Ask(a)) = s.wishes.pop() else { panic!("didn't search") };
            assert_eq!((a.web.as_deref(), a.turn), (Some("blue mug"), turn));
            assert!(s.sticker(id).unwrap().busy);
            // What it finds can't start another search or run anything.
            let run = Widget { kind: Kind::Command { why: "".into(), command: "dir".into() }, buttons: vec![] };
            let found = if good { Ok(vec![note("At the mug shop."), look("more"), run, Widget::plain()]) } else { Err("no".into()) };
            s.command(Cmd::Answer(id, turn, found), &mut shot);
            let i = &s.items[&id];
            assert_eq!(i.options.len(), 2);
            assert_eq!(i.options[0].buttons, [Button::google("blue mug")]);
            assert!(i.trouble.is_none() && !s.sticker(id).unwrap().busy);
            assert!(!s.wishes.iter().any(|w| matches!(w, Wish::Ask(_))));
        }
    }
}
