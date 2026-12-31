//! BeatAI: a music studio with controls of glass. This file is the window; everything in it is drawn and decided elsewhere.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod agent;
mod app;
mod audio;
mod bubble;
#[cfg(feature = "drive")]
mod drive;
mod dsp;
mod engine;
mod files;
mod gfx;
mod input;
mod io;
mod menus;
mod mixer;
mod ops;
mod panels;
mod plan;
mod platform;
mod playlist;
#[cfg(feature = "drive")]
mod puppet;
mod record;
mod roll;
mod song;
mod sounds;
mod synth;
mod tools;
mod ui;

use app::{App, Ask, Op, Settings, Typing, Want};
use bubble::Bubble;
use engine::Desk;
use gfx::Rgb;
use gfx::gpu::{Gpu, Shown};
use input::{Button, Key as K, Mouse, Stroke};
use io::{Heard, Midi, Output};
use platform::Native;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};
use ui::Cursor;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalPosition, LogicalSize};
use winit::event::{ElementState, Ime, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoopProxy};
use winit::keyboard::{Key, ModifiersState, NamedKey, PhysicalKey};
use winit::window::{CursorIcon, Fullscreen, Theme, Window, WindowId};

const MAC: bool = cfg!(target_os = "macos");

/// What reaches the window from other threads and from the system.
pub enum Event {
    /// something happened elsewhere; look at it
    Wake,
    Run(Op),
    /// files were opened from outside
    Given,
    /// the person answered whether the microphone may be used
    MayListen(bool),
    Sound(u32, Result<(Output, Desk), String>),
    Mic(u32, Result<Heard, String>),
    Files(Ask, Vec<PathBuf>),
}

struct Shell {
    line: EventLoopProxy<Event>,
    native: Native,
    given: Vec<PathBuf>,
    live: Option<Live>,
}

struct Live {
    app: App,
    window: Arc<Window>,
    /// gone for a moment while the graphics driver is being replaced
    gpu: Option<Gpu>,
    bubble: Bubble,
    agent: Option<agent::Link>,
    line: EventLoopProxy<Event>,
    midi: Midi,
    out: Option<Output>,
    mic: Option<cpal::Stream>,
    /// the newest tries to open a device; answers to older ones are thrown away
    out_no: u32,
    mic_no: u32,
    opening: bool,

    t0: Instant,
    last: Instant,
    /// pictures follow each other, so the time between them counts
    flowing: bool,
    /// seconds that have passed but were not shown yet
    owed: f32,
    /// seconds between two pictures of this screen
    beat: f32,
    /// something may still arrive until then
    awake: Instant,
    due: Option<Instant>,
    looked: Instant,
    hidden: bool,

    size: (u32, u32),
    dpr: f32,
    pulled: bool,
    mods: ModifiersState,
    left_is: Button,
    dropped: Vec<PathBuf>,
    /// a system dialog is open
    asking: bool,
    set: Settings,
    cursor: Cursor,
    title: String,
    bg: Rgb,
    done: bool,
    #[cfg(feature = "drive")]
    puppet: Option<puppet::Puppet>,
}

