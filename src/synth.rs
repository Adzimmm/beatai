//! The instruments. One `Voice` is one sounding note; `Voice::render` adds it to a bus.

use crate::audio::Sample;
use crate::dsp::*;
use crate::song::Shape;
use crate::sounds::Kind;
use std::f32::consts::PI;
use std::sync::Arc;

pub const BLOCK: usize = 64;

/// A sine that fades by itself: one partial of a drum skin or a bell.
#[derive(Clone, Copy, Default)]
struct Ring {
    x: f32,
    y: f32,
    c: f32,
    s: f32,
    l: f32,
    r: f32,
}
impl Ring {
    fn new(f: f32, amp: f32, t60: f32, pan: f32, sr: f32) -> Ring {
        if f > sr * 0.45 {
            return Ring::default();
        }
        let k = fall(t60, sr);
        let (s, c) = (2.0 * PI * f / sr).sin_cos();
        Ring { x: 0.0, y: amp, c: c * k, s: s * k, l: 1.0 - pan.max(0.0), r: 1.0 + pan.min(0.0) }
    }
    #[inline]
    fn run(&mut self) -> f32 {
        let v = self.x;
        self.x = v * self.c + self.y * self.s;
        self.y = self.y * self.c - v * self.s;
        v
    }
}

/// Noise through a filter, with a short rise and a fade; can strike several times (a clap).
#[derive(Clone, Copy, Default)]
struct Burst {
    lvl: f32,
    k: f32,
    rise: f32,
    up: f32,
    f: Svf,
    mode: u8,
    again: u32,
    gap: u32,
    t: u32,
    peak: f32,
    tail: f32,
}
#[derive(Clone, Copy)]
enum Pass {
    Low,
    Band,
    High,
}
impl Burst {
    fn new(pass: Pass, f: f32, q: f32, peak: f32, t60: f32, sr: f32) -> Burst {
        Burst { lvl: peak, k: fall(t60, sr), rise: 0.0, up: 1.0 / (0.0006 * sr), f: Svf::at(f, q, sr), mode: pass as u8, peak, ..Default::default() }
    }
    #[inline]
    fn run(&mut self, n: f32) -> f32 {
        if self.again > 0 {
            self.t += 1;
            if self.t == self.gap {
                self.t = 0;
                self.again -= 1;
                self.lvl = self.peak;
                self.rise = 0.0;
                if self.again == 0 {
                    self.k = self.tail;
                }
            }
        }
        self.rise = (self.rise + self.up).min(1.0);
        let (l, b, h) = self.f.run(n);
        let v = match self.mode {
            0 => l,
            1 => b,
            _ => h,
        } * self.lvl
            * self.rise;
        self.lvl *= self.k;
        v
    }
}

/// Everything that is struck and left to ring.
#[derive(Clone, Copy)]
struct Perc {
    rings: [Ring; 8],
    n: usize,
    ph: f32,
    dt: f32,
    drop: f32,
    dk: f32,
    lvl: f32,
    lk: f32,
    burst: [Burst; 2],
    warm: f32,
    life: f32,
}

/// Everything that is blown, bowed or held.
#[derive(Clone, Copy)]
struct Tone {
    kind: Kind,
    dt: f32,
    cur: f32,
    gk: f32,
    ph: [f32; 4],
    env: f32,
    up: f32,
    rk: f32,
    off: bool,
    flt: [Svf; 3],
    fe: f32,
    fk: f32,
    vib: f32,
    vr: f32,
    vd: f32,
    vt: f32,
    vk: f32,
    vel: f32,
    chiff: f32,
    ck: f32,
}

