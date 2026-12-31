//! The sound engine. It lives on the audio thread: it never waits, never locks and never asks for memory.

use crate::dsp::*;
use crate::plan::{Chan, Plan, Score};
use crate::song::{Param, Shape, curve, gain_of};
use crate::sounds::Kind;
use crate::synth::{BLOCK, Start, Voice};
use crate::audio::Sample;
use rtrb::{Consumer, Producer, RingBuffer};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::*};
use std::time::Instant;

pub const STRIPS: usize = 128;
/// the strip for sounds that are only being tried
const TRY: usize = STRIPS;
const VOICES: usize = 128;

pub enum Cmd {
    Plan(Arc<Plan>),
    /// start at a step, after `count` steps of clicks
    Play { from: f64, count: f64 },
    Stop,
    Seek(f64),
    Down { ch: usize, pitch: u8, vel: f32 },
    Up { ch: usize, pitch: u8 },
    Tap { ch: usize, pitch: u8, vel: f32, secs: f32 },
    /// play a sound that is not in the song
    Try { kind: Kind, pitch: u8, sample: Option<Arc<Sample>>, vol: f32, room: f32, secs: f32 },
    Hush,
}

pub enum Report {
    /// memory to be freed elsewhere
    Trash(Arc<Plan>),
    /// a key went down or up, where the song was, and how many steps are left of the count-in
    Key { down: bool, pitch: u8, vel: f32, at: Option<f64>, count: f64 },
    /// the song played to its end
    Ended,
}

/// Numbers that both threads can see.
pub struct Shared {
    t0: Instant,
    seq: AtomicU32,
    pos: AtomicU64,
    when: AtomicU64,
    pub playing: AtomicBool,
    pub counting: AtomicBool,
    /// steps per second
    rate: AtomicU64,
    /// seconds between the engine and the ear
    pub late: AtomicU32,
    pub peaks: Vec<AtomicU32>,
    pub main: [AtomicU32; 2],
    /// the channel that a MIDI keyboard plays
    pub focus: AtomicU32,
}

fn raise(a: &AtomicU32, v: f32) {
    if v > f32::from_bits(a.load(Relaxed)) {
        a.store(v.to_bits(), Relaxed);
    }
}
/// The loudest moment since the last call.
pub fn take(a: &AtomicU32) -> f32 {
    f32::from_bits(a.swap(0, Relaxed))
}

impl Shared {
    fn new() -> Shared {
        Shared {
            t0: Instant::now(), seq: AtomicU32::new(0), pos: AtomicU64::new(0), when: AtomicU64::new(0), playing: AtomicBool::new(false), counting: AtomicBool::new(false),
            rate: AtomicU64::new(0), late: AtomicU32::new(0), peaks: (0..STRIPS).map(|_| AtomicU32::new(0)).collect(), main: [AtomicU32::new(0), AtomicU32::new(0)], focus: AtomicU32::new(0),
        }
    }
    fn publish(&self, pos: f64, rate: f64) {
        self.seq.fetch_add(1, AcqRel);
        self.pos.store(pos.to_bits(), Release);
        self.rate.store(rate.to_bits(), Release);
        self.when.store(self.t0.elapsed().as_nanos() as u64, Release);
        self.seq.fetch_add(1, AcqRel);
    }
    /// Where the song is at this moment, in steps, and how fast it moves.
    pub fn now(&self) -> (f64, f64) {
        for _ in 0..50 {
            let a = self.seq.load(Acquire);
            let (p, r, w) = (f64::from_bits(self.pos.load(Acquire)), f64::from_bits(self.rate.load(Acquire)), self.when.load(Acquire));
            if a & 1 == 0 && a == self.seq.load(Acquire) {
                let since = (self.t0.elapsed().as_nanos() as f64 - w as f64) / 1e9 - f32::from_bits(self.late.load(Relaxed)) as f64;
                return (p + r * since.clamp(-0.5, 0.25), r);
            }
            std::hint::spin_loop();
        }
        (f64::from_bits(self.pos.load(Acquire)), 0.0)
    }
}

/// The user interface's side of the engine.
pub struct Desk {
    pub tx: Producer<Cmd>,
    pub rx: Consumer<Report>,
    pub shared: Arc<Shared>,
}

