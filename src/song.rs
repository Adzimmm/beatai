//! The song: everything that is saved, undone and sent to the sound engine.

use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

/// Steps in one bar (sixteenth notes, 4/4).
pub const BAR: f64 = 16.0;

static UID: AtomicU32 = AtomicU32::new(1);
/// A number that no other note or clip has while the program runs.
pub fn uid() -> u32 {
    UID.fetch_add(1, Ordering::Relaxed)
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Hue {
    Coral,
    Ember,
    Amber,
    Gold,
    Lime,
    Teal,
    Sky,
    Blue,
    Violet,
    Green,
    Mint,
    Mist,
    Pink,
}

impl Hue {
    pub const ALL: [Hue; 13] = [
        Hue::Coral, Hue::Ember, Hue::Amber, Hue::Gold, Hue::Lime, Hue::Teal, Hue::Sky, Hue::Blue, Hue::Violet,
        Hue::Green, Hue::Mint, Hue::Mist, Hue::Pink,
    ];
    pub fn rgb(self) -> [f32; 3] {
        let h: u32 = match self {
            Hue::Coral => 0xff6655,
            Hue::Ember => 0xff8c5f,
            Hue::Amber => 0xffa437,
            Hue::Gold => 0xffca3a,
            Hue::Lime => 0xcbd549,
            Hue::Teal => 0x2bc9b4,
            Hue::Sky => 0x43b9ff,
            Hue::Blue => 0x5b90ff,
            Hue::Violet => 0x9885ff,
            Hue::Green => 0x5fca70,
            Hue::Mint => 0x8cdaa2,
            Hue::Mist => 0x9db4c9,
            Hue::Pink => 0xff85b4,
        };
        [(h >> 16) as f32 / 255.0, (h >> 8 & 255) as f32 / 255.0, (h & 255) as f32 / 255.0]
    }
    pub fn nth(i: usize) -> Hue {
        // neighbours in a list should not look alike
        const ORDER: [usize; 13] = [0, 6, 3, 8, 5, 12, 4, 7, 2, 9, 1, 11, 10];
        Hue::ALL[ORDER[i % 13]]
    }
}

/// What a channel plays: a built-in sound, or a piece of audio that belongs to the song.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Sound {
    Preset(String),
    Audio(u32),
}

/// Shape and effects of one channel. Every field has a neutral value, so old files keep opening.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Shape {
    pub tune: f32,    // semitones
    pub attack: f32,  // 0..1
    pub release: f32, // 0..1, .5 = as designed
    pub cut: f32,     // 0..1, 1 = open
    pub low: f32,     // dB
    pub mid: f32,
    pub high: f32,
    pub drive: f32, // 0..1
    pub squeeze: f32,
    pub echo: f32,
}

