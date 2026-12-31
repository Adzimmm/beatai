//! What the Agent can do to the song. Each tool that changes something is one step of Undo.
//!
//! Bars are counted from 1 here, as the interface shows them; steps in a pattern from 0, sixteen to a bar.

use crate::app::*;
use crate::roll::SCALES;
use crate::song::*;
use crate::sounds::{self, PRESETS};
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

type Got<T> = Result<T, String>;

const MOST_NOTES: usize = 20_000;
const MOST: usize = 256;
const LAST_BAR: f64 = 2000.0;

fn tool(name: &str, about: &str, fields: Value, must: &[&str]) -> Value {
    json!({"name": name, "description": about, "inputSchema": {"type": "object", "properties": fields, "required": must, "additionalProperties": false}})
}

/// The tools, as the Agent's brain is told of them.
pub fn list() -> Vec<Value> {
    let which = |what: &str| json!({"type": ["integer", "string"], "description": format!("the {what}'s number in get_song, or its name")});
    let n = |lo: f64, hi: f64, about: &str| json!({"type": "number", "minimum": lo, "maximum": hi, "description": about});
    let s = |about: &str| json!({"type": "string", "description": about});
    let b = |about: &str| json!({"type": "boolean", "description": about});
    let bar = |about: &str| n(1.0, LAST_BAR, about);
    let mut channel = json!({
        "name": s("its name"), "sound": s("a built-in sound, see list_sounds"),
        "volume": n(0.0, 1.0, "fader; 0.8 is 0 dB"), "pan": n(-1.0, 1.0, "-1 left, 0 middle, 1 right"), "room": n(0.0, 1.0, "reverb"), "echo": n(0.0, 1.0, "echo"),
        "mute": b("silent"), "solo": b("only this one is heard"), "tune": n(-24.0, 24.0, "semitones"), "attack": n(0.0, 1.0, "0 starts at once"), "release": n(0.0, 1.0, "0.5 as made"),
        "cutoff": n(0.0, 1.0, "low-pass filter, 1 is open"), "low": n(-18.0, 18.0, "dB"), "mid": n(-18.0, 18.0, "dB"), "high": n(-18.0, 18.0, "dB"), "drive": n(0.0, 1.0, "distortion"), "squeeze": n(0.0, 1.0, "compression"),
    });
    let new_channel = channel.clone();
    channel["channel"] = which("channel");
    let scales: Vec<_> = SCALES.iter().map(|s| s.0).collect();
    vec![
        tool("get_song", "The whole song without the notes: tempo, channels, patterns, tracks, clips in the playlist, markers. Start here.", json!({}), &[]),
        tool("get_pattern", "The notes of one pattern.", json!({"pattern": which("pattern")}), &["pattern"]),
        tool("list_sounds", "The built-in sounds a channel can play.", json!({}), &[]),
        tool("set_song", "Changes the song's own settings. Give only what changes.", json!({
            "name": s("the song's name"), "bpm": n(20.0, 400.0, "tempo"), "swing": n(0.0, 1.0, "0 is straight"), "master": n(0.0, 1.0, "main volume; 0.8 is 0 dB"),
            "scale": {"type": "string", "enum": scales, "description": "shown in the piano roll"}, "key": s("the scale's first note, like D or F#"),
            "loop": b("loop when playing"), "loop_from": bar("first bar of the loop"), "loop_to": bar("last bar of the loop, included"),
        }), &[]),
        tool("add_channel", "Adds an instrument with a built-in sound.", new_channel, &["sound"]),
        tool("set_channel", "Changes an instrument: sound, mix or effects. Give only what changes.", channel, &["channel"]),
        tool("remove_channel", "Takes out an instrument and all its notes, clips and curves.", json!({"channel": which("channel")}), &["channel"]),
        tool("add_pattern", "Adds an empty pattern.", json!({"name": s("its name"), "bars": {"type": "integer", "minimum": 1, "maximum": 64}}), &["name"]),
        tool("set_pattern", "Renames a pattern or changes its length. Notes past a new end are lost.", json!({"pattern": which("pattern"), "name": s("its name"), "bars": {"type": "integer", "minimum": 1, "maximum": 64}}), &["pattern"]),
        tool("remove_pattern", "Takes out a pattern and its clips.", json!({"pattern": which("pattern")}), &["pattern"]),
        tool("write_notes", "Writes notes of one channel into a pattern: `hits` for rhythm, `notes` for melody and chords, or both. Without `add` the channel's old notes in this pattern are replaced; an empty list clears them.", json!({
            "pattern": which("pattern"), "channel": which("channel"),
            "hits": s("one character for each step: X loud, x normal, o soft, . nothing; spaces and | are ignored. A short line is repeated to fill the pattern"),
            "notes": {"type": "array", "items": {"type": "object", "properties": {
                "at": n(0.0, 1024.0, "start, in steps from 0"), "len": n(0.05, 1024.0, "length in steps, 1 if left out"), "pitch": {"type": ["string", "integer"], "description": "like C4, F#3, Bb2, or a MIDI number; the sound's own pitch if left out"}, "vel": n(0.0, 1.0, "strength, 0.75 if left out"),
            }, "required": ["at"], "additionalProperties": false}},
            "add": b("keep the notes that are there"),
        }), &["pattern", "channel"]),
        tool("add_track", "Adds a row to the playlist.", json!({"name": s("its name")}), &["name"]),
        tool("set_track", "Renames or mutes a row of the playlist.", json!({"track": which("track"), "name": s("its name"), "mute": b("silent")}), &["track"]),
        tool("remove_track", "Takes out a row of the playlist with its clips.", json!({"track": which("track")}), &["track"]),
        tool("add_clips", "Puts patterns, or the audio of a channel (imported files and ambience), into the playlist. Only what is in the playlist is heard in the song. A pattern repeats for as long as its clip lasts.", json!({
            "clips": {"type": "array", "minItems": 1, "items": {"type": "object", "properties": {
                "pattern": which("pattern"), "channel": which("channel with audio"), "track": which("track"), "bar": bar("where it starts"), "bars": n(0.0625, LAST_BAR, "how long; the content's own length if left out"),
            }, "required": ["bar"], "additionalProperties": false}},
        }), &["clips"]),
        tool("set_clip", "Moves a clip or changes its length.", json!({"clip": {"type": "integer", "description": "the clip's id in get_song"}, "track": which("track"), "bar": bar("where it starts"), "bars": n(0.0625, LAST_BAR, "how long")}), &["clip"]),
        tool("remove_clips", "Takes clips out of the playlist.", json!({"clips": {"type": "array", "minItems": 1, "items": {"type": "integer"}, "description": "ids in get_song"}}), &["clips"]),
        tool("add_curve", "Automation: a curve in the playlist that moves one control of a channel.", json!({
            "channel": which("channel"), "control": {"type": "string", "enum": Param::ALL.map(|p| p.name())}, "track": which("track"), "bar": bar("where it starts"), "bars": n(0.0625, LAST_BAR, "how long"),
            "points": {"type": "array", "minItems": 1, "maxItems": 200, "items": {"type": "array", "items": {"type": "number", "minimum": 0, "maximum": 1}, "minItems": 2, "maxItems": 2}, "description": "[place, height], both 0 to 1"},
        }), &["channel", "control", "bar", "bars", "points"]),
        tool("set_markers", "Names the parts of the song (Intro, Chorus). Replaces all markers.", json!({"markers": {"type": "array", "items": {"type": "object", "properties": {"bar": bar("where"), "name": s("its name")}, "required": ["bar", "name"], "additionalProperties": false}}}), &["markers"]),
        tool("play", "Starts or stops playing.", json!({"on": b("play or stop"), "bar": bar("start here"), "only_pattern": which("pattern to hear alone")}), &["on"]),
        tool("undo", "Takes back the last changes, yours or the person's, one step for each tool that changed something.", json!({"steps": {"type": "integer", "minimum": 1, "maximum": 50}}), &[]),
        tool("new_song", "Starts an empty song. Refused while the open one is not saved.", json!({}), &[]),
        tool("import_audio", "Brings sound files into the song, each as a channel with a clip. It is ready a moment later: look with get_song.", json!({"files": {"type": "array", "minItems": 1, "maxItems": 32, "items": {"type": "string"}, "description": "names of attached files, or full paths"}, "bar": bar("where the clips start")}), &["files"]),
        tool("export_wav", "Writes the song as a WAV into the BeatAI folder in Music. Never replaces a file.", json!({}), &[]),
        tool("save_song", "Saves the song to its own file. Only when the person asks.", json!({}), &[]),
    ]
}

