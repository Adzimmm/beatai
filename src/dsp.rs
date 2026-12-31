//! Small building blocks for sound: noise, oscillators, filters, reverb, echo, limiter.

use std::f32::consts::PI;

pub type Frame = [f32; 2];

pub fn hz(m: f32) -> f32 {
    440.0 * ((m - 69.0) / 12.0).exp2()
}

/// Per-sample factor that falls by 64 dB in `secs`.
pub fn fall(secs: f32, sr: f32) -> f32 {
    (-7.4 / (secs.max(1e-4) * sr)).exp()
}
/// Per-sample share of the way to a target, reached in about `secs`.
pub fn ease(secs: f32, sr: f32) -> f32 {
    1.0 - (-1.0 / (secs.max(1e-5) * sr)).exp()
}

/// sin(2πx) for any x, to about 1e-4.
#[inline]
pub fn sin1(x: f32) -> f32 {
    let x = x - (x + 0.5).floor(); // -.5 .. .5
    let y = x * (8.0 - 16.0 * x.abs());
    y * (0.775 + 0.225 * y.abs())
}

#[derive(Clone, Copy)]
pub struct Rng(pub u32);
impl Rng {
    pub fn new(seed: u32) -> Rng {
        Rng(seed.wrapping_mul(2654435761) | 1)
    }
    #[inline]
    pub fn bits(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0
    }
    /// 0 .. 1
    #[inline]
    pub fn unit(&mut self) -> f32 {
        (self.bits() >> 8) as f32 * (1.0 / 16777216.0)
    }
    /// -1 .. 1
    #[inline]
    pub fn white(&mut self) -> f32 {
        self.unit() * 2.0 - 1.0
    }
}

#[inline]
fn blep(t: f32, dt: f32) -> f32 {
    if t < dt {
        let x = t / dt;
        x + x - x * x - 1.0
    } else if t > 1.0 - dt {
        let x = (t - 1.0) / dt;
        x * x + x + x + 1.0
    } else {
        0.0
    }
}
#[inline]
pub fn step(ph: &mut f32, dt: f32) {
    *ph += dt;
    if *ph >= 1.0 {
        *ph -= 1.0;
    }
}
/// Band-limited saw; moves the phase on.
#[inline]
pub fn saw(ph: &mut f32, dt: f32) -> f32 {
    let v = 2.0 * *ph - 1.0 - blep(*ph, dt);
    step(ph, dt);
    v
}
/// Band-limited pulse of width `w`.
#[inline]
pub fn pulse(ph: &mut f32, dt: f32, w: f32) -> f32 {
    let p = *ph;
    let q = if p + 1.0 - w >= 1.0 { p - w } else { p + 1.0 - w };
    let v = if p < w { 1.0 } else { -1.0 } + blep(p, dt) - blep(q, dt);
    step(ph, dt);
    v
}

/// State variable filter that stays stable while its frequency moves.
#[derive(Clone, Copy, Default)]
pub struct Svf {
    a1: f32,
    a2: f32,
    a3: f32,
    k: f32,
    s1: f32,
    s2: f32,
}
impl Svf {
    pub fn at(f: f32, q: f32, sr: f32) -> Svf {
        let mut s = Svf::default();
        s.set(f, q, sr);
        s
    }
    #[inline]
    pub fn set(&mut self, f: f32, q: f32, sr: f32) {
        let g = (PI * (f / sr).clamp(1e-5, 0.49)).tan();
        self.k = 1.0 / q;
        self.a1 = 1.0 / (1.0 + g * (g + self.k));
        self.a2 = g * self.a1;
        self.a3 = g * self.a2;
    }
    /// (low, band, high); the band peaks at 1
    #[inline]
    pub fn run(&mut self, x: f32) -> (f32, f32, f32) {
        let v3 = x - self.s2;
        let v1 = self.a1 * self.s1 + self.a2 * v3;
        let v2 = self.s2 + self.a2 * self.s1 + self.a3 * v3;
        self.s1 = 2.0 * v1 - self.s1;
        self.s2 = 2.0 * v2 - self.s2;
        (v2, v1 * self.k, x - self.k * v1 - v2)
    }
    #[inline]
    pub fn low(&mut self, x: f32) -> f32 {
        self.run(x).0
    }
    #[inline]
    pub fn band(&mut self, x: f32) -> f32 {
        self.run(x).1
    }
    #[inline]
    pub fn high(&mut self, x: f32) -> f32 {
        self.run(x).2
    }
}