impl Live {
    fn new(el: &ActiveEventLoop, line: &EventLoopProxy<Event>, native: &Native, given: Option<PathBuf>) -> Result<Live, String> {
        let set = Settings::load();
        let mut size = set.size.unwrap_or([1280.0, 800.0]);
        let mut attrs = Window::default_attributes().with_title("BeatAI").with_visible(false).with_min_inner_size(LogicalSize::new(760.0, 560.0));
        if let Some(m) = el.primary_monitor().or_else(|| el.available_monitors().next()) {
            let room = m.size().to_logical::<f64>(m.scale_factor());
            size = [size[0].min(room.width - 24.0).max(760.0), size[1].min(room.height - 100.0).max(560.0)];
            if !MAC {
                let at = m.position().to_logical::<f64>(m.scale_factor());
                attrs = attrs.with_position(LogicalPosition::new(at.x + (room.width - size[0]) / 2.0, at.y + ((room.height - size[1]) / 2.0 - 30.0).max(0.0)));
            }
        }
        let attrs = attrs.with_inner_size(LogicalSize::new(size[0], size[1]));
        let window = Arc::new(el.create_window(platform::dress(attrs)).map_err(|e| format!("The window could not be opened: {e}"))?);
        let (s, dpr) = (window.inner_size(), window.scale_factor() as f32);
        let gpu = pollster::block_on(Gpu::new(Some(window.clone()), s.width, s.height)).map_err(|e| format!("BeatAI draws with the graphics chip, and it cannot be used: {e}."))?;

        let l = line.clone();
        let wake: io::Wake = Arc::new(move || {
            let _ = l.send_event(Event::Wake);
        });
        // a silent desk until the loudspeaker is open
        let mut app = App::new(engine::pair(48000.0).1, set.clone(), dpr, !MAC);
        (app.w, app.h) = (s.width as f32 / dpr, s.height as f32 / dpr);
        app.lights = native.lights(&window);
        app.sys_dark = window.theme() == Some(Theme::Dark);
        app.work.wake = Some(wake.clone());
        let (bubble, agent) = (Bubble::new(Some(&window)), agent::Link::open(wake.clone()));
        (app.u().calm, app.sys_solid) = platform::ease();
        app.start(given);
        app.boot();
        let now = Instant::now();
        let mut l = Live {
            app, window, gpu: Some(gpu), bubble, agent, line: line.clone(), midi: Midi::new(wake), out: None, mic: None, out_no: 0, mic_no: 0, opening: false,
            t0: now, last: now, flowing: false, owed: 0.0, beat: 1.0 / 60.0, awake: now, due: None, looked: now, hidden: false,
            size: (s.width, s.height), dpr, pulled: false, mods: ModifiersState::empty(), left_is: Button::Left, dropped: vec![], asking: false, set, cursor: Cursor::Arrow, title: String::new(), bg: [-1.0; 3], done: false,
            #[cfg(feature = "drive")]
            puppet: puppet::Puppet::from_args(),
        };
        l.open_sound();
        l.pace();
        l.dress(native);
        if !MAC {
            l.frame(native); // the window opens with its picture in it
        }
        l.window.set_visible(true);
        #[cfg(feature = "drive")]
        let quiet = puppet::quiet();
        #[cfg(not(feature = "drive"))]
        let quiet = false;
        if !quiet {
            l.window.focus_window();
        }
        l.touch(0.5);
        Ok(l)
    }

    fn secs(&self) -> f64 {
        self.t0.elapsed().as_secs_f64()
    }

    /// Looks at everything soon, and keeps looking for a moment: what the sound engine answers comes a little later.
    fn touch(&mut self, secs: f32) {
        self.awake = self.awake.max(Instant::now() + Duration::from_secs_f32(secs));
        self.window.request_redraw();
    }

    /// How often this screen shows a new picture.
    fn pace(&mut self) {
        let hz = self.window.current_monitor().and_then(|m| m.refresh_rate_millihertz()).map_or(60.0, |m| m as f32 / 1000.0);
        self.beat = 1.0 / hz.clamp(30.0, 500.0);
    }

    /* ───────── pictures ───────── */

