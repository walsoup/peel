//! How a sticker moves: peeling, dangling from your hand, flying, sticking,
//! crumpling. The shader turns these numbers into bent vinyl.

use crate::math::*;
use crate::shape::{Image, Shape};
use std::sync::Arc;

const STEP: f32 = 1.0 / 240.0;
/// Radius of the curl while peeling.
pub const CURL_R: f32 = 24.0;
/// How high a held sticker floats.
const HOLD: f32 = 46.0;
/// Which way it rolls up. The shader has the same one.
const ROLL_DIR: V2 = V2 { x: -0.9578, y: -0.2873 };

/// Things worth hearing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fx {
    Snip,
    Pop,
    Stick(f32),
    /// Rolled up and thrown away.
    Bin,
    /// A button went down.
    Press,
    /// It turned into something.
    Ready,
    /// A timer ran out.
    Chime,
}

/// What a sticker used to be, while it changes into something else.
#[derive(Clone)]
pub struct Was {
    pub shape: Arc<Shape>,
    pub face: Arc<Image>,
    /// Its centre, measured from the new one's.
    pub off: V2,
    /// 0 = still the old thing, 1 = done.
    pub t: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    /// On the desktop, maybe with a lifted corner.
    Stuck,
    Held,
    /// Let go with speed.
    Flying,
    /// Rolling up and fading. Gone soon.
    Tossed,
}

/// A value on a spring.
#[derive(Clone, Copy, Default, Debug)]
pub struct Spring {
    pub x: f32,
    pub v: f32,
}
impl Spring {
    fn step(&mut self, target: f32, freq: f32, damping: f32, dt: f32) {
        self.v += ((target - self.x) * freq * freq - 2.0 * damping * freq * self.v) * dt;
        self.x += self.v * dt;
    }
}

#[derive(Clone)]
pub struct Sticker {
    pub id: u32,
    pub shape: Arc<Shape>,
    pub face: Arc<Image>,
    pub was: Option<Was>,
    /// The agent is thinking about it.
    pub busy: bool,
    /// Stuck onto another sticker, which does the moving for both.
    pub mounted: bool,
    pub phase: Phase,
    pub pos: V2,
    pub angle: f32,
    /// How big it is. Its shape and everything else about it is measured at 1.
    pub zoom: f32,
    zoom_goal: f32,
    /// The spot under your pointer, on screen and on the sticker. It stays put
    /// while the size changes.
    pin: Option<(V2, V2)>,
    pub vel: V2,
    pub spin: f32,
    pub lift: Spring,

    /// Direction the peel travels, in the sticker's own space.
    pub peel_dir: V2,
    /// How far the peel has travelled from the edge.
    pub peel: Spring,
    /// 1 = shaped by the peel, 0 = shaped by the air.
    pub peel_mix: f32,
    /// How far round the lifted part curls, in radians.
    pub curl: f32,
    /// How tight the curl is. Opens up as it comes free.
    pub curl_r: f32,

    /// Where it's held, in its own space.
    pub grab: V2,
    /// Where the hand slides to when the shape shrinks away from under it.
    grab_goal: V2,
    /// Bend from moving through air, in its own space.
    pub bend: V2,
    bend_v: V2,
    pub ripple: f32,
    pub ripple_phase: f32,
    pub squash: Spring,
    /// Air bubbles under a freshly stuck sticker, 1 fading to 0.
    pub bubbles: f32,
    /// How far it's rolled up, 0 to 1.
    pub roll: f32,
    roll_goal: f32,
    /// How far across it the roll has come, along ROLL_DIR.
    pub roll_line: f32,
    pub wear: f32,
    pub opacity: f32,
    pub dead: bool,

    /// Just came off the desktop, so it still owes a pop.
    picked: bool,
    /// Light sweeping across a fresh sticker, 1 fading to 0.
    pub shine: f32,

    cursor: V2,
    hand_v: V2,
    hand_a: V2,
    hand_last: V2,
    rest_corner: f32,
    turns: Vec<(f32, V2)>,
    clock: f32,
    /// Where it was cut from, until that has been shown.
    pub left_from: Option<(V2, f32)>,
}

pub struct World {
    pub calm: bool,
    pub screens: Vec<(V2, V2)>,
}

