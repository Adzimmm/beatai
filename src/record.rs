//! Recording: notes from the keys and MIDI, and sound from the microphone.

use crate::app::*;
use crate::audio;
use crate::dsp::Frame;
use crate::plan::unswung;
use crate::song::*;
use rtrb::Consumer;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;

/// The longest pattern a recording grows, in steps.
const LONGEST: f64 = 64.0 * BAR;

/// Notes that are being recorded.
pub struct Take {
    pub pat: usize,
    /// the step of the song where the pattern begins
    from: f64,
    /// keys that are down: their note, and when it began
    open: HashMap<u8, (u32, f64)>,
    /// the clip that grows while the song plays
    grows: Option<u32>,
}

/// Where the song was when a piece of the microphone's sound arrived.
#[derive(Clone, Copy)]
pub struct Mark {
    pub frame: u64,
    pub step: f64,
    pub rolling: bool,
}

const GRAIN: usize = 512;

#[derive(Default)]
pub struct Mic {
    rate: f32,
    feed: Option<(Consumer<Frame>, Consumer<Mark>)>,
    frames: Vec<Frame>,
    peaks: Vec<f32>,
    /// the step where recording began, and guesses of the frame that belongs to it
    from: Option<f64>,
    zero: Vec<f64>,
}

impl Mic {
    pub fn open(&mut self, rate: f32, frames: Consumer<Frame>, marks: Consumer<Mark>) {
        *self = Mic { rate, feed: Some((frames, marks)), ..Mic::default() };
    }
    pub fn on(&self) -> bool {
        self.feed.is_some()
    }
    /// The step of the song where the recorded sound begins.
    pub fn began(&self) -> Option<f64> {
        self.from
    }
    /// Collects what has arrived. `start` is where the song began to play, `step` how long a step takes.
    fn pull(&mut self, start: f64, step: f64) {
        let Some((frames, marks)) = &mut self.feed else { return };
        let n = frames.slots();
        if let Ok(c) = frames.read_chunk(n) {
            let (a, b) = c.as_slices();
            self.frames.extend_from_slice(a);
            self.frames.extend_from_slice(b);
            c.commit_all();
        }
        while (self.peaks.len() + 1) * GRAIN <= self.frames.len() {
            let i = self.peaks.len() * GRAIN;
            self.peaks.push(self.frames[i..i + GRAIN].iter().fold(0f32, |a, f| a.max(f[0].abs()).max(f[1].abs())));
        }
        while let Ok(m) = marks.pop() {
            if m.rolling && self.zero.len() < 400 {
                let from = *self.from.get_or_insert(m.step.max(start));
                self.zero.push(m.frame as f64 + (from - m.step) * step * self.rate as f64);
            }
        }
    }
    /// The frame that belongs to the first step: the middle of all guesses, so one late callback does not matter.
    fn first(&self) -> usize {
        let mut z = self.zero.clone();
        z.sort_by(f64::total_cmp);
        z.get(z.len() / 2).map_or(0, |v| v.max(0.0) as usize)
    }
    /// The loudness of what was recorded so far, in `n` parts.
    pub fn outline(&self, n: usize) -> Vec<f32> {
        let a = (self.first() / GRAIN).min(self.peaks.len());
        let p = &self.peaks[a..];
        (0..n.min(p.len())).map(|i| { let k = p.len() as f32 / n.min(p.len()) as f32; p[(i as f32 * k) as usize..(((i + 1) as f32 * k) as usize).max((i as f32 * k) as usize + 1).min(p.len())].iter().cloned().fold(0.0, f32::max) }).collect()
    }
    /// Ends the recording and hands it over: the sound, its rate, and its place in the song.
    fn finish(&mut self) -> Option<(Vec<Frame>, f32, f64)> {
        let first = self.first();
        let was = std::mem::take(self);
        let from = was.from?;
        let mut v = was.frames;
        if first >= v.len() {
            return None;
        }
        v.drain(..first);
        // a microphone on one side of a stereo input belongs in the middle
        let top = v.iter().fold([0f32; 2], |a, f| [a[0].max(f[0].abs()), a[1].max(f[1].abs())]);
        if top[1] < top[0] * 0.02 {
            v.iter_mut().for_each(|f| f[1] = f[0]);
        } else if top[0] < top[1] * 0.02 {
            v.iter_mut().for_each(|f| f[0] = f[1]);
        }
        Some((v, was.rate, from))
    }
}

