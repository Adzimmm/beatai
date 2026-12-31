//! What the hands do: the pointer, the wheel, keys and dropped files.

use crate::app::*;
use crate::engine::Cmd;
use crate::gfx::*;
use crate::menus::Page;
use crate::playlist::Grip;
use crate::song::*;
use crate::sounds::{self, Group, PRESETS};
use crate::ui::*;
use std::collections::HashSet;
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Button {
    Left,
    Middle,
    Right,
}

/// A press, with the keys that were held down at that moment. `cmd` is Ctrl on Windows.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Mouse {
    pub right: bool,
    pub twice: bool,
    pub shift: bool,
    pub cmd: bool,
    pub alt: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Key {
    Char(char),
    Enter,
    Esc,
    Tab,
    Back,
    Delete,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    Full,
    Other,
}

pub struct Stroke<'a> {
    pub key: Key,
    /// the letter at this place on an English keyboard, so the notes lie the same on every keyboard
    pub place: char,
    pub text: Option<&'a str>,
    /// the key is held and repeats
    pub again: bool,
}

/// What the pressed button is doing. Places in the song are kept, not places on the screen, so the view can move underneath.
pub enum Drag {
    None,
    /// a control was pressed; it acts when it is let go
    Press,
    /// it already acted, or nothing happens
    Held,
    Pan { x: f32, y: f32, sx: f32, sy: f32 },
    /// `range` is how many points take it from one end to the other
    Dial { dial: Dial, y: f32, v: f32, range: f32, moved: bool },
    Bpm { y: f32, v: f32, moved: bool },
    /// a step that is on: let go to clear it, pull up or down for its loudness, sideways to clear more
    Step { ch: u16, step: u16, x: f32, y: f32, vel: f32, moved: bool },
    Paint { ch: u16, on: bool, last: u16 },
    Rack { x: f32, y: f32 },
    Tabs { x: f32, moved: bool },
    Text,
    Carry { x: f32, y: f32 },
    Mark { i: usize, x: f32, moved: bool },
    // playlist
    Seek,
    LoopEdge { end: bool },
    LoopNew { from: f64 },
    Marquee { x: f32, y: f32, keep: HashSet<u32> },
    Clips { x: f32, y: f32, bar: f64, lane: i32, lead: u32, start: Vec<Clip>, moved: bool, copy: bool },
    ClipEdge { x: f32, bar: f64, front: bool, lead: u32, start: Vec<Clip>, moved: bool },
    Point { uid: u32, i: usize, moved: bool },
    // piano roll
    RollSeek,
    Loudness { x: f32 },
    Keys { ch: usize, pitch: u8 },
    Erase { any: bool },
    Notes { x: f32, y: f32, step: f32, pitch: i32, lead: u32, start: Vec<Note>, moved: bool, copy: bool },
    NoteEnd { step: f32, lead: u32, start: Vec<Note>, moved: bool },
}

/// The keys that play notes, from C upwards.
const TYPED: &str = "awsedftgyhujk";

impl App {
    /* ───────── pointer ───────── */

    pub fn point(&mut self, x: f32, y: f32) {
        self.seen_at = (x, y);
        let free = matches!(self.drag, Drag::None | Drag::Press);
        if (x - self.tap.1).hypot(y - self.tap.2) > 8.0 {
            self.tap.0 = -9.0; // what moved away in between is no double click
        }
        let u = self.u();
        u.at = (x, y);
        let hot = u.zone_at(x, y).map(|z| z.act);
        // what is being turned or pulled stays warm wherever the pointer goes
        u.hot = if free { hot } else { u.held.or(hot) };
        if self.pressed.is_none() {
            self.mo.glow.to = if hot.is_some_and(|a| a != Act::Canvas) { 0.55 } else { 0.0 };
        }
        if let Some(m) = &mut self.menu {
            m.pick = if let Some(Act::Item(i)) = hot { Some(i as usize) } else { None };
        }
        let d = std::mem::replace(&mut self.drag, Drag::None);
        self.drag = self.dragged(d, x, y);
        self.poke();
    }

    /// The pointer left the window.
    pub fn leave(&mut self) {
        if self.pressed.is_none() {
            self.point(-1e3, -1e3);
        }
    }