impl Sticker {
    pub fn new(id: u32, shape: Arc<Shape>, face: Arc<Image>, pos: V2) -> Self {
        Sticker {
            id,
            shape,
            face,
            was: None,
            busy: false,
            mounted: false,
            phase: Phase::Stuck,
            pos,
            angle: 0.0,
            zoom: 1.0,
            zoom_goal: 1.0,
            pin: None,
            vel: V2::default(),
            spin: 0.0,
            // Hops up off the page as it's cut.
            lift: Spring { x: 0.0, v: 1100.0 },
            peel_dir: v2(-0.78, 0.62),
            peel: Spring { x: 0.0, v: 0.0 },
            peel_mix: 1.0,
            curl: 1.9,
            curl_r: CURL_R,
            grab: V2::default(),
            grab_goal: V2::default(),
            bend: V2::default(),
            bend_v: V2::default(),
            ripple: 0.0,
            ripple_phase: 0.0,
            squash: Spring { x: 0.0, v: 9.0 },
            bubbles: 0.0,
            roll: 0.0,
            roll_goal: 0.0,
            roll_line: 0.0,
            wear: 0.0,
            opacity: 1.0,
            dead: false,
            picked: false,
            shine: 1.0,
            cursor: pos,
            hand_v: V2::default(),
            hand_a: V2::default(),
            hand_last: pos,
            // A fresh cut lifts one corner, as an invitation.
            rest_corner: 26.0,
            turns: Vec::new(),
            clock: 0.0,
            left_from: Some((pos, 0.0)),
        }
    }

    /// Turn into something else, in place. `shift` is where the new centre is,
    /// measured from the old one.
    pub fn become_(&mut self, shape: Arc<Shape>, face: Arc<Image>, shift: V2) {
        let was = Was { shape: self.shape.clone(), face: self.face.clone(), off: -shift, t: 0.0 };
        self.was = Some(was);
        self.shape = shape;
        self.face = face;
        self.pos += shift.rot(self.angle) * self.zoom;
        if let Some((_, on)) = &mut self.pin {
            *on = *on - shift;
        }
        self.grab = self.grab - shift;
        // Keep hold of it, even if what you were holding is gone.
        self.grab_goal = self.grab;
        while self.grab_goal.len() > 4.0 && !self.shape.hit(self.grab_goal * 1.08) {
            self.grab_goal = self.grab_goal * 0.92;
        }
    }

    /// A little jump, for good news and for finished timers.
    pub fn hop(&mut self, k: f32) {
        if self.phase == Phase::Stuck && !self.mounted {
            self.lift.v += 700.0 * k;
        }
        self.squash.v += 9.0 * k;
    }

    pub fn wiggle(&mut self, k: f32) {
        self.squash.v += 5.0;
        if !self.mounted {
            self.angle += 0.05 * k;
            self.lift.v += 260.0;
        }
    }

    pub fn glint(&mut self) {
        self.shine = 1.0;
    }

    /// Bend and move with the sticker this one is stuck to. `at` is where this
    /// one sits on it.
    pub fn ride(&mut self, on: &Sticker, at: V2) {
        (self.zoom, self.zoom_goal, self.pin) = (on.zoom, on.zoom, None);
        self.pos = on.pos + at.rot(on.angle) * on.zoom;
        self.angle = on.angle;
        self.lift = on.lift;
        self.bend = on.bend;
        self.ripple = on.ripple;
        self.ripple_phase = on.ripple_phase;
        self.grab = on.grab - at;
        self.peel_dir = on.peel_dir;
        self.curl = on.curl;
        self.curl_r = on.curl_r;
        self.peel_mix = on.peel_mix;
        // The fold line runs through both at the same place.
        let line = on.shape.extent(on.peel_dir).0 + on.peel.x - at.dot(on.peel_dir);
        self.peel.x = line - self.shape.extent(on.peel_dir).0;
        self.peel.v = 0.0;
        self.roll = on.roll;
        self.roll_line = on.roll_line - at.dot(ROLL_DIR);
        self.opacity = on.opacity;
        self.phase = on.phase;
        self.vel = on.vel;
        self.dead = on.dead;
    }

    /// Its own sticker again.
    pub fn unmount(&mut self) {
        self.mounted = false;
        self.phase = Phase::Stuck;
        self.rest_corner = 0.0;
        self.peel = Spring::default();
        self.peel_mix = 1.0;
        self.left_from = None;
    }