/* ───────── what was given ───────── */

struct Args<'a>(&'a Map<String, Value>);
impl<'a> Args<'a> {
    fn of(v: &'a Value, known: &Value) -> Got<Args<'a>> {
        let m = v.as_object().ok_or("The arguments must be an object.")?;
        let have = known["properties"].as_object().ok_or("no such tool")?;
        if let Some(k) = m.keys().find(|k| !have.contains_key(*k)) {
            return Err(format!("There is no “{k}” here. Known: {}.", have.keys().cloned().collect::<Vec<_>>().join(", ")));
        }
        if let Some(k) = known["required"].as_array().into_iter().flatten().filter_map(|k| k.as_str()).find(|k| m.get(*k).is_none_or(Value::is_null)) {
            return Err(format!("“{k}” is missing."));
        }
        Ok(Args(m))
    }
    fn get(&self, k: &str) -> Option<&'a Value> {
        self.0.get(k).filter(|v| !v.is_null())
    }
    fn num(&self, k: &str, lo: f64, hi: f64) -> Got<Option<f64>> {
        let Some(v) = self.get(k) else { return Ok(None) };
        match v.as_f64().filter(|v| *v >= lo && *v <= hi) {
            Some(v) => Ok(Some(v)),
            None => Err(format!("“{k}” must be a number from {lo} to {hi}.")),
        }
    }
    fn whole(&self, k: &str, lo: u64, hi: u64) -> Got<Option<u64>> {
        let Some(v) = self.get(k) else { return Ok(None) };
        v.as_u64().filter(|v| *v >= lo && *v <= hi).map(Some).ok_or(format!("“{k}” must be a whole number from {lo} to {hi}."))
    }
    fn yes(&self, k: &str) -> Got<Option<bool>> {
        self.get(k).map(|v| v.as_bool().ok_or(format!("“{k}” must be true or false."))).transpose()
    }
    fn text(&self, k: &str) -> Got<Option<&'a str>> {
        self.get(k).map(|v| v.as_str().ok_or(format!("“{k}” must be text."))).transpose()
    }
    /// A name for something in the song.
    fn name(&self, k: &str) -> Got<Option<String>> {
        let Some(s) = self.text(k)? else { return Ok(None) };
        let s: String = s.chars().filter(|c| !c.is_control()).take(60).collect();
        let s = s.trim();
        if s.is_empty() { Err(format!("“{k}” is empty.")) } else { Ok(Some(s.into())) }
    }
    fn list(&self, k: &str) -> Got<Option<&'a Vec<Value>>> {
        self.get(k).map(|v| v.as_array().ok_or(format!("“{k}” must be a list."))).transpose()
    }
}