    fn dragged(&mut self, d: Drag, x: f32, y: f32) -> Drag {
        let m = self.mods;
        match d {
            Drag::None | Drag::Press | Drag::Held => d,
            Drag::Pan { x: ox, y: oy, sx, sy } => {
                let (nx, ny) = (sx + ox - x, sy + oy - y);
                match self.view {
                    PLAYLIST => {
                        let most = self.list_max();
                        (self.li.sx, self.li.sy) = (nx.clamp(0.0, most.0.max(sx)), ny.clamp(0.0, most.1));
                        self.li.to_y = None;
                        self.follow = false;
                    }
                    ROLL => {
                        let most = self.roll_max();
                        (self.ro.sx, self.ro.ry) = (nx.clamp(0.0, most.0), ny.clamp(0.0, most.1));
                    }
                    _ => self.mx = nx.clamp(0.0, self.mix_max()),
                }
                d
            }
            Drag::Dial { dial, y: oy, v, range, moved } => {
                if !moved && (y - oy).abs() < 2.0 {
                    return d;
                }
                if !moved {
                    self.mark();
                }
                let v = v + (oy - y) / range * if m.cmd || m.shift { 0.12 } else { 1.0 };
                // a fader stays under the pointer; a knob turns back at once from its end
                let v = if range > 150.0 { v } else { v.clamp(0.0, 1.0) };
                dial.set(&mut self.song, v);
                self.edited(false);
                Drag::Dial { dial, y, v, range, moved: true }
            }
            Drag::Bpm { y: oy, v, moved } => {
                if !moved && (y - oy).abs() < 2.0 {
                    return d;
                }
                if !moved {
                    self.mark();
                }
                let fine = m.cmd || m.shift;
                let v = (v + (oy - y) / if fine { 30.0 } else { 3.0 }).clamp(20.0, 300.0);
                self.song.bpm = if fine { (v * 10.0).round() / 10.0 } else { v.round() };
                self.edited(false);
                Drag::Bpm { y, v, moved: true }
            }
            Drag::Step { ch, step, x: ox, y: oy, vel, moved } => {
                if !moved && (x - ox).abs() > 9.0 && (x - ox).abs() > (y - oy).abs() {
                    self.mark();
                    self.set_step(ch, step, None);
                    return self.dragged(Drag::Paint { ch, on: false, last: step }, x, y);
                }
                if !moved && (y - oy).abs() < 4.0 {
                    return d;
                }
                if !moved {
                    self.mark();
                }
                let v = (vel + (oy - y) / 90.0).clamp(0.05, 1.0);
                self.set_step(ch, step, Some(v));
                self.say_at(rect(ox - 12.0, oy - 14.0, 24.0, 24.0), format!("Loudness {:.0}%", v * 100.0));
                Drag::Step { ch, step, x: ox, y: oy, vel, moved: true }
            }
            Drag::Paint { ch, on, last } => {
                let Some(Act::Steps(c, s)) = self.u().zone_at(x, y).map(|z| z.act) else { return d };
                if c != ch || s == last {
                    return d;
                }
                // a quick hand skips over steps; they are filled in too
                for k in last.min(s)..=last.max(s) {
                    if k != last {
                        self.set_step(ch, k, on.then_some(0.85));
                    }
                }
                Drag::Paint { ch, on, last: s }
            }
            Drag::Rack { x: ox, y: oy } => {
                let h = self.g.home;
                self.mo.rack_x.to = (x - ox).clamp(8.0 - h.x, (self.w - 8.0 - h.w - h.x).max(8.0 - h.x));
                self.mo.rack_y.to = (y - oy).clamp(60.0 - h.y, self.h - 70.0 - h.y);
                d
            }
            Drag::Tabs { x: ox, moved } => {
                let moved = moved || (x - ox).abs() > 5.0;
                if moved {
                    self.mo.tab.to = self.tab_at(x);
                }
                Drag::Tabs { x: ox, moved }
            }
            Drag::Text => {
                self.caret(x, true);
                d
            }
            Drag::Carry { x: ox, y: oy } => {
                if let Some(c) = &mut self.carry {
                    c.out |= (x - ox).hypot(y - oy) > 7.0;
                }
                d
            }
            Drag::Mark { i, x: ox, moved } => {
                if !moved && (x - ox).abs() < 5.0 || i >= self.song.markers.len() {
                    return d;
                }
                if !moved {
                    self.mark();
                }
                self.song.markers[i].at = self.bar_at(x - 14.0).round().max(0.0);
                self.edited(false);
                Drag::Mark { i, x: ox, moved: true }
            }
            d if self.view == PLAYLIST => self.list_drag(d, x, y, m),
            d if self.view == ROLL => self.roll_drag(d, x, y, m),
            _ => Drag::None,
        }
    }

    fn tab_at(&self, x: f32) -> f32 {
        let r = self.g.tabs;
        ((x - r.x - 4.0) / ((r.w - 8.0) / 3.0) - 0.5).clamp(0.0, 2.0)
    }

    pub fn press(&mut self, b: Button) {
        if self.pressed.is_some() {
            return;
        }
        self.pressed = Some(b);
        let (x, y) = self.seen_at;
        let twice = b == Button::Left && self.now - self.tap.0 < 0.36 && (x - self.tap.1).hypot(y - self.tap.2) < 8.0;
        self.tap = (if twice || b != Button::Left { -9.0 } else { self.now }, x, y);
        self.poke();
        self.begin(b, twice, x, y);
    }