    /// The box around it on screen, as if it lay straight.
    pub fn corners(&self) -> (V2, V2) {
        let ((x0, x1), (y0, y1)) = (self.shape.extent(v2(1.0, 0.0)), self.shape.extent(v2(0.0, 1.0)));
        (self.pos + v2(x0, y0) * self.zoom, self.pos + v2(x1, y1) * self.zoom)
    }

    pub fn to_local(&self, p: V2) -> V2 {
        (p - self.pos).rot(-self.angle) * (1.0 / self.zoom)
    }

    /// Bigger or smaller. A notch of the wheel is a tenth.
    pub fn resize(&mut self, notches: f32, at: V2) {
        if self.phase == Phase::Tossed {
            return;
        }
        // Never so small that you can't grab it.
        let least = (44.0 / self.shape.w.max(self.shape.h) as f32).clamp(0.2, 1.0);
        let want = self.zoom_goal * 1.1f32.powf(notches);
        self.zoom_goal = want.clamp(least, 2.0);
        if want != self.zoom_goal && self.squash.v.abs() < 1.0 {
            // That's as far as it goes.
            self.squash.v += 3.0 * notches.signum();
        }
        self.pin = Some((at, self.to_local(at)));
    }

    fn tick_size(&mut self, dt: f32, w: &World) {
        if self.zoom == self.zoom_goal {
            self.pin = None;
            return;
        }
        self.zoom = approach(self.zoom, self.zoom_goal, 24.0, dt);
        if w.calm || (self.zoom / self.zoom_goal - 1.0).abs() < 0.001 {
            self.zoom = self.zoom_goal;
        }
        if let (Phase::Stuck, Some((at, on))) = (self.phase, self.pin) {
            self.pos = at - on.rot(self.angle) * self.zoom;
        }
    }

    pub fn grab(&mut self, at: V2) {
        if self.phase == Phase::Tossed {
            return;
        }
        self.pin = None;
        self.cursor = at;
        self.hand_last = at;
        self.hand_v = V2::default();
        self.hand_a = V2::default();
        self.turns.clear();
        self.grab = self.to_local(at);
        self.grab_goal = self.grab;
        self.wear = (self.wear + 0.04).min(1.0);
        if self.phase == Phase::Stuck {
            // Comes away at once, in your hand from the first pixel. The peel
            // sweeps across while it's already moving; you never wait for it.
            if self.grab.len() > 24.0 {
                self.peel_dir = (-self.grab).norm();
            }
            self.curl_r = CURL_R * 1.6;
            self.curl = 1.2;
            self.lift.v = 420.0;
            self.picked = true;
            if let Some((_, t)) = &mut self.left_from {
                *t = 1.0;
            }
        }
        self.phase = Phase::Held;
    }

    pub fn drag(&mut self, at: V2) {
        self.cursor = at;
    }

    pub fn release(&mut self) {
        match self.phase {
            Phase::Held => {
                self.vel = self.hand_v.clamp_len(5200.0);
                if self.roll_goal >= 0.7 {
                    self.toss();
                } else {
                    self.roll_goal = 0.0;
                    self.phase = Phase::Flying;
                }
            }
            _ => {}
        }
    }

    /// Roll it up and get rid of it.
    pub fn bin(&mut self) {
        if self.phase != Phase::Tossed {
            // It keeps going the way it rolls, or the way you were moving it.
            let push = if self.in_hand() { self.hand_v.clamp_len(900.0) } else { V2::default() };
            self.vel = push + (ROLL_DIR * 240.0).rot(self.angle);
            self.toss();
        }
    }

    fn toss(&mut self) {
        self.roll_goal = 1.0;
        self.phase = Phase::Tossed;
    }

    /// Flat and still again, as if it had never been rolled up.
    pub fn unroll(&mut self) {
        self.phase = Phase::Stuck;
        self.roll = 0.0;
        self.roll_goal = 0.0;
        self.opacity = 1.0;
        self.lift = Spring::default();
        self.peel = Spring::default();
        self.peel_mix = 1.0;
        self.curl_r = CURL_R;
        self.rest_corner = 14.0;
        self.vel = V2::default();
        self.spin = 0.0;
        self.angle = 0.0;
        self.bend = V2::default();
        self.bend_v = V2::default();
        self.ripple = 0.0;
        self.turns.clear();
        self.left_from = None;
    }