    fn frame(&mut self, native: &Native) {
        self.ask_agent();
        if !self.fit(native) {
            return;
        }
        let t = Instant::now();
        // time moves in whole beats of the screen, so a picture that was a little late does not make a jump
        let mut dt = self.beat;
        if self.flowing {
            self.owed += (t - self.last).as_secs_f32();
            dt *= (self.owed / self.beat).round().max(1.0);
            self.owed = (self.owed - dt).clamp(-self.beat, self.beat);
        } else {
            self.owed = 0.0;
        }
        self.last = t;
        self.app.now = self.secs();
        if self.out.as_ref().is_some_and(|o| o.broken.load(Relaxed)) && !self.opening {
            self.out = None;
            self.open_sound();
        }
        #[cfg(feature = "drive")]
        if let Some(p) = &mut self.puppet {
            if p.act(&mut self.app) {
                self.app.poke();
            }
            #[cfg(target_os = "macos")]
            for s in p.sys.drain(..) {
                platform::test(&self.window, &s);
            }
            if let Some((w, h)) = p.wish.take() {
                let _ = self.window.request_inner_size(LogicalSize::new(w, h));
                if let Some(g) = &self.gpu {
                    g.in_step(w != 1200.0);
                }
            }
        }
        self.bubble.carry(|| native.pointer(&self.window));
        let draw = self.app.step(dt.min(0.05)) | (self.bubble.due && !self.hidden);
        let mut wait = None;
        if draw && !self.hidden {
            self.app.build();
            if self.agent.is_some() {
                self.bubble.frame(&self.window, &self.app);
            }
            #[cfg(feature = "drive")]
            let made = Instant::now();
            let shown = self.gpu.as_mut().map_or(Shown::Again, |g| g.show(&self.app.picture(), &mut self.bubble.layer));
            #[cfg(feature = "drive")]
            if let Some(p) = &mut self.puppet {
                p.seen(t, (made - t).as_secs_f32() * 1000.0, made.elapsed().as_secs_f32() * 1000.0);
            }
            match shown {
                Shown::Yes => {}
                Shown::Again => {
                    self.app.poke();
                    wait = Some(0.016);
                    if self.gpu.as_ref().is_none_or(|g| g.lost()) {
                        self.renew();
                        wait = Some(0.5);
                    }
                }
                Shown::Hidden => wait = Some(0.05),
            }
        }
        self.flowing = draw || self.app.need > 0;
        if self.flowing && !self.hidden && wait.is_none() {
            self.window.request_redraw();
        } else if self.flowing || t < self.awake {
            // nothing on the screen holds the pace now, so the clock does
            self.due = Some(t + Duration::from_secs_f32(wait.unwrap_or(if self.hidden { 0.033 } else { 0.01 })));
        }
    }

    /// Does to the song what the Agent asked for.
    fn ask_agent(&mut self) {
        if let Some(a) = &mut self.agent {
            a.tick(&mut self.app);
            adzim_agent::set_recording(self.app.take.is_some());
        }
    }

    /// Follows the window's size and scale. False when there is nothing to draw on.
    fn fit(&mut self, native: &Native) -> bool {
        let (s, d) = (self.window.inner_size(), self.window.scale_factor() as f32);
        if s.width < 16 || s.height < 16 {
            // put away on the taskbar; the song goes on
            if self.app.playing || self.app.job.is_some() {
                self.app.now = self.secs();
                self.app.step(0.033);
                self.due = Some(Instant::now() + Duration::from_millis(33));
            }
            return false;
        }
        if (s.width, s.height) != self.size || d != self.dpr {
            (self.size, self.dpr) = ((s.width, s.height), d);
            self.app.u().d.text.set_dpr(d);
            if let Some(g) = &mut self.gpu {
                g.resize(s.width, s.height);
            }
            self.app.resize(s.width as f32 / d, s.height as f32 / d);
        }
        let lights = native.lights(&self.window);
        if lights != self.app.lights {
            self.app.lights = lights;
            self.app.poke();
        }
        let pulled = native.stretching(&self.window);
        if pulled != self.pulled {
            self.pulled = pulled;
            if let Some(g) = &self.gpu {
                g.in_step(pulled);
            }
        }
        true
    }

    /// The graphics driver was replaced or fell over: starts again with a new one.
    fn renew(&mut self) {
        self.gpu = None; // a window has room for only one
        if let Ok(g) = pollster::block_on(Gpu::new(Some(self.window.clone()), self.size.0, self.size.1)) {
            self.gpu = Some(g);
            self.app.u().d.text.wipe();
            self.bubble.renew();
            self.app.poke();
        }
    }

    /// Keeps what the system draws around the picture in line with it.
    fn dress(&mut self, native: &Native) {
        let c = self.bubble.cursor().unwrap_or_else(|| self.app.cursor());
        if c != self.cursor {
            self.cursor = c;
            self.window.set_cursor(match c {
                Cursor::Arrow => CursorIcon::Default,
                Cursor::Grab => CursorIcon::Grab,
                Cursor::Grabbing => CursorIcon::Grabbing,
                Cursor::Sideways => CursorIcon::EwResize,
                Cursor::Upright => CursorIcon::NsResize,
                Cursor::Cross => CursorIcon::Crosshair,
                Cursor::Text => CursorIcon::Text,
            });
        }
        let name = &self.app.song.name;
        let title = if MAC { name.clone() } else { format!("{}{name} - BeatAI", if self.app.dirty() { "• " } else { "" }) };
        if title != self.title {
            self.window.set_title(&title);
            self.title = title;
        }
        native.state(&self.window, !self.app.past.is_empty(), !self.app.future.is_empty(), !self.app.dirty());
        let bg = gfx::Theme::at(self.app.mo.dark.v.clamp(0.0, 1.0), false).bg;
        if bg != self.bg {
            self.bg = bg;
            native.paint(&self.window, bg, self.app.mo.dark.v > 0.5);
        }
    }

