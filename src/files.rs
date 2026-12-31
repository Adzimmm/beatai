//! Files: songs, imported audio, exported WAV, settings, and a copy that is kept in case the program ends badly.

use crate::app::*;
use crate::audio;
use crate::engine::bounce;
use crate::io::Wake;
use crate::plan;
use crate::song::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

pub type Sounds = HashMap<u32, Arc<Audio>>;

#[derive(Serialize, Deserialize)]
struct Sheet {
    song: Song,
    #[serde(default)]
    audio: Vec<Entry>,
    /// where the song was saved before, in a kept copy
    #[serde(default, skip_serializing_if = "Option::is_none")]
    home: Option<PathBuf>,
}
#[derive(Serialize, Deserialize)]
struct Entry {
    id: u32,
    name: String,
    ext: String,
}

pub struct Loaded {
    pub song: Song,
    pub audio: Sounds,
    pub home: Option<PathBuf>,
}

const FOLDER: &str = "BeatAI";

fn settings_file() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join(FOLDER).join("settings.json"))
}
fn kept_file() -> Option<PathBuf> {
    Some(dirs::data_dir()?.join(FOLDER).join("Recovered.beatai"))
}
/// Writes down why the program ended, beside the kept copy of the song.
/// One failure often brings on others, and the first one tells the reason: all of them are kept.
pub fn note_crash(what: &str) {
    static BEFORE: Mutex<String> = Mutex::new(String::new());
    let Some(d) = dirs::data_dir().map(|d| d.join(FOLDER)) else { return };
    let mut all = BEFORE.lock().unwrap_or_else(|e| e.into_inner());
    if all.len() > 20_000 {
        return;
    }
    all.push_str(what);
    all.push('\n');
    let _ = fs::create_dir_all(&d);
    let _ = fs::write(d.join("Last problem.txt"), format!("BeatAI {} on {} {}\n{all}", env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH));
}
fn plain(e: std::io::Error) -> String {
    use std::io::ErrorKind::*;
    match e.kind() {
        NotFound => "The file is no longer there.".into(),
        PermissionDenied => "This place cannot be written to. Choose another folder.".into(),
        StorageFull => "The disk is full.".into(),
        _ => format!("The disk reports: {e}"),
    }
}

/// Writes a song beside its old file first, so a failure never costs what was there.
pub fn write_song(path: &Path, song: &Song, audio: &Sounds, home: Option<PathBuf>) -> Result<(), String> {
    use zip::write::SimpleFileOptions;
    let used: Vec<(u32, &Arc<Audio>)> = song.channels.iter().filter_map(|c| if let Sound::Audio(id) = c.sound { audio.get(&id).map(|a| (id, a)) } else { None }).collect();
    let sheet = Sheet { song: song.clone(), audio: used.iter().map(|(id, a)| Entry { id: *id, name: a.name.clone(), ext: a.ext.clone() }).collect(), home };
    let json = serde_json::to_vec(&sheet).map_err(|e| e.to_string())?;
    if let Some(d) = path.parent() {
        fs::create_dir_all(d).map_err(plain)?;
    }
    let part = path.with_extension("beatai-part");
    let write = || -> Result<(), String> {
        let bad = |e: zip::result::ZipError| match e {
            zip::result::ZipError::Io(e) => plain(e),
            e => e.to_string(),
        };
        let mut z = zip::ZipWriter::new(fs::File::create(&part).map_err(plain)?);
        z.start_file("song.json", SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated)).map_err(bad)?;
        z.write_all(&json).map_err(plain)?;
        let mut done = vec![];
        for (id, a) in &used {
            if !done.contains(id) {
                done.push(*id);
                z.start_file(format!("audio/{id}.{}", a.ext), SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored).large_file(a.bytes.len() > 1 << 31)).map_err(bad)?;
                z.write_all(&a.bytes).map_err(plain)?;
            }
        }
        let f = z.finish().map_err(bad)?;
        f.sync_all().map_err(plain)?;
        Ok(())
    };
    let got = write().and_then(|_| fs::rename(&part, path).map_err(plain));
    if got.is_err() {
        let _ = fs::remove_file(&part);
    }
    got
}