    fn begin(&mut self, b: Button, twice: bool, x: f32, y: f32) {
        let act = self.u().zone_at(x, y).map_or(Act::Canvas, |z| z.act);
        let zone = self.u().zone_at(x, y).map_or(rect(x, y, 1.0, 1.0), |z| z.r);
        if act == Act::Away {
            if self.asking() {
                return;
            }
            self.end_typing(true);
            let was = self.menu.is_some();
            self.close_menu();
            if b == Button::Right && was {
                // straight on to what lies underneath
                let u = self.u();
                if let Some(i) = u.zones.iter().rposition(|z| z.act == Act::Away) {
                    u.zones.truncate(i);
                    self.begin(b, false, x, y);
                }
            }
            return;
        }
        if self.typing == Typing::Search && !matches!(act, Act::Search | Act::Do(Op::ClearFind) | Act::Hear(_) | Act::Add(_) | Act::List) {
            self.end_typing(true);
        }
        let m = Mouse { right: b == Button::Right, twice, ..self.mods };
        let u = self.u();
        (u.held, u.hot) = (Some(act), Some(act));
        if act != Act::Canvas {
            self.mo.glow.to = 1.2;
        }
        self.drag = match act {
            Act::Canvas if b == Button::Middle => match self.view {
                PLAYLIST => Drag::Pan { x, y, sx: self.li.sx, sy: self.li.sy },
                ROLL => Drag::Pan { x, y, sx: self.ro.sx, sy: self.ro.ry },
                _ => Drag::Pan { x, y, sx: self.mx, sy: 0.0 },
            },
            Act::Canvas => match self.view {
                PLAYLIST => {
                    self.name_r = rect(x, y, 1.0, 1.0);
                    self.list_press(x, y, m)
                }
                ROLL => self.roll_press(x, y, m),
                _ => Drag::Pan { x, y, sx: self.mx, sy: 0.0 },
            },
            _ if b == Button::Middle => Drag::Held,
            _ if m.right => {
                self.right(act, zone, x, y);
                match act {
                    Act::Steps(ch, s) => Drag::Paint { ch, on: false, last: s },
                    _ => Drag::Held,
                }
            }
            Act::Grab => {
                self.wants.push(if twice { Want::ZoomWindow } else { Want::MoveWindow });
                // the system follows the pointer from here on
                self.pressed = None;
                self.u().held = None;
                Drag::None
            }
            Act::Tabs => {
                self.mo.lift.to = 1.0;
                self.lower = 0.0;
                self.mo.tab.to = self.tab_at(x).round();
                Drag::Tabs { x, moved: false }
            }
            Act::Do(op @ (Op::Play | Op::Record)) => {
                self.run(op);
                Drag::Held
            }
            Act::Search | Act::Field => {
                if act == Act::Search && self.typing != Typing::Search {
                    self.end_typing(true);
                    self.typing = Typing::Search;
                    self.wants.push(Want::Typing(true));
                }
                if twice {
                    if let Some(f) = self.typed_in() {
                        (f.a, f.b) = (0, f.text.len());
                    }
                    Drag::Held
                } else {
                    self.caret(x, m.shift);
                    Drag::Text
                }
            }
            Act::Hear(s) => {
                self.audition(s);
                self.carry = Some(Carry { src: s, out: false });
                Drag::Carry { x, y }
            }
            Act::RackBar => {
                if twice {
                    (self.mo.rack_x.to, self.mo.rack_y.to) = (0.0, 0.0);
                    Drag::Held
                } else {
                    Drag::Rack { x: x - self.mo.rack_x.to, y: y - self.mo.rack_y.to }
                }
            }
            Act::Name(n) => self.press_name(n, zone, x, m),
            Act::Steps(ch, s) => {
                let own = self.song.patterns[self.pat].notes.iter().find(|n| n.ch == ch && n.at == s as f32).map(|n| n.vel);
                self.ch = ch as usize;
                match own {
                    Some(vel) => Drag::Step { ch, step: s, x, y, vel, moved: false },
                    None => {
                        self.mark();
                        self.set_step(ch, s, Some(0.85));
                        if !self.playing {
                            self.hear(ch as usize, None, 0.85);
                        }
                        Drag::Paint { ch, on: true, last: s }
                    }
                }
            }
            Act::Dial(d) => {
                if let (Some(c), true) = (d.channel(), self.view == MIXER) {
                    self.ch = c as usize;
                }
                let tall = zone.h > 100.0;
                if twice {
                    self.rest_dial(d);
                    Drag::Held
                } else if tall {
                    // a press beside the cap brings it here
                    let (v, at) = (d.get(&self.song), self.fader_at(y));
                    let far = (v - at).abs() * self.fader_tall() > 20.0;
                    if far {
                        self.mark();
                        d.set(&mut self.song, at);
                        self.edited(false);
                    }
                    Drag::Dial { dial: d, y, v: if far { at } else { v }, range: self.fader_tall(), moved: far }
                } else {
                    Drag::Dial { dial: d, y, v: d.get(&self.song), range: 130.0, moved: false }
                }
            }
            Act::EqDot(k) => match self.edit {
                Some(c) => {
                    let d = [Dial::Low(c as u16), Dial::Mid(c as u16), Dial::High(c as u16)][k as usize % 3];
                    if twice {
                        self.rest_dial(d);
                        Drag::Held
                    } else {
                        Drag::Dial { dial: d, y, v: d.get(&self.song), range: 78.0, moved: false }
                    }
                }
                None => Drag::Held,
            },
            Act::Bpm => {
                if twice {
                    self.name_r = zone;
                    self.run(Op::Rename(Thing::Tempo));
                    Drag::Held
                } else {
                    Drag::Bpm { y, v: self.song.bpm, moved: false }
                }
            }
            Act::Do(_) | Act::Button(_) | Act::Item(_) | Act::Hue(_) | Act::Add(_) | Act::Led(_) | Act::Mini(_) => Drag::Press,
            _ => Drag::Held,
        };
    }

    fn rest_dial(&mut self, d: Dial) {
        self.mark();
        let v = d.rest(&self.song);
        d.set(&mut self.song, v);
        self.edited(false);
    }

    /// The right button on glass and names.
    fn right(&mut self, act: Act, zone: Rect, x: f32, y: f32) {
        let at = rect(x, y, 1.0, 1.0);
        match act {
            Act::Steps(ch, s) => {
                self.mark();
                self.set_step(ch, s, None);
            }
            Act::Do(Op::TrMute(i)) => self.open_menu(Page::Track(i), at),
            Act::Name(n) if n & 0x8000 != 0 => self.open_menu(Page::Track(n & 0x7fff), at),
            Act::Name(n) if n & 0x4000 != 0 => self.open_menu(Page::Marker(n & 0x3fff), at),
            Act::Name(i) | Act::Mini(i) => {
                self.ch = i as usize;
                self.open_menu(Page::Channel(i), at);
            }
            Act::Led(i) => self.run(Op::Solo(i)),
            Act::Dial(d) => match (d.channel(), zone.h > 100.0) {
                (Some(c), true) => {
                    self.ch = c as usize;
                    self.open_menu(Page::Channel(c), at);
                }
                _ => self.rest_dial(d),
            },
            Act::Hear(Src::Audio(i)) => self.open_menu(Page::Channel(i), at),
            Act::Do(Op::Record) => self.open_menu(Page::Record, zone),
            _ => {}
        }
    }