    /// Every two seconds: were devices plugged in, did settings change, is there work to keep?
    fn look(&mut self) {
        self.looked = Instant::now();
        if let Some(n) = self.midi.look() {
            self.app.tell(format!("“{n}” is connected. It plays the chosen channel."));
        }
        if self.out.as_ref().is_some_and(|o| o.silent()) && !self.opening && io::has_output() {
            self.open_sound();
        }
        if !self.window.is_maximized() && self.window.fullscreen().is_none() && self.app.w > 100.0 {
            self.app.set.size = Some([self.app.w as f64, self.app.h as f64]);
        }
        if self.app.set != self.set {
            self.app.set.save();
            self.set = self.app.set.clone();
        }
        self.pace();
        self.window.request_redraw();
    }

    /* ───────── devices ───────── */

    /// Opens the loudspeaker beside the window's thread, because some take their time.
    fn open_sound(&mut self) {
        self.out_no += 1;
        self.opening = true;
        let (no, line, want, frames, socket) = (self.out_no, self.line.clone(), self.app.set.output.clone(), self.app.set.frames, self.midi.socket.clone());
        let l = self.line.clone();
        let wake: io::Wake = Arc::new(move || {
            let _ = l.send_event(Event::Wake);
        });
        let _ = std::thread::Builder::new().name("open sound".into()).spawn(move || {
            let _ = line.send_event(Event::Sound(no, io::open_output(want.as_deref(), frames, &socket, wake)));
        });
    }

    fn open_mic(&mut self) {
        self.mic_no += 1;
        let (no, line, want, shared) = (self.mic_no, self.line.clone(), self.app.set.input.clone(), self.app.desk.shared.clone());
        let _ = std::thread::Builder::new().name("open microphone".into()).spawn(move || {
            let _ = line.send_event(Event::Mic(no, io::open_mic(want.as_deref(), shared)));
        });
    }

    fn event(&mut self, e: Event) {
        self.app.now = self.secs();
        match e {
            Event::Wake => self.ask_agent(),
            Event::Run(op) if !self.asking && self.bubble.command(op) => {}
            Event::Run(op) => {
                // a question comes before the menu bar
                if !self.asking && (!self.app.asking() || op == Op::Quit) {
                    self.app.close_menu();
                    self.app.run(op);
                    if self.app.typing != Typing::No {
                        self.bubble.let_go();
                    }
                }
            }
            Event::Given => self.app.dropped(platform::given()),
            Event::MayListen(true) => self.open_mic(),
            Event::MayListen(false) => self.app.mic_ready(Err(io::NO_MIC.into())),
            Event::Sound(no, got) if no == self.out_no => {
                self.opening = false;
                match got {
                    Ok((out, desk)) => {
                        self.app.replug(desk);
                        self.out = Some(out);
                    }
                    Err(e) => {
                        if self.out.as_ref().is_none_or(|o| !o.silent()) {
                            let (out, desk) = io::silence(&self.midi.socket);
                            self.app.replug(desk);
                            self.out = Some(out);
                        }
                        self.app.tell(e);
                    }
                }
            }
            Event::Mic(no, got) if no == self.mic_no => self.app.mic_ready(got.map(|(s, rate, frames, marks)| {
                self.mic = Some(s);
                (rate, frames, marks)
            })),
            Event::Sound(..) | Event::Mic(..) => {} // something newer is on its way
            Event::Files(ask, files) => {
                self.asking = false;
                self.app.picked_files(ask, files);
            }
        }
        self.touch(0.3);
    }

    /* ───────── what the app asks for ───────── */