/// Finds something by its number or its name.
fn find<'a>(v: &Value, what: &str, names: impl Iterator<Item = &'a str>) -> Got<usize> {
    let names: Vec<&str> = names.collect();
    let by_name = |s: &str| names.iter().position(|n| *n == s).or_else(|| names.iter().position(|n| n.to_lowercase() == s.trim().to_lowercase()));
    let i = match v {
        Value::String(s) => by_name(s).or_else(|| s.trim().parse().ok()),
        v => v.as_u64().map(|v| v as usize),
    };
    i.filter(|i| *i < names.len()).ok_or_else(|| format!("There is no {what} {v}. There are: {}.", names.iter().enumerate().map(|(i, n)| format!("{i} {n}")).collect::<Vec<_>>().join(", ")))
}
fn channel(s: &Song, v: &Value) -> Got<usize> {
    find(v, "channel", s.channels.iter().map(|c| c.name.as_str()))
}
fn pattern(s: &Song, v: &Value) -> Got<usize> {
    find(v, "pattern", s.patterns.iter().map(|p| p.name.as_str()))
}
fn track(s: &Song, v: &Value) -> Got<usize> {
    find(v, "track", s.tracks.iter().map(|t| t.name.as_str()))
}
fn preset(name: &str) -> Got<&'static sounds::Preset> {
    PRESETS.iter().find(|p| p.name.eq_ignore_ascii_case(name.trim())).ok_or_else(|| format!("There is no sound “{name}”. There are: {}.", PRESETS.iter().map(|p| p.name).collect::<Vec<_>>().join(", ")))
}

/// C, F#, Bb, E♭: the note in its octave.
fn letter(s: &str) -> Option<(i32, &str)> {
    let c = s.chars().next()?;
    let base = match c.to_ascii_uppercase() {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => return None,
    };
    let rest = &s[1..];
    for (sign, by) in [("#", 1), ("♯", 1), ("b", -1), ("♭", -1)] {
        if let Some(r) = rest.strip_prefix(sign) {
            return Some((base + by, r));
        }
    }
    Some((base, rest))
}
fn pitch(v: &Value) -> Got<u8> {
    let n = match v {
        Value::String(s) => letter(s.trim()).and_then(|(k, r)| Some(k + (r.parse::<i32>().ok().filter(|o| (-2..=10).contains(o))? + 1) * 12)).or_else(|| s.trim().parse().ok()),
        v => v.as_i64().and_then(|v| i32::try_from(v).ok()),
    };
    n.and_then(|n| u8::try_from(n).ok()).filter(|n| *n < 128).ok_or(format!("{v} is no pitch. Write it like C4, F#3 or 60."))
}

/* ───────── what is told back ───────── */

fn round(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}
fn show_channel(s: &Song, i: usize) -> Value {
    let c = &s.channels[i];
    let r = |v: f32| round(v as f64);
    let mut v = json!({"channel": i, "name": c.name, "sound": match &c.sound { Sound::Preset(n) => n.as_str(), Sound::Audio(_) => "(audio)" }, "volume": r(c.vol), "pan": r(c.pan * 2.0 - 1.0), "room": r(c.room)});
    if c.mute {
        v["mute"] = true.into();
    }
    if c.solo {
        v["solo"] = true.into();
    }
    let (h, d) = (c.shape, Shape::default());
    for (k, a, b) in [("tune", h.tune, d.tune), ("attack", h.attack, d.attack), ("release", h.release, d.release), ("cutoff", h.cut, d.cut), ("low", h.low, d.low), ("mid", h.mid, d.mid), ("high", h.high, d.high), ("drive", h.drive, d.drive), ("squeeze", h.squeeze, d.squeeze), ("echo", h.echo, d.echo)] {
        if a != b {
            v[k] = r(a).into();
        }
    }
    v
}
fn show_clip(s: &Song, c: &Clip) -> Value {
    let mut v = json!({"clip": c.uid, "track": c.track, "bar": round(c.at + 1.0), "bars": round(c.len)});
    match &c.body {
        Body::Pattern(p) => v["pattern"] = (*p).into(),
        Body::Audio(ch) => v["audio_of"] = (*ch).into(),
        Body::Curve { ch, param, pts } => {
            v["curve_of"] = (*ch).into();
            v["control"] = param.name().into();
            v["points"] = json!(pts.iter().map(|p| p.map(|v| round(v as f64))).collect::<Vec<_>>());
        }
    }
    debug_assert!((c.track as usize) < s.tracks.len());
    v
}
fn show_song(a: &App) -> Value {
    let s = &a.song;
    json!({
        "name": s.name, "saved": !a.dirty() && a.path.is_some(), "bpm": s.bpm, "swing": round(s.swing as f64), "master": round(s.master as f64),
        "scale": SCALES[s.scale as usize % SCALES.len()].0, "key": NOTE[s.key as usize % 12],
        "loop": s.loop_on, "loop_from": s.loop_at + 1.0, "loop_to": s.loop_end, "bars": s.end(), "playing": a.playing,
        "channels": (0..s.channels.len()).map(|i| show_channel(s, i)).collect::<Vec<_>>(),
        "patterns": s.patterns.iter().enumerate().map(|(i, p)| {
            let mut used: Vec<u16> = p.notes.iter().map(|n| n.ch).collect();
            used.sort_unstable();
            used.dedup();
            json!({"pattern": i, "name": p.name, "bars": p.len as f64 / BAR, "notes": p.notes.len(), "channels": used})
        }).collect::<Vec<_>>(),
        "tracks": s.tracks.iter().enumerate().map(|(i, t)| json!({"track": i, "name": t.name, "mute": t.mute})).collect::<Vec<_>>(),
        "clips": s.clips.iter().map(|c| show_clip(s, c)).collect::<Vec<_>>(),
        "markers": s.markers.iter().map(|m| json!({"bar": round(m.at + 1.0), "name": m.name})).collect::<Vec<_>>(),
        "open_pattern": a.pat,
    })
}