struct Strip {
    id: u32,
    gain: [f32; 2],
    room: f32,
    echo: f32,
    cut: f32,
    lp: [Svf; 2],
    eq: [Biquad; 3],
    eq_db: [f32; 3],
    comp: Squeeze,
    rest: u32,
}
impl Strip {
    fn new() -> Strip {
        Strip { id: u32::MAX, gain: [-1.0; 2], room: 0.0, echo: 0.0, cut: 1.0, lp: [Svf::default(); 2], eq: [Biquad::default(); 3], eq_db: [0.0; 3], comp: Squeeze::default(), rest: 0 }
    }
}

pub struct Engine {
    sr: f32,
    plan: Arc<Plan>,
    shared: Arc<Shared>,
    rx: Consumer<Cmd>,
    tx: Producer<Report>,
    midi: Option<Consumer<[u8; 3]>>,
    pedal: bool,
    playing: bool,
    /// steps
    pos: f64,
    /// clicks still to come before the song starts
    count: f64,
    cur: usize,
    /// the place the song just jumped from, faded out while the new one fades in
    ghost: Option<f64>,
    ghost_n: f32,
    fresh: f32,
    voices: Vec<Voice>,
    age: u64,
    strips: Vec<Strip>,
    bus: Vec<[Frame; BLOCK]>,
    used: Vec<bool>,
    trial: Chan,
    room: Room,
    echo: Echo,
    lim: Limiter,
    tick: (f32, f32, f32, u32),
    out_gain: f32,
}

pub fn pair(sr: f32) -> (Engine, Desk) {
    let (tx, rx) = RingBuffer::new(1024);
    let (rtx, rrx) = RingBuffer::new(1024);
    let shared = Arc::new(Shared::new());
    (Engine::new(sr, shared.clone(), rx, rtx), Desk { tx, rx: rrx, shared })
}

impl Engine {
    fn new(sr: f32, shared: Arc<Shared>, rx: Consumer<Cmd>, tx: Producer<Report>) -> Engine {
        Engine {
            sr, plan: Arc::new(Plan::silence()), shared, rx, tx, midi: None, pedal: false, playing: false, pos: 0.0, count: 0.0, cur: 0, ghost: None, ghost_n: 0.0, fresh: 1.0,
            voices: (0..VOICES).map(|i| Voice::new(sr, i as u32)).collect(),
            age: 0,
            strips: (0..=STRIPS).map(|_| Strip::new()).collect(),
            bus: vec![[[0.0; 2]; BLOCK]; STRIPS + 1],
            used: vec![false; STRIPS + 1],
            trial: Chan { id: u32::MAX - 1, kind: Kind::Kick, sample: None, vol: 0.76, pan: 0.5, room: 0.1, silent: false, shape: Shape::default(), curved: false },
            room: Room::new(sr), echo: Echo::new(sr), lim: Limiter::new(sr), tick: (0.0, 0.0, 0.0, 0), out_gain: -1.0,
        }
    }

    pub fn set_midi(&mut self, m: Consumer<[u8; 3]>) {
        self.midi = Some(m);
    }

    fn per_step(&self) -> f64 {
        self.sr as f64 * 15.0 / self.plan.bpm
    }

    fn chan(&self, i: usize) -> Option<&Chan> {
        if i == TRY { Some(&self.trial) } else { self.plan.chans.get(i) }
    }

    fn take_plan(&mut self, p: Arc<Plan>) {
        let old = std::mem::replace(&mut self.plan, p);
        // strips and voices follow their channel to its new place
        for i in 0..self.plan.chans.len().min(STRIPS) {
            let id = self.plan.chans[i].id;
            if self.strips[i].id != id {
                match (i + 1..STRIPS).find(|&j| self.strips[j].id == id) {
                    Some(j) => self.strips.swap(i, j),
                    None => {
                        self.strips[i] = Strip::new();
                        self.strips[i].id = id;
                    }
                }
            }
        }
        for v in self.voices.iter_mut().filter(|v| v.on && v.ch != TRY) {
            if self.plan.chans.get(v.ch).is_none_or(|c| c.id != v.cid) {
                match self.plan.chans.iter().take(STRIPS).position(|c| c.id == v.cid) {
                    Some(i) => v.ch = i,
                    None => {
                        v.on = false;
                    }
                }
            }
        }
        if old.solo != self.plan.solo && self.playing {
            self.pos = if self.plan.solo.is_some() { 0.0 } else { self.pos };
            self.cut_notes(0.04);
        }
        self.cur = self.plan.score.evs.partition_point(|e| e.t < self.pos - 1e-9);
        self.echo.time((3.0 * 15.0 / self.plan.bpm) as f32);
        let _ = self.tx.push(Report::Trash(old));
    }

