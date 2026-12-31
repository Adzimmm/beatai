//! Runs the program without a window from a small script, for checking how it looks and behaves.
//!
//! `beatai --drive script.txt [--inter] [song.beatai]`

use crate::app::*;
use crate::bubble::{Bubble, Layer};
use crate::dsp::Frame;
use crate::engine::{Engine, pair};
use crate::gfx::gpu::Gpu;
use crate::input::{Button, Key, Stroke};
use std::io::Write;
use std::path::{Path, PathBuf};

const FPS: f64 = 60.0;
const RATE: f32 = 48000.0;

struct Run {
    app: App,
    engine: Engine,
    gpu: Gpu,
    dpr: f32,
    now: f64,
    left: f64,
    heard: Vec<Frame>,
    slowest: f64,
    bubble: Bubble,
}

impl Run {
    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.now += 1.0 / FPS;
            self.left += RATE as f64 / FPS;
            let k = self.left as usize;
            self.left -= k as f64;
            let at = self.heard.len();
            self.heard.resize(at + k, [0.0; 2]);
            for part in self.heard[at..].chunks_mut(256) {
                self.engine.render(part);
            }
            self.app.now = self.now;
            if self.app.step(1.0 / FPS as f32) {
                let t = std::time::Instant::now();
                self.app.build();
                let took = t.elapsed().as_secs_f64();
                self.slowest = self.slowest.max(took);
                // letters go to the card as they are made
                let pic = self.app.picture();
                if took > 0.012 {
                    println!("  slow picture: {:.1} ms at {:.2}, {} letters", took * 1000.0, self.now, pic.uploads.len());
                }
                if !pic.uploads.is_empty() {
                    let _ = self.gpu.read(&pic, &mut Layer::default());
                }
            }
            for w in std::mem::take(&mut self.app.wants) {
                println!("  wants {w:?}");
            }
        }
    }
    fn shot(&mut self, path: &Path) {
        self.app.build();
        let (w, h, px) = self.gpu.read(&self.app.picture(), &mut self.bubble.layer);
        let mut e = png::Encoder::new(std::io::BufWriter::new(std::fs::File::create(path).expect("a place for the picture")), w, h);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        e.write_header().unwrap().write_image_data(&px).unwrap();
        println!("  {} {w}×{h}", path.display());
    }
    fn go(&mut self, x: f32, y: f32) {
        self.app.now = self.now;
        self.app.point(x, y);
    }
    fn click(&mut self, b: Button, x: f32, y: f32) {
        self.go(x, y);
        self.app.press(b);
        self.frames(2);
        self.app.release(b);
        self.frames(1);
    }
    fn key(&mut self, name: &str, down: bool, up: bool) {
        let mut m = self.app.mods;
        let mut last = "";
        for p in name.split('+') {
            match p {
                "cmd" => m.cmd = true,
                "shift" => m.shift = true,
                "alt" => m.alt = true,
                _ => last = p,
            }
        }
        let old = std::mem::replace(&mut self.app.mods, m);
        let (key, place) = match last {
            "space" => (Key::Char(' '), ' '),
            "enter" => (Key::Enter, '\0'),
            "esc" => (Key::Esc, '\0'),
            "tab" => (Key::Tab, '\0'),
            "back" => (Key::Back, '\0'),
            "delete" => (Key::Delete, '\0'),
            "left" => (Key::Left, '\0'),
            "right" => (Key::Right, '\0'),
            "up" => (Key::Up, '\0'),
            "down" => (Key::Down, '\0'),
            "home" => (Key::Home, '\0'),
            "end" => (Key::End, '\0'),
            s => {
                let c = s.chars().next().unwrap_or('+');
                (Key::Char(c), c.to_ascii_lowercase())
            }
        };
        let text = if let Key::Char(c) = key { Some(c.to_string()) } else { None };
        if down {
            self.app.key(Stroke { key, place, text: text.as_deref(), again: false });
        }
        if up {
            self.app.key_up(place);
        }
        self.app.mods = old;
    }
    fn say(&self, what: &str) {
        let a = &self.app;
        match what {
            "song" => println!("{}", serde_json::to_string_pretty(&a.song).unwrap()),
            "notes" => {
                for n in &a.song.patterns[a.pat].notes {
                    println!("  {} at {:.2} len {:.2} pitch {} vel {:.2}", a.song.channels[n.ch as usize].name, n.at, n.len, n.pitch, n.vel);
                }
            }
            "roll" => {
                for n in a.song.patterns[a.ro.pat].notes.iter().filter(|n| n.ch as usize == a.ro.ch) {
                    println!("  at {:.2} len {:.2} pitch {} vel {:.2} {}", n.at, n.len, n.pitch, n.vel, if a.ro.sel.contains(&n.uid) { "chosen" } else { "" });
                }
            }
            "tracks" => println!("  {:?}", a.song.tracks.iter().map(|t| format!("{}{}", t.name, if t.mute { " (mute)" } else { "" })).collect::<Vec<_>>()),
            "channels" => println!("  {:?}", a.song.channels.iter().map(|c| format!("{} vol {:.2} pan {:.2} room {:.2}{}{}", c.name, c.vol, c.pan, c.room, if c.mute { " mute" } else { "" }, if c.solo { " solo" } else { "" })).collect::<Vec<_>>()),
            "clips" | "chosen" => {
                for c in a.song.clips.iter().filter(|c| what == "clips" || a.li.sel.contains(&c.uid)) {
                    println!("  track {} bar {:.3} len {:.3} off {:.2} {} {:?}", c.track, c.at, c.len, c.off, a.clip_name(c), a.li.sel.contains(&c.uid));
                }
            }
            _ => println!(
                "  t {:.2} view {} pos {:.2} play {} rec {} only {} pattern “{}” channel {} clips {} notes {} chosen {}/{} undo {} dirty {} menu {:?} dialog {:?} toast {:?} hot {:?} cursor {:?} zx {:.1} sx {:.0} slowest {:.2} ms",
                self.now, a.view, a.pos, a.playing, a.rec, a.only, a.song.patterns[a.pat].name, a.song.channels.get(a.ch).map_or("-", |c| &c.name), a.song.clips.len(), a.song.patterns.iter().map(|p| p.notes.len()).sum::<usize>(), a.li.sel.len(), a.ro.sel.len(), a.past.len(), a.dirty(),
                a.menu.as_ref().map(|m| m.items.iter().map(|i| i.label.as_str()).collect::<Vec<_>>()), a.dialog.as_ref().map(|d| &d.title), a.toast.as_ref().map(|t| &t.text), a.ui.as_ref().and_then(|u| u.hot), a.cursor(), a.li.zx, a.li.sx, self.slowest * 1000.0
            ),
        }
    }
}