/* ───────── the tools ───────── */

/// Runs one tool. `home` is where finished files go, `attached` where the files of a message are.
pub fn call(app: &mut App, name: &str, args: &Value, home: &Path, attached: &Path) -> Got<Value> {
    let all = list();
    let t = all.iter().find(|t| t["name"] == name).ok_or(format!("There is no tool “{name}”."))?;
    let none = json!({});
    let a = Args::of(if args.is_null() { &none } else { args }, &t["inputSchema"])?;
    match name {
        "get_song" => return Ok(show_song(app)),
        "get_pattern" => {
            let i = pattern(&app.song, &a.0["pattern"])?;
            let p = &app.song.patterns[i];
            let mut notes: Vec<&Note> = p.notes.iter().collect();
            notes.sort_by(|a, b| (a.ch, a.at).partial_cmp(&(b.ch, b.at)).unwrap_or(std::cmp::Ordering::Equal));
            return Ok(json!({"pattern": i, "name": p.name, "steps": p.len, "notes": notes.iter().map(|n| json!({"channel": n.ch, "at": round(n.at as f64), "len": round(n.len as f64), "pitch": pitch_name(n.pitch), "vel": round(n.vel as f64)})).collect::<Vec<_>>()}));
        }
        "list_sounds" => return Ok(json!(PRESETS.iter().map(|p| json!({"sound": p.name, "group": p.group.name(), "pitch": pitch_name(p.root), "ambience": p.kind.ambient()})).collect::<Vec<_>>())),
        _ => {}
    }
    if app.asking() {
        return Err("BeatAI is asking the person something in a window. Nothing was changed; ask them to answer it first.".into());
    }
    if app.take.is_some() {
        return Err("BeatAI is recording. Nothing was changed; try again when it has stopped.".into());
    }
    match name {
        "play" => {
            let only = a.get("only_pattern").map(|v| pattern(&app.song, v)).transpose()?;
            let bar = a.num("bar", 1.0, LAST_BAR)?;
            let on = a.yes("on")?.unwrap_or(true);
            if app.playing {
                app.play(false);
            }
            if on {
                app.only = only.is_some();
                if let Some(p) = only {
                    app.set_pat(p);
                }
                app.score_old = true;
                app.plan_old = true;
                if let Some(b) = bar.or(only.map(|_| 1.0)) {
                    app.seek((b - 1.0) * BAR);
                }
                app.play(true);
            }
            Ok(json!({"playing": app.playing, "bar": round((app.pos / BAR).floor() + 1.0)}))
        }
        "undo" => {
            let n = a.whole("steps", 1, 50)?.unwrap_or(1) as usize;
            let n = n.min(app.past.len());
            app.close_menu();
            app.end_typing(true);
            for _ in 0..n {
                app.travel(true);
            }
            Ok(json!({"undone": n}))
        }
        "new_song" => {
            if app.dirty() {
                return Err("The open song has changes that are not saved. Ask the person to save it first, or save_song if they tell you to.".into());
            }
            app.close_menu();
            app.end_typing(true);
            app.replace(Song::blank(), Default::default(), None);
            Ok(show_song(app))
        }
        "import_audio" => {
            let mut files = vec![];
            for f in a.list("files")?.into_iter().flatten() {
                let f = f.as_str().ok_or("“files” must be a list of names.")?;
                let given = Path::new(f);
                let p = if given.is_absolute() { given.to_path_buf() } else { attached.join(given.file_name().ok_or("That is no file name.")?) };
                if !p.is_file() {
                    return Err(format!("There is no file “{f}”."));
                }
                files.push(p);
            }
            let bar = a.num("bar", 1.0, LAST_BAR)?.unwrap_or((app.pos / BAR).floor() + 1.0);
            app.spot = (bar - 1.0, usize::MAX);
            let n = files.len();
            app.import(files);
            Ok(json!({"reading": n, "bar": bar}))
        }
        "export_wav" => {
            if app.job.is_some() {
                return Err("An export is going on already.".into());
            }
            if app.song.clips.is_empty() {
                return Err("The playlist is empty, so there is nothing to export yet.".into());
            }
            std::fs::create_dir_all(home).map_err(|e| format!("The folder {} could not be made: {e}", home.display()))?;
            let to = free_file(home, &crate::files::safe_name(&app.song.name));
            app.export(to.clone(), false);
            Ok(json!({"writing": to.display().to_string()}))
        }
        "save_song" => {
            let p = app.path.clone().ok_or("The song has no file yet. Ask the person to press Save and choose a place.")?;
            app.save_to(p.clone());
            Ok(json!({"saving": p.display().to_string()}))
        }
        _ => edit(app, |app| change(app, name, &a)),
    }
}