/// One plucked string: a loop of delay that loses a little brightness each time round.
#[derive(Clone, Copy, Default)]
struct Wire {
    at: usize,
    len: usize,
    i: usize,
    b: f32,
    g: f32,
    last: f32,
    c: f32,
    ax: f32,
    ay: f32,
}
impl Wire {
    fn pluck(at: usize, f: f32, bright: f32, t60: f32, vel: f32, buf: &mut [f32], rng: &mut Rng, sr: f32) -> Wire {
        let room = buf.len() / 2;
        let b = 0.5 - 0.28 * bright;
        let d = (sr / f - b).clamp(3.0, room as f32 - 2.0);
        let len = (d - 0.2) as usize;
        let frac = d - len as f32;
        let w = &mut buf[at..at + len];
        let (mut lp, k) = (0.0, 0.25 + 0.6 * bright * vel);
        for v in w.iter_mut() {
            lp += (rng.white() - lp) * k;
            *v = lp;
        }
        // plucked near the bridge, and with nothing left standing still
        let pick = ((len as f32) * 0.17) as usize + 1;
        for i in (pick..len).rev() {
            w[i] -= w[i - pick];
        }
        let mean = w.iter().sum::<f32>() / len as f32;
        let top = w.iter().fold(1e-3f32, |a, v| a.max((v - mean).abs()));
        w.iter_mut().for_each(|v| *v = (*v - mean) / top * vel);
        Wire { at, len, i: 0, b, g: 10f32.powf(-3.0 / (t60 * f)), last: 0.0, c: (1.0 - frac) / (1.0 + frac), ax: 0.0, ay: 0.0 }
    }
    #[inline]
    fn run(&mut self, buf: &mut [f32]) -> f32 {
        let d = buf[self.at + self.i];
        let v = (d * (1.0 - self.b) + self.last * self.b) * self.g;
        self.last = d;
        let y = self.c * (v - self.ay) + self.ax;
        (self.ax, self.ay) = (v, y);
        buf[self.at + self.i] = y;
        self.i += 1;
        if self.i == self.len {
            self.i = 0;
        }
        d
    }
}

#[derive(Clone, Copy)]
struct Strings {
    w: [Wire; 2],
    body: [Svf; 2],
    env: f32,
    rk: f32,
    off: bool,
    quiet: u32,
}

/// Electric piano: two sines, one bending the other.
#[derive(Clone, Copy)]
struct Tines {
    ph: f32,
    dt: f32,
    lvl: f32,
    lk: f32,
    bend: f32,
    bk: f32,
    tine: f32,
    tk: f32,
    trem: f32,
    td: f32,
    env: f32,
    rk: f32,
    off: bool,
}

struct Play {
    s: Arc<Sample>,
    at: f64,
    rate: f64,
    lvl: f32,
    env: f32,
    rk: f32,
    off: bool,
    gated: bool,
}

enum Core {
    Off,
    Perc(Perc),
    Tone(Tone),
    Strings(Strings),
    Tines(Tines),
    Play(Play),
}

pub struct Start<'a> {
    pub kind: Kind,
    pub sample: Option<&'a Arc<Sample>>,
    pub pitch: u8,
    pub vel: f32,
    /// samples until the note is let go; `u64::MAX` while a key is held
    pub gate: u64,
    /// samples before it begins
    pub wait: u32,
    pub shape: &'a Shape,
    /// pitch to slide from
    pub from: Option<f32>,
}

pub struct Voice {
    pub on: bool,
    /// id of the channel it belongs to, and that channel's place in the plan
    pub cid: u32,
    pub ch: usize,
    pub pitch: u8,
    /// played by hand, so the transport leaves it alone
    pub live: bool,
    pub born: u64,
    pub freq: f32,
    wait: u32,
    gate: u64,
    rest: u64,
    core: Core,
    rng: Rng,
    buf: Vec<f32>,
    rise: f32,
    up: f32,
    cut: f32,
    ck: f32,
    pub level: f32,
}

impl Voice {
    pub fn new(sr: f32, seed: u32) -> Voice {
        Voice {
            on: false, cid: 0, ch: 0, pitch: 60, live: false, born: 0, freq: 0.0, wait: 0, gate: 0, rest: 0, core: Core::Off, rng: Rng::new(seed + 1),
            buf: vec![0.0; (sr / 26.0) as usize * 2], rise: 1.0, up: 1.0, cut: 1.0, ck: 1.0, level: 0.0,
        }
    }