    fn cut_notes(&mut self, secs: f32) {
        let sr = self.sr;
        self.voices.iter_mut().filter(|v| v.on && !v.live).for_each(|v| v.choke(secs, sr));
    }

    fn jump(&mut self, to: f64, secs: f32) {
        if self.playing {
            self.ghost = Some(self.pos);
            self.ghost_n = 1.0;
        }
        self.fresh = 0.0;
        self.cut_notes(secs);
        self.pos = to.max(0.0);
        self.cur = self.plan.score.evs.partition_point(|e| e.t < self.pos - 1e-9);
    }

    /// Long notes that began before this place start again here.
    fn chase(&mut self) {
        let plan = self.plan.clone();
        for e in plan.score.evs[..self.cur].iter().rev().take(4000) {
            let left = e.t + e.dur - self.pos;
            if left > 0.5 && self.plan.chans.get(e.ch as usize).is_some_and(|c| c.kind.sustains() && c.sample.is_none()) {
                self.sound(e.ch as usize, e.pitch, e.vel, self.gate(self.pos, left), 0, false);
            }
        }
    }

    /// Length of a note in samples; it ends where the loop turns back.
    fn gate(&self, t: f64, dur: f64) -> u64 {
        let dur = match self.plan.lap {
            Some((_, b)) if t < b => dur.min(b - t),
            _ => dur,
        };
        (dur * self.per_step() * 0.985) as u64
    }

    fn sound(&mut self, ch: usize, pitch: u8, vel: f32, gate: u64, wait: u32, live: bool) {
        let plan = self.plan.clone();
        let trial;
        let c = if ch == TRY {
            trial = self.trial.clone();
            &trial
        } else {
            match plan.chans.get(ch) {
                Some(c) if ch < STRIPS => c,
                _ => return,
            }
        };
        if c.silent && !live {
            return;
        }
        let mut from = None;
        if c.sample.is_none() && c.kind.slides() {
            let near = (self.sr * 0.03) as u64;
            for v in self.voices.iter_mut().filter(|v| v.on && v.ch == ch && !v.choked()) {
                if v.held() || v.left() > 0 || v.rested() < near {
                    from = Some(v.freq);
                }
                v.choke(0.05, self.sr);
            }
        }
        let i = self.voices.iter().position(|v| !v.on).unwrap_or_else(|| {
            let quiet = |v: &Voice| v.level + if v.live { 10.0 } else { 0.0 };
            (0..VOICES).min_by(|&a, &b| quiet(&self.voices[a]).total_cmp(&quiet(&self.voices[b]))).unwrap()
        });
        self.age += 1;
        let v = &mut self.voices[i];
        (v.ch, v.cid, v.live, v.born) = (ch, c.id, live, self.age);
        v.start(&Start { kind: c.kind, sample: c.sample.as_ref(), pitch, vel, gate, wait, shape: &c.shape, from }, self.sr);
    }

    fn key(&mut self, ch: usize, pitch: u8, vel: f32, down: bool) {
        if down {
            self.sound(ch, pitch, vel, u64::MAX, 0, true);
        } else if !self.pedal {
            self.voices.iter_mut().filter(|v| v.on && v.live && v.ch == ch && v.pitch == pitch && v.held()).for_each(|v| v.release());
        }
        let _ = self.tx.push(Report::Key { down, pitch, vel, at: self.playing.then_some(self.pos), count: self.count });
    }