pub fn run(args: Vec<String>) {
    let script = std::fs::read_to_string(&args[0]).expect("a script to follow");
    let inter = args.iter().any(|a| a == "--inter");
    let song = args.iter().skip(1).find(|a| a.ends_with(".beatai")).map(PathBuf::from);
    let (engine, desk) = pair(RATE);
    let first = script.lines().find(|l| l.starts_with("size ")).map(|l| l.split_whitespace().skip(1).filter_map(|v| v.parse::<f32>().ok()).collect::<Vec<_>>()).unwrap_or_default();
    let get = |i: usize, d: f32| first.get(i).copied().unwrap_or(d);
    let (w, h, dpr) = (get(0, 1280.0), get(1, 800.0), get(2, 2.0));
    let mut app = App::new(desk, Settings { look: 1, ..Default::default() }, dpr, inter);
    app.work.at_once = true;
    (app.w, app.h, app.lights) = (w, h, cfg!(target_os = "macos") && !inter);
    let gpu = pollster::block_on(Gpu::new(None, (w * dpr) as u32, (h * dpr) as u32)).expect("a graphics card");
    println!("{}", gpu.name);
    if song.is_some() {
        app.start(song);
    }
    app.boot();
    let mut r = Run { app, engine, gpu, dpr, now: 0.0, left: 0.0, heard: vec![], slowest: 0.0, bubble: Bubble::new(None) };
    for (i, line) in script.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        println!("{line}");
        let v: Vec<&str> = line.split_whitespace().collect();
        let n = |i: usize| v.get(i).and_then(|s| s.parse::<f32>().ok()).unwrap_or(0.0);
        let rest = line.split_once(' ').map_or("", |s| s.1);
        match v[0] {
            "size" => {
                r.app.resize(n(1), n(2));
                r.gpu.resize((n(1) * r.dpr) as u32, (n(2) * r.dpr) as u32);
                r.app.poke();
                r.frames(1);
            }
            "wait" => r.frames((n(1) as f64 * FPS).round() as usize),
            "look" => r.app.run(Op::Look(n(1) as u8)),
            "solid" => r.app.run(Op::Solid),
            "calm" => r.app.u().calm = true,
            "move" => {
                r.go(n(1), n(2));
                r.frames(1);
            }
            // the Agent's bubble: `bubble` draws it, `bubble x y` clicks there first
            "bubble" => {
                use egui::{Event as E, PointerButton as P, pos2};
                let at = pos2(n(1), n(2));
                let hit = |pressed| E::PointerButton { pos: at, button: P::Primary, pressed, modifiers: Default::default() };
                let steps = if v.len() > 2 { vec![vec![], vec![E::PointerMoved(at)], vec![hit(true)], vec![hit(false)]] } else { vec![] };
                for e in steps.into_iter().chain([vec![], vec![], vec![], vec![]]) {
                    r.now += 0.05;
                    r.bubble.still(&r.app, r.dpr, r.now, e);
                }
            }
            // one of the Agent's tools: `agent name {json}`
            "agent" => {
                let (t, a) = rest.split_once(' ').unwrap_or((rest, "{}"));
                let here = Path::new("target/agent");
                println!("  {:?}", crate::tools::call(&mut r.app, t, &serde_json::from_str(a).expect("json"), here, here).map(|v| v.to_string()));
                r.frames(2);
            }
            "press" => r.app.press(Button::Left),
            "release" => r.app.release(Button::Left),
            "click" => r.click(Button::Left, n(1), n(2)),
            "right" => r.click(Button::Right, n(1), n(2)),
            "double" => {
                r.click(Button::Left, n(1), n(2));
                r.click(Button::Left, n(1), n(2));
            }
            "drag" | "erase" | "pan" => {
                let b = if v[0] == "drag" { Button::Left } else if v[0] == "erase" { Button::Right } else { Button::Middle };
                r.go(n(1), n(2));
                r.app.press(b);
                r.frames(1);
                let k = if n(5) > 0.0 { (n(5) as f64 * FPS) as usize } else { 12 };
                for i in 1..=k {
                    let t = i as f32 / k as f32;
                    r.go(n(1) + (n(3) - n(1)) * t, n(2) + (n(4) - n(2)) * t);
                    r.frames(1);
                }
                r.app.release(b);
                r.frames(1);
            }
            "hold" => {
                r.app.mods = Default::default();
                for k in &v[1..] {
                    match *k {
                        "cmd" => r.app.mods.cmd = true,
                        "shift" => r.app.mods.shift = true,
                        "alt" => r.app.mods.alt = true,
                        _ => {}
                    }
                }
            }
            "wheel" => {
                r.app.wheel(n(1), n(2), false);
                r.frames(1);
            }
            "notch" => {
                r.app.wheel(n(1), n(2), true);
                r.frames(1);
            }
            "pinch" => {
                r.app.pinch(n(1));
                r.frames(1);
            }
            "key" => {
                r.key(v[1], true, true);
                r.frames(1);
            }
            "down" => {
                r.key(v[1], true, false);
                r.frames(1);
            }
            "up" => {
                r.key(v[1], false, true);
                r.frames(1);
            }
            "type" => {
                for c in rest.chars() {
                    r.app.key(Stroke { key: Key::Char(c), place: c.to_ascii_lowercase(), text: Some(&c.to_string()), again: false });
                    r.frames(1);
                }
            }
            // a line of the open menu, or an answer to the open question, by its words
            "pick" => {
                let line = r.app.menu.as_ref().and_then(|m| m.items.iter().position(|i| i.label.starts_with(rest)));
                let answer = r.app.dialog.as_ref().and_then(|d| d.buttons.iter().find(|b| b.0.starts_with(rest)).map(|b| b.1));
                match (line, answer) {
                    (_, Some(op)) => r.app.run(op),
                    (Some(i), _) => r.app.pick(i),
                    _ => println!("  !! no line “{rest}”"),
                }
                r.frames(18);
            }
            "open" => {
                r.app.picked_files(Ask::Open, vec![PathBuf::from(rest)]);
                r.frames(2);
            }
            "import" => {
                r.app.picked_files(Ask::Import, vec![PathBuf::from(rest)]);
                r.frames(2);
            }
            "drop" => {
                r.app.dropped(rest.split(" | ").map(PathBuf::from).collect());
                r.frames(2);
            }
            "save" => {
                r.app.picked_files(Ask::Save, vec![PathBuf::from(rest)]);
                r.frames(2);
            }
            "export" => {
                r.app.picked_files(Ask::Export, vec![PathBuf::from(rest)]);
                r.frames(2);
            }
            "stems" => {
                r.app.picked_files(Ask::Stems, vec![PathBuf::from(rest)]);
                r.frames(2);
            }
            "wav" => {
                let _ = std::fs::write(rest, crate::audio::wav(&r.heard, RATE as u32));
                let top = r.heard.iter().flatten().fold(0f32, |a, v| a.max(v.abs()));
                println!("  {:.1} s, loudest {top:.3}", r.heard.len() as f32 / RATE);
                r.heard.clear();
            }
            "nomic" => {
                r.app.waiting = true;
                r.app.mic_ready(Err(crate::io::NO_MIC.into()));
                r.frames(40);
            }
            "loud" => {
                // how loud the last second was, to see whether something sounds
                let k = r.heard.len().saturating_sub(RATE as usize);
                let p = r.heard[k..].iter().map(|f| f[0] * f[0] + f[1] * f[1]).sum::<f32>() / (2.0 * (r.heard.len() - k).max(1) as f32);
                println!("  {:.1} dB", 10.0 * p.max(1e-12).log10());
            }
            "shot" => r.shot(Path::new(rest)),
            "say" => r.say(v.get(1).copied().unwrap_or("")),
            _ => println!("  line {}: not understood", i + 1),
        }
        let _ = std::io::stdout().flush();
    }
    r.say("");
}
