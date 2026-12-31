//! The program itself: what is open, what is selected, and how time passes.

use crate::audio::Sample;
use crate::engine::{Cmd, Desk, Report, take};
use crate::gfx::*;
use crate::input::Mouse;
use crate::record::{Mic, Take};
use crate::menus::{Dialog, Page, Toast};
use crate::plan::{self, Score};
use crate::song::*;
use crate::sounds;
use crate::ui::*;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;

pub const TOP: f32 = 96.0;
pub const HEAD: f32 = 128.0;
pub const KEYS: f32 = 74.0;
pub const PLAYLIST: usize = 0;
pub const ROLL: usize = 1;
pub const MIXER: usize = 2;

/* ───────── commands ───────── */

/// Something with a name and a colour.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Thing {
    Song,
    Pattern(u16),
    Channel(u16),
    Track(u16),
    Marker(u16),
    Tempo,
}

/// Everything the program can be told to do, from a button, a menu or a key.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Op {
    Nothing,
    Page(Page),
    ClearFind,
    // song
    New,
    Demo,
    Open,
    Recent(u8),
    Save,
    SaveAs,
    Import,
    Export,
    Stems,
    Quit,
    Rename(Thing),
    Paint(Thing, u8),
    // edit
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    Duplicate,
    Delete,
    SelectAll,
    Quantise,
    Split,
    // view
    View(u8),
    Side,
    Rack,
    Look(u8),
    FlipLook,
    Solid,
    FullScreen,
    ZoomIn,
    ZoomOut,
    // playing
    Play,
    ToStart,
    Loop,
    LoopHere,
    Metro,
    Only,
    Record,
    RecNotes,
    RecMic,
    CountIn,
    SnapRec,
    Panic,
    // patterns
    PatNew,
    PatPick(u16),
    PatPrev,
    PatNext,
    PatCopy(u16),
    PatDelete(u16),
    PatBars(u16, u16),
    PatDouble(u16),
    RackPage(i8),
    // channels
    ChEdit(u16),
    ChRoll(u16),
    ChFill(u16, u8),
    ChClear(u16),
    ChCopy(u16),
    ChMove(u16, i8),
    ChDelete(u16),
    ChSound(u16, u8),
    ChReset(u16),
    Mute(u16),
    Solo(u16),
    AddSound,
    CloseEdit,
    // playlist
    TrAdd,
    TrMute(u16),
    TrMove(u16, i8),
    TrDelete(u16),
    PutPattern(u16),
    PutCurve(u16, Param),
    ClipOpen,
    ClipUnique,
    MarkHere,
    MarkDelete(u16),
    // piano roll
    Grid(u8),
    Scale(u8),
    Key(u8),
    Ghosts,
    // sound devices
    Output(u8),
    Input(u8),
    Frames(u16),
    // dialogs
    Dismiss,
    SaveFirst,
    DropChanges,
    Recover,
    ForgetRecovered,
    StopExport,
    /// open the file that was dropped or double-clicked
    OpenPending,
    /// show an exported file in its folder
    Reveal,
}

/// A value that is turned with a knob or pushed with a fader.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Dial {
    Swing,
    Master,
    Vol(u16),
    Pan(u16),
    Room(u16),
    Echo(u16),
    Tune(u16),
    Attack(u16),
    Release(u16),
    Cut(u16),
    Low(u16),
    Mid(u16),
    High(u16),
    Drive(u16),
    Squeeze(u16),
}