fn free_file(home: &Path, name: &str) -> PathBuf {
    let mut p = home.join(format!("{name}.wav"));
    let mut n = 2;
    while p.exists() {
        p = home.join(format!("{name} {n}.wav"));
        n += 1;
    }
    p
}

/// Changes the song as one step of Undo, or not at all.
fn edit(app: &mut App, f: impl FnOnce(&mut App) -> Got<Value>) -> Got<Value> {
    app.close_menu();
    app.end_typing(true);
    let (before, redo) = (app.song.clone(), std::mem::take(&mut app.future));
    app.mark();
    let got = f(app);
    if got.is_err() {
        app.song = before;
        app.past.pop();
        app.future = redo;
        app.settle();
        return got;
    }
    app.song.mend();
    app.settle();
    app.edited(true);
    app.unmark();
    got
}

fn change(app: &mut App, name: &str, a: &Args) -> Got<Value> {
    let done = json!({"done": true});
    match name {
        "set_song" => {
            let s = &mut app.song;
            if let Some(v) = a.name("name")? {
                s.name = v;
            }
            if let Some(v) = a.num("bpm", 20.0, 400.0)? {
                s.bpm = v as f32;
            }
            if let Some(v) = a.num("swing", 0.0, 1.0)? {
                s.swing = v as f32;
            }
            if let Some(v) = a.num("master", 0.0, 1.0)? {
                s.master = v as f32;
            }
            if let Some(v) = a.text("scale")? {
                s.scale = SCALES.iter().position(|s| s.0.eq_ignore_ascii_case(v)).ok_or(format!("There is no scale “{v}”."))? as u8;
            }
            if let Some(v) = a.text("key")? {
                s.key = letter(v.trim()).filter(|k| k.1.is_empty()).ok_or(format!("“{v}” is no note."))?.0.rem_euclid(12) as u8;
            }
            if let Some(v) = a.yes("loop")? {
                s.loop_on = v;
            }
            if let Some(v) = a.num("loop_from", 1.0, LAST_BAR)? {
                s.loop_at = v - 1.0;
            }
            if let Some(v) = a.num("loop_to", 1.0, LAST_BAR)? {
                s.loop_end = v;
            }
            if s.loop_end <= s.loop_at {
                return Err("The loop ends before it begins.".into());
            }
            Ok(done)
        }
        "add_channel" => {
            if app.song.channels.len() >= MOST {
                return Err("There are too many channels.".into());
            }
            let p = preset(a.text("sound")?.unwrap_or_default())?;
            let i = app.song.add_preset(p.name);
            set_channel(app, i, a, false)?;
            app.ch = i;
            Ok(show_channel(&app.song, i))
        }
        "set_channel" => {
            let i = channel(&app.song, &a.0["channel"])?;
            set_channel(app, i, a, true)?;
            Ok(show_channel(&app.song, i))
        }
        "remove_channel" => {
            let i = channel(&app.song, &a.0["channel"])?;
            app.song.remove_channel(i);
            for k in [&mut app.ch, &mut app.ro.ch] {
                if *k > i {
                    *k -= 1;
                }
            }
            app.edit = None;
            app.mo.edit.to = 0.0;
            Ok(done)
        }
        "add_pattern" => {
            if app.song.patterns.len() >= MOST {
                return Err("There are too many patterns.".into());
            }
            let name = a.name("name")?.unwrap_or_default();
            let len = a.whole("bars", 1, 64)?.unwrap_or(1) as u32 * 16;
            let hue = Hue::nth(app.song.patterns.len());
            app.song.patterns.push(Arc::new(Pattern { name, hue, len, notes: vec![] }));
            app.pat = app.song.patterns.len() - 1;
            Ok(json!({"pattern": app.pat, "bars": len / 16}))
        }
        "set_pattern" => {
            let i = pattern(&app.song, &a.0["pattern"])?;
            let (name, bars) = (a.name("name")?, a.whole("bars", 1, 64)?);
            let p = app.song.pattern(i);
            if let Some(n) = name {
                p.name = n;
            }
            if let Some(b) = bars {
                p.len = b as u32 * 16;
                let len = p.len as f32;
                p.notes.retain(|n| n.at < len);
                p.notes.iter_mut().for_each(|n| n.len = n.len.min(len - n.at));
                (app.ro.zoom, app.ro.sx) = (1.0, 0.0);
            }
            Ok(done)
        }
        "remove_pattern" => {
            let i = pattern(&app.song, &a.0["pattern"])?;
            if app.song.patterns.len() < 2 {
                return Err("A song keeps at least one pattern. Clear its notes instead.".into());
            }
            app.song.remove_pattern(i);
            for k in [&mut app.pat, &mut app.ro.pat] {
                if *k > i {
                    *k -= 1;
                }
            }
            Ok(done)
        }
        "write_notes" => write_notes(app, a),
        "add_track" => {
            if app.song.tracks.len() >= MOST {
                return Err("There are too many tracks.".into());
            }
            let i = app.song.tracks.len();
            app.song.tracks.push(Track { name: a.name("name")?.unwrap_or_default(), hue: Hue::nth(i), mute: false });
            Ok(json!({"track": i}))
        }
        "set_track" => {
            let i = track(&app.song, &a.0["track"])?;
            let (name, mute) = (a.name("name")?, a.yes("mute")?);
            let t = &mut app.song.tracks[i];
            t.name = name.unwrap_or(std::mem::take(&mut t.name));
            t.mute = mute.unwrap_or(t.mute);
            Ok(done)
        }
        "remove_track" => {
            let i = track(&app.song, &a.0["track"])?;
            if app.song.tracks.len() < 2 {
                return Err("A song keeps at least one track.".into());
            }
            app.song.remove_track(i);
            Ok(done)
        }
        "add_clips" => {
            let mut made = vec![];
            for (n, v) in a.list("clips")?.into_iter().flatten().enumerate() {
                made.push(add_clip(app, v).map_err(|e| format!("Clip {}: {e}", n + 1))?);
            }
            Ok(json!({"clips": made}))
        }
        "set_clip" => {
            let id = a.whole("clip", 0, u32::MAX as u64)?.unwrap_or(0) as u32;
            let to = a.get("track").map(|v| track(&app.song, v)).transpose()?;
            let (at, len) = (a.num("bar", 1.0, LAST_BAR)?, a.num("bars", 0.0625, LAST_BAR)?);
            let i = app.song.clips.iter().position(|c| c.uid == id).ok_or(format!("There is no clip {id}. Look with get_song."))?;
            let c = &mut app.song.clips[i];
            c.track = to.map_or(c.track, |t| t as u16);
            c.at = at.map_or(c.at, |b| b - 1.0);
            c.len = len.unwrap_or(c.len);
            let c = c.clone();
            Ok(show_clip(&app.song, &c))
        }
        "remove_clips" => {
            for v in a.list("clips")?.into_iter().flatten() {
                let i = app.song.clips.iter().position(|c| Some(c.uid as u64) == v.as_u64()).ok_or(format!("There is no clip {v}. Look with get_song."))?;
                app.song.clips.remove(i);
            }
            Ok(done)
        }
        "add_curve" => {
            let ch = channel(&app.song, &a.0["channel"])? as u16;
            let want = a.text("control")?.unwrap_or_default();
            let param = Param::ALL.into_iter().find(|p| p.name().eq_ignore_ascii_case(want)).ok_or(format!("A curve cannot move “{want}”."))?;
            let (at, len) = (a.num("bar", 1.0, LAST_BAR)?.unwrap_or(1.0) - 1.0, a.num("bars", 0.0625, LAST_BAR)?.unwrap_or(4.0));
            let mut pts: Vec<[f32; 2]> = vec![];
            for p in a.list("points")?.into_iter().flatten() {
                let v: Vec<f64> = p.as_array().into_iter().flatten().filter_map(Value::as_f64).filter(|v| (0.0..=1.0).contains(v)).collect();
                let [x, y] = v[..] else { return Err("Each point must be [place, height], both from 0 to 1.".into()) };
                pts.push([x as f32, y as f32]);
            }
            if pts.is_empty() || pts.len() > 200 {
                return Err("A curve has 1 to 200 points.".into());
            }
            pts.sort_by(|a, b| a[0].total_cmp(&b[0]));
            let t = place(app, a.get("track"), at, len)?;
            let c = Clip { track: t as u16, at, len, off: 0.0, body: Body::Curve { ch, param, pts }, uid: uid() };
            app.song.clips.push(c.clone());
            Ok(show_clip(&app.song, &c))
        }
        "set_markers" => {
            let mut all = vec![];
            let known = json!({"properties": {"bar": 0, "name": 0}, "required": ["bar", "name"]});
            for v in a.list("markers")?.into_iter().flatten().take(200) {
                let m = Args::of(v, &known)?;
                all.push(Marker { at: m.num("bar", 1.0, LAST_BAR)?.unwrap_or(1.0) - 1.0, name: m.name("name")?.unwrap_or_default() });
            }
            all.sort_by(|a, b| a.at.total_cmp(&b.at));
            app.song.markers = all;
            Ok(done)
        }
        _ => Err(format!("There is no tool “{name}”.")),
    }
}