impl App {
    pub fn start_recording(&mut self) {
        self.rec = true;
        self.mo.rec.to = 1.0;
        self.plan_old = true;
        if self.rec_mic {
            // the song begins once the microphone is open
            self.waiting = true;
            self.wants.push(Want::Mic(true));
        } else if !self.playing {
            self.play(true);
        }
        self.poke();
    }

    /// The microphone runs, or it could not be opened.
    pub fn mic_ready(&mut self, got: Result<(f32, Consumer<Frame>, Consumer<Mark>), String>) {
        if !std::mem::replace(&mut self.waiting, false) {
            self.wants.push(Want::Mic(false));
            return;
        }
        match got {
            Ok((rate, frames, marks)) => {
                self.mic.open(rate, frames, marks);
                if !self.playing {
                    self.play(true);
                }
            }
            Err(e) => {
                self.stop_recording();
                self.tell(e);
            }
        }
    }

    pub fn stop_recording(&mut self) {
        self.rec = false;
        self.waiting = false;
        self.mo.rec.to = 0.0;
        self.finish_take();
        self.wants.push(Want::Mic(false));
        self.plan_old = true;
        self.poke();
    }

    /// A key of the keyboard, a MIDI keyboard or the piano roll went down or up. `count` steps are left of the count-in.
    pub fn record_key(&mut self, down: bool, pitch: u8, vel: f32, at: Option<f64>, count: f64) {
        if !self.rec || self.rec_mic || !self.playing {
            return;
        }
        let Some(at) = at else { return };
        let late = f32::from_bits(self.desk.shared.late.load(Relaxed)) as f64 / self.song.step_secs();
        // people play to what they hear, and that is a little behind the engine
        let heard = if count > 0.0 {
            if count + late > 1.2 {
                return;
            }
            at // a touch too early for the first beat is still the first beat
        } else if at >= self.began - 1e-6 && at - late < self.began {
            self.began
        } else {
            (at - late).max(0.0)
        };
        if down {
            self.note_down(pitch, vel, heard, at);
        } else {
            self.note_up(pitch, heard);
        }
    }

    fn note_down(&mut self, pitch: u8, vel: f32, heard: f64, engine: f64) {
        let ch = self.keys_channel();
        if ch >= self.song.channels.len() {
            return;
        }
        self.open_take(heard, ch);
        let Some(t) = &mut self.take else { return };
        let p = Arc::make_mut(&mut self.song.patterns[t.pat]);
        let local = unswung(heard, self.song.swing as f64) - t.from;
        let local = if self.set.snap_rec { local.round() } else { (local * 16.0).round() / 16.0 };
        let at = if t.grows.is_some() { local.max(0.0) } else { local.rem_euclid(p.len as f64) };
        if t.grows.is_some() && at >= p.len as f64 {
            p.len = ((at / BAR).floor() * BAR + BAR) as u32;
        }
        let u = uid();
        // the same key again in the next lap takes the place of the old note
        p.notes.retain(|n| n.ch as usize != ch || n.pitch != pitch || (n.at - at as f32).abs() > 1e-3);
        p.notes.push(Note { ch: ch as u16, at: at as f32, len: 1.0, pitch, vel, uid: u });
        t.open.insert(pitch, (u, heard));
        // the hand just played it, so the engine gets to know of it only after its place has passed
        let ahead = (local + t.from - engine).max(0.0) * self.song.step_secs();
        self.quiet = self.time + ahead + 0.05;
        self.edited(true);
    }