/// Two-pole section for the channel equaliser (RBJ shapes).
#[derive(Clone, Copy)]
pub struct Biquad {
    b: [f32; 3],
    a: [f32; 2],
    z: [Frame; 2],
}
impl Default for Biquad {
    fn default() -> Self {
        Biquad { b: [1.0, 0.0, 0.0], a: [0.0; 2], z: [[0.0; 2]; 2] }
    }
}
#[derive(Clone, Copy, PartialEq)]
pub enum Eq {
    LowShelf,
    Peak,
    HighShelf,
}
pub const EQ_AT: [(Eq, f32, f32); 3] = [(Eq::LowShelf, 130.0, 0.7), (Eq::Peak, 1000.0, 0.75), (Eq::HighShelf, 6000.0, 0.7)];

pub fn eq_coef(kind: Eq, f: f32, q: f32, db: f32, sr: f32) -> ([f32; 3], [f32; 2]) {
    let a = 10f32.powf(db / 40.0);
    let w = 2.0 * PI * (f / sr).min(0.49);
    let (s, c) = w.sin_cos();
    let al = s / (2.0 * q);
    let r = 2.0 * a.sqrt() * al;
    let (b, d) = match kind {
        Eq::Peak => ([1.0 + al * a, -2.0 * c, 1.0 - al * a], [1.0 + al / a, -2.0 * c, 1.0 - al / a]),
        Eq::LowShelf => (
            [a * ((a + 1.0) - (a - 1.0) * c + r), 2.0 * a * ((a - 1.0) - (a + 1.0) * c), a * ((a + 1.0) - (a - 1.0) * c - r)],
            [(a + 1.0) + (a - 1.0) * c + r, -2.0 * ((a - 1.0) + (a + 1.0) * c), (a + 1.0) + (a - 1.0) * c - r],
        ),
        Eq::HighShelf => (
            [a * ((a + 1.0) + (a - 1.0) * c + r), -2.0 * a * ((a - 1.0) + (a + 1.0) * c), a * ((a + 1.0) + (a - 1.0) * c - r)],
            [(a + 1.0) - (a - 1.0) * c + r, 2.0 * ((a - 1.0) - (a + 1.0) * c), (a + 1.0) - (a - 1.0) * c - r],
        ),
    };
    ([b[0] / d[0], b[1] / d[0], b[2] / d[0]], [d[1] / d[0], d[2] / d[0]])
}
/// Loudness in dB of such a section at frequency `f`, for drawing the curve.
pub fn eq_db(kind: Eq, at: f32, q: f32, db: f32, f: f32) -> f32 {
    let sr = 48000.0;
    let (b, a) = eq_coef(kind, at, q, db, sr);
    let w = 2.0 * PI * f / sr;
    let (s1, c1) = w.sin_cos();
    let (s2, c2) = (2.0 * w).sin_cos();
    let (nr, ni) = (b[0] + b[1] * c1 + b[2] * c2, -(b[1] * s1 + b[2] * s2));
    let (dr, di) = (1.0 + a[0] * c1 + a[1] * c2, -(a[0] * s1 + a[1] * s2));
    10.0 * ((nr * nr + ni * ni) / (dr * dr + di * di)).log10()
}
impl Biquad {
    pub fn set(&mut self, kind: Eq, f: f32, q: f32, db: f32, sr: f32) {
        (self.b, self.a) = eq_coef(kind, f, q, db, sr);
    }
    #[inline]
    pub fn run(&mut self, x: Frame) -> Frame {
        let mut y = [0.0; 2];
        for i in 0..2 {
            y[i] = self.b[0] * x[i] + self.z[0][i];
            self.z[0][i] = self.b[1] * x[i] - self.a[0] * y[i] + self.z[1][i];
            self.z[1][i] = self.b[2] * x[i] - self.a[1] * y[i];
        }
        y
    }
}

#[inline]
pub fn soft(x: f32) -> f32 {
    // tanh, close enough for warmth
    let x = x.clamp(-3.0, 3.0);
    x * (27.0 + x * x) / (27.0 + 9.0 * x * x)
}

struct Line {
    buf: Vec<f32>,
    i: usize,
}
impl Line {
    fn new(secs: f32, sr: f32) -> Line {
        Line { buf: vec![0.0; ((secs * sr) as usize).max(4)], i: 0 }
    }
    #[inline]
    fn read(&self) -> f32 {
        self.buf[self.i]
    }
    /// a little ahead of the end, for slow movement
    #[inline]
    fn read_at(&self, back: f32) -> f32 {
        let n = self.buf.len();
        let k = back as usize;
        let f = back - k as f32;
        let (a, b) = (self.buf[(self.i + k) % n], self.buf[(self.i + k + 1) % n]);
        a + (b - a) * f
    }
    #[inline]
    fn write(&mut self, x: f32) {
        self.buf[self.i] = x;
        self.i += 1;
        if self.i == self.buf.len() {
            self.i = 0;
        }
    }
    #[inline]
    fn allpass(&mut self, x: f32, g: f32) -> f32 {
        let d = self.read();
        let v = x - g * d;
        self.write(v);
        d + g * v
    }
}

