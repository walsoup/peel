//! Every sound is made on the spot, so peeling can follow your hand.

use crate::sim::Fx;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Default)]
struct Shared {
    hits: Vec<Fx>,
    /// Peel speed, 0 to 1.
    peel: f32,
    volume: f32,
}

pub struct Audio {
    shared: Arc<Mutex<Shared>>,
    stream: Option<cpal::Stream>,
    playing: bool,
    last: Instant,
    pub muted: bool,
}

impl Audio {
    pub fn new(volume: f32, muted: bool) -> Audio {
        let shared = Arc::new(Mutex::new(Shared { volume, ..Default::default() }));
        let stream = open(shared.clone());
        if stream.is_none() {
            eprintln!("peel: no usable sound output, carrying on silently");
        }
        Audio { shared, stream, playing: false, last: Instant::now(), muted }
    }

    pub fn volume(&self, v: f32) {
        if let Ok(mut s) = self.shared.lock() {
            s.volume = v;
        }
    }

    /// Call once per frame. The sound device sleeps when nothing is happening.
    pub fn frame(&mut self, hits: &[Fx], peel_speed: f32) {
        let peel = if self.muted { 0.0 } else { (peel_speed / 1500.0).clamp(0.0, 1.0) };
        let busy = !self.muted && (!hits.is_empty() || peel > 0.01);
        if let Ok(mut s) = self.shared.lock() {
            s.peel = peel;
            if busy {
                s.hits.extend_from_slice(hits);
            }
        }
        if busy {
            self.last = Instant::now();
        }
        self.idle();
        if busy && !self.playing {
            if let Some(s) = &self.stream {
                self.playing = s.play().is_ok();
            }
        }
    }

    /// Pause the device once the last sound has rung out. True when asleep.
    pub fn idle(&mut self) -> bool {
        if self.playing && self.last.elapsed() > Duration::from_millis(1300) {
            if let Some(s) = &self.stream {
                let _ = s.pause();
            }
            self.playing = false;
        }
        !self.playing
    }
}

fn open(shared: Arc<Mutex<Shared>>) -> Option<cpal::Stream> {
    let dev = cpal::default_host().default_output_device()?;
    let cfg = dev.default_output_config().ok()?;
    if cfg.sample_format() != cpal::SampleFormat::F32 {
        return None;
    }
    let ch = cfg.channels() as usize;
    let mut volume = 0.0;
    let mut synth = Synth::new(cfg.sample_rate().0 as f32);
    dev.build_output_stream(
        &cfg.into(),
        move |out: &mut [f32], _| {
            // Never wait for the drawing thread in here.
            if let Ok(mut s) = shared.try_lock() {
                volume = s.volume;
                synth.peel_goal = s.peel;
                for h in s.hits.drain(..) {
                    synth.hit(h);
                }
            }
            for f in out.chunks_mut(ch) {
                f.fill((synth.next() * volume).tanh());
            }
        },
        |e| eprintln!("peel: sound: {e}"),
        None,
    )
    .ok()
}

/// A two-pole band-pass filter.
#[derive(Default)]
struct Band {
    lo: f32,
    mid: f32,
}
impl Band {
    fn run(&mut self, x: f32, hz: f32, q: f32, rate: f32) -> f32 {
        let f = 2.0 * (std::f32::consts::PI * (hz / rate).min(0.16)).sin();
        self.lo += f * self.mid;
        let hi = x - self.lo - q * self.mid;
        self.mid += f * hi;
        self.mid
    }
}

struct Synth {
    rate: f32,
    seed: u32,
    peel_goal: f32,
    peel: f32,
    grain: f32,
    band: [Band; 4],
    /// (age in seconds, strength) for each one-shot. Negative ages are delays.
    stick: (f32, f32),
    pop: f32,
    snip: f32,
    bin: f32,
    press: f32,
    /// Age, two notes, how fast they die away, how loud.
    bell: (f32, [f32; 2], f32, f32),
    phase: f32,
}

const DONE: f32 = 9.0;

impl Synth {
    fn new(rate: f32) -> Synth {
        Synth {
            rate,
            seed: 0x9E37_79B9,
            peel_goal: 0.0,
            peel: 0.0,
            grain: 0.0,
            band: Default::default(),
            stick: (DONE, 0.0),
            pop: DONE,
            snip: DONE,
            bin: DONE,
            press: DONE,
            bell: (DONE, [440.0; 2], 9.0, 0.0),
            phase: 0.0,
        }
    }

    fn hit(&mut self, fx: Fx) {
        match fx {
            Fx::Snip => self.snip = 0.0,
            Fx::Pop => {
                self.pop = 0.0;
                self.phase = 0.0;
            }
            Fx::Stick(k) => {
                self.stick = (0.0, k);
                self.phase = 0.0;
            }
            Fx::Bin => self.bin = 0.0,
            Fx::Press => self.press = 0.0,
            Fx::Ready => self.bell = (0.0, [659.3, 987.8], 9.0, 0.10),
            Fx::Chime => self.bell = (0.0, [1046.5, 1318.5], 5.5, 0.17),
        }
    }