impl Default for Shape {
    fn default() -> Self {
        Shape { tune: 0.0, attack: 0.0, release: 0.5, cut: 1.0, low: 0.0, mid: 0.0, high: 0.0, drive: 0.0, squeeze: 0.0, echo: 0.0 }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Channel {
    pub id: u32,
    pub name: String,
    pub sound: Sound,
    pub hue: Hue,
    pub vol: f32,
    pub pan: f32,
    pub room: f32,
    #[serde(default)]
    pub mute: bool,
    #[serde(default)]
    pub solo: bool,
    #[serde(default)]
    pub shape: Shape,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Note {
    pub ch: u16,
    pub at: f32,
    pub len: f32,
    pub pitch: u8,
    pub vel: f32,
    #[serde(skip, default = "uid")]
    pub uid: u32,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Pattern {
    pub name: String,
    pub hue: Hue,
    pub len: u32, // steps
    pub notes: Vec<Note>,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Track {
    pub name: String,
    pub hue: Hue,
    #[serde(default)]
    pub mute: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Param {
    Volume,
    Pan,
    Cutoff,
    Room,
    Echo,
}

impl Param {
    pub const ALL: [Param; 5] = [Param::Volume, Param::Pan, Param::Cutoff, Param::Room, Param::Echo];
    pub fn name(self) -> &'static str {
        match self {
            Param::Volume => "Volume",
            Param::Pan => "Pan",
            Param::Cutoff => "Cutoff",
            Param::Room => "Room",
            Param::Echo => "Echo",
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Body {
    /// a pattern, repeated for as long as the clip lasts
    Pattern(u16),
    /// a channel's own audio, played from `off` seconds
    Audio(u16),
    /// a curve that moves one control of a channel
    Curve { ch: u16, param: Param, pts: Vec<[f32; 2]> },
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Clip {
    pub track: u16,
    pub at: f64,  // bars
    pub len: f64, // bars
    /// where in its content the clip starts: steps for a pattern, seconds for audio
    #[serde(default)]
    pub off: f64,
    pub body: Body,
    #[serde(skip, default = "uid")]
    pub uid: u32,
}

impl Clip {
    pub fn end(&self) -> f64 {
        self.at + self.len
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Marker {
    pub at: f64, // bars
    pub name: String,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Song {
    pub format: u32,
    pub name: String,
    pub bpm: f32,
    pub swing: f32,
    pub master: f32,
    pub loop_on: bool,
    pub loop_at: f64, // bars
    pub loop_end: f64,
    pub channels: Vec<Channel>,
    pub patterns: Vec<Arc<Pattern>>,
    pub tracks: Vec<Track>,
    pub clips: Vec<Clip>,
    #[serde(default)]
    pub markers: Vec<Marker>,
    /// the scale shown in the piano roll, and the note it starts on
    #[serde(default)]
    pub scale: u8,
    #[serde(default)]
    pub key: u8,
    pub next_id: u32,
}

/// Fader position to gain. .8 is 0 dB, 1 is a little over +4 dB.
pub fn gain_of(p: f32) -> f32 {
    if p < 0.005 { 0.0 } else { (p / 0.8).powf(2.2) }
}
pub fn pos_of(gain: f32) -> f32 {
    if gain < 1e-4 { 0.0 } else { (0.8 * gain.powf(1.0 / 2.2)).clamp(0.0, 1.0) }
}
pub fn db_text(p: f32) -> String {
    let g = gain_of(p);
    if g <= 0.0 {
        return "−∞".into();
    }
    let d = 20.0 * g.log10();
    let d = if d.abs() < 0.05 { 0.0 } else { d };
    format!("{d:.1}").replace('-', "−")
}

/// Where number `i` of a list ends up when `from` is taken out and put back at `to`.
fn shifted(i: u16, from: usize, to: usize) -> u16 {
    let i = i as usize;
    (if i == from {
        to
    } else if from < i && i <= to {
        i - 1
    } else if to <= i && i < from {
        i + 1
    } else {
        i
    }) as u16
}

pub const NOTE: [&str; 12] = ["C", "C♯", "D", "E♭", "E", "F", "F♯", "G", "G♯", "A", "B♭", "B"];
pub fn pitch_name(m: u8) -> String {
    format!("{}{}", NOTE[m as usize % 12], m as i32 / 12 - 1)
}

/// Height of a curve clip at t (0..1), eased between its points.
pub fn curve(pts: &[[f32; 2]], t: f32) -> f32 {
    match pts {
        [] => 0.0,
        [p] => p[1],
        _ => {
            let mut i = 0;
            while i + 2 < pts.len() && t > pts[i + 1][0] {
                i += 1;
            }
            let ([a, y], [b, z]) = (pts[i], pts[i + 1]);
            let k = ((t - a) / (b - a).max(1e-6)).clamp(0.0, 1.0);
            y + (z - y) * k * k * (3.0 - 2.0 * k)
        }
    }
}

impl Song {
    pub fn blank() -> Song {
        let mut s = Song {
            format: 1,
            name: "Untitled".into(),
            bpm: 96.0,
            swing: 0.0,
            master: 0.8,
            loop_on: true,
            loop_at: 0.0,
            loop_end: 4.0,
            channels: vec![],
            patterns: vec![],
            tracks: vec![],
            clips: vec![],
            markers: vec![],
            scale: 0,
            key: 0,
            next_id: 1,
        };
        for n in ["Kick", "Snare", "Hi-hat", "Bass"] {
            s.add_preset(n);
        }
        s.patterns.push(Arc::new(Pattern { name: "Pattern 1".into(), hue: Hue::Coral, len: 16, notes: vec![] }));
        for i in 0..8 {
            s.tracks.push(Track { name: format!("Track {}", i + 1), hue: Hue::nth(i), mute: false });
        }
        s
    }

    pub fn fresh_id(&mut self) -> u32 {
        self.next_id += 1;
        self.next_id - 1
    }

    pub fn add_channel(&mut self, name: &str, sound: Sound, hue: Hue, vol: f32, pan: f32, room: f32) -> usize {
        let id = self.fresh_id();
        self.channels.push(Channel { id, name: name.into(), sound, hue, vol, pan, room, mute: false, solo: false, shape: Shape::default() });
        self.channels.len() - 1
    }

    pub fn add_preset(&mut self, name: &str) -> usize {
        let p = crate::sounds::find(name);
        let twins = self.channels.iter().filter(|c| c.sound == Sound::Preset(p.name.into())).count();
        let label = if twins == 0 { p.name.to_string() } else { format!("{} {}", p.name, twins + 1) };
        self.add_channel(&label, Sound::Preset(p.name.into()), p.hue, p.vol, 0.5, p.room)
    }

    /// Takes a channel out, with every note, audio clip and curve that used it.
    pub fn remove_channel(&mut self, i: usize) {
        self.channels.remove(i);
        let i = i as u16;
        for p in &mut self.patterns {
            if p.notes.iter().any(|n| n.ch >= i) {
                let p = Arc::make_mut(p);
                p.notes.retain(|n| n.ch != i);
                p.notes.iter_mut().filter(|n| n.ch > i).for_each(|n| n.ch -= 1);
            }
        }
        self.clips.retain(|c| !matches!(c.body, Body::Audio(ch) | Body::Curve { ch, .. } if ch == i));
        for c in &mut self.clips {
            if let Body::Audio(ch) | Body::Curve { ch, .. } = &mut c.body {
                if *ch > i {
                    *ch -= 1;
                }
            }
        }
    }

    /// Moves a channel to another place in the list; its notes and clips follow.
    pub fn move_channel(&mut self, from: usize, to: usize) {
        let c = self.channels.remove(from);
        self.channels.insert(to, c);
        let at = |i: u16| shifted(i, from, to);
        for p in &mut self.patterns {
            if p.notes.iter().any(|n| at(n.ch) != n.ch) {
                Arc::make_mut(p).notes.iter_mut().for_each(|n| n.ch = at(n.ch));
            }
        }
        for c in &mut self.clips {
            if let Body::Audio(ch) | Body::Curve { ch, .. } = &mut c.body {
                *ch = at(*ch);
            }
        }
    }
    pub fn move_track(&mut self, from: usize, to: usize) {
        let t = self.tracks.remove(from);
        self.tracks.insert(to, t);
        self.clips.iter_mut().for_each(|c| c.track = shifted(c.track, from, to));
    }

    pub fn remove_pattern(&mut self, i: usize) {
        self.patterns.remove(i);
        let i = i as u16;
        self.clips.retain(|c| !matches!(c.body, Body::Pattern(p) if p == i));
        for c in &mut self.clips {
            if let Body::Pattern(p) = &mut c.body {
                if *p > i {
                    *p -= 1;
                }
            }
        }
    }

    pub fn remove_track(&mut self, i: usize) {
        self.tracks.remove(i);
        let i = i as u16;
        self.clips.retain(|c| c.track != i);
        self.clips.iter_mut().filter(|c| c.track > i).for_each(|c| c.track -= 1);
    }

    pub fn pattern(&mut self, i: usize) -> &mut Pattern {
        Arc::make_mut(&mut self.patterns[i])
    }

    /// The bar after the last clip, at least four.
    pub fn end(&self) -> f64 {
        self.clips.iter().map(|c| c.end()).fold(4.0, f64::max).ceil()
    }

    pub fn step_secs(&self) -> f64 {
        15.0 / self.bpm as f64
    }

    /// Repairs anything a damaged or hand-edited file could hold, so the rest of the program can index freely.
    pub fn mend(&mut self) {
        let fin = |v: f32, d: f32| if v.is_finite() { v } else { d };
        self.bpm = fin(self.bpm, 96.0).clamp(20.0, 400.0);
        self.swing = fin(self.swing, 0.0).clamp(0.0, 1.0);
        self.master = fin(self.master, 0.8).clamp(0.0, 1.0);
        if self.patterns.is_empty() {
            self.patterns.push(Arc::new(Pattern { name: "Pattern 1".into(), hue: Hue::Coral, len: 16, notes: vec![] }));
        }
        if self.tracks.is_empty() {
            self.tracks.push(Track { name: "Track 1".into(), hue: Hue::Coral, mute: false });
        }
        let (nc, np, nt) = (self.channels.len() as u16, self.patterns.len() as u16, self.tracks.len() as u16);
        for c in &mut self.channels {
            c.vol = fin(c.vol, 0.76).clamp(0.0, 1.0);
            c.pan = fin(c.pan, 0.5).clamp(0.0, 1.0);
            c.room = fin(c.room, 0.0).clamp(0.0, 1.0);
        }
        for p in &mut self.patterns {
            let len = p.len.clamp(1, 64 * 16);
            let bad = |n: &Note| n.ch >= nc || !n.at.is_finite() || n.at < 0.0 || n.at >= len as f32 || !n.len.is_finite() || n.len <= 0.0 || !n.vel.is_finite() || n.pitch > 127;
            if len != p.len || p.notes.iter().any(bad) {
                let p = Arc::make_mut(p);
                p.len = len;
                p.notes.retain(|n| !bad(n));
            }
        }
        self.clips.retain(|c| {
            c.track < nt && c.at.is_finite() && c.at >= 0.0 && c.len.is_finite() && c.len > 0.0 && c.off.is_finite()
                && match &c.body {
                    Body::Pattern(p) => *p < np,
                    Body::Audio(ch) => *ch < nc,
                    Body::Curve { ch, pts, .. } => *ch < nc && !pts.is_empty() && pts.iter().flatten().all(|v| v.is_finite()),
                }
        });
        if !(self.loop_at.is_finite() && self.loop_end.is_finite() && self.loop_at >= 0.0 && self.loop_end > self.loop_at) {
            (self.loop_at, self.loop_end) = (0.0, 4.0);
        }
        self.next_id = self.next_id.max(self.channels.iter().map(|c| c.id + 1).max().unwrap_or(1));
    }

    /// The song that opens the first time: the same one the interface preview plays.
    pub fn demo() -> Song {
        let mut s = Song::blank();
        s.name = "Rimba Malam".into();
        (s.scale, s.key) = (6, 2);
        s.swing = 0.18;
        s.loop_at = 16.0;
        s.loop_end = 32.0;
        s.channels.clear();
        s.patterns.clear();
        s.tracks.clear();
        for (n, vol, pan, room) in [
            ("Kompang", 0.78, 0.42, 0.12), ("Kompang anak", 0.70, 0.66, 0.16), ("Gendang", 0.78, 0.5, 0.12), ("Kick", 0.80, 0.5, 0.0),
            ("Marakas", 0.58, 0.6, 0.1), ("Gong", 0.76, 0.5, 0.4), ("Bonang", 0.68, 0.36, 0.34), ("Saron", 0.66, 0.64, 0.3),
            ("Bass", 0.74, 0.5, 0.02), ("Seruling", 0.72, 0.54, 0.46), ("Rebab", 0.64, 0.4, 0.4), ("Tali", 0.66, 0.5, 0.36),
            ("Hujan", 0.62, 0.5, 0.1), ("Cengkerik", 0.56, 0.3, 0.3), ("Angin", 0.60, 0.7, 0.2),
        ] {
            let p = crate::sounds::find(n);
            s.add_channel(n, Sound::Preset(n.into()), p.hue, vol, pan, room);
        }
        fn hits(ch: u16, line: &str) -> Vec<Note> {
            let pitch = if ch == 5 { crate::sounds::find("Gong").root } else { 60 };
            line.bytes().enumerate().filter(|(_, c)| *c != b'.').map(|(i, c)| Note { ch, at: i as f32, len: 1.0, pitch, vel: match c { b'X' => 1.0, b'x' => 0.74, _ => 0.45 }, uid: uid() }).collect()
        }
        fn tune(ch: u16, line: &str) -> Vec<Note> {
            let (mut t, mut out) = (0.0, vec![]);
            for w in line.split(' ') {
                let (p, l) = w.split_once('/').unwrap();
                let (p, l): (u8, f32) = (p.parse().unwrap(), l.parse().unwrap());
                if p > 0 {
                    out.push(Note { ch, at: t, len: l, pitch: p, vel: if t % 8.0 == 0.0 { 0.88 } else { 0.72 }, uid: uid() });
                }
                t += l;
            }
            out
        }
        let mut pat = |name: &str, hue, len, notes: Vec<Vec<Note>>| s.patterns.push(Arc::new(Pattern { name: name.into(), hue, len, notes: notes.concat() }));
        pat("Langkah", Hue::Ember, 16, vec![hits(0, "X..x..x.x..x..x."), hits(2, "X.....x...x....."), hits(4, "..o...x...o...x.")]);
        let mut gong = hits(5, "X...............");
        gong[0].vel = 0.5;
        pat("Kejar", Hue::Coral, 16, vec![
            hits(0, "X..xx.x.X..xx.xx"), hits(1, "..x..x.x..x..x.x"), hits(2, "X.....X...x...x."), hits(3, "X...X...X...X..."),
            hits(4, "o.x.o.x.o.x.o.x."), gong, tune(6, "74/1 0/1 69/1 74/1 0/1 70/1 69/1 0/1 65/1 0/1 69/1 70/1 0/1 74/1 75/1 0/1"),
        ]);
        let n = |ch, at, len, pitch, vel| Note { ch, at, len, pitch, vel, uid: uid() };
        pat("Gong", Hue::Amber, 64, vec![vec![n(5, 0.0, 16.0, 38, 1.0), n(5, 32.0, 12.0, 45, 0.7), n(5, 48.0, 8.0, 46, 0.62), n(5, 56.0, 8.0, 45, 0.5)]]);
        pat("Bonang", Hue::Gold, 32, vec![tune(6, "74/2 69/2 70/2 74/2 75/2 74/2 70/2 69/2 65/2 69/2 74/2 70/2 69/2 65/2 63/2 62/2")]);
        pat("Saron", Hue::Lime, 64, vec![tune(7, "62/4 65/4 69/4 70/4 69/4 65/4 63/4 62/4 70/4 69/4 65/4 69/4 63/4 65/4 63/4 62/4")]);
        pat("Bass", Hue::Teal, 64, vec![tune(8, "38/6 38/2 0/2 38/2 41/2 38/2 38/6 38/2 0/2 38/2 45/2 41/2 34/6 34/2 0/2 34/2 38/2 34/2 39/6 39/2 0/2 39/2 41/2 39/2")]);
        pat("Seruling", Hue::Sky, 64, vec![tune(9, "81/6 82/2 81/4 77/4 75/6 74/2 74/8 77/4 81/4 82/2 81/2 77/4 75/4 77/2 75/2 74/8")]);
        pat("Rebab", Hue::Blue, 64, vec![tune(10, "62/12 63/4 65/16 62/8 58/8 57/16")]);
        let mut pad = vec![];
        for (at, len, ps) in [(0.0, 32.0, [50, 57, 62, 65]), (32.0, 16.0, [46, 53, 58, 62]), (48.0, 16.0, [51, 58, 62, 65])] {
            pad.extend(ps.map(|p| n(11, at, len, p, 0.6)));
        }
        pat("Tali", Hue::Violet, 64, vec![pad]);

        for (name, hue) in [
            ("Rentak", Hue::Coral), ("Gong", Hue::Amber), ("Bonang", Hue::Gold), ("Saron", Hue::Lime), ("Bass", Hue::Teal), ("Seruling", Hue::Sky),
            ("Rebab", Hue::Blue), ("Tali", Hue::Violet), ("Hujan", Hue::Green), ("Cengkerik", Hue::Mint), ("Angin", Hue::Mist), ("Cutoff", Hue::Pink),
        ] {
            s.tracks.push(Track { name: name.into(), hue, mute: false });
        }
        let mut put = |track: u16, body: Body, at: &[(f64, f64)]| {
            for &(at, len) in at {
                s.clips.push(Clip { track, at, len, off: 0.0, body: body.clone(), uid: uid() });
            }
        };
        put(0, Body::Pattern(0), &[(4.0, 4.0), (8.0, 4.0), (12.0, 3.0), (33.0, 3.0)]);
        put(0, Body::Pattern(1), &[(16.0, 4.0), (20.0, 4.0), (24.0, 4.0), (28.0, 4.0)]);
        put(1, Body::Pattern(2), &[(0.0, 4.0), (4.0, 4.0), (8.0, 4.0), (12.0, 4.0), (16.0, 4.0), (20.0, 4.0), (24.0, 4.0), (28.0, 4.0), (32.0, 4.0), (36.0, 4.0)]);
        put(2, Body::Pattern(3), &[(8.0, 4.0), (12.0, 4.0), (32.0, 4.0)]);
        put(3, Body::Pattern(4), &[(10.0, 2.0), (16.0, 4.0), (20.0, 4.0), (24.0, 4.0), (28.0, 4.0), (36.0, 3.0)]);
        put(4, Body::Pattern(5), &[(8.0, 4.0), (12.0, 3.0), (16.0, 8.0), (24.0, 8.0)]);
        put(5, Body::Pattern(6), &[(4.0, 4.0), (12.0, 4.0), (20.0, 4.0), (28.0, 4.0), (34.0, 4.0)]);
        put(6, Body::Pattern(7), &[(0.0, 4.0), (9.0, 3.0), (16.0, 4.0), (24.0, 4.0), (36.0, 4.0)]);
        put(7, Body::Pattern(8), &[(0.0, 8.0), (12.0, 4.0), (16.0, 8.0), (24.0, 8.0), (32.0, 8.0)]);
        put(8, Body::Audio(12), &[(0.0, 13.0), (18.0, 5.0), (30.0, 10.0)]);
        put(9, Body::Audio(13), &[(0.0, 7.0), (9.0, 5.0), (22.0, 4.0), (32.0, 8.0)]);
        put(10, Body::Audio(14), &[(6.0, 4.0), (13.0, 6.0), (27.0, 6.0)]);
        let cut = |pts: &[[f32; 2]]| Body::Curve { ch: 11, param: Param::Cutoff, pts: pts.to_vec() };
        put(11, cut(&[[0.0, 0.2], [0.45, 0.4], [1.0, 0.95]]), &[(8.0, 8.0)]);
        put(11, cut(&[[0.0, 0.95], [0.3, 0.42], [0.62, 0.62], [1.0, 1.0]]), &[(20.0, 12.0)]);
        for (at, name) in [(0.0, "Intro"), (8.0, "Masuk rimba"), (16.0, "Kejar"), (32.0, "Reda")] {
            s.markers.push(Marker { at, name: name.into() });
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_is_whole() {
        let mut s = Song::demo();
        let (notes, clips) = (s.patterns.iter().map(|p| p.notes.len()).sum::<usize>(), s.clips.len());
        s.mend();
        assert_eq!(notes, s.patterns.iter().map(|p| p.notes.len()).sum::<usize>());
        assert_eq!(clips, s.clips.len());
        assert_eq!(s.end(), 40.0);
    }

    #[test]
    fn removing_a_channel_keeps_the_rest_pointing_right() {
        let mut s = Song::demo();
        let bass = s.channels.iter().position(|c| c.name == "Bass").unwrap();
        let before: Vec<_> = s.patterns[5].notes.iter().map(|n| n.pitch).collect();
        s.remove_channel(3); // the kick, in front of the bass
        assert_eq!(s.channels[bass - 1].name, "Bass");
        assert!(s.patterns[5].notes.iter().all(|n| n.ch as usize == bass - 1));
        assert_eq!(before, s.patterns[5].notes.iter().map(|n| n.pitch).collect::<Vec<_>>());
        assert!(s.clips.iter().any(|c| matches!(&c.body, Body::Curve { ch, .. } if s.channels[*ch as usize].name == "Tali")));
        assert!(s.clips.iter().any(|c| matches!(&c.body, Body::Audio(ch) if s.channels[*ch as usize].name == "Angin")));
    }

    #[test]
    fn a_damaged_file_is_mended() {
        let mut s = Song::demo();
        s.bpm = f32::NAN;
        s.pattern(0).notes[0].ch = 999;
        s.clips[0].body = Body::Pattern(999);
        s.clips[1].at = f64::INFINITY;
        s.loop_end = -4.0;
        s.mend();
        assert_eq!(s.bpm, 96.0);
        assert!(s.loop_end > s.loop_at);
        assert!(s.patterns[0].notes.iter().all(|n| (n.ch as usize) < s.channels.len()));
        assert!(s.clips.iter().all(|c| c.at.is_finite()));
    }

    #[test]
    fn moving_a_channel_takes_its_notes_along() {
        let mut s = Song::demo();
        let gong = s.patterns[2].notes[0].ch as usize;
        assert_eq!(s.channels[gong].name, "Gong");
        for (from, to) in [(gong, 0), (0, 9), (9, 3)] {
            s.move_channel(from, to);
            assert_eq!(s.channels[to].name, "Gong");
            assert!(s.patterns[2].notes.iter().all(|n| n.ch as usize == to));
            let bass = s.patterns.iter().find(|p| p.name == "Bass").unwrap().notes[0].ch;
            assert_eq!(s.channels[bass as usize].name, "Bass");
        }
        let c = s.clips.iter().find(|c| matches!(c.body, Body::Audio(_))).unwrap().clone();
        let name = s.tracks[c.track as usize].name.clone();
        s.move_track(c.track as usize, 0);
        assert_eq!(s.tracks[s.clips.iter().find(|k| k.uid == c.uid).unwrap().track as usize].name, name);
    }

    #[test]
    fn faders_read_right() {
        assert_eq!(db_text(0.8), "0.0");
        assert_eq!(db_text(0.0), "−∞");
        assert!((pos_of(gain_of(0.6)) - 0.6).abs() < 1e-4);
    }

    #[test]
    fn json_round_trip() {
        let s = Song::demo();
        let mut t: Song = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        // uids are only for the running program
        for (a, b) in t.clips.iter_mut().zip(&s.clips) {
            a.uid = b.uid;
        }
        assert_eq!(s.clips, t.clips);
        assert_eq!(s.channels, t.channels);
        assert_eq!(s.patterns.len(), t.patterns.len());
    }
}