    fn listen(&mut self) {
        while let Ok(c) = self.rx.pop() {
            match c {
                Cmd::Plan(p) => self.take_plan(p),
                Cmd::Play { from, count } => {
                    self.jump(from, 0.03);
                    self.playing = true;
                    self.count = count;
                    if count <= 0.0 {
                        self.chase();
                    }
                }
                Cmd::Stop => {
                    let at = self.pos;
                    self.jump(at, 0.09);
                    self.playing = false;
                    self.count = 0.0;
                }
                Cmd::Seek(p) => {
                    self.jump(p, 0.03);
                    if self.playing {
                        self.chase();
                    }
                }
                Cmd::Down { ch, pitch, vel } => self.key(ch, pitch, vel, true),
                Cmd::Up { ch, pitch } => self.key(ch, pitch, 0.0, false),
                Cmd::Tap { ch, pitch, vel, secs } => self.sound(ch, pitch, vel, (secs * self.sr) as u64, 0, true),
                Cmd::Try { kind, pitch, sample, vol, room, secs } => {
                    let sr = self.sr;
                    self.voices.iter_mut().filter(|v| v.on && v.ch == TRY).for_each(|v| v.choke(0.04, sr));
                    (self.trial.kind, self.trial.sample, self.trial.vol, self.trial.room) = (kind, sample, vol, room);
                    self.sound(TRY, pitch, 0.85, (secs * sr) as u64, 0, true);
                }
                Cmd::Hush => {
                    let sr = self.sr;
                    self.voices.iter_mut().filter(|v| v.on).for_each(|v| v.choke(0.05, sr));
                }
            }
        }
        while let Some(m) = self.midi.as_mut().and_then(|m| m.pop().ok()) {
            let ch = self.shared.focus.load(Relaxed) as usize;
            match m[0] & 0xf0 {
                0x90 if m[2] > 0 => self.key(ch, m[1] & 127, 0.12 + 0.88 * m[2] as f32 / 127.0, true),
                0x80 | 0x90 => self.key(ch, m[1] & 127, 0.0, false),
                0xb0 if m[1] == 64 => {
                    self.pedal = m[2] >= 64;
                    if !self.pedal {
                        // keys that are really still down cannot be told apart here, so everything held is let go
                        self.voices.iter_mut().filter(|v| v.on && v.live && v.held()).for_each(|v| v.release());
                    }
                }
                _ => {}
            }
        }
    }

    pub fn render(&mut self, out: &mut [Frame]) {
        self.listen();
        let rate = if self.playing && self.count <= 0.0 { 1.0 / self.per_step() * self.sr as f64 } else { 0.0 };
        self.shared.playing.store(self.playing, Relaxed);
        self.shared.counting.store(self.playing && self.count > 0.0, Relaxed);
        self.shared.publish(self.pos, rate);
        let mut i = 0;
        while i < out.len() {
            let mut n = BLOCK.min(out.len() - i);
            if self.playing {
                let sps = self.per_step();
                if self.count > 0.0 {
                    n = n.min((self.count * sps).ceil() as usize).max(1);
                } else {
                    let end = match self.plan.lap {
                        Some((_, b)) if self.pos < b => b,
                        _ if self.plan.endless => f64::MAX / 1e9,
                        _ => self.plan.score.end.max(self.pos),
                    };
                    let left = ((end - self.pos) * sps).round() as usize;
                    if left == 0 {
                        match self.plan.lap {
                            Some((a, b)) if self.pos < b + 0.01 && self.pos >= b - 0.01 => {
                                self.ghost = Some(self.pos);
                                self.ghost_n = 1.0;
                                self.fresh = 0.0;
                                self.pos = a;
                                self.cur = self.plan.score.evs.partition_point(|e| e.t < a - 1e-9);
                                self.chase();
                            }
                            _ => {
                                self.jump(0.0, 0.4);
                                self.playing = false;
                                let _ = self.tx.push(Report::Ended);
                            }
                        }
                        continue;
                    }
                    n = n.min(left);
                }
            }
            self.block(&mut out[i..i + n]);
            i += n;
        }
    }