/// A room: eight delay lines that feed each other.
pub struct Room {
    pre: [Line; 2],
    diff: [[Line; 3]; 2],
    lines: Vec<Line>,
    gain: [f32; 8],
    damp: [f32; 8],
    dk: f32,
    lo: [f32; 2],
    lk: f32,
    lfo: f32,
    lfo_d: f32,
}
impl Room {
    pub fn new(sr: f32) -> Room {
        let ms = [31.7, 37.1, 43.3, 48.9, 56.3, 63.1, 71.9, 81.7];
        let t60 = 2.6;
        let mut gain = [0.0; 8];
        for (g, m) in gain.iter_mut().zip(ms) {
            *g = 10f32.powf(-3.0 * (m / 1000.0) / t60);
        }
        let d = |a: f32, b: f32, c: f32| [Line::new(a / 1000.0, sr), Line::new(b / 1000.0, sr), Line::new(c / 1000.0, sr)];
        Room {
            pre: [Line::new(0.014, sr), Line::new(0.019, sr)],
            diff: [d(4.7, 7.9, 12.1), d(5.3, 8.6, 11.3)],
            lines: ms.iter().map(|m| Line::new(m / 1000.0, sr)).collect(),
            gain,
            damp: [0.0; 8],
            dk: 1.0 - (-2.0 * PI * 5200.0 / sr).exp(),
            lo: [0.0; 2],
            lk: 1.0 - (-2.0 * PI * 140.0 / sr).exp(),
            lfo: 0.0,
            lfo_d: 0.31 / sr,
        }
    }
    #[inline]
    pub fn run(&mut self, x: Frame) -> Frame {
        let mut ins = [0.0; 2];
        for c in 0..2 {
            self.lo[c] += (x[c] - self.lo[c]) * self.lk;
            let v = x[c] - self.lo[c];
            let p = self.pre[c].read();
            self.pre[c].write(v);
            let mut v = p;
            for l in &mut self.diff[c] {
                v = l.allpass(v, 0.62);
            }
            ins[c] = v;
        }
        step(&mut self.lfo, self.lfo_d);
        let m = 6.0 + 5.0 * sin1(self.lfo);
        let mut v = [0.0; 8];
        let mut sum = 0.0;
        for i in 0..8 {
            let r = if i == 2 { self.lines[i].read_at(m) } else if i == 5 { self.lines[i].read_at(12.0 - m) } else { self.lines[i].read() };
            self.damp[i] += (r - self.damp[i]) * self.dk;
            v[i] = self.damp[i] * self.gain[i];
            sum += v[i];
        }
        let h = sum * 0.25;
        for i in 0..8 {
            self.lines[i].write(ins[i & 1] * 0.5 + v[i] - h);
        }
        [(v[0] - v[3] + v[4] - v[7]) * 0.72, (v[1] - v[2] + v[5] - v[6]) * 0.72]
    }
}

/// Echo in time with the song, bouncing left and right.
pub struct Echo {
    buf: Vec<Frame>,
    i: usize,
    len: f32,
    goal: f32,
    lp: [f32; 2],
    hp: [f32; 2],
    lk: f32,
    hk: f32,
    sr: f32,
}
impl Echo {
    pub fn new(sr: f32) -> Echo {
        Echo { buf: vec![[0.0; 2]; (sr * 3.0) as usize], i: 0, len: sr * 0.4, goal: sr * 0.4, lp: [0.0; 2], hp: [0.0; 2], lk: 1.0 - (-2.0 * PI * 3800.0 / sr).exp(), hk: 1.0 - (-2.0 * PI * 180.0 / sr).exp(), sr }
    }
    pub fn time(&mut self, secs: f32) {
        self.goal = (secs * self.sr).clamp(64.0, self.buf.len() as f32 - 4.0);
    }
    #[inline]
    pub fn run(&mut self, x: Frame) -> Frame {
        self.len += (self.goal - self.len) * 0.0002;
        let n = self.buf.len();
        let p = self.i as f32 + n as f32 - self.len;
        let k = p as usize;
        let f = p - k as f32;
        let (a, b) = (self.buf[k % n], self.buf[(k + 1) % n]);
        let mut d = [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f];
        for c in 0..2 {
            self.lp[c] += (d[c] - self.lp[c]) * self.lk;
            self.hp[c] += (self.lp[c] - self.hp[c]) * self.hk;
            d[c] = self.lp[c] - self.hp[c];
        }
        // the first repeat leans left, the next right, and so on
        let mono = (x[0] + x[1]) * 0.5;
        self.buf[self.i] = [mono * 0.9 + x[0] * 0.1 + d[1] * 0.42, x[1] * 0.1 + d[0] * 0.42];
        self.i = (self.i + 1) % n;
        d
    }
}