    fn wants(&mut self, el: &ActiveEventLoop, native: &Native) {
        while !self.app.wants.is_empty() {
            for w in std::mem::take(&mut self.app.wants) {
                match w {
                    Want::File(ask, name) => self.ask_files(ask, &name),
                    Want::MoveWindow => {
                        let _ = self.window.drag_window();
                    }
                    Want::ZoomWindow => native.zoom(&self.window),
                    Want::FullScreen => self.window.set_fullscreen(if self.window.fullscreen().is_some() { None } else { Some(Fullscreen::Borderless(None)) }),
                    Want::Quit => {
                        self.done = true;
                        el.exit();
                    }
                    Want::Sound => self.open_sound(),
                    Want::Mic(true) => match native.may_listen() {
                        Some(true) => self.open_mic(),
                        Some(false) => self.app.mic_ready(Err(io::NO_MIC.into())),
                        None => {} // the person is being asked
                    },
                    Want::Mic(false) => {
                        self.mic = None;
                        self.mic_no += 1;
                    }
                    Want::Typing(on) => self.window.set_ime_allowed(on),
                    Want::CopyText(s) => {
                        let _ = arboard::Clipboard::new().and_then(|mut c| c.set_text(s));
                    }
                    Want::PasteText => {
                        if let Ok(s) = arboard::Clipboard::new().and_then(|mut c| c.get_text()) {
                            self.app.text(s.lines().next().unwrap_or(""));
                        }
                    }
                    Want::Reveal(p) => platform::reveal(&p),
                }
            }
        }
        self.dress(native);
    }

    /// Opens a file dialog of the system. It is made here and waited for on another thread.
    fn ask_files(&mut self, ask: Ask, name: &str) {
        if std::mem::replace(&mut self.asking, true) {
            return;
        }
        let name = files::safe_name(name);
        let mut d = rfd::AsyncFileDialog::new().set_parent(&*self.window);
        if let (Ask::Open | Ask::Save, Some(p)) = (ask, self.app.path.as_ref().and_then(|p| p.parent())) {
            d = d.set_directory(p);
        }
        let line = self.line.clone();
        let wait = move |f: std::pin::Pin<Box<dyn Future<Output = Vec<rfd::FileHandle>> + Send>>| {
            let _ = std::thread::Builder::new().name("dialog".into()).spawn(move || {
                let files = pollster::block_on(f).iter().map(|f| f.path().to_path_buf()).collect();
                let _ = line.send_event(Event::Files(ask, files));
            });
        };
        macro_rules! one {
            ($f:expr) => {{
                let f = $f;
                wait(Box::pin(async move { f.await.into_iter().collect() }))
            }};
        }
        match ask {
            Ask::Open => one!(d.set_title("Open a song").add_filter("BeatAI song", &["beatai"]).pick_file()),
            Ask::Save => one!(d.set_title("Save the song").add_filter("BeatAI song", &["beatai"]).set_file_name(format!("{name}.beatai")).save_file()),
            Ask::Export => one!(d.set_title("Export as WAV").add_filter("WAV", &["wav"]).set_file_name(format!("{name}.wav")).save_file()),
            Ask::Stems => one!(d.set_title("Choose a folder for the channels").pick_folder()),
            Ask::Import => {
                let f = d.set_title("Import audio").add_filter("Audio", audio::KINDS).pick_files();
                wait(Box::pin(async move { f.await.unwrap_or_default() }));
            }
        }
    }

    /* ───────── hands ───────── */

    fn hand(&self) -> Mouse {
        let m = self.mods;
        Mouse { shift: m.shift_key(), cmd: if MAC { m.super_key() } else { m.control_key() }, alt: m.alt_key(), ..Default::default() }
    }