fn set_channel(app: &mut App, i: usize, a: &Args, sound: bool) -> Got<()> {
    if let Some(n) = a.text("sound")?.filter(|_| sound) {
        let new = preset(n)?;
        let c = &mut app.song.channels[i];
        let was = sounds::root(&c.sound);
        if let Sound::Preset(old) = &c.sound {
            if c.name.starts_with(old.as_str()) {
                c.name = c.name.replacen(old.as_str(), new.name, 1);
            }
            if c.hue == sounds::find(old).hue {
                c.hue = new.hue;
            }
        }
        c.sound = Sound::Preset(new.name.into());
        // plain steps stay plain steps
        let mine = |n: &Note| n.ch as usize == i && n.pitch == was;
        for p in app.song.patterns.iter_mut().filter(|p| was != new.root && p.notes.iter().any(mine)) {
            Arc::make_mut(p).notes.iter_mut().filter(|n| mine(n)).for_each(|n| n.pitch = new.root);
        }
        if !new.kind.ambient() {
            // it has no long audio any more
            app.song.clips.retain(|c| c.body != Body::Audio(i as u16));
        }
    }
    let c = &mut app.song.channels[i];
    if let Some(n) = a.name("name")? {
        c.name = n;
    }
    c.mute = a.yes("mute")?.unwrap_or(c.mute);
    c.solo = a.yes("solo")?.unwrap_or(c.solo);
    if let Some(v) = a.num("pan", -1.0, 1.0)? {
        c.pan = v as f32 / 2.0 + 0.5;
    }
    let h = &mut c.shape;
    for (k, lo, hi, to) in [
        ("volume", 0.0, 1.0, &mut c.vol), ("room", 0.0, 1.0, &mut c.room), ("echo", 0.0, 1.0, &mut h.echo), ("tune", -24.0, 24.0, &mut h.tune), ("attack", 0.0, 1.0, &mut h.attack), ("release", 0.0, 1.0, &mut h.release),
        ("cutoff", 0.0, 1.0, &mut h.cut), ("low", -18.0, 18.0, &mut h.low), ("mid", -18.0, 18.0, &mut h.mid), ("high", -18.0, 18.0, &mut h.high), ("drive", 0.0, 1.0, &mut h.drive), ("squeeze", 0.0, 1.0, &mut h.squeeze),
    ] {
        if let Some(v) = a.num(k, lo, hi)? {
            *to = v as f32;
        }
    }
    h.tune = h.tune.round();
    Ok(())
}

