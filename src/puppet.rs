//! Moves the pointer and presses keys in the real window from a small script, and measures how smooth that is.
//!
//! `beatai --live script.txt`: every line says for how many seconds it goes on, and what happens meanwhile.

use crate::app::{App, Ask, Op};
use crate::input::Button;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::time::Instant;

/// What the loudspeaker's thread tells: calls, the heaviest call and the longest pause in thousandths of a buffer, the loudest sample.
pub static CALLS: AtomicU32 = AtomicU32::new(0);
pub static HEAVY: AtomicU32 = AtomicU32::new(0);
pub static PAUSE: AtomicU32 = AtomicU32::new(0);
pub static LOUD: AtomicU32 = AtomicU32::new(0);
pub static BUFFER: AtomicU32 = AtomicU32::new(0);
pub static ERRORS: AtomicU32 = AtomicU32::new(0);

/// Is this a test in the real window?
pub fn live() -> bool {
    std::env::args().nth(1).is_some_and(|a| a == "--live")
}
/// A test that leaves the keyboard to whoever is at work. Full screen needs `BEATAI_FRONT=1`.
pub fn quiet() -> bool {
    live() && std::env::var_os("BEATAI_FRONT").is_none()
}

pub struct Puppet {
    /// another size for the window
    pub wish: Option<(f32, f32)>,
    /// what the system itself is to send
    pub sys: Vec<String>,
    lines: Vec<String>,
    at: usize,
    since: Option<Instant>,
    begun: bool,
    last: Option<Instant>,
    /// milliseconds: between two pictures, making one, handing it over
    seen: Vec<[f32; 3]>,
    name: String,
}

impl Puppet {
    pub fn from_args() -> Option<Puppet> {
        let mut a = std::env::args().skip(1);
        if a.next()? != "--live" {
            return None;
        }
        let lines = std::fs::read_to_string(a.next()?).ok()?.lines().filter(|l| !l.trim().is_empty()).map(String::from).collect();
        Some(Puppet { wish: None, sys: vec![], lines, at: 0, since: None, begun: false, last: None, seen: vec![], name: "start".into() })
    }

    pub fn seen(&mut self, t: Instant, make: f32, show: f32) {
        if let Some(l) = self.last {
            self.seen.push([(t - l).as_secs_f32() * 1000.0, make, show]);
        }
        self.last = Some(t);
    }

    fn tell(&mut self) {
        let mut v = std::mem::take(&mut self.seen);
        if v.len() > 5 {
            let col = |v: &mut Vec<[f32; 3]>, k: usize| {
                v.sort_by(|a, b| a[k].total_cmp(&b[k]));
                let n = v.len();
                (v[n / 2][k], v[n * 95 / 100][k], v[n * 99 / 100][k], v[n - 1][k])
            };
            let all: f32 = v.iter().map(|x| x[0]).sum();
            let gap = col(&mut v, 0);
            let late = v.iter().filter(|x| x[0] > gap.0 * 1.5).count();
            println!("{:<22} {:>4} pictures, {:.1} a second; between them {:.1} / {:.1} / {:.1} / {:.1} ms, {late} late; making {:.2?}; showing {:.2?}", self.name, v.len(), v.len() as f32 * 1000.0 / all, gap.0, gap.1, gap.2, gap.3, col(&mut v, 1), col(&mut v, 2));
        }
        let calls = CALLS.swap(0, Relaxed);
        if calls > 0 {
            println!("{:<22} sound: {calls} calls of {} frames, heaviest {:.0} % of its time, longest pause {:.2} buffers, loudest {:.2}, errors {}", "", BUFFER.load(Relaxed), HEAVY.swap(0, Relaxed) as f32 / 10.0, PAUSE.swap(0, Relaxed) as f32 / 1000.0, f32::from_bits(LOUD.swap(0, Relaxed)), ERRORS.load(Relaxed));
        }
        self.last = None;
    }

    /// Does what is due. Pictures must keep coming while this gives true.
    pub fn act(&mut self, app: &mut App) -> bool {
        let now = Instant::now();
        loop {
            let Some(line) = self.lines.get(self.at).cloned() else { return false };
            let v: Vec<&str> = line.split_whitespace().collect();
            let n = |i: usize| v.get(i).and_then(|s| s.parse::<f32>().ok()).unwrap_or(0.0);
            let t = (now - *self.since.get_or_insert(now)).as_secs_f32();
            let part = if n(0) > 0.0 { (t / n(0)).min(1.0) } else { 1.0 };
            let first = !std::mem::replace(&mut self.begun, true);
            let glide = |a: usize| (n(a) + (n(a + 2) - n(a)) * part, n(a + 1) + (n(a + 3) - n(a + 1)) * part);
            match v[1] {
                "move" => {
                    let p = glide(2);
                    app.point(p.0, p.1);
                }
                "drag" => {
                    let p = glide(2);
                    app.point(p.0, p.1);
                    if first {
                        app.press(Button::Left);
                    }
                }
                "sway" => app.point(n(2) + n(4) * (t * 5.0).sin(), n(3) + n(5) * (t * 3.0).sin()),
                "wheel" => app.wheel(n(2) * (t * 1.7).cos(), n(3) * (t * 1.7).cos(), false),
                "pinch" => app.pinch(n(2) * (t * 2.0).cos()),
                "stretch" => self.wish = Some(if part < 1.0 { (n(2) + (n(4) - n(2)) * part, n(3) + (n(5) - n(3)) * part) } else { (1200.0, 760.0) }),
                "click" if first => {
                    app.point(n(2), n(3));
                    app.press(Button::Left);
                    app.release(Button::Left);
                }
                "do" if first => match v[2] {
                    "play" => app.run(Op::Play),
                    "rack" => app.run(Op::Rack),
                    "view" => app.run(Op::View(n(3) as u8)),
                    "look" => app.run(Op::Look(n(3) as u8)),
                    "full" => app.run(Op::FullScreen),
                    "quit" => app.run(Op::Quit),
                    w => println!("not understood: {w}"),
                },
                "sys" if v[2] == "pull" => {
                    let p = glide(3);
                    if first {
                        self.sys.push(format!("move {} {}", p.0, p.1));
                        self.sys.push(format!("down {} {}", p.0, p.1));
                    }
                    self.sys.push(format!("drag {} {}", p.0, p.1));
                    if part >= 1.0 {
                        self.sys.push(format!("up {} {}", p.0, p.1));
                    }
                }
                "sys" if v[2] == "click" => {
                    for k in ["move", "down", "up"] {
                        self.sys.push(format!("{k} {} {}", v[3], v[4]));
                    }
                }
                "sys" if first => self.sys.push(v[2..].join(" ")),
                "file" if first => {
                    let kind = match v[2] {
                        "open" => Ask::Open,
                        "import" => Ask::Import,
                        "save" => Ask::Save,
                        "stems" => Ask::Stems,
                        _ => Ask::Export,
                    };
                    app.picked_files(kind, vec![v[3..].join(" ").into()]);
                }
                "part" if first => {
                    self.name = v[2..].join(" ");
                    self.tell();
                    self.name.clear();
                }
                "say" if first => println!("{:<22} bar {:.2}, playing {}, view {}, {:.0}×{:.0}, message {:?}", "", app.pos / 16.0 + 1.0, app.playing, app.view, app.w, app.h, app.toast.as_ref().map(|t| &t.text)),
                _ => {}
            }
            if t < n(0) {
                return true;
            }
            if v[1] == "drag" {
                app.release(Button::Left);
            }
            self.at += 1;
            (self.since, self.begun) = (None, false);
            if n(0) > 0.0 {
                return true;
            }
        }
    }
}