    /// A press on the name of a track, a marker or a channel.
    fn press_name(&mut self, n: u16, zone: Rect, x: f32, m: Mouse) -> Drag {
        self.name_r = zone;
        if n & 0x8000 != 0 {
            let i = n & 0x7fff;
            if m.twice {
                self.run(Op::Rename(Thing::Track(i)));
            } else {
                if !m.shift {
                    self.li.sel.clear();
                }
                self.li.sel.extend(self.song.clips.iter().filter(|c| c.track == i).map(|c| c.uid));
            }
        } else if n & 0x4000 != 0 {
            let i = n & 0x3fff;
            if m.twice {
                self.run(Op::Rename(Thing::Marker(i)));
            } else {
                return Drag::Mark { i: i as usize, x, moved: false };
            }
        } else if m.twice {
            self.edit_channel(n as usize, zone);
        } else {
            if self.view == ROLL {
                self.run(Op::ChRoll(n));
            }
            self.ch = n as usize;
            self.plan_old = true; // the keys play this channel now
            if self.view != MIXER {
                self.hear(n as usize, None, 0.85);
            }
        }
        Drag::Held
    }

    pub fn release(&mut self, b: Button) {
        if self.pressed != Some(b) {
            return;
        }
        self.pressed = None;
        let (x, y) = self.seen_at;
        let u = self.u();
        let held = u.held.take();
        let hot = u.zone_at(x, y).map(|z| z.act);
        u.hot = hot;
        self.mo.glow.to = self.mo.glow.to.min(if hot == Some(Act::Canvas) { 0.0 } else { 0.55 });
        let far = (x - self.tap.1).hypot(y - self.tap.2) > 5.0;
        match std::mem::replace(&mut self.drag, Drag::None) {
            Drag::Press if hot == held => {
                if let Some(a) = held {
                    self.pushed(a);
                }
            }
            Drag::Clips { moved: false, lead, .. } if !self.mods.shift && self.li.sel.len() > 1 => self.li.sel = [lead].into(),
            Drag::Notes { moved: false, lead, .. } if !self.mods.shift && self.ro.sel.len() > 1 => self.ro.sel = [lead].into(),
            Drag::Keys { ch, pitch } => self.send(Cmd::Up { ch, pitch }),
            Drag::Erase { any: false } if !far => self.open_menu(Page::Roll, rect(x, y, 1.0, 1.0)),
            Drag::Step { ch, step, moved: false, .. } => {
                self.mark();
                self.set_step(ch, step, None);
            }
            Drag::Mark { i, moved, .. } => {
                if moved {
                    let mut v = std::mem::take(&mut self.song.markers);
                    v.sort_by(|a, b| a.at.total_cmp(&b.at));
                    self.song.markers = v;
                } else if let Some(k) = self.song.markers.get(i) {
                    self.seek(k.at * BAR);
                }
            }
            Drag::Tabs { x: ox, moved } => {
                let to = if moved { self.tab_at(x) } else { self.tab_at(ox) };
                self.show(to.round() as usize);
                self.lower = self.time + 0.19;
            }
            Drag::Carry { .. } => self.put_down(),
            _ => {}
        }
        // a menu can be pressed open, pulled through and let go on a line of it
        if let (Some(Act::Item(i)), true, true) = (hot, held != hot, far) {
            if i != u16::MAX && self.menu.is_some() {
                self.pick(i as usize);
            }
        }
        self.li.lifted = false;
        self.unmark();
        self.poke();
    }

    /// Gives up what the pointer is doing, for instance when the window loses it.
    pub fn let_go(&mut self) {
        if let Drag::Keys { ch, pitch } = std::mem::replace(&mut self.drag, Drag::None) {
            self.send(Cmd::Up { ch, pitch });
        }
        for (_, (ch, pitch)) in std::mem::take(&mut self.typed) {
            self.send(Cmd::Up { ch, pitch });
        }
        self.pressed = None;
        self.carry = None;
        self.li.lifted = false;
        self.u().held = None;
        self.poke();
    }

    /// A control was pressed and let go.
    fn pushed(&mut self, a: Act) {
        match a {
            Act::Do(op) => self.run(op),
            Act::Button(i) => {
                if let Some(op) = self.dialog.as_ref().and_then(|d| d.buttons.get(i as usize)).map(|b| b.1) {
                    self.run(op);
                }
            }
            Act::Item(u16::MAX) => self.menu_back(),
            Act::Item(i) => self.pick(i as usize),
            Act::Hue(h) => self.pick_hue(h as usize),
            Act::Add(s) => self.add_sound(s),
            Act::Led(i) => self.run(Op::Mute(i)),
            Act::Mini(i) => self.open_roll(self.pat, i as usize),
            _ => {}
        }
    }

    /// Sets the loudness of a plain step, or takes it away.
    pub fn set_step(&mut self, ch: u16, step: u16, vel: Option<f32>) {
        let Some(c) = self.song.channels.get(ch as usize) else { return };
        let root = sounds::root(&c.sound);
        let p = self.song.pattern(self.pat);
        if step as u32 >= p.len {
            return;
        }
        let at = step as f32;
        match (vel, p.notes.iter_mut().find(|n| n.ch == ch && n.at == at)) {
            (Some(v), Some(n)) => n.vel = v,
            (Some(v), None) => p.notes.push(Note { ch, at, len: 1.0, pitch: root, vel: v, uid: uid() }),
            (None, _) => p.notes.retain(|n| n.ch != ch || n.at != at),
        }
        self.edited(true);
    }

    /// Lets a sound of the browser be heard: as the song has set it, if the song uses it.
    fn audition(&mut self, s: Src) {
        match s {
            Src::Audio(i) => self.hear(i as usize, None, 0.85),
            Src::Preset(i) => {
                let p = &PRESETS[i as usize];
                let sound = Sound::Preset(p.name.into());
                if let Some(k) = self.song.channels.iter().position(|c| c.sound == sound && !c.mute) {
                    self.hear(k, None, 0.85);
                    return;
                }
                self.grow_nature(&sound);
                let sample = self.nature.get(p.name).cloned();
                self.send(Cmd::Try { kind: p.kind, pitch: p.root, sample, vol: p.vol, room: p.room, secs: if p.kind.ambient() { 2.5 } else { 0.32 } });
            }
        }
    }