fn write_notes(app: &mut App, a: &Args) -> Got<Value> {
    let (pi, ci) = (pattern(&app.song, &a.0["pattern"])?, channel(&app.song, &a.0["channel"])?);
    let (ch, root) = (ci as u16, sounds::root(&app.song.channels[ci].sound));
    let len = app.song.patterns[pi].len as f32;
    let mut new = vec![];
    if a.get("hits").is_none() && a.get("notes").is_none() {
        return Err("Give “hits” or “notes”.".into());
    }
    if let Some(line) = a.text("hits")? {
        let mut hits = vec![];
        for c in line.chars().filter(|c| !c.is_whitespace() && *c != '|') {
            hits.push(match c {
                'X' => 1.0,
                'x' => 0.74,
                'o' | 'O' => 0.45,
                '.' | '-' | '_' => 0.0,
                c => return Err(format!("“{c}” is no hit. Use X, x, o and .")),
            });
        }
        if hits.len() > len as usize {
            return Err(format!("“hits” has {} steps, but the pattern has {len}. Make it longer with set_pattern.", hits.len()));
        }
        if !hits.is_empty() {
            for (i, vel) in hits.iter().cycle().take(len as usize).enumerate().filter(|(_, v)| **v > 0.0) {
                new.push(Note { ch, at: i as f32, len: 1.0, pitch: root, vel: *vel, uid: uid() });
            }
        }
    }
    let known = json!({"properties": {"at": 0, "len": 0, "pitch": 0, "vel": 0}, "required": ["at"]});
    for (i, v) in a.list("notes")?.into_iter().flatten().enumerate() {
        let one = || -> Got<Note> {
            let n = Args::of(v, &known)?;
            let at = n.num("at", 0.0, 1024.0)?.unwrap_or(0.0) as f32;
            if at >= len {
                return Err(format!("it starts at step {at}, but the pattern has {len}. Make it longer with set_pattern."));
            }
            let l = n.num("len", 0.05, 1024.0)?.unwrap_or(1.0) as f32;
            Ok(Note { ch, at, len: l.min(len - at), pitch: n.get("pitch").map_or(Ok(root), pitch)?, vel: n.num("vel", 0.0, 1.0)?.unwrap_or(0.75) as f32, uid: uid() })
        };
        new.push(one().map_err(|e| format!("Note {}: {e}", i + 1))?);
    }
    let keep = a.yes("add")?.unwrap_or(false);
    let p = app.song.pattern(pi);
    if !keep {
        p.notes.retain(|n| n.ch != ch);
    }
    if p.notes.len() + new.len() > MOST_NOTES {
        return Err("That is too many notes for one pattern.".into());
    }
    let n = new.len();
    p.notes.extend(new);
    (app.pat, app.ch) = (pi, ci);
    Ok(json!({"written": n, "in_pattern": app.song.patterns[pi].notes.len()}))
}

/// The track that was named, or one with room.
fn place(app: &mut App, given: Option<&Value>, at: f64, len: f64) -> Got<usize> {
    if let Some(v) = given {
        return track(&app.song, v);
    }
    let t = app.free_track(at, at + len);
    app.need_track(t);
    Ok(t)
}