impl Dial {
    pub fn get(self, s: &Song) -> f32 {
        use Dial::*;
        let c = |i: u16| &s.channels[i as usize];
        match self {
            Swing => s.swing,
            Master => s.master,
            Vol(i) => c(i).vol,
            Pan(i) => c(i).pan,
            Room(i) => c(i).room,
            Echo(i) => c(i).shape.echo,
            Tune(i) => c(i).shape.tune / 48.0 + 0.5,
            Attack(i) => c(i).shape.attack,
            Release(i) => c(i).shape.release,
            Cut(i) => c(i).shape.cut,
            Low(i) => c(i).shape.low / 36.0 + 0.5,
            Mid(i) => c(i).shape.mid / 36.0 + 0.5,
            High(i) => c(i).shape.high / 36.0 + 0.5,
            Drive(i) => c(i).shape.drive,
            Squeeze(i) => c(i).shape.squeeze,
        }
    }
    /// The channel it belongs to.
    pub fn channel(self) -> Option<u16> {
        use Dial::*;
        match self {
            Swing | Master => None,
            Vol(i) | Pan(i) | Room(i) | Echo(i) | Tune(i) | Attack(i) | Release(i) | Cut(i) | Low(i) | Mid(i) | High(i) | Drive(i) | Squeeze(i) => Some(i),
        }
    }
    pub fn set(self, s: &mut Song, v: f32) {
        use Dial::*;
        let v = v.clamp(0.0, 1.0);
        // two-sided knobs hold on to their middle
        let v = if self.both() && (v - 0.5).abs() < 0.018 { 0.5 } else { v };
        if self.channel().is_some_and(|i| i as usize >= s.channels.len()) {
            return;
        }
        let i = match self {
            Swing => return s.swing = v,
            Master => return s.master = v,
            d => d.channel().unwrap_or(0) as usize,
        };
        let c = &mut s.channels[i];
        match self {
            Swing | Master => {}
            Vol(_) => c.vol = v,
            Pan(_) => c.pan = v,
            Room(_) => c.room = v,
            Echo(_) => c.shape.echo = v,
            Tune(_) => c.shape.tune = ((v - 0.5) * 48.0).round(),
            Attack(_) => c.shape.attack = v,
            Release(_) => c.shape.release = v,
            Cut(_) => c.shape.cut = v,
            Low(_) => c.shape.low = (v - 0.5) * 36.0,
            Mid(_) => c.shape.mid = (v - 0.5) * 36.0,
            High(_) => c.shape.high = (v - 0.5) * 36.0,
            Drive(_) => c.shape.drive = v,
            Squeeze(_) => c.shape.squeeze = v,
        }
    }
    /// Where a double click puts it back to.
    pub fn rest(self, s: &Song) -> f32 {
        use Dial::*;
        let preset = |i: u16| match &s.channels[i as usize].sound {
            Sound::Preset(n) => sounds::get(n),
            _ => None,
        };
        match self {
            Swing | Attack(_) | Drive(_) | Squeeze(_) | Echo(_) => 0.0,
            Master => 0.8,
            Vol(i) => preset(i).map_or(0.76, |p| p.vol),
            Room(i) => preset(i).map_or(0.0, |p| p.room),
            Cut(_) => 1.0,
            _ => 0.5,
        }
    }
    pub fn both(self) -> bool {
        use Dial::*;
        matches!(self, Pan(_) | Tune(_) | Release(_) | Low(_) | Mid(_) | High(_))
    }
    pub fn name(self) -> &'static str {
        use Dial::*;
        match self {
            Swing => "Swing",
            Master | Vol(_) => "Volume",
            Pan(_) => "Pan",
            Room(_) => "Room",
            Echo(_) => "Echo",
            Tune(_) => "Tune",
            Attack(_) => "Attack",
            Release(_) => "Release",
            Cut(_) => "Cutoff",
            Low(_) => "Low",
            Mid(_) => "Mid",
            High(_) => "High",
            Drive(_) => "Drive",
            Squeeze(_) => "Squeeze",
        }
    }
    pub fn say(self, s: &Song) -> String {
        use Dial::*;
        let v = self.get(s);
        match self {
            Master | Vol(_) => format!("{} dB", db_text(v)),
            Pan(_) if v == 0.5 => "Centre".into(),
            Pan(_) => format!("{:.0}% {}", (v - 0.5).abs() * 200.0, if v < 0.5 { "left" } else { "right" }),
            Tune(_) => match ((v - 0.5) * 48.0).round() as i32 {
                0 => "In tune".into(),
                n => format!("{}{} semitone{}", if n > 0 { "+" } else { "−" }, n.abs(), if n.abs() == 1 { "" } else { "s" }),
            },
            Attack(_) if v < 0.026 => "Instant".into(),
            Attack(_) => format!("{:.2} s", v * v * 1.6),
            Release(_) if v == 0.5 => "As made".into(),
            Release(_) => format!("× {:.2}", ((v - 0.5) * 6.0).exp2()),
            Cut(_) if v >= 0.995 => "Open".into(),
            Cut(_) => match 90.0 * (v * 7.8).exp2() {
                f if f < 1000.0 => format!("{f:.0} Hz"),
                f => format!("{:.1} kHz", f / 1000.0),
            },
            Low(_) | Mid(_) | High(_) => match (v - 0.5) * 36.0 {
                d if d.abs() < 0.05 => "0 dB".into(),
                d => format!("{}{:.1} dB", if d > 0.0 { "+" } else { "−" }, d.abs()),
            },
            _ if v < 0.005 => "Off".into(),
            _ => format!("{:.0}%", v * 100.0),
        }
    }
}