pub fn read_song(path: &Path) -> Result<Loaded, String> {
    const NOT: &str = "This file is not a song made with BeatAI, or it is damaged.";
    let mut z = zip::ZipArchive::new(fs::File::open(path).map_err(plain)?).map_err(|_| NOT)?;
    let mut json = String::new();
    z.by_name("song.json").map_err(|_| NOT)?.take(200 << 20).read_to_string(&mut json).map_err(|_| NOT)?;
    let mut s: Sheet = serde_json::from_str(&json).map_err(|_| NOT)?;
    if s.song.format > 1 {
        return Err("This song was made with a newer version of BeatAI. Get the new version to open it.".into());
    }
    s.song.mend();
    let mut out = HashMap::new();
    for e in s.audio {
        let mut bytes = vec![];
        if let Ok(f) = z.by_name(&format!("audio/{}.{}", e.id, e.ext)) {
            let _ = f.take(2 << 30).read_to_end(&mut bytes);
        }
        let bytes: Arc<[u8]> = bytes.into();
        // a piece that cannot be read leaves its channel silent; the rest of the song still opens
        if let Ok(sample) = audio::decode(bytes.clone(), &e.ext) {
            out.insert(e.id, Arc::new(Audio { name: e.name, ext: e.ext, bytes, sample: Arc::new(sample) }));
        }
    }
    let most = out.keys().max().map_or(0, |m| m + 1);
    s.song.next_id = s.song.next_id.max(most);
    Ok(Loaded { song: s.song, audio: out, home: s.home })
}

impl Settings {
    pub fn load() -> Settings {
        let mut s: Settings = settings_file().and_then(|p| fs::read(p).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        s.recent.retain(|p| p.exists());
        s.frames = s.frames.clamp(64, 4096);
        s
    }
    pub fn save(&self) {
        let Some(p) = settings_file() else { return };
        let _ = p.parent().map(fs::create_dir_all);
        if let Ok(b) = serde_json::to_vec_pretty(self) {
            let _ = fs::write(p, b);
        }
    }
}

/* ───────── work on other threads ───────── */

enum Done {
    Opened { path: PathBuf, got: Result<Loaded, String> },
    Imported { spot: (f64, usize), files: Vec<(String, Result<Audio, String>)> },
    Saved { path: PathBuf, rev: u64, err: Option<String> },
    Kept { rev: u64, ok: bool },
    Exported { path: PathBuf, err: Option<String> },
}

pub struct Work {
    tx: Sender<Done>,
    rx: Receiver<Done>,
    pub wake: Option<Wake>,
    /// do everything at once, for scripted runs
    pub at_once: bool,
    keeping: bool,
    kept_at: f64,
}
impl Work {
    pub fn new() -> Work {
        let (tx, rx) = channel();
        Work { tx, rx, wake: None, at_once: false, keeping: false, kept_at: 0.0 }
    }
    fn run(&self, name: &str, f: impl FnOnce() -> Done + Send + 'static) {
        if self.at_once {
            let _ = self.tx.send(f());
            return;
        }
        let (tx, wake) = (self.tx.clone(), self.wake.clone());
        let _ = std::thread::Builder::new().name(name.into()).spawn(move || {
            let _ = tx.send(f());
            if let Some(w) = wake {
                w();
            }
        });
    }
}

/// An export that is running.
pub struct Job {
    part: Arc<AtomicU32>,
    stop: Arc<AtomicBool>,
}
impl Job {
    /// How much of it is done, 0 to 1.
    pub fn part(&self) -> f32 {
        f32::from_bits(self.part.load(Relaxed)).clamp(0.0, 1.0)
    }
    pub fn stop(&self) {
        self.stop.store(true, Relaxed);
    }
}

fn stem(p: &Path) -> String {
    p.file_stem().map_or("Untitled".into(), |s| s.to_string_lossy().into_owned())
}
/// A name that every file system takes.
pub fn safe_name(s: &str) -> String {
    let v: String = s.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '-' } else { c }).collect();
    let v = v.trim().trim_matches('.').to_string();
    if v.is_empty() { "Untitled".into() } else { v }
}

impl App {
    /// Gives a piece of audio a channel of its own.
    pub fn add_audio(&mut self, a: Audio) -> usize {
        let id = self.song.fresh_id();
        let hue = Hue::nth(self.song.channels.len());
        let name = if self.song.channels.iter().any(|c| c.name == a.name) { self.free_name(&a.name) } else { a.name.clone() };
        let ch = self.song.add_channel(&name, Sound::Audio(id), hue, 0.8, 0.5, 0.0);
        self.audio.insert(id, Arc::new(a));
        self.edited(true);
        ch
    }