    /// Speed the glue is letting go at, for the sound.
    pub fn peel_speed(&self) -> f32 {
        if self.in_hand() && self.peel_mix > 0.15 { self.peel.v.abs() } else { 0.0 }
    }

    pub fn in_hand(&self) -> bool {
        self.phase == Phase::Held
    }

    /// Nothing left to animate.
    pub fn at_rest(&self) -> bool {
        self.phase == Phase::Stuck
            && self.peel.v.abs() < 0.5
            && (self.mounted || self.zoom == self.zoom_goal)
            && (self.mounted || (self.peel.x - self.corner()).abs() < 0.2)
            && self.squash.x.abs() < 0.002
            && self.squash.v.abs() < 0.02
            && self.bubbles <= 0.0
            && self.shine <= 0.0
            && !self.busy
            && self.was.is_none()
            && self.lift.x < 0.05
            && self.lift.v.abs() < 1.0
            && self.roll < 0.002
            && self.left_from.is_none_or(|(_, t)| t <= 0.0)
    }

    fn corner(&self) -> f32 {
        self.rest_corner
    }

    pub fn update(&mut self, mut dt: f32, w: &World, fx: &mut Vec<Fx>) {
        dt = dt.min(0.05);
        // Hand speed is measured once per frame, then smoothed.
        if self.in_hand() && dt > 0.0 {
            let raw = (self.cursor - self.hand_last) * (1.0 / dt);
            self.hand_last = self.cursor;
            let k = 1.0 - (-dt * 32.0).exp();
            let v = self.hand_v + (raw - self.hand_v) * k;
            let a = (v - self.hand_v) * (1.0 / dt);
            self.hand_a = self.hand_a + (a - self.hand_a) * k;
            self.hand_v = v;
        }
        while dt > 0.0 {
            let h = dt.min(STEP);
            self.tick(h, w, fx);
            dt -= h;
        }
    }

    fn tick(&mut self, dt: f32, w: &World, fx: &mut Vec<Fx>) {
        self.clock += dt;
        if let Some((_, t)) = &mut self.left_from {
            if *t > 0.0 {
                *t -= dt / 1.6;
                if *t <= 0.0 {
                    self.left_from = None;
                }
            }
        }
        if let Some(w) = &mut self.was {
            w.t += dt / 0.34;
            if w.t >= 1.0 {
                self.was = None;
            }
        }
        self.squash.step(0.0, 30.0, if w.calm { 1.0 } else { 0.32 }, dt);
        self.bubbles = (self.bubbles - dt / 0.9).max(0.0);
        self.shine = (self.shine - dt / 0.75).max(0.0);
        if self.busy && self.shine <= 0.0 {
            self.shine = 1.35;
        }
        if self.mounted {
            return;
        }
        self.tick_size(dt, w);
        match self.phase {
            Phase::Stuck => {
                let goal = self.corner();
                self.peel.step(goal, 17.0, if w.calm { 1.0 } else { 0.48 }, dt);
                self.peel.x = self.peel.x.max(0.0);
                self.curl = approach(self.curl, 1.9, 14.0, dt);
                self.lift.step(0.0, 19.0, if w.calm { 1.0 } else { 0.62 }, dt);
                if self.lift.x < 0.0 {
                    self.lift = Spring::default();
                }
                self.settle(dt);
            }
            Phase::Held => self.tick_held(dt, w, fx),
            Phase::Flying => self.tick_flying(dt, w, fx),
            Phase::Tossed => {
                self.vel = self.vel * (-3.0 * dt).exp();
                self.pos += self.vel * dt;
                self.lift.step(14.0, 22.0, 1.0, dt);
                self.relax(dt);
                if w.calm {
                    self.opacity -= dt / 0.12;
                } else {
                    self.roll = (self.roll + dt / 0.24).min(1.0);
                    if self.roll > 0.72 {
                        self.opacity -= dt / 0.13;
                    }
                }
                self.dead = self.opacity <= 0.0;
            }
        }
        if self.phase != Phase::Tossed {
            self.roll = approach(self.roll, self.roll_goal, 16.0, dt);
        }
        let (lo, hi) = self.shape.extent(ROLL_DIR);
        self.roll_line = lerp(lo, hi, self.roll * (2.0 - self.roll));
        self.ripple_phase += dt * 17.0;
    }