/* ───────── what the window is asked to do ───────── */

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ask {
    Open,
    Save,
    Import,
    Export,
    Stems,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Want {
    /// a system file dialog, with a name to suggest
    File(Ask, String),
    MoveWindow,
    ZoomWindow,
    FullScreen,
    Quit,
    /// open the sound device again
    Sound,
    Mic(bool),
    Typing(bool),
    CopyText(String),
    PasteText,
    Reveal(PathBuf),
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// 0 follows the system, 1 light, 2 dark
    pub look: u8,
    pub solid: bool,
    pub recent: Vec<PathBuf>,
    pub output: Option<String>,
    pub input: Option<String>,
    pub frames: u32,
    pub count_in: bool,
    pub snap_rec: bool,
    pub side: bool,
    pub size: Option<[f64; 2]>,
}
impl Default for Settings {
    fn default() -> Settings {
        Settings { look: 0, solid: false, recent: vec![], output: None, input: None, frames: 256, count_in: true, snap_rec: true, side: true, size: None }
    }
}

/* ───────── state ───────── */

/// A piece of audio that belongs to the song, with the file it came from.
pub struct Audio {
    pub name: String,
    pub ext: String,
    pub bytes: Arc<[u8]>,
    pub sample: Arc<Sample>,
}

pub struct Motion {
    pub side: Spring,
    pub rack: Spring,
    pub rec: Spring,
    pub tab: Spring,
    pub lift: Spring,
    pub dark: Spring,
    pub view: Spring,
    pub glow: Spring,
    pub boot: Spring,
    pub rack_x: Spring,
    pub rack_y: Spring,
    pub edit: Spring,
    pub tip: Spring,
    pub toast: Spring,
    pub ask: Spring,
}
impl Motion {
    fn new() -> Motion {
        Motion {
            side: Spring::new(0.0, 210.0, 0.84), rack: Spring::new(0.0, 210.0, 0.8), rec: Spring::new(0.0, 240.0, 0.62), tab: Spring::new(0.0, 260.0, 0.78), lift: Spring::new(0.0, 340.0, 0.8),
            dark: Spring::new(0.0, 160.0, 1.0), view: Spring::new(1.0, 260.0, 1.0), glow: Spring::new(0.0, 260.0, 1.0), boot: Spring::new(0.0, 90.0, 1.0),
            rack_x: Spring::new(0.0, 520.0, 0.8), rack_y: Spring::new(0.0, 520.0, 0.8), edit: Spring::new(0.0, 230.0, 0.82), tip: Spring::new(0.0, 420.0, 1.0), toast: Spring::new(0.0, 260.0, 0.78), ask: Spring::new(0.0, 260.0, 0.82),
        }
    }
    fn step(&mut self, dt: f32, calm: bool) -> bool {
        let mut busy = false;
        for s in [
            &mut self.side, &mut self.rack, &mut self.rec, &mut self.tab, &mut self.lift, &mut self.dark, &mut self.view, &mut self.glow, &mut self.boot, &mut self.rack_x, &mut self.rack_y, &mut self.edit, &mut self.tip, &mut self.toast,
            &mut self.ask,
        ] {
            busy |= s.step(dt, calm);
        }
        busy
    }
}

/// Where the fixed parts of the window are in this frame.
#[derive(Default, Clone, Copy)]
pub struct Geo {
    /// how far the browser pushes the song aside
    pub l: f32,
    pub side_b: Rect,
    pub side: Rect,
    pub title: f32,
    pub tabs: Rect,
    pub acts: Rect,
    pub dock: Rect,
    pub rack_b: Rect,
    pub tag: Rect,
    pub home: Rect,
    pub rack: Rect,
    pub edit: Rect,
}

pub struct List {
    pub zx: f32,
    pub sx: f32,
    pub sy: f32,
    /// where the list is gliding to by itself
    pub to_y: Option<f32>,
    pub th: f32,
    pub sel: HashSet<u32>,
    /// clips on their way to a new place: bar, track, how far lifted
    pub drift: HashMap<u32, [f32; 3]>,
    pub lifted: bool,
}
pub struct Roll {
    pub pat: usize,
    pub ch: usize,
    pub ry: f32,
    pub sx: f32,
    /// how much wider than the window the pattern is
    pub zoom: f32,
    pub sel: HashSet<u32>,
    pub drift: HashMap<u32, [f32; 2]>,
    pub grid: u8,
    pub ghosts: bool,
    pub len: f32,
    pub vel: f32,
}

/// Something carried on the pointer from the browser.
#[derive(Clone, Copy, PartialEq)]
pub struct Carry {
    pub src: Src,
    pub out: bool,
}

pub enum Board {
    Empty,
    Clips(Vec<Clip>),
    /// notes, and the step they are counted from
    Notes(Vec<Note>, f32),
}

/// What typed text goes into.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Typing {
    No,
    Search,
    Name(Thing),
}

/// The song as it was before a change, with what was open then.
pub struct Then {
    song: Song,
    rev: u64,
    /// pattern and channel, then those of the piano roll
    open: [usize; 4],
}

pub struct App {
    pub song: Song,
    pub audio: HashMap<u32, Arc<Audio>>,
    pub nature: HashMap<&'static str, Arc<Sample>>,
    pub past: Vec<Then>,
    pub future: Vec<Then>,
    pub rev: u64,
    top: u64,
    pub saved: u64,
    pub kept: u64,
    pub path: Option<PathBuf>,
    pub is_demo: bool,
    pub set: Settings,
    pub desk: Desk,
    score: Arc<Score>,
    pub score_old: bool,
    pub plan_old: bool,
    pub wants: Vec<Want>,

    pub w: f32,
    pub h: f32,
    /// leaves room for the Mac's window buttons
    pub lights: bool,
    pub sys_dark: bool,
    /// the system asks for less that can be seen through
    pub sys_solid: bool,
    pub need: u8,
    pub ui: Option<Box<Ui>>,
    pub g: Geo,
    pub mo: Motion,
    pub time: f64,

    pub view: usize,
    pub from: usize,
    pub rack_in: [bool; 3],
    pub li: List,
    pub ro: Roll,
    pub mx: f32,
    pub ch: usize,
    pub pat: usize,
    pub page: usize,
    pub rack_y: f32,
    pub list_y: f32,
    pub list_h: f32,

    pub playing: bool,
    pub pos: f64,
    pub hold: f64,
    pub follow: bool,
    pub only: bool,
    pub metro: bool,
    pub rec: bool,
    pub rec_mic: bool,
    pub take: Option<Take>,
    pub mic: Mic,
    /// the step where playing began
    pub began: f64,
    /// until then the engine is not told of notes the hand just played
    pub quiet: f64,
    pub levels: Vec<f32>,
    pub main: [f32; 2],
    pub lit: [bool; 128],
    pub oct: i32,
    pub typed: HashMap<char, (usize, u8)>,

    pub drag: crate::input::Drag,
    pub carry: Option<Carry>,
    pub board: Board,
    pub spot: (f64, usize),
    /// the bar that was pressed, off the grid
    pub cut: f64,
    pub edit: Option<usize>,
    pub edit_from: Rect,
    pub typing: Typing,
    pub find: Field,
    pub name: Field,
    pub name_r: Rect,
    pub menu: Option<Menu>,
    pub gone: Option<Menu>,
    pub dialog: Option<Dialog>,
    pub toast: Option<Toast>,
    pub tip: Option<(Act, f64)>,
    pub after: Op,
    pub tap: (f64, f32, f32),
    pub outputs: Vec<String>,
    pub inputs: Vec<String>,
    pub job: Option<crate::files::Job>,
    pub work: crate::files::Work,
    pub lost: Option<PathBuf>,
    /// a value shown beside what is being turned
    pub bubble: Option<(Rect, String)>,
    /// the lens over the tabs sinks back at this time
    pub lower: f64,
    /// where the song was before one pattern began to play alone
    pub away: f64,
    /// the microphone is being opened; playing starts when it is ready
    pub waiting: bool,
    /// a command is running from the open menu, so it means the place that was clicked
    pub from_menu: bool,
    pub pressed: Option<crate::input::Button>,
    /// the keys held beside the pointer
    pub mods: Mouse,
    pub seen_at: (f32, f32),
    /// how far the wheel still has to glide
    pub glide: (f32, f32),
    /// the real time, which goes on while nothing moves
    pub now: f64,
    pub pending: Option<PathBuf>,
    pub shown: Option<PathBuf>,
}