    pub fn start(&mut self, s: &Start, sr: f32) {
        let sh = s.shape;
        let m = s.pitch as f32 + sh.tune;
        let r = ((m - 60.0) / 12.0).exp2();
        let f = hz(m).min(sr * 0.4);
        let rel = ((sh.release - 0.5) * 6.0).exp2();
        let v = s.vel.clamp(0.0, 1.0);
        self.on = true;
        self.pitch = s.pitch;
        self.wait = s.wait;
        self.gate = s.gate;
        self.rest = 0;
        self.freq = f;
        (self.cut, self.ck) = (1.0, 1.0);
        let a = sh.attack * sh.attack * 1.6;
        (self.rise, self.up) = if a > 0.001 { (0.0, 1.0 / (a * sr)) } else { (1.0, 1.0) };
        self.level = v;
        if let Some(smp) = s.sample {
            let secs = smp.data.len() as f32 / smp.rate;
            self.core = Core::Play(Play { s: smp.clone(), at: 0.0, rate: (r * smp.rate / sr) as f64, lvl: v, env: 1.0, rk: fall(0.07 * rel * if smp.looped { 8.0 } else { 1.0 }, sr), off: false, gated: smp.looped || secs > 2.5 });
            return;
        }
        let mut p = Perc { rings: [Ring::default(); 8], n: 0, ph: 0.0, dt: 0.0, drop: 0.0, dk: 1.0, lvl: 0.0, lk: 0.0, burst: [Burst::default(); 2], warm: 0.0, life: 1.0 };
        let quick = |t: f32| (-1.0 / (t * sr)).exp();
        let tone = |a: f32, r: f32, vib: (f32, f32), fk: f32| {
            let from = s.from.map_or(1.0, |g| g / f);
            Tone {
                kind: s.kind, dt: f / sr, cur: f / sr * from, gk: ease(if s.from.is_some() { 0.028 } else { 0.02 }, sr), ph: [0.0, 0.37, 0.71, 0.13], env: 0.0,
                up: 1.0 / (if s.from.is_some() { a * 0.35 } else { a } * sr), rk: fall(r * rel, sr), off: false, flt: [Svf::default(); 3], fe: 1.0, fk: quick(fk),
                vib: 0.0, vr: vib.0 / sr, vd: vib.1, vt: -0.18, vk: 1.0 / sr, vel: v, chiff: if s.from.is_some() { 0.25 } else { 1.0 }, ck: quick(0.022),
            }
        };
        self.core = match s.kind {
            Kind::Skin { f, d, n, b } => {
                let f = f * r;
                (p.dt, p.drop, p.dk) = (f / sr, 0.16 + 0.44 * v, quick(0.011));
                (p.lvl, p.lk) = (0.8 * v, fall(d * rel, sr));
                for (i, (q, a, t)) in [(1.593, 0.34, 0.7), (2.136, 0.22, 0.55), (2.653, 0.14, 0.44), (3.156, 0.09, 0.36)].into_iter().enumerate() {
                    p.rings[i] = Ring::new(f * q, a * v * (0.45 + 0.55 * v), d * t * rel, 0.0, sr);
                }
                p.n = 4;
                p.burst[0] = Burst::new(Pass::Band, b * r.sqrt(), 0.8, n * 1.15 * v.powf(1.3), 0.075 * rel.min(2.0), sr);
                p.burst[1] = Burst::new(Pass::Low, f * 3.5, 0.7, 0.5 * v, 0.03, sr);
                Core::Perc(p)
            }
            Kind::Kick => {
                (p.dt, p.drop, p.dk) = (47.0 * r / sr, 2.5, quick(0.026));
                (p.lvl, p.lk, p.warm) = (1.05 * v, fall(0.46 * rel, sr), 0.5);
                p.burst[0] = Burst::new(Pass::Band, 3400.0, 0.7, 0.35 * v * v, 0.014, sr);
                Core::Perc(p)
            }
            Kind::Snare => {
                (p.dt, p.drop, p.dk) = (184.0 * r / sr, 0.5, quick(0.012));
                (p.lvl, p.lk) = (0.5 * v, fall(0.15 * rel, sr));
                p.rings[0] = Ring::new(331.0 * r, 0.26 * v, 0.12 * rel, 0.0, sr);
                p.n = 1;
                p.burst[0] = Burst::new(Pass::High, 1700.0, 0.6, 0.55 * v, 0.24 * rel, sr);
                p.burst[1] = Burst::new(Pass::Band, 4600.0, 0.8, 0.3 * v * v, 0.1 * rel, sr);
                Core::Perc(p)
            }
            Kind::Clap => {
                let mut b = Burst::new(Pass::Band, 1250.0 * r, 1.0, 1.25 * v, 0.05, sr);
                (b.again, b.gap, b.tail) = (3, (0.0105 * sr) as u32, fall(0.26 * rel, sr));
                p.burst[0] = b;
                p.burst[1] = Burst::new(Pass::High, 3200.0, 0.7, 0.14 * v, 0.12 * rel, sr);
                Core::Perc(p)
            }
            Kind::Hat { d } => {
                for (i, f) in [3170.0, 4180.0, 5410.0, 6230.0, 7870.0, 9440.0, 11300.0].into_iter().enumerate() {
                    let i7 = i as f32 / 6.0;
                    p.rings[i] = Ring::new(f * r, (0.05 + 0.02 * i7) * v, d * rel * (0.95 - 0.35 * i7), if i & 1 == 0 { 0.3 } else { -0.3 }, sr);
                }
                p.n = 7;
                p.burst[0] = Burst::new(Pass::High, 7300.0 * r.min(1.4), 0.7, 0.34 * v, d * rel, sr);
                p.burst[1] = Burst::new(Pass::Band, 4000.0, 1.2, 0.12 * v, 0.03, sr);
                Core::Perc(p)
            }
            Kind::Tom => {
                (p.dt, p.drop, p.dk) = (96.0 * r / sr, 0.65, quick(0.04));
                (p.lvl, p.lk, p.warm) = (0.85 * v, fall(0.55 * rel, sr), 0.2);
                p.rings[0] = Ring::new(153.0 * r, 0.2 * v, 0.26 * rel, 0.0, sr);
                p.n = 1;
                p.burst[0] = Burst::new(Pass::Band, 1100.0, 0.8, 0.28 * v, 0.03, sr);
                Core::Perc(p)
            }
            Kind::Shake => {
                let mut b = Burst::new(Pass::High, 5600.0 * r.min(1.5), 0.7, 0.55 * v, 0.095 * rel, sr);
                b.up = 1.0 / (0.012 * sr);
                p.burst[0] = b;
                Core::Perc(p)
            }
            Kind::Bell(q) => {
                // high bells fade sooner than low ones
                let len = (260.0 / f).powf(0.22) * rel;
                for (i, [k, a, t]) in q.iter().take(8).enumerate() {
                    let bright = if i < 2 { 1.0 } else { 0.35 + 0.75 * v };
                    p.rings[i] = Ring::new(f * k, a * 0.34 * v * bright, t * len, if i == 0 { 0.0 } else if i & 1 == 0 { 0.35 } else { -0.35 }, sr);
                }
                p.n = q.len().min(8);
                p.burst[0] = Burst::new(Pass::Low, (f * 5.0).min(5200.0), 0.8, 0.2 * v * v, 0.022, sr);
                Core::Perc(p)
            }
            Kind::Sub => {
                (p.dt, p.drop, p.dk) = (f / sr, 1.1, quick(0.016));
                (p.lvl, p.lk, p.warm) = (0.85 * v, fall(1.7 * rel, sr), 0.9);
                Core::Perc(p)
            }
            Kind::Bass => Core::Tone(tone(0.006, 0.09, (0.0, 0.0), 0.075)),
            Kind::Lead => Core::Tone(tone(0.008, 0.18, (5.6, 0.006), 0.16)),
            Kind::Blow => Core::Tone(tone(0.065, 0.2, (5.2, 0.009), 0.1)),
            Kind::Reed => Core::Tone(tone(0.03, 0.12, (6.0, 0.012), 0.1)),
            Kind::Bow => Core::Tone(tone(0.15, 0.34, (4.9, 0.007), 0.1)),
            Kind::Pad | Kind::Rain | Kind::Crickets | Kind::Wind => {
                let long = if s.gate == u64::MAX { 1.0 } else { s.gate as f32 / sr * 0.5 };
                Core::Tone(tone(long.clamp(0.03, 0.75), 1.3, (0.23, 0.0), 0.8))
            }
            Kind::Pluck => {
                let half = self.buf.len() / 2;
                let t60 = (3.4 * (220.0 / f).powf(0.45)).clamp(0.7, 6.0) * rel;
                let bright = (0.45 + 0.4 * v).min(0.9);
                let w = [
                    Wire::pluck(0, f * 0.9991, bright, t60, v, &mut self.buf, &mut self.rng, sr),
                    Wire::pluck(half, f * 1.0009, bright, t60 * 0.93, v * 0.8, &mut self.buf, &mut self.rng, sr),
                ];
                Core::Strings(Strings { w, body: [Svf::at(210.0, 1.6, sr), Svf::at(520.0, 1.4, sr)], env: 1.0, rk: fall(0.25 * rel, sr), off: false, quiet: 0 })
            }
            Kind::Keys => Core::Tines(Tines {
                ph: 0.0, dt: f / sr, lvl: 0.42 * v, lk: fall((5.0 * (200.0 / f).powf(0.4)).clamp(1.0, 7.0) * rel, sr), bend: 0.9 * v + 0.15, bk: fall(1.6, sr),
                tine: 0.5 * v * v, tk: fall(0.3, sr), trem: 0.0, td: 4.4 / sr, env: 1.0, rk: fall(0.22 * rel, sr), off: false,
            }),
        };
    }