    /// Lets go of a sound that was carried out of the browser.
    fn put_down(&mut self) {
        let to = self.carried_to();
        let Some(c) = self.carry.take().filter(|c| c.out) else { return };
        let (x, y) = self.seen_at;
        if let Some((bar, track, _, _)) = to {
            self.mark();
            match c.src {
                Src::Audio(ch) => self.put_audio(ch as usize, bar, track),
                Src::Preset(i) => {
                    let p = &PRESETS[i as usize];
                    let known = self.song.channels.iter().position(|k| k.sound == Sound::Preset(p.name.into()));
                    let ch = known.unwrap_or_else(|| self.song.add_preset(p.name));
                    if p.kind.ambient() {
                        self.put_audio(ch, bar, track);
                    } else {
                        // a pattern of its own, with the sound on the first step
                        let name = if self.song.patterns.iter().any(|k| k.name == p.name) { crate::ops::numbered(p.name, |n| self.song.patterns.iter().any(|k| k.name == n)) } else { p.name.to_string() };
                        let note = Note { ch: ch as u16, at: 0.0, len: 1.0, pitch: p.root, vel: 0.85, uid: uid() };
                        self.song.patterns.push(std::sync::Arc::new(Pattern { name, hue: p.hue, len: 16, notes: vec![note] }));
                        self.need_track(track);
                        let k = Clip { track: track as u16, at: bar, len: 1.0, off: 0.0, body: Body::Pattern(self.song.patterns.len() as u16 - 1), uid: uid() };
                        self.li.sel = [k.uid].into();
                        self.song.clips.push(k);
                        self.pat = self.song.patterns.len() - 1;
                        self.page = 0;
                    }
                    self.ch = ch;
                }
            }
            self.edited(true);
        } else if self.mo.rack.v > 0.5 && self.g.rack.has(x, y) {
            self.add_sound(c.src);
        }
    }

    /* ───────── wheel ───────── */

    /// Moves what is under the pointer by so many points. A wheel with notches glides there.
    pub fn wheel(&mut self, dx: f32, dy: f32, notched: bool) {
        let (dx, dy) = if self.mods.shift && dx == 0.0 { (dy, 0.0) } else { (dx, dy) };
        if notched {
            self.glide = (self.glide.0 + dx, self.glide.1 + dy);
        } else {
            self.glide = (0.0, 0.0);
            self.scroll(dx, dy);
        }
        self.poke();
    }
    pub fn pinch(&mut self, by: f32) {
        if !self.asking() && self.menu.is_none() {
            self.zoom(1.0 + by, self.seen_at.0);
        }
    }

    fn scroll(&mut self, dx: f32, dy: f32) {
        let (x, y) = self.seen_at;
        if self.asking() {
            return;
        }
        if let Some(m) = &mut self.menu {
            let tall: f32 = m.items.iter().map(|i| i.tall()).sum();
            let room = m.r.h - 12.0 - if m.title.is_empty() { 0.0 } else { 32.0 };
            m.scroll = (m.scroll + dy).clamp(0.0, (tall - room).max(0.0));
            return;
        }
        if self.mo.edit.to > 0.5 && self.g.edit.has(x, y) {
            return;
        }
        if self.mo.rack.v > 0.5 && self.g.rack.has(x, y) {
            self.rack_y = (self.rack_y + dy).clamp(0.0, self.rack_max());
            return;
        }
        if self.mo.side.v > 0.5 && self.g.side.has(x, y) {
            self.list_y = (self.list_y + dy).clamp(0.0, self.list_h);
            return;
        }
        if self.mods.cmd {
            self.zoom((-(dy + dx) * 0.01).exp(), x);
            return;
        }
        match self.view {
            PLAYLIST if self.mods.alt => {
                // taller or flatter tracks, around the pointer
                let t = (y.max(TOP) - TOP + self.li.sy) / self.li.th;
                self.li.th = (self.li.th * (-dy * 0.006).exp()).clamp(34.0, 180.0);
                self.li.sy = (t * self.li.th - y.max(TOP) + TOP).clamp(0.0, self.list_max().1);
            }
            PLAYLIST => {
                let most = self.list_max();
                if dx != 0.0 {
                    self.follow = false;
                    self.li.sx = (self.li.sx + dx).clamp(0.0, most.0.max(self.li.sx));
                }
                self.li.sy = (self.li.sy + dy).clamp(0.0, most.1);
                self.li.to_y = None;
            }
            ROLL => {
                let most = self.roll_max();
                self.ro.sx = (self.ro.sx + dx).clamp(0.0, most.0);
                self.ro.ry = (self.ro.ry + dy).clamp(0.0, most.1);
            }
            _ => self.mx = (self.mx + if dx.abs() > dy.abs() { dx } else { dy }).clamp(0.0, self.mix_max()),
        }
    }