    /// Straighten up once it's back on the desktop.
    fn settle(&mut self, dt: f32) {
        self.angle = approach(self.angle, self.angle.clamp(-0.045, 0.045), 10.0, dt);
        self.bend = self.bend * (-24.0 * dt).exp();
        self.ripple = approach(self.ripple, 0.0, 18.0, dt);
        self.peel_mix = approach(self.peel_mix, 1.0, 22.0, dt);
    }

    fn relax(&mut self, dt: f32) {
        self.peel_mix = approach(self.peel_mix, 0.0, 13.0, dt);
        self.bend = self.bend * (-6.0 * dt).exp();
    }

    fn tick_held(&mut self, dt: f32, w: &World, fx: &mut Vec<Fx>) {
        let (_, hi) = self.shape.extent(self.peel_dir);
        if self.picked {
            self.picked = false;
            fx.push(Fx::Pop);
        }
        let was = self.peel.x;
        self.peel.x = approach(self.peel.x, hi * 2.0 + 300.0, 6.5, dt);
        self.peel.v = (self.peel.x - was) / dt;
        self.curl = approach(self.curl, 0.15, 11.0, dt);
        self.curl_r = approach(self.curl_r, 260.0, 9.0, dt);
        self.peel_mix = approach(self.peel_mix, 0.0, 9.0, dt);
        self.lift.step(HOLD, 15.0, if w.calm { 1.0 } else { 0.5 }, dt);
        self.lift.x = self.lift.x.max(0.0);

        let k = 1.0 - (-dt * 16.0).exp();
        self.grab += (self.grab_goal - self.grab) * k;

        // It dangles: speeding up or slowing down swings the free end.
        let arm = (-self.grab).rot(self.angle);
        let half = self.shape.half();
        let inertia = half.dot(half) * 0.45 + arm.dot(arm);
        let push = self.hand_a * -0.55 + self.hand_v * -5.0;
        let mut twist = arm.cross(push) / inertia;
        if w.calm {
            twist = 0.0;
        }
        self.spin += (twist - self.angle * 95.0 - self.spin * 8.5) * dt;
        self.spin = self.spin.clamp(-14.0, 14.0);
        self.angle = (self.angle + self.spin * dt).clamp(-0.9, 0.9);

        // Exactly under the cursor, always. Any lag here feels like glue.
        self.pos = self.cursor - self.grab.rot(self.angle) * self.zoom;
        if self.roll > 0.0 {
            // A roll is thin, so keep it in your hand instead of off to the side.
            self.pos += (ROLL_DIR * ((self.grab.dot(ROLL_DIR) - self.roll_line) * self.roll)).rot(self.angle) * self.zoom;
        }

        self.fly_shape(self.hand_v, dt, w);
        self.watch_for_shaking(w, fx);
    }

    /// Bend and flutter from moving through the air at `v`.
    fn fly_shape(&mut self, v: V2, dt: f32, w: &World) {
        let k = if w.calm { 0.25 } else { 1.0 };
        let want = (v.rot(-self.angle) * (-2.6e-6 * k)).clamp_len(0.0062);
        self.bend_v += ((want - self.bend) * 520.0 - self.bend_v * 20.0) * dt;
        self.bend += self.bend_v * dt;
        let flap = smoothstep(500.0, 3200.0, v.len()) * 9.0 * k;
        self.ripple = approach(self.ripple, flap, 12.0, dt);
    }

    /// Shake it back and forth hard enough and it rolls up.
    fn watch_for_shaking(&mut self, _w: &World, fx: &mut Vec<Fx>) {
        let now = self.clock;
        self.turns.retain(|(t, _)| now - t < 0.75);
        let speed = self.hand_v.len();
        if speed > 850.0 {
            let dir = self.hand_v * (1.0 / speed);
            let turned = self.turns.last().is_none_or(|(_, d)| d.dot(dir) < -0.5);
            if turned {
                self.turns.push((now, dir));
                if self.turns.len() >= 6 && self.roll_goal < 1.0 {
                    self.roll_goal = (self.roll_goal + 0.36).min(1.0);
                    fx.push(Fx::Bin);
                }
            }
        }
    }