impl App {
    pub fn new(desk: Desk, set: Settings, dpr: f32, bundled: bool) -> App {
        let mut a = App {
            song: Song::demo(), audio: HashMap::new(), nature: HashMap::new(), past: vec![], future: vec![], rev: 0, top: 0, saved: 0, kept: 0, path: None, is_demo: true, set, desk,
            score: Arc::new(Score::default()), score_old: true, plan_old: true, wants: vec![],
            w: 1280.0, h: 800.0, lights: false, sys_dark: false, sys_solid: false, need: 3, ui: Some(Box::new(Ui::new(dpr, bundled))), g: Geo::default(), mo: Motion::new(), time: 0.0,
            view: 0, from: 0, rack_in: [true, false, false],
            li: List { zx: 64.0, sx: 0.0, sy: 0.0, to_y: None, th: 60.0, sel: HashSet::new(), drift: HashMap::new(), lifted: false },
            ro: Roll { pat: 0, ch: 0, ry: 0.0, sx: 0.0, zoom: 1.0, sel: HashSet::new(), drift: HashMap::new(), grid: 2, ghosts: true, len: 4.0, vel: 0.8 },
            mx: 0.0, ch: 0, pat: 0, page: 0, rack_y: 0.0, list_y: 0.0, list_h: 0.0,
            playing: false, pos: 0.0, hold: 0.0, follow: true, only: false, metro: false, rec: false, rec_mic: false, take: None, mic: Mic::default(), began: 0.0, quiet: 0.0, levels: vec![], main: [0.0; 2], lit: [false; 128], oct: 0, typed: HashMap::new(),
            drag: crate::input::Drag::None, carry: None, board: Board::Empty, spot: (0.0, 0), cut: 0.0, edit: None, edit_from: Rect::default(), typing: Typing::No, find: Field::default(), name: Field::default(), name_r: Rect::default(),
            menu: None, gone: None, dialog: None, toast: None, tip: None, after: Op::Nothing, tap: (-9.0, 0.0, 0.0), outputs: vec![], inputs: vec![], job: None, work: crate::files::Work::new(), lost: None, bubble: None, lower: 0.0, away: 0.0, waiting: false, from_menu: false, pressed: None, mods: Mouse::default(), seen_at: (-1e3, -1e3), glide: (0.0, 0.0), now: 0.0, pending: None, shown: None,
        };
        a.opened();
        a.demo_view();
        a
    }

    /// The demo opens on its busiest part, as the preview did.
    fn demo_view(&mut self) {
        self.pat = self.song.patterns.iter().position(|p| p.name == "Kejar").unwrap_or(0);
        self.ch = 6.min(self.song.channels.len().saturating_sub(1));
        self.ro.pat = self.song.patterns.iter().position(|p| p.name == "Seruling").unwrap_or(0);
        self.ro.ch = 9.min(self.song.channels.len().saturating_sub(1));
        self.pos = 15.0 * BAR;
        self.li.sx = 9.4 * self.li.zx;
    }

    /// Puts everything that belongs to a view back to its beginning, after another song has been opened.
    pub fn opened(&mut self) {
        self.past.clear();
        self.future.clear();
        self.li.sel.clear();
        self.li.drift.clear();
        self.ro.sel.clear();
        self.ro.drift.clear();
        (self.li.sx, self.li.sy, self.li.to_y, self.mx, self.page, self.rack_y, self.pos) = (0.0, 0.0, None, 0.0, 0, 0.0, 0.0);
        (self.ch, self.pat, self.ro.pat, self.ro.ch, self.ro.zoom, self.ro.sx) = (0, 0, 0, 0, 1.0, 0.0);
        self.only = false;
        self.edit = None;
        self.mo.edit.to = 0.0;
        self.levels = vec![0.0; self.song.channels.len()];
        // the piano roll starts on the first channel that has a melody
        if let Some((p, c)) = self.song.patterns.iter().enumerate().find_map(|(i, p)| p.notes.iter().find(|n| n.pitch != sounds::root(&self.song.channels[n.ch as usize].sound)).map(|n| (i, n.ch as usize))) {
            (self.ro.pat, self.ro.ch) = (p, c);
        }
        (self.score_old, self.plan_old) = (true, true);
        self.poke();
    }

    /// Starts the way the preview did: glass grows in, then the rack flows out of its button.
    pub fn boot(&mut self) {
        self.mo.boot.to = 1.0;
        self.mo.side.set(if self.set.side && self.w >= 960.0 { 1.0 } else { 0.0 });
        self.li.th = self.fair_tall();
        self.apply_look(true);
        if self.h > 560.0 {
            self.mo.rack.to = 1.0;
            self.mo.rack.d = 0.0;
        }
        self.center_roll();
        self.poke();
    }