    /// Lets the note go.
    pub fn release(&mut self) {
        self.gate = 0;
        match &mut self.core {
            Core::Tone(t) => t.off = true,
            Core::Strings(t) => t.off = true,
            Core::Tines(t) => t.off = true,
            Core::Play(t) => t.off = t.gated,
            _ => {}
        }
    }

    /// Fades it out quickly, whatever it is.
    pub fn choke(&mut self, secs: f32, sr: f32) {
        if self.wait > 0 {
            self.on = false;
        }
        self.ck = self.ck.min(fall(secs, sr));
    }
    pub fn choked(&self) -> bool {
        self.ck < 1.0
    }
    pub fn held(&self) -> bool {
        self.gate == u64::MAX
    }
    /// Samples until it is let go.
    pub fn left(&self) -> u64 {
        self.gate
    }
    /// Samples since it was let go.
    pub fn rested(&self) -> u64 {
        self.rest
    }

    pub fn render(&mut self, out: &mut [Frame], sr: f32) {
        let skip = (self.wait as usize).min(out.len());
        self.wait -= skip as u32;
        let out = &mut out[skip..];
        if out.is_empty() {
            return;
        }
        let mut tmp = [[0.0f32; 2]; BLOCK];
        let n = out.len();
        let first = self.gate.min(n as u64) as usize;
        let mut alive = first == 0 || self.run(&mut tmp[..first], sr);
        if self.gate != u64::MAX && self.gate <= n as u64 {
            self.release();
            alive = first == n || self.run(&mut tmp[first..n], sr);
        } else if self.gate != u64::MAX {
            self.gate -= n as u64;
        }
        if self.gate == 0 {
            self.rest += n as u64;
        }
        let mut top = 0f32;
        for (o, t) in out.iter_mut().zip(&tmp[..n]) {
            self.rise = (self.rise + self.up).min(1.0);
            self.cut *= self.ck;
            let g = self.rise * self.cut;
            o[0] += t[0] * g;
            o[1] += t[1] * g;
            top = top.max(t[0].abs() * g);
        }
        self.level = top;
        self.on = alive && self.cut > 6e-4;
        if !self.on {
            self.core = Core::Off;
        }
    }