    /// Lets the wheel's glide run out, and moves the view while something is held at its edge.
    pub fn step_drag(&mut self, dt: f32) -> bool {
        let mut busy = false;
        let (gx, gy) = self.glide;
        if gx.abs() + gy.abs() > 0.2 {
            let k = 1.0 - (-dt * 22.0).exp();
            self.glide = (gx * (1.0 - k), gy * (1.0 - k));
            self.scroll(gx * k, gy * k);
            busy = true;
        } else if gx != 0.0 || gy != 0.0 {
            self.glide = (0.0, 0.0);
            self.scroll(gx, gy);
        }
        let (x, y) = self.seen_at;
        let roams = match &self.drag {
            Drag::Clips { moved, .. } | Drag::ClipEdge { moved, .. } | Drag::Notes { moved, .. } | Drag::NoteEnd { moved, .. } => *moved,
            Drag::Marquee { .. } | Drag::LoopEdge { .. } | Drag::LoopNew { .. } | Drag::Seek => (x - self.tap.1).hypot(y - self.tap.2) > 6.0,
            Drag::Carry { .. } => self.view == PLAYLIST && x > self.g.l + 20.0 && self.carry.is_some_and(|c| c.out),
            _ => false,
        };
        if roams {
            let past = |v: f32, lo: f32, hi: f32| (if v < lo { v - lo } else if v > hi { v - hi } else { 0.0 }).clamp(-70.0, 70.0) * 11.0 * dt;
            let flat = matches!(self.drag, Drag::LoopEdge { .. } | Drag::LoopNew { .. } | Drag::Seek);
            let was;
            if self.view == PLAYLIST {
                was = (self.li.sx, self.li.sy);
                let most = self.list_max();
                self.li.sx = (self.li.sx + past(x, self.g.l + HEAD + 18.0, self.w - 34.0)).clamp(0.0, (most.0 + 4000.0).max(self.li.sx));
                if !flat {
                    self.li.sy = (self.li.sy + past(y, TOP + 6.0, self.h - 40.0)).clamp(0.0, most.1);
                    self.li.to_y = None;
                }
                if was != (self.li.sx, self.li.sy) {
                    self.follow = false;
                }
            } else {
                was = (self.ro.sx, self.ro.ry);
                let (most, f) = (self.roll_max(), self.roll());
                self.ro.sx = (self.ro.sx + past(x, f.x0 + 14.0, self.w - 24.0)).clamp(0.0, most.0);
                self.ro.ry = (self.ro.ry + past(y, TOP + 4.0, f.yb - 8.0)).clamp(0.0, most.1);
            }
            let is = if self.view == PLAYLIST { (self.li.sx, self.li.sy) } else { (self.ro.sx, self.ro.ry) };
            if was != is {
                self.point(x, y);
                busy = true;
            }
        }
        busy
    }

    /// What the pointer should look like now.
    pub fn cursor(&self) -> Cursor {
        let Some(u) = &self.ui else { return Cursor::Arrow };
        let (x, y) = self.seen_at;
        match &self.drag {
            Drag::Clips { moved: true, .. } | Drag::Pan { .. } | Drag::Rack { .. } | Drag::Point { .. } | Drag::Notes { moved: true, .. } => return Cursor::Grabbing,
            Drag::Carry { .. } if self.carry.is_some_and(|c| c.out) => return Cursor::Grabbing,
            Drag::ClipEdge { .. } | Drag::NoteEnd { .. } | Drag::LoopEdge { .. } | Drag::LoopNew { .. } => return Cursor::Sideways,
            Drag::Dial { .. } | Drag::Bpm { .. } | Drag::Loudness { .. } | Drag::Step { moved: true, .. } => return Cursor::Upright,
            _ => {}
        }
        match u.hot {
            Some(Act::Search | Act::Field) => Cursor::Text,
            Some(Act::Dial(_) | Act::Bpm | Act::EqDot(_)) => Cursor::Upright,
            Some(Act::Canvas) if self.view == PLAYLIST && y > TOP && x > self.g.l + HEAD - 8.0 => match self.hit_clip(x, y).map(|c| self.grip(c, x, y)) {
                Some(Grip::Front | Grip::End) => Cursor::Sideways,
                Some(_) => Cursor::Grab,
                None => Cursor::Arrow,
            },
            Some(Act::Canvas) if self.view == PLAYLIST && y > 60.0 && self.song.loop_on => {
                let near = |b: f64| (self.bar_x(b) - x).abs() < 7.0;
                if near(self.song.loop_at) || near(self.song.loop_end) { Cursor::Sideways } else { Cursor::Arrow }
            }
            Some(Act::Canvas) if self.view == ROLL && y > TOP && x > self.roll().x0 && !self.song.channels.is_empty() => {
                if y > self.roll().yb {
                    return Cursor::Upright;
                }
                match self.note_grip(x, y) {
                    Some(true) => Cursor::Sideways,
                    Some(false) => Cursor::Grab,
                    None => Cursor::Cross,
                }
            }
            _ => Cursor::Arrow,
        }
    }

    /* ───────── keys ───────── */

    /// The text field that is being typed in.
    fn typed_in(&mut self) -> Option<&mut Field> {
        match self.typing {
            Typing::No => None,
            Typing::Search => Some(&mut self.find),
            Typing::Name(_) => Some(&mut self.name),
        }
    }
    fn caret(&mut self, x: f32, select: bool) {
        let Some(f) = self.typed_in().map(|f| f.clone()) else { return };
        let at = self.u().caret_at(&f, x);
        if let Some(f) = self.typed_in() {
            f.go(at, select);
        }
    }
    /// Text from the keyboard, an input method or the clipboard.
    pub fn text(&mut self, s: &str) {
        let search = self.typing == Typing::Search;
        if let Some(f) = self.typed_in() {
            f.put(s);
            if search {
                self.list_y = 0.0;
            }
            self.poke();
        }
    }
    /// Cut, copy and the like, while a text field has them.
    pub fn edit_text(&mut self, op: Op) {
        let Some(f) = self.typed_in() else { return };
        let s = f.text[f.range()].to_string();
        match op {
            Op::SelectAll => (f.a, f.b) = (0, f.text.len()),
            Op::Paste => self.wants.push(Want::PasteText),
            Op::Cut | Op::Copy if !s.is_empty() => {
                if op == Op::Cut {
                    f.put("");
                }
                self.wants.push(Want::CopyText(s));
            }
            Op::Delete => f.erase(true, false),
            _ => {}
        }
        self.poke();
    }