    fn note_up(&mut self, pitch: u8, heard: f64) {
        let Some(t) = &mut self.take else { return };
        let Some((u, began)) = t.open.remove(&pitch) else { return };
        let p = Arc::make_mut(&mut self.song.patterns[t.pat]);
        let lap = if t.grows.is_some() { LONGEST } else { p.len as f64 };
        let long = (heard - began).rem_euclid(lap);
        let long = if self.set.snap_rec { long.round().max(1.0) } else { long.max(0.25) };
        let room = if t.grows.is_some() { LONGEST } else { p.len as f64 };
        if let Some(n) = p.notes.iter_mut().find(|n| n.uid == u) {
            n.len = long.min(room - n.at as f64).max(0.0625) as f32;
        }
        self.edited(true);
    }

    /// Finds the place for recorded notes, before the first of them.
    fn open_take(&mut self, step: f64, ch: usize) {
        if self.take.is_some() {
            return;
        }
        self.mark();
        if self.only {
            self.take = Some(Take { pat: self.pat, from: 0.0, open: HashMap::new(), grows: None });
            return;
        }
        // over a clip of the chosen pattern, the notes go into that pattern
        if let Some(c) = self.clip_at(self.pat, step) {
            self.take = Some(Take { pat: self.pat, from: c.at * BAR - c.off, open: HashMap::new(), grows: None });
            return;
        }
        let (a, b) = (self.song.loop_at * BAR, self.song.loop_end * BAR);
        let round = self.song.loop_on && step >= a && step < b && b - a <= LONGEST && b - a >= 1.0;
        let (from, len) = if round { (a, b - a) } else { ((step / BAR).floor() * BAR, BAR) };
        let c = &self.song.channels[ch];
        let (base, hue) = (c.name.clone(), c.hue);
        let taken = |n: &str| self.song.patterns.iter().any(|p| p.name == n);
        let name = if taken(&base) { crate::ops::numbered(&base, taken) } else { base };
        let track = self.free_track(from / BAR, if round { b / BAR } else { 1e6 });
        self.need_track(track);
        self.song.patterns.push(Arc::new(Pattern { name, hue, len: len.ceil() as u32, notes: vec![] }));
        let pat = self.song.patterns.len() - 1;
        let clip = Clip { track: track as u16, at: from / BAR, len: len / BAR, off: 0.0, body: Body::Pattern(pat as u16), uid: uid() };
        self.take = Some(Take { pat, from, open: HashMap::new(), grows: (!round).then_some(clip.uid) });
        self.li.sel = [clip.uid].into();
        self.song.clips.push(clip);
        self.show_track(track);
        self.pat = pat;
        self.page = 0;
        if self.view == ROLL {
            (self.ro.pat, self.ro.zoom, self.ro.sx) = (pat, 1.0, 0.0);
            self.ro.sel.clear();
        }
    }

    /// Lets held notes and the clip they are in grow with the song.
    pub fn step_take(&mut self) {
        self.mic.pull(self.began, self.song.step_secs());
        let pos = self.pos;
        let Some(t) = &mut self.take else { return };
        if !t.open.is_empty() {
            let p = Arc::make_mut(&mut self.song.patterns[t.pat]);
            for (u, began) in t.open.values() {
                if let Some(n) = p.notes.iter_mut().find(|n| n.uid == *u) {
                    let long = (pos - began).rem_euclid(p.len.max(16) as f64 * if t.grows.is_some() { 64.0 } else { 1.0 });
                    let room = if t.grows.is_some() { LONGEST } else { p.len as f64 };
                    n.len = long.clamp(0.25, (room - n.at as f64).max(0.25)) as f32;
                }
            }
        }
        if let Some(u) = t.grows {
            let need = (((pos - t.from) / BAR).floor() + 1.0).max(1.0) * BAR;
            let len = self.song.patterns[t.pat].len as f64;
            if need > len || self.song.clips.iter().any(|c| c.uid == u && c.len * BAR < len) {
                let need = need.max(len).min(LONGEST);
                Arc::make_mut(&mut self.song.patterns[t.pat]).len = need as u32;
                if let Some(c) = self.song.clips.iter_mut().find(|c| c.uid == u) {
                    c.len = need / BAR;
                }
                self.edited(true);
            }
            if need > LONGEST {
                self.finish_take();
            }
        }
    }