    fn key(&mut self, e: KeyEvent) {
        // the same key wherever a keyboard has its letters
        let place = match e.physical_key {
            PhysicalKey::Code(c) => format!("{c:?}").strip_prefix("Key").and_then(|s| s.chars().next()).unwrap_or('\0').to_ascii_lowercase(),
            _ => '\0',
        };
        if e.state == ElementState::Released {
            self.app.key_up(place);
            return;
        }
        let mut hand = self.hand();
        // AltGr writes letters on many keyboards and must not start commands
        if !MAC && hand.cmd && hand.alt && e.text.is_some() {
            (hand.cmd, hand.alt) = (false, false);
        }
        self.app.mods = hand;
        let key = match &e.logical_key {
            Key::Named(n) => match n {
                NamedKey::Enter => K::Enter,
                NamedKey::Escape => K::Esc,
                NamedKey::Tab => K::Tab,
                NamedKey::Backspace => K::Back,
                NamedKey::Delete => K::Delete,
                NamedKey::ArrowLeft => K::Left,
                NamedKey::ArrowRight => K::Right,
                NamedKey::ArrowUp => K::Up,
                NamedKey::ArrowDown => K::Down,
                NamedKey::Home => K::Home,
                NamedKey::End => K::End,
                NamedKey::PageUp => K::PageUp,
                NamedKey::PageDown => K::PageDown,
                NamedKey::Space => K::Char(' '),
                NamedKey::F11 => K::Full,
                _ => K::Other,
            },
            Key::Character(s) => match s.chars().next() {
                // shortcuts work while the keyboard writes another script
                Some(c) if hand.cmd && !c.is_ascii() && place != '\0' => K::Char(place),
                Some(c) => K::Char(c),
                None => K::Other,
            },
            _ => K::Other,
        };
        self.app.key(Stroke { key, place, text: e.text.as_deref(), again: e.repeat });
        self.app.mods = self.hand();
    }

    fn window_event(&mut self, e: WindowEvent) {
        self.app.now = self.secs();
        self.app.mods = self.hand();
        let d = self.dpr as f64;
        if self.agent.is_some() && self.bubble.event(&self.window, &e, self.mods, self.app.pressed.is_some()) {
            // the song under the bubble feels nothing of it
            match e {
                WindowEvent::CursorMoved { .. } => self.app.leave(),
                WindowEvent::MouseInput { state: ElementState::Pressed, .. } => {
                    self.app.close_menu();
                    self.app.end_typing(true);
                }
                _ => {}
            }
            self.touch(0.15);
            return;
        }
        match e {
            WindowEvent::CloseRequested => self.app.run(Op::Quit),
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                self.hidden = false;
                self.app.poke();
            }
            WindowEvent::Occluded(h) => {
                self.hidden = h;
                self.app.poke();
            }
            WindowEvent::Focused(true) => {
                (self.app.u().calm, self.app.sys_solid) = platform::ease();
                self.app.poke();
            }
            WindowEvent::Focused(false) => {
                self.mods = ModifiersState::empty();
                self.app.let_go();
                self.app.leave();
            }
            WindowEvent::ThemeChanged(t) => {
                self.app.sys_dark = t == Theme::Dark;
                self.app.apply_look(false);
                self.bg = [-1.0; 3];
            }
            WindowEvent::ModifiersChanged(m) => {
                self.mods = m.state();
                self.app.mods = self.hand();
            }
            WindowEvent::CursorMoved { position: p, .. } => self.app.point((p.x / d) as f32, (p.y / d) as f32),
            WindowEvent::CursorLeft { .. } => self.app.leave(),
            WindowEvent::MouseInput { state, button, .. } => {
                let down = state == ElementState::Pressed;
                let b = match button {
                    MouseButton::Left => {
                        if down {
                            // Control and a click is the right button on a Mac
                            self.left_is = if MAC && self.mods.control_key() { Button::Right } else { Button::Left };
                        }
                        self.left_is
                    }
                    MouseButton::Right => Button::Right,
                    MouseButton::Middle => Button::Middle,
                    _ => return,
                };
                if down { self.app.press(b) } else { self.app.release(b) }
            }
            WindowEvent::MouseWheel { delta, .. } => match delta {
                MouseScrollDelta::LineDelta(x, y) => self.app.wheel(-x * 64.0, -y * 64.0, true),
                MouseScrollDelta::PixelDelta(p) => self.app.wheel((-p.x / d) as f32, (-p.y / d) as f32, false),
            },
            WindowEvent::PinchGesture { delta, .. } if delta.is_finite() => self.app.pinch(delta as f32),
            WindowEvent::KeyboardInput { event, .. } => self.key(event),
            WindowEvent::Ime(Ime::Commit(s)) => self.app.text(&s),
            WindowEvent::DroppedFile(p) => self.dropped.push(p),
            _ => {
                if self.bubble.due {
                    self.window.request_redraw();
                }
                return;
            }
        }
        self.touch(0.15);
    }

    /// Files are dropped one by one; they belong together.
    fn drop_files(&mut self, native: &Native) {
        if self.dropped.is_empty() {
            return;
        }
        let files = std::mem::take(&mut self.dropped);
        if self.bubble.take_drop() {
            return self.touch(0.3); // they go with the message to the Agent
        }
        if self.app.asking() || self.asking {
            return;
        }
        if let Some((x, y)) = native.pointer(&self.window) {
            self.app.point(x, y);
        }
        self.app.dropped(files);
        self.window.focus_window();
        self.touch(0.3);
    }
}