    pub fn key_up(&mut self, place: char) {
        if let Some((ch, pitch)) = self.typed.remove(&place) {
            self.send(Cmd::Up { ch, pitch });
        }
    }

    pub fn key(&mut self, k: Stroke) {
        self.poke();
        // the small keys that a hint belongs to are no longer what matters
        self.mo.tip.to = 0.0;
        let m = self.mods;
        if let Some(d) = self.dialog.as_ref().filter(|_| self.mo.ask.to > 0.0) {
            let op = match k.key {
                Key::Enter => d.buttons.first().map(|b| b.1),
                Key::Esc => Some(d.buttons.iter().map(|b| b.1).find(|o| *o == Op::Dismiss).or(d.buttons.last().map(|b| b.1)).unwrap_or(Op::Dismiss)),
                _ => None,
            };
            if let (Some(op), false) = (op, k.again) {
                self.run(op);
            }
            return;
        }
        if self.typing != Typing::No {
            self.key_text(k, m);
            return;
        }
        if self.menu.is_some() {
            self.key_menu(k);
            return;
        }
        if m.cmd {
            let Key::Char(c) = k.key else { return };
            let op = match (c.to_ascii_lowercase(), m.shift) {
                ('z', false) => Op::Undo,
                ('z', true) | ('y', _) => Op::Redo,
                ('x', _) => Op::Cut,
                ('c', _) => Op::Copy,
                ('v', _) => Op::Paste,
                ('d', _) | ('b', _) => Op::Duplicate,
                ('a', _) => Op::SelectAll,
                ('k', _) => Op::Split,
                ('s', false) => Op::Save,
                ('s', true) => Op::SaveAs,
                ('o', _) => Op::Open,
                ('n', _) => Op::New,
                ('e', _) => Op::Export,
                ('i', _) => Op::Import,
                ('q', _) => Op::Quit,
                ('f', _) => Op::AddSound,
                ('=' | '+', _) => Op::ZoomIn,
                ('-', _) => Op::ZoomOut,
                _ => return,
            };
            if !k.again || matches!(op, Op::Undo | Op::Redo | Op::ZoomIn | Op::ZoomOut) {
                self.run(op);
            }
            return;
        }
        if !m.alt && !m.shift && !k.again {
            if let Some(i) = TYPED.find(k.place) {
                self.type_note(k.place, i as i32);
                return;
            }
        }
        if TYPED.contains(k.place) && !m.shift {
            return; // held down, it repeats
        }
        let grid = if self.view == ROLL { self.grid() } else { 0.0 };
        let op = match k.key {
            Key::Char(' ') => Op::Play,
            Key::Enter | Key::Home => Op::ToStart,
            Key::Back | Key::Delete => Op::Delete,
            Key::Full => Op::FullScreen,
            Key::PageUp => Op::PatPrev,
            Key::PageDown => Op::PatNext,
            Key::Esc => {
                self.escape();
                return;
            }
            Key::Tab => Op::View(((self.view + if m.shift { 2 } else { 1 }) % 3) as u8),
            Key::Left | Key::Right => {
                let d = if k.key == Key::Left { -1.0 } else { 1.0 };
                match self.view {
                    ROLL if !self.ro.sel.is_empty() => self.nudge(d * if m.shift { 4.0 } else { grid }, 0),
                    PLAYLIST if !self.li.sel.is_empty() => self.nudge_clips(d as f64 * if m.shift { 1.0 } else { self.snap() }, 0),
                    MIXER => self.ch = (self.ch as i32 + d as i32).clamp(0, self.song.channels.len() as i32 - 1).max(0) as usize,
                    _ => self.seek(((self.pos / 4.0).round() + d as f64 * if m.shift { 4.0 } else { 1.0 }).max(0.0) * 4.0),
                }
                return;
            }
            Key::Up | Key::Down => {
                let d = if k.key == Key::Up { 1 } else { -1 };
                match self.view {
                    ROLL if !self.ro.sel.is_empty() => self.nudge(0.0, d * if m.shift { 12 } else { 1 }),
                    PLAYLIST if !self.li.sel.is_empty() => self.nudge_clips(0.0, -d),
                    MIXER => {
                        let dial = Dial::Vol(self.ch as u16);
                        if self.ch < self.song.channels.len() {
                            self.mark();
                            let v = dial.get(&self.song) + d as f32 * 0.02;
                            dial.set(&mut self.song, v);
                            self.edited(false);
                        }
                    }
                    _ => {
                        // the next channel of the rack
                        let rows = self.rack_rows();
                        if let Some(&c) = rows.iter().position(|&r| r == self.ch).and_then(|i| rows.get((i as i32 - d).max(0) as usize)) {
                            self.ch = c;
                            self.plan_old = true;
                        }
                    }
                }
                return;
            }
            Key::Char(c) => match c.to_ascii_lowercase() {
                n @ '1'..='3' => Op::View(n as u8 - b'1'),
                'r' => Op::Rack,
                'b' => Op::Side,
                'm' => Op::Metro,
                'l' => Op::Loop,
                'p' => Op::Only,
                'q' => Op::Quantise,
                '+' | '=' => Op::ZoomIn,
                '-' => Op::ZoomOut,
                'z' | 'x' => {
                    self.oct = (self.oct + if c.eq_ignore_ascii_case(&'x') { 1 } else { -1 }).clamp(-3, 3);
                    let o = self.oct;
                    self.tell(match o {
                        0 => "Keys back in their own octave".to_string(),
                        _ => format!("Keys {} octave{} {}", o.abs(), if o.abs() == 1 { "" } else { "s" }, if o > 0 { "higher" } else { "lower" }),
                    });
                    return;
                }
                _ => return,
            },
            _ => return,
        };
        if !k.again || matches!(op, Op::ZoomIn | Op::ZoomOut | Op::PatPrev | Op::PatNext) {
            self.run(op);
        }
    }