/// Keeps the mix under full scale without overshoot, by looking 1.5 ms ahead.
pub struct Limiter {
    line: Vec<Frame>,
    want: Vec<f32>,
    i: usize,
    held: f32,
    sum: f32,
    box_: Vec<f32>,
    rel: f32,
    ceil: f32,
}
impl Limiter {
    pub fn new(sr: f32) -> Limiter {
        let n = (sr * 0.0015) as usize + 1;
        Limiter { line: vec![[0.0; 2]; n], want: vec![1.0; n], i: 0, held: 1.0, sum: n as f32, box_: vec![1.0; n], rel: ease(0.11, sr), ceil: 0.966 }
    }
    /// samples it holds back
    pub fn lag(&self) -> usize {
        self.line.len()
    }
    #[inline]
    pub fn run(&mut self, x: Frame) -> Frame {
        let n = self.line.len();
        let peak = x[0].abs().max(x[1].abs());
        self.want[self.i] = if peak > self.ceil { self.ceil / peak } else { 1.0 };
        let low = self.want.iter().fold(1.0f32, |a, &b| a.min(b));
        self.held = if low < self.held { low } else { self.held + (low - self.held) * self.rel };
        self.sum += self.held - self.box_[self.i];
        self.box_[self.i] = self.held;
        let y = self.line[self.i];
        self.line[self.i] = x;
        self.i += 1;
        if self.i == n {
            self.i = 0;
            self.sum = self.box_.iter().sum(); // no drift
        }
        let g = self.sum / n as f32;
        [(y[0] * g).clamp(-1.0, 1.0), (y[1] * g).clamp(-1.0, 1.0)]
    }
}

/// Squeeze: evens out loud and soft, with make-up gain.
#[derive(Clone, Copy, Default)]
pub struct Squeeze {
    env: f32,
}
impl Squeeze {
    #[inline]
    pub fn run(&mut self, x: Frame, amount: f32, up: f32, down: f32) -> Frame {
        let p = x[0].abs().max(x[1].abs());
        self.env += (p - self.env) * if p > self.env { up } else { down };
        let over = self.env / (0.5 - 0.42 * amount);
        let g = if over > 1.0 { over.powf(-0.72 * amount.sqrt()) } else { 1.0 };
        let make = 1.0 + 1.6 * amount;
        [x[0] * g * make, x[1] * g * make]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sine_is_close() {
        for i in -300..300 {
            let x = i as f32 / 97.0;
            assert!((sin1(x) - (x * 2.0 * PI).sin()).abs() < 2e-3, "{x}");
        }
    }

    #[test]
    fn limiter_never_goes_over() {
        let mut l = Limiter::new(48000.0);
        let mut r = Rng::new(7);
        for i in 0..96000 {
            let loud = if i % 9000 < 40 { 9.0 } else { 0.7 };
            let y = l.run([r.white() * loud, r.white() * loud]);
            assert!(y[0].abs() <= 1.0 && y[1].abs() <= 1.0);
        }
    }

    #[test]
    fn room_and_echo_die_away() {
        let (mut r, mut e) = (Room::new(48000.0), Echo::new(48000.0));
        let mut early = 0f32;
        let mut late = 0f32;
        for i in 0..48000 * 8 {
            let x = if i < 200 { [1.0, -1.0] } else { [0.0; 2] };
            let (a, b) = (r.run(x), e.run(x));
            let v = a[0].abs() + a[1].abs() + b[0].abs() + b[1].abs();
            assert!(v.is_finite());
            if i < 48000 { early = early.max(v) } else if i > 48000 * 7 { late = late.max(v) }
        }
        assert!(early > 0.01, "early {early}");
        assert!(late < 0.002, "late {late}");
    }

    #[test]
    fn eq_reaches_its_level() {
        assert!((eq_db(Eq::LowShelf, 130.0, 0.7, 9.0, 20.0) - 9.0).abs() < 0.4);
        assert!((eq_db(Eq::HighShelf, 6000.0, 0.7, -9.0, 20000.0) + 9.0).abs() < 0.6);
        assert!((eq_db(Eq::Peak, 1000.0, 0.75, 6.0, 1000.0) - 6.0).abs() < 0.05);
        assert!(eq_db(Eq::Peak, 1000.0, 0.75, 0.0, 300.0).abs() < 1e-3);
    }
}