    /// Tracks are as tall as it takes to show twelve of them.
    fn fair_tall(&self) -> f32 {
        ((self.h - TOP) / 12.1).max(46.0).round()
    }
    /// The window has another size.
    pub fn resize(&mut self, w: f32, h: f32) {
        // tracks grow with the window, unless the person has set them
        let own = self.li.th != self.fair_tall();
        let was = std::mem::replace(&mut self.w, w);
        self.h = h;
        if !own {
            self.li.th = self.fair_tall();
        }
        if w < 820.0 && was >= 820.0 {
            self.mo.side.to = 0.0;
        } else if w >= 960.0 && was < 960.0 && self.set.side {
            self.mo.side.to = 1.0;
        }
        if h <= 560.0 {
            self.mo.rack.to = 0.0;
        }
        self.li.sy = self.li.sy.min(self.list_max().1);
        self.li.sx = self.li.sx.min(self.list_max().0.max(0.0));
        self.poke();
    }
    /// A question waits for its answer.
    pub fn asking(&self) -> bool {
        self.dialog.is_some() && self.mo.ask.to > 0.0
    }

    pub fn poke(&mut self) {
        self.need = self.need.max(2);
    }
    pub fn u(&mut self) -> &mut Ui {
        self.ui.as_mut().expect("not while drawing")
    }
    pub fn dirty(&self) -> bool {
        self.rev != self.saved
    }
    pub fn dark(&self) -> bool {
        match self.set.look {
            1 => false,
            2 => true,
            _ => self.sys_dark,
        }
    }
    pub fn apply_look(&mut self, now: bool) {
        let to = self.dark() as u8 as f32;
        if now { self.mo.dark.set(to) } else { self.mo.dark.to = to }
        self.poke();
    }

    /* ───────── editing ───────── */

    /// Remembers the song as it is, before something changes it.
    pub fn mark(&mut self) {
        self.past.push(Then { song: self.song.clone(), rev: self.rev, open: self.open() });
        if self.past.len() > 200 {
            self.past.remove(0);
        }
        self.future.clear();
    }
    fn open(&self) -> [usize; 4] {
        [self.pat, self.ch, self.ro.pat, self.ro.ch]
    }
    /// Forgets the last mark if the song came out the same.
    pub fn unmark(&mut self) {
        if self.past.last().is_some_and(|p| p.song == self.song) {
            self.rev = self.past.pop().unwrap().rev;
        }
    }
    /// Every state of the song has a number of its own, so undoing back to the saved one is known to be saved.
    pub fn changed(&mut self) {
        self.top += 1;
        self.rev = self.top;
    }
    /// Something in the song changed. `notes` when it was more than the setting of a channel.
    pub fn edited(&mut self, notes: bool) {
        self.changed();
        self.plan_old = true;
        self.score_old |= notes;
        self.poke();
    }
    pub fn travel(&mut self, back: bool) {
        let (from, to) = if back { (&mut self.past, &mut self.future) } else { (&mut self.future, &mut self.past) };
        let Some(then) = from.pop() else { return };
        let old = Then { rev: self.rev, open: [self.pat, self.ch, self.ro.pat, self.ro.ch], song: std::mem::replace(&mut self.song, then.song) };
        // what moved glides to its place
        for c in &self.song.clips {
            if let Some(o) = old.song.clips.iter().find(|o| o.uid == c.uid && (o.at != c.at || o.track != c.track)) {
                self.li.drift.entry(c.uid).or_insert([o.at as f32, o.track as f32, 0.0]);
            }
        }
        if let (Some(a), Some(b)) = (old.song.patterns.get(self.ro.pat), self.song.patterns.get(self.ro.pat)) {
            if !Arc::ptr_eq(a, b) {
                for n in &b.notes {
                    if let Some(o) = a.notes.iter().find(|o| o.uid == n.uid && (o.at != n.at || o.pitch != n.pitch)) {
                        self.ro.drift.entry(n.uid).or_insert([o.at, o.pitch as f32]);
                    }
                }
            }
        }
        // numbers mean something else once a pattern or a channel came or went
        if self.song.patterns.len() != old.song.patterns.len() {
            (self.pat, self.ro.pat) = (then.open[0], then.open[2]);
        }
        if self.song.channels.len() != old.song.channels.len() {
            (self.ch, self.ro.ch) = (then.open[1], then.open[3]);
        }
        to.push(old);
        self.settle();
        self.edited(true);
        self.rev = then.rev;
    }
    /// Keeps every place that points into the song inside it.
    pub fn settle(&mut self) {
        let (nc, np) = (self.song.channels.len(), self.song.patterns.len());
        self.pat = self.pat.min(np - 1);
        self.ch = self.ch.min(nc.saturating_sub(1));
        self.ro.pat = self.ro.pat.min(np - 1);
        self.ro.ch = self.ro.ch.min(nc.saturating_sub(1));
        if self.edit.is_some_and(|e| e >= nc) {
            self.edit = None;
            self.mo.edit.to = 0.0;
        }
        let have: HashSet<u32> = self.song.clips.iter().map(|c| c.uid).collect();
        self.li.sel.retain(|u| have.contains(u));
        let pages = self.pages();
        self.page = self.page.min(pages - 1);
        self.levels.resize(nc, 0.0);
    }