    fn escape(&mut self) {
        if self.carry.take().is_some() {
            self.drag = Drag::Held;
        } else if self.mo.edit.to > 0.5 {
            self.run(Op::CloseEdit);
        } else if self.toast.is_some() && self.job.is_none() {
            self.mo.toast.to = 0.0;
        } else {
            self.li.sel.clear();
            self.ro.sel.clear();
        }
    }

    /// Plays a note on the letters.
    fn type_note(&mut self, place: char, i: i32) {
        if self.typed.contains_key(&place) {
            return;
        }
        let ch = self.keys_channel();
        let Some(c) = self.song.channels.get(ch) else { return };
        let root = sounds::root(&c.sound) as i32;
        let struck = matches!(&c.sound, Sound::Preset(n) if matches!(sounds::find(n).group, Group::Percussion | Group::Drums) || sounds::find(n).name == "Ceng-ceng");
        // drums have one pitch: every key strikes them
        let pitch = if struck { root } else { root - root % 12 + 12 * self.oct + i }.clamp(0, 127) as u8;
        self.typed.insert(place, (ch, pitch));
        self.send(Cmd::Down { ch, pitch, vel: 0.85 });
    }

    fn key_text(&mut self, k: Stroke, m: Mouse) {
        let word = if cfg!(target_os = "macos") { m.alt } else { m.cmd };
        let search = self.typing == Typing::Search;
        let Some(f) = self.typed_in() else { return };
        match k.key {
            Key::Enter | Key::Tab => self.end_typing(true),
            Key::Esc => {
                if search {
                    self.find = Field::default();
                    self.list_y = 0.0;
                }
                self.end_typing(false);
            }
            Key::Left if m.cmd && !word => f.go(0, m.shift),
            Key::Right if m.cmd && !word => f.go(f.text.len(), m.shift),
            Key::Left => f.arrow(true, word, m.shift),
            Key::Right => f.arrow(false, word, m.shift),
            Key::Up | Key::Home => f.go(0, m.shift),
            Key::Down | Key::End => f.go(f.text.len(), m.shift),
            Key::Back if m.cmd && !word => {
                if f.a == f.b {
                    f.a = 0;
                }
                f.put("");
            }
            Key::Back => f.erase(true, word),
            Key::Delete => f.erase(false, word),
            Key::Char(c) if m.cmd => {
                let op = match c.to_ascii_lowercase() {
                    'a' => Op::SelectAll,
                    'c' => Op::Copy,
                    'x' => Op::Cut,
                    'v' => Op::Paste,
                    's' => {
                        self.end_typing(true);
                        self.run(Op::Save);
                        return;
                    }
                    _ => return,
                };
                self.edit_text(op);
            }
            _ => {
                if let Some(t) = k.text.filter(|t| !t.chars().any(|c| c.is_control())) {
                    self.text(t);
                }
            }
        }
        if search {
            self.list_y = self.list_y.min(self.list_h);
        }
    }

    fn key_menu(&mut self, k: Stroke) {
        let Some(m) = &mut self.menu else { return };
        let n = m.items.len();
        let ok = |i: &Item| !i.off && i.hues.is_none();
        match k.key {
            Key::Esc => self.close_menu(),
            Key::Left | Key::Back => self.menu_back(),
            Key::Up | Key::Down => {
                let d = if k.key == Key::Down { 1 } else { n - 1 };
                let mut i = m.pick.unwrap_or(if d == 1 { n - 1 } else { 0 });
                for _ in 0..n {
                    i = (i + d) % n;
                    if ok(&m.items[i]) {
                        m.pick = Some(i);
                        break;
                    }
                }
                // the chosen line stays in sight
                let top: f32 = m.items[..i].iter().map(|i| i.tall()).sum();
                let room = m.r.h - 12.0 - if m.title.is_empty() { 0.0 } else { 32.0 };
                m.scroll = m.scroll.clamp((top + m.items[i].tall() - room).max(0.0), top.max(0.0));
            }
            Key::Right => {
                if let Some(i) = m.pick.filter(|&i| m.items[i].mark == Mark::More) {
                    self.pick(i);
                }
            }
            Key::Enter | Key::Char(' ') if !k.again => {
                if let Some(i) = m.pick {
                    self.pick(i);
                }
            }
            _ => {}
        }
    }

    /// Moves the chosen clips by keys.
    fn nudge_clips(&mut self, bars: f64, tracks: i32) {
        let own = self.picked();
        let n = self.song.tracks.len() as i32;
        if own.iter().any(|c| c.at + bars < -1e-6 || !(0..n).contains(&(c.track as i32 + tracks))) {
            return;
        }
        self.mark();
        for c in self.song.clips.iter_mut().filter(|c| self.li.sel.contains(&c.uid)) {
            self.li.drift.entry(c.uid).or_insert([c.at as f32, c.track as f32, 0.0]);
            c.at = (c.at + bars).max(0.0);
            c.track = (c.track as i32 + tracks) as u16;
        }
        self.edited(true);
    }

    /// Files that were dropped on the window.
    pub fn dropped(&mut self, files: Vec<PathBuf>) {
        if let Some(p) = files.iter().find(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("beatai"))) {
            self.pending = Some(p.clone());
            self.run(Op::OpenPending);
            return;
        }
        self.spot = match self.carried_spot() {
            Some(s) => s,
            None => ((self.pos / BAR).floor(), usize::MAX),
        };
        self.import(files);
    }
    /// The place in the playlist under the pointer, if it is over one.
    fn carried_spot(&self) -> Option<(f64, usize)> {
        let (x, y) = self.seen_at;
        (self.view == PLAYLIST && x > self.g.l + HEAD && y > TOP && y < self.h - 90.0).then(|| (self.bar_at(x).floor().max(0.0), self.lane_at(y).max(0) as usize))
    }
}
