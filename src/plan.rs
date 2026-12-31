//! What the sound engine plays: the song, flattened into plain lists in order of time.

use crate::audio::Sample;
use crate::song::*;
use crate::sounds::{self, Kind};
use std::sync::Arc;

/// One note. Times are in steps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ev {
    pub t: f64,
    pub dur: f64,
    pub ch: u16,
    pub pitch: u8,
    pub vel: f32,
}

/// One stretch of audio.
#[derive(Clone, Copy, Debug)]
pub struct Run {
    pub t0: f64,
    pub t1: f64,
    pub off: f64, // seconds
    pub ch: u16,
}

#[derive(Clone, Debug)]
pub struct Curve {
    pub t0: f64,
    pub t1: f64,
    pub ch: u16,
    pub param: Param,
    pub pts: Vec<[f32; 2]>,
}

#[derive(Default)]
pub struct Score {
    pub evs: Vec<Ev>,
    pub runs: Vec<Run>,
    pub curves: Vec<Curve>,
    pub end: f64,
}

#[derive(Clone)]
pub struct Chan {
    pub id: u32,
    pub kind: Kind,
    pub sample: Option<Arc<Sample>>,
    pub vol: f32,
    pub pan: f32,
    pub room: f32,
    pub silent: bool,
    pub shape: Shape,
    pub curved: bool,
}

pub struct Plan {
    pub bpm: f64,
    pub master: f32,
    pub metro: bool,
    pub lap: Option<(f64, f64)>,
    /// goes on past the end of the song, while something is recorded
    pub endless: bool,
    /// plays one pattern by itself, over and over
    pub solo: Option<usize>,
    pub chans: Vec<Chan>,
    pub score: Arc<Score>,
}

impl Plan {
    pub fn silence() -> Plan {
        Plan { bpm: 96.0, master: 0.8, metro: false, lap: None, endless: false, solo: None, chans: vec![], score: Arc::new(Score::default()) }
    }
}

/// Swing pushes every second sixteenth late, and what lies between moves along with it.
fn swung(t: f64, swing: f64) -> f64 {
    let s = swing * 0.6;
    let pair = (t / 2.0).floor() * 2.0;
    let x = t - pair;
    pair + if x < 1.0 { x * (1.0 + s) } else { (1.0 + s) + (x - 1.0) * (1.0 - s) }
}

/// The even place of something that was played in swung time.
pub fn unswung(t: f64, swing: f64) -> f64 {
    let s = swing * 0.6;
    let pair = (t / 2.0).floor() * 2.0;
    let x = t - pair;
    pair + if x < 1.0 + s { x / (1.0 + s) } else { 1.0 + (x - 1.0 - s) / (1.0 - s) }
}

pub fn score(song: &Song, solo: Option<usize>) -> Score {
    let mut s = Score::default();
    let sw = song.swing as f64;
    if let Some(p) = solo.and_then(|i| song.patterns.get(i)) {
        s.evs = p.notes.iter().map(|n| Ev { t: swung(n.at as f64, sw), dur: n.len as f64, ch: n.ch, pitch: n.pitch, vel: n.vel }).collect();
        s.end = p.len as f64;
    } else {
        for c in song.clips.iter().filter(|c| !song.tracks[c.track as usize].mute) {
            let (t0, t1) = (c.at * BAR, c.end() * BAR);
            match &c.body {
                Body::Pattern(i) => {
                    let p = &song.patterns[*i as usize];
                    let len = p.len as f64;
                    let mut lap = t0 - c.off;
                    while lap < t1 {
                        for n in &p.notes {
                            let t = lap + n.at as f64;
                            if t >= t0 - 1e-6 && t < t1 - 1e-6 {
                                s.evs.push(Ev { t: swung(t, sw), dur: (n.len as f64).min(t1 - t), ch: n.ch, pitch: n.pitch, vel: n.vel });
                            }
                        }
                        lap += len;
                    }
                }
                Body::Audio(ch) => s.runs.push(Run { t0, t1, off: c.off, ch: *ch }),
                Body::Curve { ch, param, pts } => s.curves.push(Curve { t0, t1, ch: *ch, param: *param, pts: pts.clone() }),
            }
        }
        s.end = song.end() * BAR;
    }
    s.evs.sort_by(|a, b| a.t.total_cmp(&b.t));
    s.curves.sort_by(|a, b| a.t0.total_cmp(&b.t0));
    s
}

/// `sample` finds the audio of a channel, for sounds that are audio.
pub fn plan(song: &Song, score: Arc<Score>, solo: Option<usize>, metro: bool, sample: impl Fn(&Sound) -> Option<Arc<Sample>>) -> Plan {
    let any = song.channels.iter().any(|c| c.solo);
    let chans = song.channels.iter().enumerate().map(|(i, c)| Chan {
        id: c.id,
        kind: match &c.sound {
            Sound::Preset(n) => sounds::find(n).kind,
            Sound::Audio(_) => Kind::Kick,
        },
        sample: sample(&c.sound),
        vol: c.vol,
        pan: c.pan,
        room: c.room,
        silent: c.mute || any && !c.solo,
        shape: c.shape,
        curved: score.curves.iter().any(|k| k.ch as usize == i),
    });
    Plan {
        bpm: song.bpm as f64,
        master: song.master,
        metro,
        lap: match solo {
            Some(_) => Some((0.0, score.end)),
            None => song.loop_on.then_some((song.loop_at * BAR, song.loop_end * BAR)),
        },
        endless: false,
        solo,
        chans: chans.collect(),
        score,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swing_keeps_the_beat() {
        for t in [0.0, 2.0, 14.0, 128.0] {
            assert_eq!(swung(t, 0.8), t);
        }
        assert!((swung(5.0, 0.5) - 5.3).abs() < 1e-9);
        assert!(swung(5.99, 1.0) < 6.0);
        for t in [0.3, 1.0, 1.7, 5.25, 40.9] {
            assert!((unswung(swung(t, 0.7), 0.7) - t).abs() < 1e-9);
        }
    }

    #[test]
    fn patterns_repeat_inside_their_clip() {
        let song = Song::demo();
        let s = score(&song, None);
        assert!(s.evs.windows(2).all(|w| w[0].t <= w[1].t));
        // "Langkah" plays in bars 5 to 15, then 34 to 36: eleven and three bars of six kompang hits
        let kompang = s.evs.iter().filter(|e| e.ch == 0 && e.t < 15.0 * BAR).count();
        assert_eq!(kompang, 11 * 6);
        assert_eq!(s.end, 40.0 * BAR);
        // nothing sounds past the end of its clip
        let bass = s.evs.iter().filter(|e| e.ch == 8 && e.t < 15.0 * BAR);
        assert!(bass.map(|e| e.t + e.dur).fold(0.0, f64::max) <= 15.0 * BAR + 0.2);
    }

    #[test]
    fn a_trimmed_front_drops_what_came_before() {
        let mut song = Song::demo();
        song.clips.retain(|c| matches!(c.body, Body::Pattern(3)));
        song.clips.truncate(1);
        song.clips[0].off = 16.0;
        song.clips[0].len = 1.0;
        let s = score(&song, None);
        assert_eq!(s.evs.len(), 8);
        assert_eq!(s.evs[0].pitch, song.patterns[3].notes[8].pitch);
    }

    #[test]
    fn a_muted_track_is_silent() {
        let mut song = Song::demo();
        song.tracks[0].mute = true;
        assert!(score(&song, None).evs.iter().all(|e| e.ch != 0));
        assert!(score(&song, Some(0)).evs.iter().any(|e| e.ch == 0), "a pattern played by itself has no track");
    }
}