    /// Puts another song in place of this one.
    pub fn replace(&mut self, song: Song, audio: Sounds, path: Option<PathBuf>) {
        self.take = None;
        self.mic = Default::default();
        if self.rec {
            self.stop_recording();
        }
        if self.playing {
            self.play(false);
        }
        self.send(crate::engine::Cmd::Hush);
        (self.song, self.audio, self.path, self.is_demo) = (song, audio, path, false);
        self.opened();
        self.changed();
        (self.saved, self.kept) = (self.rev, self.rev);
        self.toast = None;
    }

    pub fn open_file(&mut self, path: PathBuf) {
        self.tell(format!("Opening “{}”…", stem(&path)));
        self.work.run("open", move || Done::Opened { got: read_song(&path), path });
    }

    pub fn save_to(&mut self, path: PathBuf) {
        let (song, audio, rev) = (self.song.clone(), self.audio.clone(), self.rev);
        self.work.run("save", move || Done::Saved { err: write_song(&path, &song, &audio, None).err(), path, rev });
    }

    pub fn import(&mut self, files: Vec<PathBuf>) {
        if files.is_empty() {
            return;
        }
        let spot = self.spot;
        self.tell(if files.len() == 1 { format!("Reading “{}”…", stem(&files[0])) } else { format!("Reading {} files…", files.len()) });
        self.work.run("import", move || {
            let read = |p: &PathBuf| -> Result<Audio, String> {
                let ext = p.extension().map_or(String::new(), |e| e.to_string_lossy().to_lowercase());
                let bytes: Arc<[u8]> = fs::read(p).map_err(plain)?.into();
                let sample = audio::decode(bytes.clone(), &ext)?;
                Ok(Audio { name: stem(p), ext: if ext.is_empty() { "wav".into() } else { ext }, bytes, sample: Arc::new(sample) })
            };
            Done::Imported { spot, files: files.iter().map(|p| (stem(p), read(p))).collect() }
        });
    }

    /// The person chose files in a system dialog, or none.
    pub fn picked_files(&mut self, ask: Ask, files: Vec<PathBuf>) {
        let Some(first) = files.first().cloned() else {
            if ask == Ask::Save {
                self.after = Op::Nothing; // it is not saved, so nothing may be lost
            }
            return;
        };
        match ask {
            Ask::Open => self.open_file(first),
            Ask::Import => self.import(files),
            Ask::Save => {
                let path = if first.extension().is_some_and(|e| e.eq_ignore_ascii_case("beatai")) { first } else { PathBuf::from(format!("{}.beatai", first.display())) };
                let name = stem(&path);
                if name != safe_name(&self.song.name) {
                    self.song.name = name;
                }
                self.save_to(path);
            }
            Ask::Export => {
                let path = if first.extension().is_some_and(|e| e.eq_ignore_ascii_case("wav")) { first } else { PathBuf::from(format!("{}.wav", first.display())) };
                self.export(path, false);
            }
            Ask::Stems => self.export(first, true),
        }
    }

    /// Writes the song as WAV: one file, or one for every channel that plays.
    pub fn export(&mut self, path: PathBuf, stems: bool) {
        if self.job.is_some() {
            return;
        }
        for s in self.song.channels.iter().map(|c| c.sound.clone()).collect::<Vec<_>>() {
            self.grow_nature(&s);
        }
        let score = Arc::new(plan::score(&self.song, None));
        let p = Arc::new(plan::plan(&self.song, score.clone(), None, false, |s| self.sample_of(s)));
        let mut parts: Vec<(Option<usize>, PathBuf)> = vec![(None, path.clone())];
        if stems {
            let plays = |i: usize| !p.chans[i].silent && (score.evs.iter().any(|e| e.ch as usize == i) || score.runs.iter().any(|r| r.ch as usize == i));
            let base = safe_name(&self.song.name);
            // they get a folder of their own, and never take the place of an older one
            let mut home = path.join(format!("{base} channels"));
            let mut k = 2;
            while home.exists() {
                home = path.join(format!("{base} channels {k}"));
                k += 1;
            }
            parts.clear();
            for (i, c) in self.song.channels.iter().enumerate().filter(|(i, _)| plays(*i)) {
                let mut name = format!("{base} - {}", safe_name(&c.name));
                if parts.iter().any(|(_, q)| stem(q).eq_ignore_ascii_case(&name)) {
                    name = format!("{name} {}", i + 1);
                }
                parts.push((Some(i), home.join(format!("{name}.wav"))));
            }
        }
        if parts.is_empty() || score.evs.is_empty() && score.runs.is_empty() {
            self.tell("The playlist is empty, so there is nothing to export yet.");
            return;
        }
        let job = Job { part: Arc::new(AtomicU32::new(0)), stop: Arc::new(AtomicBool::new(false)) };
        let (part, stop) = (job.part.clone(), job.stop.clone());
        let what = if stems { format!("Exporting {} channels", parts.len()) } else { "Exporting".to_string() };
        self.job = Some(job);
        self.toast = Some(crate::menus::Toast { text: what, until: f64::MAX, op: Some(("Cancel".into(), Op::StopExport)) });
        self.mo.toast.to = 1.0;
        self.work.run("export", move || {
            let all = parts.len() as f32;
            let made = &parts[0].1;
            let first = if stems { made.parent().unwrap_or(made).to_path_buf() } else { made.clone() };
            if stems {
                if let Err(e) = fs::create_dir_all(&first) {
                    return Done::Exported { path: first, err: Some(plain(e)) };
                }
            }
            for (k, (only, to)) in parts.into_iter().enumerate() {
                let tell = |v: f32| {
                    part.store(((k as f32 + v) / all).to_bits(), Relaxed);
                    !stop.load(Relaxed)
                };
                let Some(data) = bounce(p.clone(), 48000.0, only, tell) else { return Done::Exported { path: first, err: Some(String::new()) } };
                if let Err(e) = fs::write(&to, audio::wav(&data, 48000)) {
                    return Done::Exported { path: first, err: Some(plain(e)) };
                }
            }
            part.store(1f32.to_bits(), Relaxed);
            Done::Exported { path: first, err: None }
        });
        self.poke();
    }