    fn tick_flying(&mut self, dt: f32, w: &World, fx: &mut Vec<Fx>) {
        self.peel_mix = approach(self.peel_mix, 0.0, 12.0, dt);
        self.vel = self.vel * (-5.2 * dt).exp();
        self.pos += self.vel * dt;
        self.spin *= (-5.0 * dt).exp();
        self.angle = (self.angle + self.spin * dt).clamp(-0.9, 0.9);
        self.fly_shape(self.vel, dt, w);
        // A throw stops with most of it showing. Placed slowly, it can hang off
        // the edge if that's where you put it.
        let half = self.shape.half() * (0.62 * self.zoom);
        self.stay_inside(w, if self.vel.len() > 420.0 { half } else { V2::default() });

        if self.vel.len() > 420.0 {
            self.lift.step(HOLD * 0.8, 15.0, 0.8, dt);
            return;
        }
        // Slow enough: down it goes, picking up speed on the way.
        self.lift.v = self.lift.v.min(0.0) - 5200.0 * dt;
        self.lift.x += self.lift.v * dt;
        self.bend = self.bend * (-20.0 * dt).exp();
        self.ripple = approach(self.ripple, 0.0, 25.0, dt);
        if self.lift.x <= 0.0 {
            let hit = (-self.lift.v / 700.0).clamp(0.25, 1.0);
            self.lift = Spring::default();
            self.vel = V2::default();
            self.phase = Phase::Stuck;
            self.spin = 0.0;
            self.peel = Spring::default();
            self.peel_mix = 1.0;
            self.curl_r = CURL_R;
            self.rest_corner = 0.0;
            if !w.calm {
                self.squash.v = 26.0 * hit;
                self.bubbles = 1.0;
            }
            fx.push(Fx::Stick(hit));
        }
    }

    pub fn keep_on_screen(&mut self, w: &World) {
        self.stay_inside(w, V2::default());
    }