    pub fn sample_of(&self, s: &Sound) -> Option<Arc<Sample>> {
        match s {
            Sound::Audio(id) => self.audio.get(id).map(|a| a.sample.clone()),
            Sound::Preset(n) => self.nature.get(sounds::find(n).name).cloned(),
        }
    }
    /// Makes the loops of rain, insects and wind that the song uses.
    pub fn grow_nature(&mut self, s: &Sound) {
        if let Sound::Preset(n) = s {
            let p = sounds::find(n);
            if p.kind.ambient() && !self.nature.contains_key(p.name) {
                let sr = 44100.0;
                self.nature.insert(p.name, Arc::new(Sample::new(sr, crate::synth::ambience(p.kind, p.root < 60, sr), true)));
            }
        }
    }
    /// The pattern that plays by itself, if one does.
    pub fn solo(&self) -> Option<usize> {
        self.only.then_some(self.pat)
    }
    pub fn make_plan(&mut self) -> plan::Plan {
        for s in self.song.channels.iter().map(|c| c.sound.clone()).collect::<Vec<_>>() {
            self.grow_nature(&s);
        }
        if self.score_old {
            self.score = Arc::new(plan::score(&self.song, self.solo()));
        }
        let mut p = plan::plan(&self.song, self.score.clone(), self.solo(), self.metro, |s| self.sample_of(s));
        if self.rec {
            p.endless = true;
            if self.rec_mic {
                p.lap = None; // a voice is recorded in one line, never over itself
            }
        }
        p
    }
    pub fn sync(&mut self) {
        if !(self.score_old || self.plan_old) || self.time < self.quiet {
            return;
        }
        let p = Arc::new(self.make_plan());
        if self.desk.tx.push(Cmd::Plan(p)).is_ok() {
            (self.score_old, self.plan_old) = (false, false);
        }
        self.desk.shared.focus.store(self.keys_channel() as u32, Relaxed);
    }
    pub fn send(&mut self, c: Cmd) {
        self.sync();
        let _ = self.desk.tx.push(c);
        self.poke();
    }
    /// The engine was built anew, for another device.
    pub fn replug(&mut self, desk: Desk) {
        self.desk = desk;
        (self.score_old, self.plan_old, self.quiet) = (true, true, 0.0);
        self.sync();
        if self.playing {
            self.send(Cmd::Play { from: self.pos, count: 0.0 });
            self.hold = self.time + 0.06;
        }
        self.poke();
    }
    /// The channel that typed and MIDI notes play.
    pub fn keys_channel(&self) -> usize {
        if self.view == ROLL { self.ro.ch } else { self.ch }
    }
    /// Lets a channel be heard.
    pub fn hear(&mut self, ch: usize, pitch: Option<u8>, vel: f32) {
        let Some(c) = self.song.channels.get(ch) else { return };
        let long = sounds::is_ambient(&c.sound) || matches!(c.sound, Sound::Audio(_));
        let pitch = pitch.unwrap_or(sounds::root(&c.sound));
        self.send(Cmd::Tap { ch, pitch, vel, secs: if long { 2.5 } else { 0.32 } });
    }

    /* ───────── playing ───────── */

    pub fn end_step(&self) -> f64 {
        match self.solo() {
            Some(p) => self.song.patterns[p].len as f64,
            None => self.song.end() * BAR,
        }
    }
    pub fn play(&mut self, on: bool) {
        if on {
            if self.pos >= self.end_step() - 0.01 {
                self.pos = 0.0;
            }
            let count = if self.rec && self.set.count_in { BAR } else { 0.0 };
            self.began = self.pos;
            self.send(Cmd::Play { from: self.pos, count });
            (self.playing, self.follow, self.hold) = (true, true, self.time + 0.06);
        } else {
            self.playing = false;
            self.finish_take();
            self.send(Cmd::Stop);
            self.pos = self.pos.floor();
        }
        self.poke();
    }
    pub fn seek(&mut self, to: f64) {
        self.pos = to.clamp(0.0, (self.end_step() - 1.0).max(0.0));
        self.hold = self.time + 0.06;
        if self.playing {
            self.send(Cmd::Seek(self.pos));
        }
        self.poke();
    }
    /// Beginning of a step, in the pattern `p`, that sounds right now.
    pub fn local(&self, p: usize) -> Option<f64> {
        if !self.playing || self.desk.shared.counting.load(Relaxed) {
            return None;
        }
        let len = self.song.patterns.get(p)?.len as f64;
        if self.only {
            return (p == self.pat).then_some(self.pos % len);
        }
        self.clip_at(p, self.pos).map(|c| (self.pos - c.at * BAR + c.off).rem_euclid(len))
    }
    /// The clip of a pattern that covers this step of the song.
    pub fn clip_at(&self, p: usize, step: f64) -> Option<&Clip> {
        self.song.clips.iter().find(|c| c.body == Body::Pattern(p as u16) && step >= c.at * BAR - 1e-6 && step < c.end() * BAR - 1e-6)
    }

    /* ───────── time ───────── */