    /// Ends what is being recorded and puts it in its final shape.
    pub fn finish_take(&mut self) {
        let now = self.pos;
        let held: Vec<u8> = self.take.as_ref().map_or(vec![], |t| t.open.keys().copied().collect());
        for p in held {
            self.note_up(p, now);
        }
        if let Some(t) = self.take.take() {
            if let Some(u) = t.grows {
                // empty bars at the end are not needed
                let p = Arc::make_mut(&mut self.song.patterns[t.pat]);
                let end = p.notes.iter().map(|n| (n.at + n.len) as f64).fold(1.0, f64::max);
                p.len = (((end - 0.01) / BAR).ceil() * BAR).clamp(BAR, LONGEST) as u32;
                let len = p.len;
                p.notes.iter_mut().for_each(|n| n.len = n.len.min(len as f32 - n.at));
                if let Some(c) = self.song.clips.iter_mut().find(|c| c.uid == u) {
                    c.len = len as f64 / BAR;
                }
            }
            self.quiet = 0.0;
            self.edited(true);
        }
        if self.mic.on() {
            self.mic.pull(self.began, self.song.step_secs());
            match self.mic.finish().filter(|m| m.0.len() as f32 > m.1 * 0.15) {
                Some((frames, rate, from)) => self.put_recording(frames, rate, from),
                None => self.tell("Nothing was recorded."),
            }
        }
    }

    fn put_recording(&mut self, frames: Vec<Frame>, rate: f32, from: f64) {
        let loud = frames.iter().flatten().fold(0f32, |a, v| a.max(v.abs()));
        let bytes = audio::wav(&frames, rate as u32);
        let sample = audio::Sample::new(rate, frames, false);
        self.mark();
        let name = if self.song.channels.iter().any(|c| c.name == "Recording") { self.free_name("Recording") } else { "Recording".into() };
        let track = self.free_track(from / BAR, from / BAR + sample.secs() / self.song.step_secs() / BAR);
        let ch = self.add_audio(Audio { name, ext: "wav".into(), bytes: bytes.into(), sample: Arc::new(sample) });
        self.put_audio(ch, from / BAR, track);
        if loud < 0.002 {
            self.tell("The recording is silent. Check the microphone and its permission.");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rtrb::RingBuffer;

    #[test]
    fn a_recording_lands_where_it_was_heard() {
        // the song starts 1000 frames into the recording; callbacks come with some jitter
        let (mut tx, rx) = RingBuffer::new(200_000);
        let (mut mtx, mrx) = RingBuffer::new(1000);
        let mut mic = Mic::default();
        mic.open(48000.0, rx, mrx);
        let step = 0.125; // seconds
        for b in 0..200u64 {
            for i in 0..480 {
                let f = b * 480 + i;
                let _ = tx.push([if f >= 1000 { 0.5 } else { 0.0 }, 0.0]);
            }
            let jitter = [0.0, 30.0, -20.0, 5.0][b as usize % 4];
            let at = (b * 480) as f64;
            let _ = mtx.push(Mark { frame: b * 480, step: 8.0 + (at + jitter - 1000.0) / 48000.0 / step, rolling: at > 960.0 });
        }
        mic.pull(8.0, step);
        let (v, rate, from) = mic.finish().unwrap();
        assert_eq!(rate, 48000.0);
        // the first mark was already past the start, so that is where the recording begins
        let missed = (from - 8.0) * step * 48000.0;
        assert!((0.0..500.0).contains(&missed), "{missed}");
        assert!((v.len() as f64 - (96000.0 - 1000.0 - missed)).abs() < 60.0, "{}", v.len());
        assert_eq!(v[0], [0.5, 0.5], "a one-sided microphone goes to the middle");
    }
}