    fn run(&mut self, out: &mut [Frame], sr: f32) -> bool {
        let rng = &mut self.rng;
        match &mut self.core {
            Core::Off => false,
            Core::Perc(p) => {
                for o in out.iter_mut() {
                    let noise = rng.white();
                    let mut v = 0.0;
                    if p.lvl > 1e-5 {
                        v = sin1(p.ph) * p.lvl;
                        step(&mut p.ph, p.dt * (1.0 + p.drop));
                        p.drop *= p.dk;
                        p.lvl *= p.lk;
                    }
                    if p.warm > 0.0 {
                        v += (soft(v * 2.2) * 0.72 - v) * p.warm;
                    }
                    v += p.burst[0].run(noise) + if p.burst[1].lvl > 1e-5 { p.burst[1].run(noise) } else { 0.0 };
                    let (mut l, mut r) = (v, v);
                    for k in &mut p.rings[..p.n] {
                        let x = k.run();
                        l += x * k.l;
                        r += x * k.r;
                    }
                    *o = [l, r];
                }
                let ring = p.rings[..p.n].iter().map(|r| r.x.abs() + r.y.abs()).fold(0.0, f32::max);
                p.life = p.lvl.max(ring).max(p.burst[0].lvl).max(p.burst[1].lvl);
                p.life > 7e-5
            }
            Core::Tone(t) => t.run(out, rng, sr),
            Core::Strings(s) => {
                let mut top = 0f32;
                for o in out.iter_mut() {
                    let (a, b) = (s.w[0].run(&mut self.buf), s.w[1].run(&mut self.buf));
                    let m = (a + b) * 0.5;
                    let body = s.body[0].band(m) * 0.55 + s.body[1].band(m) * 0.35;
                    if s.off {
                        s.env *= s.rk;
                    }
                    let g = s.env * 0.62;
                    *o = [(m + body + (a - b) * 0.22) * g, (m + body - (a - b) * 0.22) * g];
                    top = top.max(m.abs() * g);
                }
                s.quiet = if top < 1e-4 { s.quiet + out.len() as u32 } else { 0 };
                s.env > 6e-4 && s.quiet < 4000
            }
            Core::Tines(t) => {
                for o in out.iter_mut() {
                    let m = sin1(t.ph) * t.bend * 0.16 + sin1(t.ph * 14.0) * t.tine * 0.07;
                    let v = sin1(t.ph + m) * t.lvl * t.env;
                    step(&mut t.ph, t.dt);
                    step(&mut t.trem, t.td);
                    t.lvl *= t.lk;
                    t.bend *= t.bk;
                    t.tine *= t.tk;
                    if t.off {
                        t.env *= t.rk;
                    }
                    let w = sin1(t.trem) * 0.16;
                    *o = [v * (1.0 + w), v * (1.0 - w)];
                }
                t.lvl * t.env > 7e-5
            }
            Core::Play(p) => {
                for o in out.iter_mut() {
                    let Some(v) = p.s.at(p.at) else { return false };
                    if p.off {
                        p.env *= p.rk;
                    }
                    let g = p.lvl * p.env;
                    *o = [v[0] * g, v[1] * g];
                    p.at += p.rate;
                }
                p.env > 6e-4
            }
        }
    }
}