fn add_clip(app: &mut App, v: &Value) -> Got<Value> {
    let known = json!({"properties": {"pattern": 0, "channel": 0, "track": 0, "bar": 0, "bars": 0}, "required": ["bar"]});
    let a = Args::of(v, &known)?;
    let at = a.num("bar", 1.0, LAST_BAR)?.unwrap_or(1.0) - 1.0;
    let len = a.num("bars", 0.0625, LAST_BAR)?;
    let (body, own) = match (a.get("pattern"), a.get("channel")) {
        (Some(p), None) => {
            let p = pattern(&app.song, p)?;
            (Body::Pattern(p as u16), app.song.patterns[p].len as f64 / BAR)
        }
        (None, Some(c)) => {
            let c = channel(&app.song, c)?;
            let sound = app.song.channels[c].sound.clone();
            app.grow_nature(&sound);
            let s = app.sample_of(&sound).ok_or(format!("“{}” has no audio of its own. Write its notes into a pattern and put that here.", app.song.channels[c].name))?;
            (Body::Audio(c as u16), if s.looped { 4.0 } else { s.secs() / (app.song.step_secs() * BAR) })
        }
        _ => return Err("give either “pattern” or “channel”.".into()),
    };
    let len = len.unwrap_or(own).max(0.0625);
    let t = place(app, a.get("track"), at, len)?;
    let c = Clip { track: t as u16, at, len, off: 0.0, body, uid: uid() };
    app.song.clips.push(c.clone());
    Ok(show_clip(&app.song, &c))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        let mut a = App::new(crate::engine::pair(48000.0).1, Settings::default(), 1.0, true);
        a.work.at_once = true;
        a
    }
    fn go(a: &mut App, t: &str, v: Value) -> Got<Value> {
        call(a, t, &v, Path::new("/nowhere"), Path::new("/nowhere"))
    }

    #[test]
    fn a_beat_from_nothing() {
        let mut a = app();
        go(&mut a, "new_song", json!({})).unwrap();
        assert!(a.song.clips.is_empty() && !a.dirty());
        go(&mut a, "set_song", json!({"bpm": 88, "key": "F#", "scale": "minor", "loop_from": 1, "loop_to": 8})).unwrap();
        assert_eq!((a.song.bpm, a.song.key, a.song.scale, a.song.loop_end), (88.0, 6, 2, 8.0));
        let p = go(&mut a, "add_pattern", json!({"name": "Beat", "bars": 2})).unwrap()["pattern"].clone();
        go(&mut a, "write_notes", json!({"pattern": p, "channel": "kick", "hits": "X...x... | X...x..."})).unwrap();
        assert_eq!(a.song.patterns[1].notes.len(), 8); // one bar, repeated over two
        go(&mut a, "write_notes", json!({"pattern": "Beat", "channel": "Bass", "notes": [{"at": 0, "len": 4, "pitch": "F#2"}, {"at": 30, "len": 8, "pitch": 40}]})).unwrap();
        let n: Vec<_> = a.song.patterns[1].notes.iter().filter(|n| n.ch == 3).map(|n| (n.pitch, n.len)).collect();
        assert_eq!(n, [(42, 4.0), (40, 2.0)]);
        let c = go(&mut a, "add_clips", json!({"clips": [{"pattern": "Beat", "bar": 1, "bars": 8}, {"pattern": "Beat", "bar": 5}]})).unwrap();
        assert_eq!((a.song.clips[0].at, a.song.clips[0].len, a.song.clips[1].track), (0.0, 8.0, 1));
        go(&mut a, "remove_clips", json!({"clips": [c["clips"][1]["clip"]]})).unwrap();
        assert_eq!(a.song.clips.len(), 1);
        assert_eq!(a.past.len(), 6);
        assert!(go(&mut a, "new_song", json!({})).is_err()); // not saved
        go(&mut a, "undo", json!({"steps": 6})).unwrap();
        assert!(a.song.clips.is_empty() && a.song.bpm == 96.0 && !a.dirty());
    }

    #[test]
    fn what_goes_wrong_changes_nothing() {
        let mut a = app();
        let was = a.song.clone();
        for (t, v) in [
            ("set_song", json!({"name": "New", "bpm": 9999})), ("set_song", json!({"tempo": 90})), ("set_channel", json!({"channel": "Nobody"})), ("write_notes", json!({"pattern": 0, "channel": 0, "hits": "X..?"})),
            ("write_notes", json!({"pattern": 0, "channel": 0, "notes": [{"at": 0}, {"at": 500}]})), ("add_clips", json!({"clips": [{"pattern": 0, "bar": 1}, {"channel": "Kick", "bar": 1}]})), ("remove_clips", json!({"clips": [4000000]})),
            ("add_curve", json!({"channel": 0, "control": "Pan", "bar": 1, "bars": 1, "points": [[0, 7]]})), ("import_audio", json!({"files": ["../../secret.wav"]})), ("nothing", json!({})), ("get_pattern", json!({})),
        ] {
            assert!(go(&mut a, t, v.clone()).is_err(), "{t} {v}");
            assert!(a.song == was && a.past.is_empty() && !a.dirty(), "{t} {v}");
        }
    }

    #[test]
    fn mix_and_curves() {
        let mut a = app();
        go(&mut a, "set_channel", json!({"channel": "Bass", "pan": -1, "volume": 0.5, "low": 6, "mute": true})).unwrap();
        let c = a.song.channels.iter().find(|c| c.name == "Bass").unwrap();
        assert_eq!((c.pan, c.vol, c.shape.low, c.mute), (0.0, 0.5, 6.0, true));
        let v = go(&mut a, "add_curve", json!({"channel": "Tali", "control": "cutoff", "bar": 3, "bars": 2, "points": [[1, 1], [0, 0.2]]})).unwrap();
        assert_eq!(v["points"], json!([[0.0, 0.2], [1.0, 1.0]]));
        go(&mut a, "add_channel", json!({"sound": "hujan", "name": "Rain two"})).unwrap();
        go(&mut a, "add_clips", json!({"clips": [{"channel": "Rain two", "bar": 2}]})).unwrap();
        let n = a.song.channels.len();
        go(&mut a, "remove_channel", json!({"channel": "Rain two"})).unwrap();
        assert_eq!(a.song.channels.len(), n - 1);
        a.sync();
    }

    #[test]
    fn pitches() {
        for (s, n) in [("C4", 60), ("F#3", 54), ("Bb2", 46), ("e♭4", 63), ("60", 60), ("C-1", 0)] {
            assert_eq!(pitch(&json!(s)).unwrap(), n, "{s}");
        }
        for s in ["H2", "", "C99", "♯", "é4"] {
            assert!(pitch(&json!(s)).is_err(), "{s}");
        }
    }

    #[test]
    fn the_list_names_only_tools_there_are() {
        let mut a = app();
        for t in list() {
            let e = go(&mut a, t["name"].as_str().unwrap(), json!({"zzz": 1})).unwrap_err();
            assert!(e.contains("zzz"));
        }
    }
}