    fn noise(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        self.seed as f32 / u32::MAX as f32 * 2.0 - 1.0
    }

    fn next(&mut self) -> f32 {
        let dt = 1.0 / self.rate;
        let n = self.noise();
        let mut out = 0.0;

        // Glue letting go: lots of tiny snaps, faster and brighter with speed.
        self.peel += (self.peel_goal - self.peel) * 28.0 * dt;
        if self.peel > 0.002 {
            let chance = (180.0 + 2600.0 * self.peel) * dt;
            if self.noise().abs() < chance {
                self.grain = 0.4 + 0.6 * self.noise().abs();
            }
            self.grain *= 1.0 - 900.0 * dt;
            let src = n * (self.grain + 0.10);
            let hz = 1300.0 + 2600.0 * self.peel;
            out += self.band[0].run(src, hz, 0.7, self.rate) * self.peel.sqrt() * 0.55;
        }

        // Thup.
        let (t, k) = self.stick;
        if t < 0.4 {
            self.phase += (62.0 + 105.0 * (-t * 45.0).exp()) * dt;
            let body = (self.phase * std::f32::consts::TAU).sin() * (-t * 26.0).exp();
            let slap = self.band[1].run(n, 820.0, 0.9, self.rate) * (-t * 120.0).exp();
            out += (body * 0.75 + slap * 0.5) * (0.35 + 0.65 * k) * (t * 900.0).min(1.0);
            self.stick.0 += dt;
        }

        if self.pop < 0.12 {
            self.phase += (260.0 + 2600.0 * self.pop) * dt;
            out += (self.phase * std::f32::consts::TAU).sin() * (-self.pop * 60.0).exp() * 0.30 * (self.pop * 1500.0).min(1.0);
            self.pop += dt;
        }

        // Two blades.
        if self.snip < 0.2 {
            let blade = |at: f32| if self.snip > at { (-(self.snip - at) * 170.0).exp() } else { 0.0 };
            let env = blade(0.0) * 0.6 + blade(0.055);
            out += self.band[2].run(n, 5200.0, 0.55, self.rate) * env * 0.32;
            self.snip += dt;
        }

        // A button.
        if self.press < 0.05 {
            let (t, tau) = (self.press, std::f32::consts::TAU);
            out += ((t * 1900.0 * tau).sin() * 0.6 + n * 0.25) * (-t * 260.0).exp() * 0.22 * (t * 4000.0).min(1.0);
            self.press += dt;
        }

        // Two small bells, one just after the other.
        let (t, notes, fall, loud) = self.bell;
        if t < 1.1 {
            for (i, hz) in notes.into_iter().enumerate() {
                let t = t - i as f32 * 0.11;
                if t > 0.0 {
                    let w = t * hz * std::f32::consts::TAU;
                    let tone = w.sin() + 0.35 * (w * 2.76).sin() * (-t * 14.0).exp() + 0.15 * (w * 2.0).sin();
                    out += tone * (-t * fall).exp() * loud * (t * 400.0).min(1.0) * (1.0 - t / 1.1).max(0.0);
                }
            }
            self.bell.0 += dt;
        }

        // Zip: paper rolling up, quicker and brighter as it goes.
        if self.bin < 0.3 {
            let t = self.bin / 0.3;
            let env = (t * 12.0).min(1.0) * (1.0 - t) * (1.0 - t);
            out += self.band[3].run(n, 900.0 + 4200.0 * t, 0.9, self.rate) * env * 0.5;
            self.bin += dt;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sounds_are_audible_and_never_blow_up() {
        for rate in [44100.0, 48000.0, 192000.0] {
            for fx in [Fx::Snip, Fx::Pop, Fx::Stick(1.0), Fx::Bin, Fx::Press, Fx::Ready, Fx::Chime] {
                let mut s = Synth::new(rate);
                s.hit(fx);
                let peak = (0..(rate * 1.2) as usize).map(|_| s.next().abs()).fold(0.0, f32::max);
                assert!((0.03..2.5).contains(&peak), "{fx:?} at {rate}: {peak}");
                let tail = (0..1000).map(|_| s.next().abs()).fold(0.0, f32::max);
                assert!(tail < 0.02, "{fx:?} never ends: {tail}");
            }
            let mut s = Synth::new(rate);
            s.peel_goal = 1.0;
            let peak = (0..rate as usize).map(|_| s.next().abs()).fold(0.0, f32::max);
            assert!((0.03..2.5).contains(&peak), "peel at {rate}: {peak}");
        }
    }
}