impl Tone {
    fn run(&mut self, out: &mut [Frame], rng: &mut Rng, sr: f32) -> bool {
        let f0 = self.dt * sr;
        for part in out.chunks_mut(16) {
            // filters follow slowly enough to be set every sixteenth sample
            match self.kind {
                Kind::Bass => self.flt[0].set((190.0 + f0) * 4.6f32.powf(self.fe) * (0.6 + 0.6 * self.vel), 1.9, sr),
                Kind::Lead => self.flt[0].set(1500.0 + 4200.0 * self.fe * self.vel + f0 * 2.0, 1.2, sr),
                Kind::Blow => {
                    self.flt[0].set(f0 * 1.5, 2.6, sr);
                    self.flt[1].set((f0 * 3.2).min(9000.0), 1.2, sr);
                }
                Kind::Reed => {
                    self.flt[0].set(1150.0, 1.5, sr);
                    self.flt[1].set(1900.0, 1.7, sr);
                    self.flt[2].set(3300.0, 2.2, sr);
                }
                Kind::Bow => {
                    self.flt[0].set(1900.0 + 700.0 * self.vel, 1.1, sr);
                    self.flt[1].set(460.0, 2.0, sr);
                    self.flt[2].set(1050.0, 2.4, sr);
                }
                _ => {
                    let c = 1350.0 + 350.0 * sin1(self.vib) + 900.0 * self.vel * self.env;
                    self.flt[0].set(c, 0.75, sr);
                    self.flt[1].set(c * 1.06, 0.75, sr);
                }
            }
            for o in part {
                self.cur += (self.dt - self.cur) * self.gk;
                self.vt += self.vk;
                step(&mut self.vib, self.vr);
                let deep = (self.vt * 3.0).clamp(0.0, 1.0);
                let wave = sin1(self.vib) * deep;
                let dt = (self.cur * (1.0 + self.vd * wave)).min(0.45);
                if self.off {
                    self.env *= self.rk;
                } else {
                    self.env = (self.env + self.up).min(1.0);
                }
                self.fe *= self.fk;
                self.chiff *= self.ck;
                let e = self.env * self.vel;
                *o = match self.kind {
                    Kind::Bass => {
                        let sub = sin1(self.ph[0]);
                        let v = self.flt[0].low(saw(&mut self.ph[0], dt) * 0.85) + sub * 0.62;
                        let v = soft(v * 1.25) * 0.5 * e;
                        [v, v]
                    }
                    Kind::Lead => {
                        let (a, b) = (saw(&mut self.ph[0], dt * 0.9962), saw(&mut self.ph[1], dt * 1.0038));
                        let c = pulse(&mut self.ph[2], dt * 0.5, 0.5) * 0.5;
                        let v = self.flt[0].low(a + b + c) * 0.17 * e;
                        let w = (a - b) * 0.022 * e;
                        [v + w, v - w]
                    }
                    Kind::Blow => {
                        let p = self.ph[0];
                        let tone = sin1(p) + sin1(p * 2.0) * (0.16 + 0.1 * self.vel) + sin1(p * 3.0) * 0.085 + sin1(p * 4.0) * 0.02;
                        self.ph[0] += dt;
                        if self.ph[0] >= 1.0 {
                            self.ph[0] -= 1.0;
                        }
                        let n = rng.white();
                        let air = self.flt[0].band(n) * 0.2 + self.flt[1].band(n) * (0.05 + 0.75 * self.chiff);
                        let v = (tone * (1.0 + 0.09 * wave) + air) * 0.3 * e;
                        [v, v]
                    }
                    Kind::Reed => {
                        let x = saw(&mut self.ph[0], dt) + pulse(&mut self.ph[1], dt * 1.003, 0.32) * 0.55;
                        let v = self.flt[0].band(x) * 0.7 + self.flt[1].band(x) + self.flt[2].band(x) * 0.5 + x * 0.05;
                        let v = v * (1.0 + 0.12 * wave) * 0.2 * e;
                        [v, v]
                    }
                    Kind::Bow => {
                        let x = saw(&mut self.ph[0], dt * 0.9972) + saw(&mut self.ph[1], dt * 1.0028) + rng.white() * (0.05 + 0.35 * self.chiff);
                        let v = self.flt[0].low(x) * 0.62 + self.flt[1].band(x) * 0.55 + self.flt[2].band(x) * 0.35;
                        let v = v * (1.0 + 0.1 * wave) * 0.155 * e;
                        [v, v]
                    }
                    _ => {
                        let (a, b, c) = (saw(&mut self.ph[0], dt * 0.9947), saw(&mut self.ph[1], dt), saw(&mut self.ph[2], dt * 1.0049));
                        let d = saw(&mut self.ph[3], dt * 2.0021) * 0.25;
                        let k = 0.105 * e;
                        [self.flt[0].low(a + b * 0.75 + d) * k, self.flt[1].low(c + b * 0.75 - d) * k]
                    }
                };
            }
        }
        !(self.off && self.env < 5e-4)
    }
}