    /// Lets `dt` seconds pass. True when the picture has to be drawn again.
    pub fn step(&mut self, dt: f32) -> bool {
        self.time += dt as f64;
        let calm = self.u().calm;
        let mut busy = self.mo.step(dt, calm);
        busy |= self.u().step(dt);
        self.g.l = self.mo.side.v.max(0.0) * 236.0;
        let k = if calm { 1.0 } else { 1.0 - (-dt * 30.0).exp() };

        // clips and notes glide to where they were put
        let lifted = self.li.lifted;
        let (clips, sel) = (&self.song.clips, &self.li.sel);
        self.li.drift.retain(|u, d| {
            let Some(c) = clips.iter().find(|c| c.uid == *u) else { return false };
            let to = [c.at as f32, c.track as f32, if lifted && sel.contains(u) { 1.0 } else { 0.0 }];
            let far: f32 = d.iter().zip(&to).map(|(a, b)| (a - b).abs()).sum();
            d.iter_mut().zip(&to).for_each(|(a, b)| *a += (b - *a) * k);
            busy |= far > 0.0015;
            far > 0.0015 || to[2] > 0.0
        });
        if let Some(p) = self.song.patterns.get(self.ro.pat) {
            self.ro.drift.retain(|u, d| {
                let Some(n) = p.notes.iter().find(|n| n.uid == *u) else { return false };
                let far = (d[0] - n.at).abs() + (d[1] - n.pitch as f32).abs();
                *d = [d[0] + (n.at - d[0]) * k, d[1] + (n.pitch as f32 - d[1]) * k];
                busy |= far > 0.002;
                far > 0.002
            });
        }

        busy |= self.hear_back();
        self.step_take();
        if self.playing {
            busy = true;
            self.advance(dt as f64);
            if self.follow && self.view == PLAYLIST && !self.only {
                let lane = self.w - self.g.l - HEAD;
                let to = ((self.pos / BAR) as f32 * self.li.zx - lane * 0.42).max(0.0);
                let far = (to - self.li.sx).abs() > lane;
                self.li.sx += (to - self.li.sx) * (1.0 - (-dt * if far { 12.0 } else { 5.0 }).exp());
            }
        }
        if let Some(to) = self.li.to_y {
            let to = to.clamp(0.0, self.list_max().1);
            self.li.sy += (to - self.li.sy) * if calm { 1.0 } else { 1.0 - (-dt * 13.0).exp() };
            if (to - self.li.sy).abs() < 0.3 {
                (self.li.sy, self.li.to_y) = (to, None);
            }
            busy = true;
        }
        // meters fall back slowly
        let fall = (-dt * 7.0).exp();
        self.levels.resize(self.song.channels.len(), 0.0);
        for (i, l) in self.levels.iter_mut().enumerate() {
            let v = self.desk.shared.peaks.get(i).map_or(0.0, take).max(*l * fall);
            busy |= v > 0.002 || (*l > 0.0) != (v > 0.002);
            *l = if v > 0.002 { v } else { 0.0 };
        }
        for i in 0..2 {
            let v = take(&self.desk.shared.main[i]).max(self.main[i] * fall);
            busy |= v > 0.002 || self.main[i] > 0.0;
            self.main[i] = if v > 0.002 { v } else { 0.0 };
        }

        busy |= self.step_menus(dt);
        busy |= self.step_drag(dt);
        busy |= self.step_files();
        if self.typing != Typing::No {
            let f = if self.typing == Typing::Search { &mut self.find } else { &mut self.name };
            let was = f.blink < 0.55;
            f.blink = (f.blink + dt) % 1.1;
            busy |= was != (f.blink < 0.55);
        }
        self.sync();
        if busy {
            self.need = self.need.max(1);
        }
        let draw = self.need > 0;
        self.need = self.need.saturating_sub(1);
        draw
    }

    /// Follows the engine's clock without its small jitter.
    fn advance(&mut self, dt: f64) {
        let sh = &self.desk.shared;
        let rate = 1.0 / self.song.step_secs();
        if sh.counting.load(Relaxed) {
            return;
        }
        if self.time < self.hold || !sh.playing.load(Relaxed) {
            if self.time >= self.hold - 0.03 && sh.playing.load(Relaxed) {
                self.pos += rate * dt;
            }
            return;
        }
        let (now, _) = sh.now();
        let guess = self.pos + rate * dt;
        let miss = now - guess;
        self.pos = if miss.abs() > 0.8 { now.max(0.0) } else { guess + miss * 0.12 };
    }

    /// Reads what the sound engine has to say.
    fn hear_back(&mut self) -> bool {
        let mut busy = false;
        while let Ok(r) = self.desk.rx.pop() {
            match r {
                Report::Trash(_) => {}
                Report::Ended => {
                    (self.playing, self.pos) = (false, 0.0);
                    if self.rec {
                        self.stop_recording();
                    }
                    busy = true;
                }
                Report::Key { down, pitch, vel, at, count } => {
                    self.lit[pitch as usize & 127] = down;
                    self.record_key(down, pitch, vel, at, count);
                    busy = true;
                }
            }
        }
        busy
    }

    /* ───────── moving about ───────── */

    pub fn show(&mut self, v: usize) {
        if v != self.view {
            (self.from, self.view) = (self.view, v);
            self.mo.view.set(0.0);
            self.mo.view.to = 1.0;
            if v == ROLL {
                self.center_roll();
            }
            self.mo.rack.to = if self.rack_in[v] && self.h > 560.0 { 1.0 } else { 0.0 };
            self.end_typing(true);
            self.plan_old = true; // the keyboard may play another channel now
            self.drag = crate::input::Drag::None;
            self.li.lifted = false;
        }
        self.mo.tab.to = v as f32;
        self.poke();
    }
    pub fn open_roll(&mut self, pat: usize, ch: usize) {
        if (self.ro.pat, self.ro.ch) != (pat, ch) {
            self.ro.sel.clear();
            self.ro.drift.clear();
            (self.ro.zoom, self.ro.sx) = (1.0, 0.0);
            // new notes are as long as most of those that are already here
            let long: Vec<f32> = self.song.patterns[pat].notes.iter().filter(|n| n.ch as usize == ch).map(|n| n.len).collect();
            if let Some(l) = long.iter().copied().max_by_key(|l| long.iter().filter(|k| *k == l).count()) {
                self.ro.len = l;
            }
        }
        (self.ro.pat, self.ro.ch, self.ch) = (pat, ch, ch);
        self.set_pat(pat);
        self.center_roll();
        self.show(ROLL);
        self.plan_old = true;
    }
    pub fn set_pat(&mut self, p: usize) {
        if p != self.pat && p < self.song.patterns.len() {
            self.pat = p;
            self.page = 0;
            self.score_old |= self.only;
            self.poke();
        }
    }
    /// The last step row that fits: rack rows show at most this many steps at a time.
    pub fn per_page(&self) -> usize {
        let len = self.song.patterns[self.pat].len as usize;
        if len <= 16 { 16 } else { 32 }
    }
    pub fn pages(&self) -> usize {
        (self.song.patterns[self.pat].len as usize).div_ceil(self.per_page())
    }
    pub fn name_of(&self, t: Thing) -> String {
        match t {
            Thing::Song => self.song.name.clone(),
            Thing::Pattern(i) => self.song.patterns.get(i as usize).map_or(String::new(), |p| p.name.clone()),
            Thing::Channel(i) => self.song.channels.get(i as usize).map_or(String::new(), |c| c.name.clone()),
            Thing::Track(i) => self.song.tracks.get(i as usize).map_or(String::new(), |t| t.name.clone()),
            Thing::Marker(i) => self.song.markers.get(i as usize).map_or(String::new(), |m| m.name.clone()),
            Thing::Tempo => format!("{}", (self.song.bpm * 10.0).round() / 10.0),
        }
    }