    fn block(&mut self, out: &mut [Frame]) {
        let n = out.len();
        let plan = self.plan.clone();
        let sps = self.per_step();
        let rolling = self.playing && self.count <= 0.0;
        let p0 = self.pos;
        let p1 = p0 + n as f64 / sps;
        self.used.iter_mut().for_each(|u| *u = false);

        if self.playing {
            // clicks: on every beat, higher on the first of the bar
            if plan.metro || self.count > 0.0 {
                let (a, b) = if self.count > 0.0 { (-self.count, -self.count + n as f64 / sps) } else { (p0, p1) };
                let beat = (a / 4.0 - 1e-9).ceil() * 4.0;
                if beat < b - 1e-9 {
                    let first = (beat / 16.0 - (beat / 16.0).round()).abs() < 1e-6;
                    self.tick = (if first { 1760.0 } else { 1175.0 } / self.sr, 0.0, 0.34, ((beat - a) * sps).max(0.0) as u32);
                }
            }
            if self.count > 0.0 {
                self.count -= n as f64 / sps;
                if self.count < 1e-6 {
                    self.count = 0.0;
                    self.chase();
                }
            }
        }
        if rolling {
            while let Some(e) = plan.score.evs.get(self.cur).copied() {
                if e.t >= p1 - 1e-9 {
                    break;
                }
                self.cur += 1;
                let wait = ((e.t - p0) * sps).round().max(0.0) as u32;
                self.sound(e.ch as usize, e.pitch, e.vel, self.gate(e.t, e.dur), wait.min(n as u32 - 1), false);
            }
        }

        for v in self.voices.iter_mut().filter(|v| v.on) {
            if !self.used[v.ch] {
                self.used[v.ch] = true;
                self.bus[v.ch][..n].fill([0.0; 2]);
            }
            v.render(&mut self.bus[v.ch][..n], self.sr);
        }
        let fade = 1.0 / (self.sr * 0.012);
        if rolling {
            self.play_audio(&plan.score, p0, n, sps, self.fresh, fade);
            self.fresh = (self.fresh + fade * n as f32).min(1.0);
            self.pos = p1;
        }
        if let Some(g) = self.ghost {
            self.play_audio(&plan.score, g, n, sps, self.ghost_n, -fade);
            self.ghost_n -= fade * n as f32;
            self.ghost = (self.ghost_n > 0.0).then_some(g + n as f64 / sps);
        }

        let mut dry = [[0.0f32; 2]; BLOCK];
        let mut wet = [[0.0f32; 2]; BLOCK];
        let mut ech = [[0.0f32; 2]; BLOCK];
        for i in (0..plan.chans.len().min(STRIPS)).chain([TRY]) {
            if self.used[i] {
                self.strips[i].rest = 0;
            } else {
                self.strips[i].rest = self.strips[i].rest.saturating_add(n as u32);
                if self.strips[i].rest > 6000 {
                    continue;
                }
                self.bus[i][..n].fill([0.0; 2]);
            }
            self.strip(i, n, &mut dry, &mut wet, &mut ech);
        }

        let goal = gain_of(plan.master) * 0.92;
        let from = if self.out_gain < 0.0 { goal } else { self.out_gain };
        self.out_gain = goal;
        let mut top = [0f32; 2];
        for (k, o) in out.iter_mut().enumerate() {
            let g = from + (goal - from) * k as f32 / n as f32;
            let (r, e) = (self.room.run(wet[k]), self.echo.run(ech[k]));
            let mut v = [(dry[k][0] + r[0] + e[0]) * g, (dry[k][1] + r[1] + e[1]) * g];
            if self.tick.2 > 1e-4 {
                if self.tick.3 > 0 {
                    self.tick.3 -= 1;
                } else {
                    let c = (sin1(self.tick.1) + 0.3 * sin1(self.tick.1 * 3.0)) * self.tick.2;
                    step(&mut self.tick.1, self.tick.0);
                    self.tick.2 *= fall(0.055, self.sr);
                    v = [v[0] + c, v[1] + c];
                }
            }
            *o = self.lim.run(v);
            top = [top[0].max(o[0].abs()), top[1].max(o[1].abs())];
        }
        raise(&self.shared.main[0], top[0]);
        raise(&self.shared.main[1], top[1]);
    }

    /// Audio clips are read straight from their place in the song, so jumping about needs no bookkeeping.
    fn play_audio(&mut self, score: &Score, p0: f64, n: usize, sps: f64, g0: f32, dg: f32) {
        let p1 = p0 + n as f64 / sps;
        for r in score.runs.iter().filter(|r| r.t1 > p0 && r.t0 < p1) {
            let ch = r.ch as usize;
            let Some(c) = self.plan.chans.get(ch).filter(|c| ch < STRIPS && !c.silent) else { continue };
            let Some(s) = &c.sample else { continue };
            if !self.used[ch] {
                self.used[ch] = true;
                self.bus[ch][..n].fill([0.0; 2]);
            }
            let secs = 1.0 / self.sr as f64;
            let (fin, fout) = if s.looped { (0.5, 0.9) } else { (0.003, 0.006) };
            let rate = s.rate as f64 * ((c.shape.tune / 12.0) as f64).exp2();
            let (t0, t1) = ((p0 - r.t0) * sps * secs, (r.t1 - r.t0) * sps * secs);
            for (k, o) in self.bus[ch][..n].iter_mut().enumerate() {
                let t = t0 + k as f64 * secs;
                if t < 0.0 || t >= t1 {
                    continue;
                }
                let Some(v) = s.at((t + r.off) * rate) else { break };
                let g = (g0 + dg * k as f32).clamp(0.0, 1.0) * (t / fin).min((t1 - t) / fout).min(1.0) as f32;
                o[0] += v[0] * g;
                o[1] += v[1] * g;
            }
        }
    }