    fn stay_inside(&mut self, w: &World, margin: V2) {
        let screens: Vec<(V2, V2)> = w
            .screens
            .iter()
            .map(|s| {
                let half = (s.1 - s.0) * 0.45;
                let m = v2(margin.x.min(half.x), margin.y.min(half.y));
                (s.0 + m, s.1 - m)
            })
            .collect();
        let inside = |s: &(V2, V2), p: V2| p.x >= s.0.x && p.y >= s.0.y && p.x <= s.1.x && p.y <= s.1.y;
        if screens.is_empty() || screens.iter().any(|s| inside(s, self.pos)) {
            return;
        }
        let clamp = |s: &(V2, V2)| v2(self.pos.x.clamp(s.0.x, s.1.x), self.pos.y.clamp(s.0.y, s.1.y));
        let near = screens
            .iter()
            .map(clamp)
            .min_by(|a, b| (*a - self.pos).len().total_cmp(&(*b - self.pos).len()))
            .unwrap();
        if near.x != self.pos.x {
            self.vel.x *= -0.35;
        }
        if near.y != self.pos.y {
            self.vel.y *= -0.35;
        }
        self.pos = near;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shape::{cut, Image};

    fn world() -> World {
        World { calm: false, screens: vec![(v2(0.0, 0.0), v2(1920.0, 1080.0))] }
    }
    fn sticker() -> Sticker {
        let img = Image { w: 800, h: 600, px: vec![0; 800 * 600 * 4] };
        let path = [v2(300.0, 200.0), v2(500.0, 200.0), v2(500.0, 320.0), v2(300.0, 320.0)];
        let (s, i, c) = cut(&img, &path, 9.0).unwrap();
        Sticker::new(1, Arc::new(s), Arc::new(i), c)
    }
    fn run(s: &mut Sticker, secs: f32, fx: &mut Vec<Fx>) {
        for _ in 0..(secs * 60.0) as usize {
            s.update(1.0 / 60.0, &world(), fx);
        }
    }
    fn drag(s: &mut Sticker, to: V2, secs: f32, fx: &mut Vec<Fx>) {
        let (from, n) = (s.cursor, (secs * 60.0) as usize);
        for i in 1..=n {
            s.drag(from + (to - from) * (i as f32 / n as f32));
            s.update(1.0 / 60.0, &world(), fx);
        }
    }

    #[test]
    fn comes_to_rest_so_we_can_stop_drawing() {
        let (mut s, mut fx) = (sticker(), vec![]);
        run(&mut s, 3.0, &mut fx);
        assert!(s.at_rest(), "{:?} {:?}", s.peel, s.squash);
    }

    #[test]
    fn follows_the_hand_from_the_first_frame() {
        let (mut s, mut fx) = (sticker(), vec![]);
        run(&mut s, 1.0, &mut fx);
        let (start, at) = (s.pos, v2(310.0, 260.0));
        s.grab(at);
        for i in 1..=30 {
            let to = at + v2(4.0 * i as f32, 0.0);
            s.drag(to);
            s.update(1.0 / 60.0, &world(), &mut fx);
            assert!((s.pos + s.grab.rot(s.angle) - to).len() < 0.01, "lagging on frame {i}");
        }
        assert!(s.pos.x > start.x + 100.0 && fx.contains(&Fx::Pop));
    }

    #[test]
    fn peels_from_any_side_in_any_direction() {
        for grab in [v2(302.0, 260.0), v2(498.0, 260.0), v2(400.0, 202.0), v2(400.0, 260.0)] {
            for k in 0..8 {
                let (mut s, mut fx) = (sticker(), vec![]);
                run(&mut s, 0.5, &mut fx);
                s.grab(grab);
                let to = v2(900.0, 540.0) + v2(400.0, 0.0).rot(k as f32 * 0.785);
                drag(&mut s, to, 0.6, &mut fx);
                run(&mut s, 0.6, &mut fx);
                assert_eq!(s.phase, Phase::Held, "{grab:?} {k}");
                let held = s.pos + s.grab.rot(s.angle);
                assert!((held - to).len() < 2.0, "not under the cursor: {held:?} {to:?}");
                s.release();
                run(&mut s, 3.0, &mut fx);
                assert!(s.at_rest() && s.pos.x.is_finite());
                assert!(matches!(fx.last(), Some(Fx::Stick(_))));
            }
        }
    }

    #[test]
    fn hard_throws_stay_on_screen() {
        let (mut s, mut fx) = (sticker(), vec![]);
        s.grab(v2(400.0, 260.0));
        drag(&mut s, v2(900.0, 500.0), 0.5, &mut fx);
        drag(&mut s, v2(1850.0, 900.0), 0.08, &mut fx);
        s.release();
        run(&mut s, 3.0, &mut fx);
        assert!(s.at_rest());
        assert!(s.pos.x <= 1920.0 && s.pos.y <= 1080.0);
    }

    #[test]
    fn shaking_rolls_it_up_but_normal_dragging_does_not() {
        let (mut s, mut fx) = (sticker(), vec![]);
        s.grab(v2(400.0, 260.0));
        drag(&mut s, v2(900.0, 500.0), 0.5, &mut fx);
        for i in 0..4 {
            drag(&mut s, v2(if i % 2 == 0 { 1300.0 } else { 900.0 }, 500.0), 0.35, &mut fx);
        }
        assert!(!fx.contains(&Fx::Bin));
        for i in 0..14 {
            drag(&mut s, v2(if i % 2 == 0 { 1080.0 } else { 900.0 }, 500.0), 0.08, &mut fx);
        }
        assert!(s.roll_goal >= 1.0, "{}", s.roll_goal);
        s.release();
        run(&mut s, 3.0, &mut fx);
        assert!(s.dead);
    }

    #[test]
    fn changing_shape_in_your_hand_keeps_hold_of_it() {
        let (mut s, mut fx) = (sticker(), vec![]);
        s.grab(v2(306.0, 210.0));
        let to = v2(900.0, 500.0);
        drag(&mut s, to, 0.3, &mut fx);
        let small = Arc::new(Shape::rounded(v2(60.0, 60.0), 30.0, 7.0));
        s.become_(small, s.face.clone(), v2(0.0, 0.0));
        for _ in 0..60 {
            s.update(1.0 / 60.0, &world(), &mut fx);
            assert!((s.pos + s.grab.rot(s.angle) - to).len() < 0.01);
        }
        assert!(s.was.is_none() && s.shape.hit(s.grab), "holding thin air: {:?}", s.grab);
        s.release();
        run(&mut s, 2.0, &mut fx);
        assert!(s.at_rest());
    }

    #[test]
    fn calm_mode_does_not_wobble() {
        let calm = World { calm: true, ..world() };
        let (mut s, mut fx) = (sticker(), vec![]);
        s.grab(v2(400.0, 260.0));
        for i in 0..60 {
            s.drag(v2(400.0 + i as f32 * 12.0, 260.0));
            s.update(1.0 / 60.0, &calm, &mut fx);
        }
        assert_eq!(s.phase, Phase::Held);
        assert!(s.angle.abs() < 0.01);
    }
}