    /* ───────── drawing ───────── */

    fn place(&mut self) {
        let (w, h, l) = (self.w, self.h, self.g.l);
        let bx = if self.lights { 84.0 } else { 12.0 };
        let side = self.mo.side.v;
        let mid = (l + HEAD + w) / 2.0;
        let acts = if w < 900.0 { 40.0 } else { 120.0 };
        let (dw, tabs) = (510.0, if w < 900.0 { 288.0 } else { 312.0 });
        let g = &mut self.g;
        g.side_b = rect(mix(bx, 190.0, side), 12.0, 40.0, 40.0);
        g.side = rect(12.0, 12.0, 224.0, h - 24.0);
        g.title = mix(bx + 52.0, l + 16.0, side);
        g.acts = rect(w - 12.0 - acts, 12.0, acts, 40.0);
        g.tabs = rect(if w - l >= 900.0 { mid - tabs / 2.0 } else { w - 20.0 - acts - tabs }, 12.0, tabs, 40.0);
        let dx = (mid - (dw + 64.0) / 2.0).clamp(8.0, (w - dw - 72.0 - 48.0).max(8.0)); // the Agent's bubble is in the corner
        g.dock = rect(dx, h - 72.0, dw, 56.0);
        g.rack_b = rect(dx + dw + 8.0, h - 72.0, 56.0, 56.0);
        g.tag = rect(mix(dx + 10.0, dx - 92.0, self.mo.rec.v), h - 64.0, 84.0, 40.0);
        let rw = (w - l - 152.0).max((w - 24.0).min(560.0)).min(752.0);
        let rh = 60.0 + self.rack_tall();
        let g = &mut self.g;
        g.home = rect((mid - rw / 2.0).clamp(8.0, (w - rw - 12.0).max(8.0)), h - 84.0 - rh, rw, rh);
        g.rack = rect(g.home.x + self.mo.rack_x.v, g.home.y + self.mo.rack_y.v, rw, rh);
        g.edit = rect(w - 12.0 - 304.0, 64.0, 304.0, 432.0);
    }

    /// Makes the picture for this moment.
    pub fn build(&mut self) {
        let mut ui = self.ui.take().expect("one frame at a time");
        for _ in 0..3 {
            ui.d.text.stale = false;
            self.compose(&mut ui);
            if !ui.d.text.stale {
                break; // the letter store was not wiped half-way
            }
        }
        ui.d.light = [ui.at.0, ui.at.1, self.mo.glow.v];
        // what lies under a resting pointer changes when the picture does
        if self.pressed.is_none() {
            let hot = ui.zone_at(ui.at.0, ui.at.1).map(|z| z.act);
            if hot != ui.hot {
                ui.hot = hot;
                self.need = self.need.max(2);
            }
        }
        self.ui = Some(ui);
    }

    fn compose(&mut self, ui: &mut Ui) {
        self.place();
        ui.th = Theme::at(self.mo.dark.v.clamp(0.0, 1.0), self.set.solid || self.sys_solid);
        ui.zones.clear();
        ui.d.begin(self.w, self.h);
        ui.d.boot = self.mo.boot.v;
        ui.d.light = [ui.at.0, ui.at.1, self.mo.glow.v];
        ui.zone(rect(0.0, 0.0, self.w, self.h), Act::Canvas, "");

        // the song itself, under all glass
        let t = self.mo.view.v.clamp(0.0, 1.0);
        let old = t < 0.995 && self.from != self.view;
        if old {
            ui.d.group(1.0, mix(1.0, 1.03, t));
            let n = ui.zones.len();
            self.draw_view(ui, self.from);
            ui.zones.truncate(n);
        }
        ui.d.group(if old { t } else { 1.0 }, if old { mix(0.975, 1.0, t) } else { 1.0 });
        self.draw_view(ui, self.view);

        ui.d.stage();
        let th = ui.th;
        self.view_glass(ui, t);
        ui.zone(rect(0.0, 0.0, self.w, 56.0), Act::Grab, "");
        self.draw_title(ui);
        self.draw_side(ui);
        ui.d.glass(&[Melt::pill(self.g.tabs, &th)], PILL, &th, Look::default());
        ui.d.glass(&[Melt::pill(self.g.acts, &th)], PILL, &th, Look::default());
        self.draw_tabs(ui);
        self.draw_acts(ui);
        self.draw_bottom(ui);
        self.draw_edit(ui);
        self.draw_over(ui);
        ui.d.end();
    }

    fn draw_view(&mut self, ui: &mut Ui, v: usize) {
        match v {
            PLAYLIST => self.draw_playlist(ui),
            ROLL => self.draw_roll(ui),
            _ => self.draw_mixer(ui),
        }
    }

    pub fn picture(&mut self) -> gpu::Picture<'_> {
        let (w, h) = (self.w, self.h);
        let ui = self.ui.as_mut().unwrap();
        let uploads = std::mem::take(&mut ui.d.text.uploads);
        gpu::Picture { size: [w, h], dpr: ui.d.text.dpr, bg: ui.th.bg, inst: &ui.d.inst, stages: &ui.d.stages, uploads }
    }
}