    fn strip(&mut self, i: usize, n: usize, dry: &mut [Frame; BLOCK], wet: &mut [Frame; BLOCK], ech: &mut [Frame; BLOCK]) {
        let sr = self.sr;
        let Some(c) = self.chan(i) else { return };
        let sh = c.shape;
        let (mut vol, mut pan, mut room, mut echo, mut cut, silent) = (c.vol, c.pan, c.room, sh.echo, sh.cut, c.silent);
        if c.curved {
            for k in self.plan.score.curves.iter().filter(|k| k.ch as usize == i && k.t0 <= self.pos) {
                let v = curve(&k.pts, ((self.pos - k.t0) / (k.t1 - k.t0)).min(1.0) as f32);
                match k.param {
                    Param::Volume => vol = v,
                    Param::Pan => pan = v,
                    Param::Cutoff => cut = v,
                    Param::Room => room = v,
                    Param::Echo => echo = v,
                }
            }
        }
        let s = &mut self.strips[i];
        let b = &mut self.bus[i][..n];
        // tone filter
        s.cut += (cut - s.cut) * 0.12;
        if s.cut < 0.995 {
            let f = 90.0 * (s.cut * 7.8).exp2();
            s.lp.iter_mut().for_each(|l| l.set(f, 0.95, sr));
            for x in b.iter_mut() {
                *x = [s.lp[0].low(x[0]), s.lp[1].low(x[1])];
            }
        }
        // equaliser
        for (k, db) in [sh.low, sh.mid, sh.high].into_iter().enumerate() {
            if s.eq_db[k] != db {
                s.eq_db[k] += (db - s.eq_db[k]).clamp(-1.5, 1.5);
                let (kind, f, q) = EQ_AT[k];
                s.eq[k].set(kind, f, q, s.eq_db[k], sr);
            }
            if s.eq_db[k] != 0.0 {
                b.iter_mut().for_each(|x| *x = s.eq[k].run(*x));
            }
        }
        if sh.drive > 0.005 {
            let (g, back) = (1.0 + 14.0 * sh.drive * sh.drive, 1.0 / (1.0 + 3.2 * sh.drive));
            b.iter_mut().for_each(|x| *x = [soft(x[0] * g) * back, soft(x[1] * g) * back]);
        }
        if sh.squeeze > 0.005 {
            let (up, down) = (ease(0.006, sr), ease(0.13, sr));
            b.iter_mut().for_each(|x| *x = s.comp.run(*x, sh.squeeze, up, down));
        }
        // fader, pan and sends, ramped across the block so nothing clicks
        let g = if silent { 0.0 } else { gain_of(vol) };
        let a = pan.clamp(0.0, 1.0) * std::f32::consts::FRAC_PI_2;
        let goal = [g * a.cos() * std::f32::consts::SQRT_2, g * a.sin() * std::f32::consts::SQRT_2];
        if s.gain[0] < 0.0 {
            (s.gain, s.room, s.echo) = (goal, room, echo);
        }
        let k = (n as f32 / BLOCK as f32 * 0.35).min(1.0);
        let next = [s.gain[0] + (goal[0] - s.gain[0]) * k, s.gain[1] + (goal[1] - s.gain[1]) * k];
        let (r1, e1) = (s.room + (room - s.room) * k, s.echo + (echo - s.echo) * k);
        let mut top = 0f32;
        for (j, x) in b.iter().enumerate() {
            let t = (j + 1) as f32 / n as f32;
            let v = [x[0] * (s.gain[0] + (next[0] - s.gain[0]) * t), x[1] * (s.gain[1] + (next[1] - s.gain[1]) * t)];
            top = top.max(v[0].abs()).max(v[1].abs());
            let (r, e) = (s.room + (r1 - s.room) * t, s.echo + (e1 - s.echo) * t);
            for c in 0..2 {
                dry[j][c] += v[c];
                wet[j][c] += v[c] * r;
                ech[j][c] += v[c] * e;
            }
        }
        (s.gain, s.room, s.echo) = (next, r1, e1);
        if i < STRIPS {
            raise(&self.shared.peaks[i], top);
        }
    }
}