    /// Takes in what other threads have finished, and keeps a copy of unsaved work about once a minute.
    pub fn step_files(&mut self) -> bool {
        let mut busy = self.job.is_some();
        while let Ok(d) = self.work.rx.try_recv() {
            busy = true;
            self.done(d);
        }
        if self.dirty() && self.kept != self.rev && !self.work.keeping && self.now - self.work.kept_at > 45.0 && !self.work.at_once {
            if let Some(p) = kept_file() {
                self.work.keeping = true;
                let (song, audio, rev, home) = (self.song.clone(), self.audio.clone(), self.rev, self.path.clone());
                self.work.run("keep", move || Done::Kept { ok: write_song(&p, &song, &audio, home).is_ok(), rev });
            }
        }
        busy
    }

    fn done(&mut self, d: Done) {
        match d {
            Done::Opened { path, got } => match got {
                Ok(l) => {
                    let kept = Some(&path) == kept_file().as_ref();
                    let home = if kept { l.home } else { Some(path.clone()) };
                    self.replace(l.song, l.audio, home);
                    self.show(PLAYLIST);
                    if kept {
                        self.saved = 0; // it exists nowhere else yet
                        self.kept = self.rev;
                    } else {
                        self.remember(path);
                    }
                }
                Err(e) => {
                    self.toast = None;
                    self.set.recent.retain(|p| *p != path || p.exists());
                    self.ask(&format!("“{}” cannot be opened", stem(&path)), &e, &[("OK", Op::Dismiss)]);
                }
            },
            Done::Imported { spot, files } => {
                self.toast = None;
                self.mark();
                let mut bad = vec![];
                let mut track = (spot.1 != usize::MAX).then_some(spot.1);
                for (name, got) in files {
                    match got {
                        Ok(a) => {
                            let bars = a.sample.secs() / self.song.step_secs() / BAR;
                            let ch = self.add_audio(a);
                            let t = track.take().unwrap_or_else(|| self.free_track(spot.0, spot.0 + bars));
                            self.put_audio(ch, spot.0, t);
                            self.ch = ch;
                        }
                        Err(e) => bad.push(format!("“{name}”: {e}")),
                    }
                }
                if !bad.is_empty() {
                    self.ask(if bad.len() == 1 { "A sound could not be imported" } else { "Some sounds could not be imported" }, &bad.join("\n"), &[("OK", Op::Dismiss)]);
                }
                self.unmark();
            }
            Done::Saved { path, rev, err } => match err {
                None => {
                    self.saved = rev;
                    self.is_demo = false;
                    self.path = Some(path.clone());
                    self.remember(path);
                    if !self.dirty() {
                        self.forget_kept();
                    }
                    self.go_on();
                }
                Some(e) => {
                    self.after = Op::Nothing;
                    self.ask("The song could not be saved", &e, &[("Save somewhere else", Op::SaveAs), ("Cancel", Op::Dismiss)]);
                }
            },
            Done::Kept { rev, ok } => {
                self.work.keeping = false;
                self.work.kept_at = self.now;
                if ok {
                    self.kept = rev;
                    if !self.dirty() {
                        self.forget_kept(); // it was saved in the meantime
                    }
                }
            }
            Done::Exported { path, err } => {
                self.job = None;
                match err {
                    None => {
                        self.tell(format!("Exported “{}”", path.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned())));
                        if let Some(t) = &mut self.toast {
                            t.until = self.time + 8.0;
                            t.op = Some((if cfg!(target_os = "macos") { "Show in Finder" } else { "Show in folder" }.into(), Op::Reveal));
                        }
                        self.shown = Some(path);
                    }
                    Some(e) if e.is_empty() => self.tell("The export was cancelled."),
                    Some(e) => {
                        self.toast = None;
                        self.ask("The export could not be finished", &e, &[("OK", Op::Dismiss)]);
                    }
                }
            }
        }
        self.poke();
    }

    fn remember(&mut self, path: PathBuf) {
        self.set.recent.retain(|p| *p != path);
        self.set.recent.insert(0, path);
        self.set.recent.truncate(10);
    }

    /// Decides what the program opens with: a file it was given, the last song, or the demo.
    pub fn start(&mut self, given: Option<PathBuf>) {
        if let Some(p) = given.or_else(|| self.set.recent.first().cloned()) {
            match read_song(&p) {
                Ok(l) => {
                    self.replace(l.song, l.audio, Some(p.clone()));
                    self.remember(p);
                }
                Err(e) => self.ask(&format!("“{}” cannot be opened", stem(&p)), &e, &[("OK", Op::Dismiss)]),
            }
        }
        if let Some(p) = kept_file().filter(|p| p.exists()) {
            self.lost = Some(p);
            self.ask("BeatAI closed before a song was saved", "A copy of your work was kept. Open it to go on where you left off.", &[("Open the copy", Op::Recover), ("Throw it away", Op::ForgetRecovered)]);
        }
    }
    pub fn recover(&mut self) {
        if let Some(p) = self.lost.take() {
            self.open_file(p);
        }
    }
    pub fn forget_kept(&mut self) {
        self.lost = None;
        if self.work.at_once {
            return;
        }
        if let Some(p) = kept_file() {
            let _ = fs::remove_file(p);
        }
    }
    /// The program ends in the normal way.
    pub fn close_down(&mut self) {
        // a copy that is being written would stay behind
        let end = Instant::now() + Duration::from_secs(5);
        while self.work.keeping && Instant::now() < end {
            if let Ok(Done::Kept { .. }) = self.work.rx.recv_timeout(Duration::from_millis(100)) {
                self.work.keeping = false;
            }
        }
        if self.lost.is_none() {
            self.forget_kept();
        }
        if !self.work.at_once {
            self.set.save();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::Sample;

    #[test]
    fn a_song_with_audio_survives_the_disk() {
        let dir = std::env::temp_dir().join(format!("beatai-test-{}", std::process::id()));
        let path = dir.join("Lagu ujian.beatai");
        let mut song = Song::demo();
        let data: Vec<[f32; 2]> = (0..9000).map(|i| [(i as f32 * 0.05).sin() * 0.7, 0.1]).collect();
        let bytes: Arc<[u8]> = audio::wav(&data, 44100).into();
        let id = song.fresh_id();
        song.add_channel("Suara", Sound::Audio(id), Hue::Pink, 0.7, 0.5, 0.1);
        let sounds: Sounds = [(id, Arc::new(Audio { name: "Suara".into(), ext: "wav".into(), bytes: bytes.clone(), sample: Arc::new(Sample::new(44100.0, data, false)) }))].into();
        write_song(&path, &song, &sounds, None).unwrap();
        // writing over it works too
        write_song(&path, &song, &sounds, None).unwrap();
        let got = read_song(&path).unwrap();
        assert_eq!(got.audio[&id].bytes, bytes);
        assert_eq!(got.audio[&id].sample.data.len(), 9000);
        assert_eq!(serde_json::to_string(&got.song).unwrap(), serde_json::to_string(&song).unwrap());
        assert!(!path.with_extension("beatai-part").exists());
        fs::write(&path, b"not a song").unwrap();
        assert!(read_song(&path).is_err());
        assert!(read_song(&dir.join("gone.beatai")).is_err());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn names_fit_every_disk() {
        assert_eq!(safe_name("Rimba: malam/2"), "Rimba- malam-2");
        assert_eq!(safe_name(" .. "), "Untitled");
    }
}