impl ApplicationHandler<Event> for Shell {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.live.is_some() {
            return;
        }
        self.given.extend(platform::given());
        let given = std::mem::take(&mut self.given);
        // a song opens with the window; sounds are brought into it afterwards
        let (songs, sounds): (Vec<PathBuf>, Vec<PathBuf>) = given.into_iter().partition(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("beatai")));
        match Live::new(el, &self.line, &self.native, songs.into_iter().next()) {
            Ok(mut l) => {
                if !sounds.is_empty() {
                    l.app.dropped(sounds);
                }
                self.live = Some(l);
            }
            Err(e) => {
                rfd::MessageDialog::new().set_level(rfd::MessageLevel::Error).set_title("BeatAI cannot start").set_description(e).show();
                el.exit();
            }
        }
    }

    fn user_event(&mut self, el: &ActiveEventLoop, e: Event) {
        if let Some(l) = &mut self.live {
            l.event(e);
            l.wants(el, &self.native);
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, e: WindowEvent) {
        let Some(l) = &mut self.live else { return };
        #[cfg(feature = "drive")]
        if e != WindowEvent::RedrawRequested && std::env::var_os("BEATAI_EVENTS").is_some() {
            println!("  event {e:?}");
        }
        if e == WindowEvent::RedrawRequested { l.frame(&self.native) } else { l.window_event(e) }
        l.wants(el, &self.native);
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        let Some(l) = &mut self.live else { return };
        l.drop_files(&self.native);
        let now = Instant::now();
        if l.due.is_some_and(|d| d <= now) {
            l.due = None;
            l.window.request_redraw();
        }
        if l.bubble.next.is_some_and(|n| n <= now) {
            l.bubble.next = None;
            l.bubble.due = true;
            l.window.request_redraw();
        }
        let look = l.looked + Duration::from_secs(2);
        if look <= now {
            l.look();
        }
        let next = l.looked + Duration::from_secs(2);
        let next = l.bubble.next.map_or(next, |n| n.min(next));
        el.set_control_flow(ControlFlow::WaitUntil(l.due.map_or(next, |d| d.min(next))));
    }

    fn exiting(&mut self, _: &ActiveEventLoop) {
        if let Some(mut l) = self.live.take() {
            if !l.done {
                l.app.close_down(); // the system ends the program
            }
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // no window: the Agent's way to the song
    if args.first().is_some_and(|a| a == "--mcp") {
        if let Err(e) = agent::mcp() {
            eprintln!("BeatAI is not open: {e}");
            std::process::exit(1);
        }
        return;
    }
    #[cfg(feature = "drive")]
    if args.first().is_some_and(|a| a == "--drive") {
        drive::run(args[1..].to_vec());
        return;
    }
    // what went wrong is written down, because a window has no other place to say it
    let old = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        files::note_crash(&p.to_string());
        old(p);
    }));
    let el = match platform::event_loop() {
        Ok(e) => e,
        Err(e) => {
            eprintln!("no window system: {e}");
            return;
        }
    };
    let line = el.create_proxy();
    let native = Native::new(line.clone());
    #[cfg(feature = "drive")]
    let args = if puppet::live() { args[2.min(args.len())..].to_vec() } else { args };
    let given = args.into_iter().map(PathBuf::from).filter(|p| p.is_file()).collect();
    let _ = el.run_app(&mut Shell { line, native, given, live: None });
}