/// Plays the whole song as fast as it can, for a file. `only` leaves one channel sounding.
pub fn bounce(plan: Arc<Plan>, sr: f32, only: Option<usize>, mut progress: impl FnMut(f32) -> bool) -> Option<Vec<Frame>> {
    let (mut e, mut desk) = pair(sr);
    let song = Plan {
        bpm: plan.bpm,
        master: plan.master,
        metro: false,
        lap: None,
        endless: false,
        solo: None,
        chans: plan.chans.iter().enumerate().map(|(i, c)| Chan { silent: c.silent || only.is_some_and(|o| o != i), ..c.clone() }).collect(),
        score: plan.score.clone(),
    };
    let secs = song.score.end * 15.0 / song.bpm;
    let _ = desk.tx.push(Cmd::Plan(Arc::new(song)));
    let _ = desk.tx.push(Cmd::Play { from: 0.0, count: 0.0 });
    let body = (secs * sr as f64) as usize;
    let mut out = vec![[0.0; 2]; body];
    // the limiter looks ahead; drop that much from the front so the first beat is on time
    let lead = e.lim.lag();
    e.render(&mut out[..0]);
    let mut skip = vec![[0.0; 2]; lead];
    e.render(&mut skip);
    for (i, b) in out.chunks_mut(4096).enumerate() {
        e.render(b);
        while desk.rx.pop().is_ok() {}
        if i % 16 == 0 && !progress((i * 4096) as f32 / body.max(1) as f32) {
            return None;
        }
    }
    // let the last notes ring out, up to eight seconds
    let mut quiet = 0;
    let mut tail = [[0.0; 2]; 1024];
    while out.len() < body + (8.0 * sr) as usize && quiet < (sr * 0.25) as usize {
        e.render(&mut tail);
        while desk.rx.pop().is_ok() {}
        let top = tail.iter().flatten().fold(0f32, |a, v| a.max(v.abs()));
        quiet = if top < 2e-4 { quiet + 1024 } else { 0 };
        out.extend(tail);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan;
    use crate::song::*;

    fn samples(s: &Sound) -> Option<Arc<Sample>> {
        let Sound::Preset(n) = s else { return None };
        let k = crate::sounds::find(n).kind;
        k.ambient().then(|| Arc::new(Sample::new(48000.0, crate::synth::ambience(k, false, 48000.0), true)))
    }
    fn plan_of(s: &Song) -> Arc<Plan> {
        Arc::new(plan::plan(s, Arc::new(plan::score(s, None)), None, false, samples))
    }
    fn rms(o: &[Frame]) -> f32 {
        (o.iter().flatten().map(|v| v * v).sum::<f32>() / (2 * o.len().max(1)) as f32).sqrt()
    }

    #[test]
    fn the_demo_song_renders_clean_and_loud_enough() {
        let song = Song::demo();
        let out = bounce(plan_of(&song), 48000.0, None, |_| true).unwrap();
        let secs = out.len() as f32 / 48000.0;
        assert!(secs > 100.0 && secs < 109.0, "{secs}");
        assert!(out.iter().flatten().all(|v| v.is_finite() && v.abs() <= 1.0));
        let bar = |b: usize| rms(&out[b * 120000..(b + 1) * 120000]);
        for b in 0..40 {
            assert!(bar(b) > 0.004, "bar {} is silent", b + 1);
        }
        assert!(bar(20) > 0.06 && bar(20) < 0.35, "chase {}", bar(20));
        assert!(rms(&out[out.len() - 2000..]) < 0.001, "it ends quietly");
    }

    #[test]
    fn notes_land_on_the_sample() {
        let mut s = Song::blank();
        s.bpm = 120.0;
        s.channels.truncate(1);
        s.pattern(0).notes = [0.0, 4.0, 7.0].map(|at| Note { ch: 0, at, len: 1.0, pitch: 60, vel: 1.0, uid: uid() }).to_vec();
        s.clips.push(Clip { track: 0, at: 0.0, len: 1.0, off: 0.0, body: Body::Pattern(0), uid: uid() });
        let out = bounce(plan_of(&s), 48000.0, None, |_| true).unwrap();
        for step in [4, 7] {
            let at = step * 6000;
            let before = out[at - 300..at - 2].iter().flatten().fold(0f32, |a, v| a.max(v.abs()));
            let after = out[at..at + 300].iter().flatten().fold(0f32, |a, v| a.max(v.abs()));
            assert!(after > 0.2 && before < 0.05, "step {step}: {before} then {after}");
        }
    }

    #[test]
    fn the_loop_turns_back_without_losing_time() {
        let mut s = Song::blank();
        (s.bpm, s.loop_at, s.loop_end) = (120.0, 1.0, 2.0);
        s.channels.truncate(1);
        s.pattern(0).notes = vec![Note { ch: 0, at: 0.0, len: 1.0, pitch: 60, vel: 1.0, uid: uid() }];
        s.clips.push(Clip { track: 0, at: 0.0, len: 4.0, off: 0.0, body: Body::Pattern(0), uid: uid() });
        let (mut e, mut d) = pair(48000.0);
        d.tx.push(Cmd::Plan(plan_of(&s))).ok().unwrap();
        d.tx.push(Cmd::Play { from: 16.0, count: 0.0 }).ok().unwrap();
        let mut out = vec![[0.0; 2]; 96000 * 4];
        out.chunks_mut(333).for_each(|c| e.render(c)); // odd sizes, as some drivers ask for
        let lag = e.lim.lag();
        for lap in 1..4 {
            let at = lap * 96000 + lag;
            assert!(out[at..at + 300].iter().any(|v| v[0].abs() > 0.2), "lap {lap}");
            assert!(out[at - 200..at - 2].iter().all(|v| v[0].abs() < 0.05), "lap {lap} is early");
        }
        assert!(e.pos >= 16.0 && e.pos <= 32.0);
    }

    #[test]
    fn stopping_goes_quiet_and_keys_still_play() {
        let (mut e, mut d) = pair(48000.0);
        d.tx.push(Cmd::Plan(plan_of(&Song::demo()))).ok().unwrap();
        d.tx.push(Cmd::Play { from: 20.0 * 16.0, count: 0.0 }).ok().unwrap();
        let mut o = vec![[0.0; 2]; 48000];
        e.render(&mut o);
        assert!(rms(&o) > 0.03);
        d.tx.push(Cmd::Stop).ok().unwrap();
        (0..6).for_each(|_| e.render(&mut o));
        assert!(rms(&o) < 0.003, "{}", rms(&o));
        assert!(!e.playing);
        d.tx.push(Cmd::Down { ch: 9, pitch: 74, vel: 0.8 }).ok().unwrap();
        e.render(&mut o);
        e.render(&mut o);
        assert!(rms(&o) > 0.01, "a held key keeps sounding");
        d.tx.push(Cmd::Up { ch: 9, pitch: 74 }).ok().unwrap();
        (0..5).for_each(|_| e.render(&mut o));
        assert!(rms(&o) < 0.002);
        let mut keys = 0;
        while let Ok(r) = d.rx.pop() {
            keys += matches!(r, Report::Key { at: None, .. }) as u32;
        }
        assert_eq!(keys, 2);
    }

    #[test]
    fn deleting_a_channel_while_it_sounds() {
        let mut s = Song::demo();
        let (mut e, mut d) = pair(44100.0);
        d.tx.push(Cmd::Plan(plan_of(&s))).ok().unwrap();
        d.tx.push(Cmd::Play { from: 16.0 * 16.0, count: 0.0 }).ok().unwrap();
        let mut o = vec![[0.0; 2]; 4410];
        while !s.channels.is_empty() {
            (0..3).for_each(|_| e.render(&mut o));
            s.remove_channel(s.channels.len() / 2);
            d.tx.push(Cmd::Plan(plan_of(&s))).ok().unwrap();
            while d.rx.pop().is_ok() {}
        }
        (0..60).for_each(|_| e.render(&mut o));
        assert!(rms(&o) < 0.002);
    }

    #[test]
    fn mute_solo_and_the_fader_do_what_they_say() {
        let mut s = Song::demo();
        let loud = |s: &Song| rms(&bounce(plan_of(s), 24000.0, None, |_| true).unwrap()[24000 * 45..24000 * 55]);
        let all = loud(&s);
        s.channels[8].solo = true;
        let one = loud(&s);
        assert!(one < all * 0.9 && one > 0.001, "{one} of {all}");
        s.channels[8].mute = true;
        assert!(loud(&s) < 1e-4);
        s.channels[8].mute = false;
        s.channels[8].vol = 0.0;
        assert!(loud(&s) < 1e-4);
    }
}