/// Weather and insects: long seamless loops, made once.
pub fn ambience(kind: Kind, low: bool, sr: f32) -> Vec<Frame> {
    let secs = 18.0;
    let (n, blend) = ((secs * sr) as usize, (2.0 * sr) as usize);
    let mut out = vec![[0.0f32; 2]; n + blend];
    let mut r = Rng::new(match kind {
        Kind::Rain => 11,
        Kind::Crickets => 23,
        _ => 37 + low as u32,
    });
    match kind {
        Kind::Rain => {
            let mut f = [[Svf::at(1000.0, 0.45, sr), Svf::at(6200.0, 0.6, sr)], [Svf::at(1120.0, 0.45, sr), Svf::at(5900.0, 0.6, sr)]];
            let mut swell = [0.0f32; 2];
            for o in out.iter_mut() {
                for c in 0..2 {
                    let w = r.white();
                    swell[c] += (r.white() - swell[c]) * 0.00004;
                    let g = 1.0 + (swell[c] * 60.0).clamp(-0.25, 0.25);
                    o[c] = (f[c][0].band(w) * 0.17 + f[c][1].high(w) * 0.05) * g;
                }
            }
            // single drops on leaves
            let mut t = 0usize;
            while t < out.len() {
                t += (r.unit() * 0.045 * sr) as usize + 40;
                let (f, a, pan) = (1100.0 + 3600.0 * r.unit() * r.unit(), 0.1 * r.unit() * r.unit() + 0.008, r.unit());
                let mut k = Ring::new(f, a, 0.012 + 0.03 * r.unit(), 0.0, sr);
                for o in out.iter_mut().skip(t).take((0.05 * sr) as usize) {
                    let v = k.run();
                    o[0] += v * (1.0 - pan);
                    o[1] += v * pan;
                }
            }
        }
        Kind::Crickets => {
            // carrier, trill rate, chirps per second, level, place
            for (f, trill, rate, a, pan) in [(4350.0, 27.0, 1.15, 0.055, 0.3), (4720.0, 31.0, 0.83, 0.036, 0.8), (3980.0, 24.0, 1.61, 0.026, 0.12), (5230.0, 36.0, 0.57, 0.02, 0.62), (2870.0, 14.0, 0.31, 0.016, 0.45)] {
                let (mut p, mut q, mut g) = (r.unit(), r.unit(), 0.0f32);
                let mut c = r.unit();
                for o in out.iter_mut() {
                    step(&mut p, f / sr);
                    step(&mut q, trill / sr);
                    step(&mut c, rate / sr);
                    let on = if c < 0.55 { 1.0 } else { 0.0 };
                    g += (on - g) * 0.0012;
                    let v = sin1(p) * (0.5 - 0.5 * sin1(q + 0.25)).powi(2) * g * a;
                    o[0] += v * (1.0 - pan);
                    o[1] += v * pan;
                }
            }
        }
        _ => {
            // wind through trees; the low one is surf
            let mut f = [Svf::default(), Svf::default(), Svf::default(), Svf::default()];
            let len = out.len();
            for (i, o) in out.iter_mut().enumerate() {
                let t = i as f32 / sr;
                let gust = if low { (0.5 - 0.5 * sin1(t / 9.0 + 0.25)).powf(1.7) } else { 0.5 + 0.28 * sin1(t / 9.0) + 0.17 * sin1(t / 4.5 + 0.3) + 0.08 * sin1(t / 1.8) };
                if i % 32 == 0 && i < len {
                    let c = if low { 240.0 + 900.0 * gust } else { 250.0 + 420.0 * gust };
                    f[0].set(c, if low { 0.5 } else { 1.9 }, sr);
                    f[1].set(c * 1.09, if low { 0.5 } else { 1.9 }, sr);
                    f[2].set(c * 3.1, 0.8, sr);
                    f[3].set(c * 3.3, 0.8, sr);
                }
                let (a, b) = (r.white(), r.white());
                let k = 0.04 + if low { 0.4 } else { 0.62 } * gust * gust;
                o[0] = (f[0].band(a) + f[2].band(a) * 0.16 * gust) * k;
                o[1] = (f[1].band(b) + f[3].band(b) * 0.16 * gust) * k;
            }
        }
    }
    // the tail melts into the beginning, so the loop has no seam
    for i in 0..blend {
        let (x, tail) = (i as f32 / blend as f32, out[n + i]);
        let (a, b) = ((x * PI / 2.0).sin(), (x * PI / 2.0).cos());
        out[i] = [out[i][0] * a + tail[0] * b, out[i][1] * a + tail[1] * b];
    }
    out.truncate(n);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sounds::PRESETS;

    fn note(kind: Kind, pitch: u8, secs: f32) -> Vec<Frame> {
        let sr = 48000.0;
        let mut v = Voice::new(sr, 3);
        v.start(&Start { kind, sample: None, pitch, vel: 0.9, gate: (secs * sr) as u64, wait: 10, shape: &Shape::default(), from: None }, sr);
        let mut out = vec![];
        while v.on && out.len() < 48000 * 14 {
            let mut b = [[0.0; 2]; BLOCK];
            v.render(&mut b, sr);
            out.extend(b);
        }
        assert!(!v.on, "{kind:?} never ends");
        out
    }

    #[test]
    fn every_sound_speaks_and_ends() {
        for p in PRESETS.iter().filter(|p| !p.kind.ambient()) {
            let o = note(p.kind, p.root, 0.5);
            let top = o.iter().flatten().fold(0f32, |a, v| a.max(v.abs()));
            assert!(o.iter().flatten().all(|v| v.is_finite()), "{}", p.name);
            assert!(top > 0.08 && top < 1.9, "{} peaks at {top}", p.name);
            assert!(o[..10].iter().flatten().all(|v| *v == 0.0), "{} starts early", p.name);
        }
    }

    /// Strongest pitch between 40 Hz and 1.2 kHz, by comparing the wave with itself.
    fn pitch_of(o: &[Frame], sr: f32) -> f32 {
        let x: Vec<f32> = o.iter().map(|f| f[0] + f[1]).collect();
        let w = &x[9600..9600 + 8192];
        let score = |lag: usize| -> f32 {
            let (mut a, mut b) = (0.0, 1e-9);
            for i in 0..w.len() - 1300 {
                a += w[i] * w[i + lag];
                b += w[i + lag] * w[i + lag];
            }
            a / b.sqrt()
        };
        let s: Vec<f32> = (0..1290).map(|l| if l < 40 { -1.0 } else { score(l) }).collect();
        let top = s.iter().cloned().fold(0.0, f32::max);
        // the first peak that is nearly as good as the best is the period itself
        let k = (41..1288).find(|&k| s[k] > top * 0.93 && s[k] >= s[k - 1] && s[k] >= s[k + 1]).unwrap();
        let (a, b, c) = (s[k - 1], s[k], s[k + 1]);
        sr / (k as f32 + 0.5 * (a - c) / (a - 2.0 * b + c))
    }

    #[test]
    fn melodic_sounds_are_in_tune() {
        let mut off = vec![];
        for (name, m) in [("Bass", 38), ("Seruling", 69), ("Rebab", 57), ("Gambus", 45), ("Gambus", 62), ("Keys", 60), ("Lead", 64), ("Saron", 62), ("Tali", 57)] {
            let p = crate::sounds::find(name);
            let got = pitch_of(&note(p.kind, m, 1.2), 48000.0);
            // the lead carries a square an octave down, which is its true period
            let cents = 1200.0 * (got * if name == "Lead" { 2.0 } else { 1.0 } / hz(m as f32)).log2();
            off.push((name, m, got, cents));
        }
        assert!(off.iter().all(|o| o.3.abs() < 14.0), "{off:#?}");
    }

    #[test]
    fn loops_have_no_seam() {
        for (k, low) in [(Kind::Rain, false), (Kind::Crickets, false), (Kind::Wind, false), (Kind::Wind, true)] {
            let o = ambience(k, low, 48000.0);
            let rms = |s: &[Frame]| (s.iter().flatten().map(|v| v * v).sum::<f32>() / s.len() as f32 / 2.0).sqrt();
            let top = o.iter().flatten().fold(0f32, |a, v| a.max(v.abs()));
            assert!(top > 0.02 && top < 1.0, "{k:?} {top}");
            let (a, b) = (rms(&o[..4800]), rms(&o[o.len() - 4800..]));
            assert!(a / b < 2.2 && b / a < 2.2, "{k:?} {a} {b}");
        }
    }
}
