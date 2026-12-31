//! Everything that opens on top: menus, questions, notices, hints, and the lens that slides over the tabs.

use crate::app::*;
use crate::gfx::*;
use crate::input::Drag;
use crate::roll::{GRIDS, SCALES};
use crate::song::*;
use crate::sounds::{Group, PRESETS};
use crate::ui::*;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Page {
    Song,
    Recent,
    Settings,
    Look,
    Output,
    Input,
    Frames,
    /// the channels, to choose which one the piano roll shows
    Voices,
    Pattern,
    Length(u16),
    Channel(u16),
    Fill(u16),
    Sound(u16),
    Track(u16),
    Marker(u16),
    Clip,
    Lane,
    LanePattern,
    LaneCurve,
    LaneParam(u16),
    Ruler,
    Record,
    Roll,
    Scale,
    Key,
}

pub struct Dialog {
    pub title: String,
    pub body: String,
    pub buttons: Vec<(String, Op)>,
}

pub struct Toast {
    pub text: String,
    /// when it leaves by itself
    pub until: f64,
    pub op: Option<(String, Op)>,
}

const PAD: f32 = 6.0;

impl App {
    fn page(&self, p: Page) -> (String, Vec<Item>) {
        fn i(label: impl Into<String>, op: Op) -> Item {
            Item::new(label, op)
        }
        let mac = cfg!(target_os = "macos");
        let (title, items) = match p {
            Page::Song => ("", vec![
                i("Rename song…", Op::Rename(Thing::Song)),
                i("New song", Op::New).keys("cmd+N").gap(),
                i("Open…", Op::Open).keys("cmd+O"),
                i("Open recent", Op::Page(Page::Recent)).more().off(self.set.recent.is_empty()),
                i("Open the demo song", Op::Demo),
                i("Save", Op::Save).keys("cmd+S").gap(),
                i("Save as…", Op::SaveAs).keys("shift+cmd+S"),
                i("Import audio…", Op::Import).keys("cmd+I").gap(),
                i("Export as WAV…", Op::Export).keys("cmd+E"),
                i("Export every channel…", Op::Stems),
                i("Settings", Op::Page(Page::Settings)).more().gap(),
            ]),
            Page::Recent => ("Recent songs", self.set.recent.iter().take(10).enumerate().map(|(k, p)| i(p.file_stem().map_or(String::new(), |s| s.to_string_lossy().into_owned()), Op::Recent(k as u8))).collect()),
            Page::Settings => ("Settings", vec![
                i("Look", Op::Page(Page::Look)).more(),
                i("Clearer panels", Op::Solid).tick(self.set.solid),
                i("Sound output", Op::Page(Page::Output)).more().gap(),
                i("Microphone", Op::Page(Page::Input)).more(),
                i("Sound delay", Op::Page(Page::Frames)).more(),
                i("Stop all sound", Op::Panic).gap(),
                i("Full screen", Op::FullScreen).keys(if mac { "ctrl+cmd+F" } else { "F11" }),
            ]),
            Page::Look => ("Look", ["Like the system", "Light", "Dark"].into_iter().enumerate().map(|(k, n)| i(n, Op::Look(k as u8)).tick(self.set.look == k as u8)).collect()),
            Page::Output => ("Sound output", std::iter::once(i("Like the system", Op::Output(0)).tick(self.set.output.is_none())).chain(self.outputs.iter().enumerate().map(|(k, n)| i(n.clone(), Op::Output(k as u8 + 1)).tick(self.set.output.as_ref() == Some(n)))).collect()),
            Page::Input => ("Microphone", std::iter::once(i("Like the system", Op::Input(0)).tick(self.set.input.is_none())).chain(self.inputs.iter().enumerate().map(|(k, n)| i(n.clone(), Op::Input(k as u8 + 1)).tick(self.set.input.as_ref() == Some(n)))).collect()),
            Page::Frames => ("Sound delay", [(128, "Shortest"), (256, "Short"), (512, "Safe"), (1024, "Safest")].into_iter().map(|(n, s)| i(s, Op::Frames(n)).keys(&format!("{n} samples")).tick(self.set.frames == n as u32)).collect()),
            Page::Voices => {
                let mut v: Vec<Item> = self.song.channels.iter().enumerate().map(|(k, c)| i(c.name.clone(), Op::ChRoll(k as u16)).dot(c.hue.rgb())).collect();
                v.push(i("Song", Op::Page(Page::Song)).more().gap());
                ("Edit another channel", v)
            }
            Page::Pattern => {
                let n = self.pat as u16;
                let mut v: Vec<Item> = self.song.patterns.iter().enumerate().map(|(k, p)| i(p.name.clone(), Op::PatPick(k as u16)).dot(p.hue.rgb()).keys(if k == self.pat { "✓" } else { "" })).collect();
                v.push(i("New pattern", Op::PatNew).gap());
                v.push(i("Duplicate this pattern", Op::PatCopy(n)));
                v.push(i("Rename…", Op::Rename(Thing::Pattern(n))));
                v.push(i("Length", Op::Page(Page::Length(n))).more());
                v.push(self.hues(Thing::Pattern(n)));
                v.push(i("Delete this pattern", Op::PatDelete(n)).grave().gap());
                ("", v)
            }
            Page::Length(n) => {
                let len = self.song.patterns[n as usize].len;
                let mut v: Vec<Item> = [1u16, 2, 3, 4, 8, 16, 32].into_iter().map(|b| i(format!("{b} bar{}", if b > 1 { "s" } else { "" }), Op::PatBars(n, b)).tick(len == b as u32 * 16)).collect();
                v.push(i("Double it, notes and all", Op::PatDouble(n)).gap().off(len > 32 * 16));
                ("Length", v)
            }
            Page::Channel(c) => {
                let ch = &self.song.channels[c as usize];
                let rows = self.song.channels.len() as u16;
                ("", vec![
                    i("Shape the sound", Op::ChEdit(c)),
                    i("Open in the piano roll", Op::ChRoll(c)),
                    i("Fill steps", Op::Page(Page::Fill(c))).more().gap(),
                    i("Clear its notes", Op::ChClear(c)),
                    i("Mute", Op::Mute(c)).tick(ch.mute).gap(),
                    i("Solo", Op::Solo(c)).tick(ch.solo),
                    i("Rename…", Op::Rename(Thing::Channel(c))).gap(),
                    i("Duplicate", Op::ChCopy(c)),
                    i("Move up", Op::ChMove(c, -1)).off(c == 0),
                    i("Move down", Op::ChMove(c, 1)).off(c + 1 >= rows),
                    self.hues(Thing::Channel(c)),
                    i("Delete channel", Op::ChDelete(c)).grave().gap(),
                ])
            }
            Page::Fill(c) => ("Fill steps", [(1, "Every step"), (2, "Every 2 steps"), (4, "Every beat"), (8, "Every 2 beats")].into_iter().map(|(n, s)| i(s, Op::ChFill(c, n))).collect()),
            Page::Sound(c) => {
                let now = &self.song.channels[c as usize].sound;
                let mut v = vec![];
                for g in Group::ALL {
                    let mut gap = !v.is_empty(); // a line between the groups
                    for (k, p) in PRESETS.iter().enumerate().filter(|(_, p)| p.group == g && p.kind.ambient() == crate::sounds::is_ambient(now)) {
                        let it = i(p.name, Op::ChSound(c, k as u8)).dot(p.hue.rgb()).keys(if *now == Sound::Preset(p.name.into()) { "✓" } else { "" });
                        v.push(if std::mem::take(&mut gap) { it.gap() } else { it });
                    }
                }
                ("Sound", v)
            }
            Page::Track(t) => {
                let n = self.song.tracks.len() as u16;
                ("", vec![
                    i("Rename…", Op::Rename(Thing::Track(t))),
                    i("Mute", Op::TrMute(t)).tick(self.song.tracks[t as usize].mute),
                    i("Move up", Op::TrMove(t, -1)).off(t == 0).gap(),
                    i("Move down", Op::TrMove(t, 1)).off(t + 1 >= n),
                    self.hues(Thing::Track(t)),
                    i("Delete track", Op::TrDelete(t)).grave().gap().off(n < 2),
                ])
            }
            Page::Marker(m) => ("", vec![i("Rename…", Op::Rename(Thing::Marker(m))), i("Delete marker", Op::MarkDelete(m)).grave()]),
            Page::Clip => {
                let own = self.picked();
                let pat = own.iter().any(|c| matches!(c.body, Body::Pattern(_)));
                let curve = own.iter().all(|c| matches!(c.body, Body::Curve { .. }));
                ("", vec![
                    i(if pat { "Open in the piano roll" } else { "Shape the sound" }, Op::ClipOpen),
                    i("Make it its own pattern", Op::ClipUnique).off(!pat),
                    i("Cut", Op::Cut).keys("cmd+X").gap(),
                    i("Copy", Op::Copy).keys("cmd+C"),
                    i("Duplicate", Op::Duplicate).keys("cmd+D"),
                    i("Split here", Op::Split).keys("cmd+K").off(curve),
                    i("Loop this part", Op::LoopHere).gap(),
                    i("Delete", Op::Delete).keys("Delete").grave().gap(),
                ])
            }
            Page::Lane => ("", vec![
                i(format!("Add “{}” here", self.song.patterns[self.pat].name), Op::PutPattern(self.pat as u16)),
                i("Add another pattern", Op::Page(Page::LanePattern)).more(),
                i("Add a curve", Op::Page(Page::LaneCurve)).more().off(self.song.channels.is_empty()),
                i("Import audio…", Op::Import).keys("cmd+I"),
                i("Paste", Op::Paste).keys("cmd+V").gap().off(!matches!(self.board, Board::Clips(_))),
                i("Select all", Op::SelectAll).keys("cmd+A"),
            ]),
            Page::LanePattern => ("Add a pattern", self.song.patterns.iter().enumerate().map(|(k, p)| i(p.name.clone(), Op::PutPattern(k as u16)).dot(p.hue.rgb())).collect()),
            Page::LaneCurve => ("Curve for", self.song.channels.iter().enumerate().map(|(k, c)| i(c.name.clone(), Op::Page(Page::LaneParam(k as u16))).dot(c.hue.rgb())).collect()),
            Page::LaneParam(c) => ("It moves", Param::ALL.into_iter().map(|p| i(p.name(), Op::PutCurve(c, p))).collect()),
            Page::Ruler => ("", vec![
                i("Add a marker here", Op::MarkHere),
                i("Loop", Op::Loop).tick(self.song.loop_on).keys("L").gap(),
                i("Loop the chosen clips", Op::LoopHere).off(self.li.sel.is_empty()),
            ]),
            Page::Record => ("Record", vec![
                i("Notes from keys or MIDI", Op::RecNotes).tick(!self.rec_mic),
                i("Microphone", Op::RecMic).tick(self.rec_mic),
                i("Count in one bar first", Op::CountIn).tick(self.set.count_in).gap(),
                i("Put notes on the grid", Op::SnapRec).tick(self.set.snap_rec),
                i("Choose microphone", Op::Page(Page::Input)).more().gap(),
            ]),
            Page::Roll => {
                let mut v: Vec<Item> = GRIDS.iter().enumerate().map(|(k, g)| i(g.0, Op::Grid(k as u8)).tick(self.ro.grid == k as u8)).collect();
                v.push(i("Scale", Op::Page(Page::Scale)).more().gap());
                v.push(i("Key", Op::Page(Page::Key)).more().off(self.song.scale == 0));
                v.push(i("Show other notes", Op::Ghosts).tick(self.ro.ghosts));
                v.push(i("Put notes on the grid", Op::Quantise).keys("Q").gap());
                v.push(i("Length of the pattern", Op::Page(Page::Length(self.ro.pat as u16))).more());
                ("Grid", v)
            }
            Page::Scale => ("Scale", SCALES.iter().enumerate().map(|(k, s)| i(s.0, Op::Scale(k as u8)).tick(self.song.scale == k as u8)).collect()),
            Page::Key => ("Key", NOTE.iter().enumerate().map(|(k, n)| i(*n, Op::Key(k as u8)).tick(self.song.key == k as u8)).collect()),
        };
        (title.to_string(), items)
    }
    fn hues(&self, t: Thing) -> Item {
        let now = match t {
            Thing::Pattern(i) => self.song.patterns[i as usize].hue,
            Thing::Channel(i) => self.song.channels[i as usize].hue,
            Thing::Track(i) => self.song.tracks[i as usize].hue,
            _ => Hue::Coral,
        };
        let mut it = Item::new("", Op::Paint(t, 0)).gap();
        it.hues = Hue::ALL.iter().position(|h| *h == now).map(|p| p as u8);
        it
    }

    fn menu_size(&mut self, title: &str, items: &[Item]) -> (f32, f32) {
        let marks = items.iter().any(|i| matches!(i.mark, Mark::Tick(_) | Mark::Dot(_)));
        let u = self.u();
        let mut w: f32 = 190.0;
        for i in items {
            let l = u.d.text.width(&i.label, 13.0, 500);
            let k = if i.keys.is_empty() { 0.0 } else { u.d.text.width(&i.keys, 12.0, 400) + 26.0 };
            w = w.max(l + k + 24.0 + PAD * 2.0 + if marks { 20.0 } else { 0.0 } + if i.mark == Mark::More { 28.0 } else { 0.0 });
            if i.hues.is_some() {
                w = w.max(226.0);
            }
        }
        w = w.max(u.d.text.width(title, 12.0, 600) + 64.0);
        let h = items.iter().map(|i| i.tall()).sum::<f32>() + PAD * 2.0 + if title.is_empty() { 0.0 } else { 32.0 };
        (w.min(340.0).ceil(), h.min(self.h - 24.0))
    }

    pub fn open_menu(&mut self, p: Page, from: Rect) {
        self.end_typing(true);
        if matches!(p, Page::Output | Page::Input) {
            (self.outputs, self.inputs) = crate::io::devices();
        }
        let (title, items) = self.page(p);
        if items.is_empty() {
            return;
        }
        let (w, h) = self.menu_size(&title, &items);
        // from a pressed place it grows out of a drop
        let point = from.w <= 1.0;
        let from = if point { rect(from.x - 9.0, from.y - 9.0, 18.0, 18.0) } else { from };
        let below = from.bottom() + if point { -8.0 } else { 6.0 };
        let mut y = below;
        if y + h > self.h - 12.0 {
            let above = from.y - h - if point { -8.0 } else { 6.0 };
            y = if above >= 12.0 { above } else { (self.h - 12.0 - h).max(12.0) };
        }
        let left = if point { from.mid().0 } else { from.x };
        let x = left.min(self.w - w - 12.0).max(12.0);
        let r = rect(x, y, w, h);
        let mut open = Spring::new(0.0, 330.0, 0.76);
        open.to = 1.0;
        self.gone = None;
        self.menu = Some(Menu { title, items, from, r, open, was: r, turn: Spring::new(1.0, 330.0, 0.82), scroll: 0.0, pick: None, back: vec![] });
        self.poke();
    }
    /// Turns the open menu to another page.
    fn turn_menu(&mut self, p: Page) {
        if matches!(p, Page::Output | Page::Input) {
            (self.outputs, self.inputs) = crate::io::devices();
        }
        let (title, items) = self.page(p);
        let Some(m) = &mut self.menu else { return };
        let old = (std::mem::replace(&mut m.title, title), std::mem::replace(&mut m.items, items));
        m.back.push(old);
        self.fit_menu();
    }
    pub fn menu_back(&mut self) {
        let Some(m) = &mut self.menu else { return };
        if let Some((t, i)) = m.back.pop() {
            (m.title, m.items) = (t, i);
            self.fit_menu();
        }
    }
    fn fit_menu(&mut self) {
        let Some(m) = self.menu.take() else { return };
        let (w, h) = self.menu_size(&m.title, &m.items);
        let shown = m.was.to(m.r, m.turn.v);
        // grows from the corner that is nearest to where it came from
        let up = m.r.y < m.from.y;
        let y = if up { m.r.bottom() - h } else { m.r.y }.min(self.h - 12.0 - h).max(12.0);
        let r = rect(m.r.x.min(self.w - w - 12.0).max(12.0), y, w, h);
        let mut turn = m.turn;
        (turn.v, turn.to, turn.d) = (0.0, 1.0, 0.0);
        self.menu = Some(Menu { was: shown, r, turn, scroll: 0.0, pick: None, ..m });
        self.poke();
    }
    pub fn close_menu(&mut self) {
        if let Some(mut m) = self.menu.take() {
            m.open.to = 0.0;
            self.gone = Some(m);
            self.poke();
        }
    }

    /// Runs the line under the pointer, or turns to its page.
    pub fn pick(&mut self, i: usize) {
        let Some(it) = self.menu.as_ref().and_then(|m| m.items.get(i)).cloned() else { return };
        if it.off || it.hues.is_some() {
            return;
        }
        if let Op::Page(p) = it.op {
            self.turn_menu(p);
            return;
        }
        self.name_r = self.menu.as_ref().map_or(Rect::default(), |m| m.from);
        self.close_menu();
        self.from_menu = true;
        self.run(it.op);
        self.from_menu = false;
    }
    pub fn pick_hue(&mut self, h: usize) {
        let thing = self.menu.as_ref().and_then(|m| m.items.iter().find_map(|i| if let (Op::Paint(t, _), Some(_)) = (i.op, i.hues) { Some(t) } else { None }));
        if let Some(t) = thing {
            self.run(Op::Paint(t, h as u8));
            if let Some(i) = self.menu.as_mut().and_then(|m| m.items.iter_mut().find(|i| i.hues.is_some())) {
                i.hues = Some(h as u8);
            }
        }
    }

    pub fn ask(&mut self, title: &str, body: &str, buttons: &[(&str, Op)]) {
        self.close_menu();
        self.end_typing(true);
        self.dialog = Some(Dialog { title: title.into(), body: body.into(), buttons: buttons.iter().map(|(s, o)| (s.to_string(), *o)).collect() });
        self.mo.ask.set(0.0);
        self.mo.ask.to = 1.0;
        self.poke();
    }
    pub fn tell(&mut self, s: impl Into<String>) {
        self.toast = Some(Toast { text: s.into(), until: self.time + 4.0, op: None });
        self.mo.toast.to = 1.0;
        self.poke();
    }
    pub fn say_at(&mut self, r: Rect, s: String) {
        self.bubble = Some((r, s));
    }

    pub fn step_menus(&mut self, dt: f32) -> bool {
        let calm = self.u().calm;
        let mut busy = false;
        for m in [&mut self.menu, &mut self.gone].into_iter().flatten() {
            busy |= m.open.step(dt, calm) | m.turn.step(dt, calm);
        }
        if self.gone.as_ref().is_some_and(|m| m.open.still() || m.open.v < 0.02) {
            self.gone = None;
        }
        if self.lower > 0.0 && self.time > self.lower {
            self.lower = 0.0;
            self.mo.lift.to = 0.0;
            busy = true;
        }
        if self.toast.as_ref().is_some_and(|t| self.time > t.until) && self.mo.toast.to > 0.0 {
            self.mo.toast.to = 0.0;
            busy = true;
        }
        if self.mo.toast.to == 0.0 && self.mo.toast.v < 0.01 {
            self.toast = None;
        }
        // a hint after resting on something for a moment
        let u = self.ui.as_ref().unwrap();
        let on = if u.held.is_none() && self.menu.is_none() && self.dialog.is_none() { u.hot } else { None };
        let has = on.is_some_and(|a| u.zones.iter().rev().any(|z| z.act == a && !z.tip.is_empty()));
        match (&self.tip, on) {
            (Some((a, _)), Some(b)) if *a == b => {
                if has && self.time - self.tip.unwrap().1 > 0.65 && self.mo.tip.to == 0.0 {
                    self.mo.tip.to = 1.0;
                    busy = true;
                }
            }
            _ => {
                if self.mo.tip.to > 0.0 {
                    self.mo.tip.to = 0.0;
                    busy = true;
                }
                if self.mo.tip.v < 0.02 || !has {
                    self.tip = on.filter(|_| has).map(|a| (a, self.time));
                }
            }
        }
        busy | (self.tip.is_some() && self.mo.tip.to == 0.0)
    }

    /* ───────── drawing ───────── */

    pub fn draw_over(&mut self, ui: &mut Ui) {
        // while a knob is held, its value floats beside it
        if let Drag::Dial { dial, .. } = self.drag {
            if let Some(z) = ui.zones.iter().rev().find(|z| z.act == Act::Dial(dial) && z.r.h < 100.0) {
                self.bubble = Some((z.r, format!("{} {}", dial.name(), dial.say(&self.song))));
            }
        }
        let up = self.mo.lift.v.clamp(0.0, 1.0);
        let carried = self.carry.filter(|c| c.out);
        let asking = self.dialog.is_some() || self.mo.ask.v > 0.01;
        let any = up > 0.01 || self.menu.is_some() || self.gone.is_some() || asking || self.mo.toast.v > 0.01 || self.mo.tip.v > 0.01 || self.bubble.is_some() || carried.is_some() || matches!(self.typing, Typing::Name(_));
        if !any {
            return;
        }
        let th = ui.th;
        if asking {
            ui.d.b(0.0, 0.0, self.w, self.h, BLACK, mix(0.22, 0.42, th.dark) * self.mo.ask.v.clamp(0.0, 1.0), 0.0);
        }
        ui.d.stage();
        if up > 0.01 {
            let r = self.g.tabs;
            let sw = (r.w - 8.0) / 3.0;
            let (g, st) = (7.0 * up, (self.mo.tab.d.abs() * 2.2).min(12.0));
            let q = rect(r.x + 4.0 + self.mo.tab.v * sw - g - st / 2.0, r.y + 4.0 - g + st * 0.15, sw + g * 2.0 + st, r.h - 8.0 + g * 2.0 - st * 0.3);
            ui.d.glass(&[Melt { r: q, round: q.h / 2.0, frost: 0.0, tint: [1.0, 1.0, 1.0, 0.05] }], LENS, &th, Look { a: up, mag: 0.07, hi: 1.3, ..Default::default() });
        }
        if let Some((r, s)) = self.bubble.take() {
            self.hint(ui, r, &s, 1.0, true);
        }
        if let (Some((a, _)), true) = (self.tip, self.mo.tip.v > 0.01) {
            if let Some((r, s)) = ui.zones.iter().rev().find(|z| z.act == a).map(|z| (z.r, z.tip)) {
                self.hint(ui, r, s, self.mo.tip.v, false);
            }
        }
        if let Some(c) = carried {
            let (name, hue) = self.src_name(c.src);
            let tw = ui.d.text.width(&name, 13.0, 600);
            let r = rect(ui.at.0 + 10.0, ui.at.1 + 8.0, tw + 46.0, 34.0);
            ui.d.glass(&[Melt::pill(r, &th)], PILL, &th, Look::default());
            ui.d.dot(r.x + 18.0, r.y + 17.0, 9.0, hue, 1.0);
            ui.d.text(&name, r.x + 31.0, r.y + 17.0, 13.0, 600, th.ink, 1.0);
        }
        self.draw_toast(ui);
        if let Some(m) = self.gone.take() {
            self.draw_menu(ui, &m, false);
            self.gone = Some(m);
        }
        if let Some(m) = self.menu.take() {
            ui.zone(rect(0.0, 0.0, self.w, self.h), Act::Away, "");
            self.draw_menu(ui, &m, true);
            self.menu = Some(m);
        }
        if let Typing::Name(_) = self.typing {
            let w = 240.0;
            let f = self.name_r;
            let y = if f.bottom() + 50.0 > self.h - 12.0 { f.y - 50.0 } else { f.bottom() + 6.0 };
            let r = rect(f.x.min(self.w - w - 12.0).max(12.0), y.max(12.0), w, 44.0);
            ui.zone(rect(0.0, 0.0, self.w, self.h), Act::Away, "");
            ui.d.glass(&[Melt { r, round: 22.0, frost: 1.0, tint: th.panel }], PANEL, &th, Look::default());
            ui.zone(r, Act::Field, "");
            let mut f = std::mem::take(&mut self.name);
            ui.field(&mut f, rect(r.x + 18.0, r.y, r.w - 36.0, r.h), 15.0, 500, true, "Name", 1.0);
            self.name = f;
        }
        if asking {
            self.draw_dialog(ui);
        }
    }

    /// A small pill of glass with a few words, beside something.
    fn hint(&self, ui: &mut Ui, r: Rect, s: &str, a: f32, above: bool) {
        let th = ui.th;
        let tw = ui.d.text.width(s, 12.0, 500);
        let w = tw + 24.0;
        let up = above && r.y > 44.0 || r.bottom() + 40.0 > self.h;
        let y = if up { r.y - 34.0 } else { r.bottom() + 8.0 };
        let q = rect((r.x + r.w / 2.0 - w / 2.0).min(self.w - w - 8.0).max(8.0), y, w, 26.0);
        ui.d.glass(&[Melt { r: q, round: 13.0, frost: 1.0, tint: th.panel }], PILL, &th, Look { a, ..Default::default() });
        ui.d.text_at(s, q.x + w / 2.0, q.y + 13.0, 12.0, 500, th.ink, a, 0.5);
    }

    fn draw_menu(&self, ui: &mut Ui, m: &Menu, live: bool) {
        let th = ui.th;
        let t = m.open.v;
        let page = m.was.to(m.r, m.turn.v);
        let r = m.from.to(page, t);
        let k = t.clamp(0.0, 1.0);
        let round = mix(m.from.h.min(m.from.w) / 2.0, 18.0, k);
        ui.d.glass(&[Melt { r, round, frost: 1.0, tint: th.panel }], PANEL, &th, Look { a: smooth(0.0, 0.22, t), ..Default::default() });
        let a = smooth(0.5, 0.95, t) * smooth(0.0, 0.7, m.turn.v);
        if a < 0.01 {
            return;
        }
        ui.d.fade = a;
        let q = page;
        if live {
            ui.zone(q, Act::Menu, "");
        }
        let mut y = q.y + PAD;
        if !m.title.is_empty() {
            let back = !m.back.is_empty();
            let act = Act::Item(u16::MAX);
            if back {
                let (hv, _) = ui.feel(act);
                ui.d.b(q.x + PAD, y, q.w - 2.0 * PAD, 28.0, th.ink, th.f1 * hv, 12.0);
                ui.d.icon(Icon::Left, q.x + PAD + 13.0, y + 14.0, 13.0, th.ink, 0.8);
                if live {
                    ui.zone(rect(q.x, y, q.w, 30.0), act, "");
                }
            }
            ui.d.text(&m.title, q.x + PAD + if back { 24.0 } else { 12.0 }, y + 14.0, 12.0, 600, th.ink, INK2);
            y += 32.0;
        }
        let list = rect(q.x, y, q.w, q.bottom() - PAD - y);
        let tall: f32 = m.items.iter().map(|i| i.tall()).sum();
        let more = tall - list.h > 1.0;
        ui.d.clip(rect(r.x, list.y - if more { 0.0 } else { 4.0 }, r.w, list.h + if more { 0.0 } else { 8.0 }), if more && m.scroll < tall - list.h - 1.0 { 16.0 } else { 0.0 }, if more && m.scroll > 1.0 { 16.0 } else { 0.0 });
        y -= m.scroll;
        let marks = m.items.iter().any(|i| matches!(i.mark, Mark::Tick(_) | Mark::Dot(_)));
        for (i, it) in m.items.iter().enumerate() {
            if it.gap {
                if i > 0 {
                    ui.d.b(q.x + PAD + 12.0, y + 4.0, q.w - 2.0 * PAD - 24.0, 1.0, th.ink, 0.12, 0.0);
                }
                y += 9.0;
            }
            if let Some(now) = it.hues {
                for (k, h) in Hue::ALL.into_iter().enumerate() {
                    let (cx, cy) = (q.x + PAD + 22.0 + (k % 7) as f32 * 29.0, y + 17.0 + (k / 7) as f32 * 29.0);
                    let act = Act::Hue(k as u8);
                    let (hv, s) = ui.feel(act);
                    ui.d.dot(cx, cy, 18.0 * s * (1.0 + 0.12 * hv), h.rgb(), 1.0);
                    if k as u8 == now {
                        ui.d.ring(cx - 12.0, cy - 12.0, 24.0, 24.0, th.ink, 0.9, 12.0, 1.6);
                    }
                    if live {
                        ui.zone(rect(cx - 14.5, cy - 14.5, 29.0, 29.0), act, "");
                    }
                }
                y += 64.0;
                continue;
            }
            let on = live && !it.off && m.pick == Some(i);
            let ra = if it.off { 0.36 } else { 1.0 };
            if on {
                ui.d.b(q.x + PAD, y, q.w - 2.0 * PAD, ROW, th.ink, th.f2, 12.0);
            }
            let x = q.x + PAD + 12.0;
            let cy = y + ROW / 2.0;
            let lx = if marks { x + 20.0 } else { x };
            match it.mark {
                Mark::Tick(true) => ui.d.icon(Icon::Check, x + 5.0, cy, 14.0, th.ink, ra),
                Mark::Dot(c) => ui.d.dot(x + 5.0, cy, 9.0, c, 1.0),
                Mark::More => ui.d.icon(Icon::Right, q.right() - PAD - 14.0, cy, 13.0, th.ink, 0.6 * ra),
                _ => {}
            }
            let keys = if it.keys.is_empty() { 0.0 } else { ui.d.text_at(&it.keys, q.right() - PAD - 12.0, cy, 12.0, 400, th.ink, 0.6 * ra, 1.0) + 14.0 };
            ui.d.fit(&it.label, lx, cy, q.right() - PAD - 12.0 - keys - lx, 13.0, 500, if it.grave { blend(th.ink, REC, 0.86) } else { th.ink }, ra);
            if live {
                let z = rect(q.x, y, q.w, ROW).cut(list);
                if z.h > 1.0 {
                    ui.zone(z, Act::Item(i as u16), "");
                }
            }
            y += ROW;
        }
        ui.d.unclip();
        ui.d.fade = 1.0;
    }

    fn draw_toast(&mut self, ui: &mut Ui) {
        let v = self.mo.toast.v;
        let Some(t) = self.toast.as_ref().filter(|_| v > 0.01) else { return };
        let th = ui.th;
        let part = self.job.as_ref().map(|j| j.part());
        let tw = ui.d.text.width(&t.text, 13.0, 500);
        let bw = t.op.as_ref().map_or(0.0, |o| ui.d.text.width(&o.0, 13.0, 600) + 26.0);
        let w = tw + 36.0 + if bw > 0.0 { bw + 4.0 } else { 0.0 } + if part.is_some() { 96.0 } else { 0.0 };
        let mid = (self.g.l + self.w) / 2.0;
        let r = rect((mid - w / 2.0).min(self.w - w - 8.0).max(8.0), mix(20.0, 64.0, v), w, 40.0);
        let a = v.clamp(0.0, 1.0);
        ui.d.glass(&[Melt { r, round: 20.0, frost: 1.0, tint: th.panel }], PANEL, &th, Look { a, ..Default::default() });
        ui.d.fade = smooth(0.4, 0.95, v);
        let cy = r.y + 20.0;
        ui.d.text(&t.text, r.x + 18.0, cy, 13.0, 500, th.ink, 1.0);
        let mut x = r.x + 18.0 + tw + 14.0;
        if let Some(p) = part {
            ui.d.b(x, cy - 2.5, 82.0, 5.0, th.ink, th.f1, 2.5);
            ui.d.b(x, cy - 2.5, (82.0 * p).max(5.0), 5.0, th.ink, 1.0, 2.5);
            x += 96.0;
        }
        if let Some((label, op)) = &t.op {
            let act = Act::Do(*op);
            let (hv, _) = ui.feel(act);
            let b = rect(x - 6.0, r.y + 6.0, bw, 28.0);
            ui.d.fill(b, th.ink, th.f1 + (th.f2 - th.f1) * hv, 14.0);
            ui.d.text_at(label, b.x + bw / 2.0, cy, 13.0, 600, th.ink, 1.0, 0.5);
            ui.zone(b, act, "");
        }
        ui.d.fade = 1.0;
    }

    fn draw_dialog(&mut self, ui: &mut Ui) {
        let v = self.mo.ask.v;
        if v < 0.01 && self.mo.ask.to == 0.0 {
            self.dialog = None;
            return;
        }
        let Some(d) = &self.dialog else { return };
        let th = ui.th;
        let w = 388.0;
        let lines = wrap(ui, &d.body, w - 52.0, 13.0);
        let h = 126.0 + lines.len() as f32 * 18.0;
        let k = mix(0.9, 1.0, v);
        let full = rect((self.w - w) / 2.0, (self.h - h) / 2.0 - 30.0, w, h);
        let r = rect(full.x + w * (1.0 - k) / 2.0, full.y + h * (1.0 - k) / 2.0, w * k, h * k);
        // once it is answered it only fades; what lies behind it can be used again
        let live = self.mo.ask.to > 0.0;
        if live {
            ui.zone(rect(0.0, 0.0, self.w, self.h), Act::Away, "");
            ui.zone(full, Act::Wall, "");
        }
        ui.d.glass(&[Melt { r, round: 26.0, frost: 1.0, tint: [th.panel[0], th.panel[1], th.panel[2], 0.72] }], PANEL, &th, Look { a: v.clamp(0.0, 1.0), ..Default::default() });
        ui.d.fade = smooth(0.4, 0.95, v);
        ui.d.fit(&d.title, full.x + 26.0, full.y + 34.0, w - 52.0, 16.0, 700, th.ink, 1.0);
        for (i, l) in lines.iter().enumerate() {
            ui.d.text(l, full.x + 26.0, full.y + 62.0 + i as f32 * 18.0, 13.0, 400, th.ink, 0.86);
        }
        // the main answer is on the right, where the hand goes
        let mut x = full.right() - 20.0;
        for (i, (label, _)) in d.buttons.iter().enumerate() {
            let act = Act::Button(i as u8);
            let (hv, k) = ui.feel(act);
            let bw = (ui.d.text.width(label, 13.0, 600) + 34.0).max(84.0);
            let b = rect(x - bw, full.bottom() - 52.0, bw, 34.0);
            let q = rect(b.x + bw * (1.0 - k) / 2.0, b.y + 17.0 * (1.0 - k), bw * k, 34.0 * k);
            let main = i == 0;
            ui.d.fill(q, th.ink, if main { 1.0 - 0.12 * hv } else { th.f1 + (th.f2 - th.f1) * hv }, 17.0);
            ui.d.text_at(label, b.x + bw / 2.0, b.y + 17.0, 13.0, 600, if main { th.bg } else { th.ink }, 1.0, 0.5);
            if live {
                ui.zone(b, act, "");
            }
            x -= bw + 8.0;
        }
        ui.d.fade = 1.0;
    }

    pub fn src_name(&self, s: Src) -> (String, Rgb) {
        match s {
            Src::Preset(i) => (PRESETS[i as usize].name.into(), PRESETS[i as usize].hue.rgb()),
            Src::Audio(i) => self.song.channels.get(i as usize).map_or((String::new(), BLACK), |c| (c.name.clone(), c.hue.rgb())),
        }
    }
}

/// Breaks text into lines no wider than `max`.
fn wrap(ui: &mut Ui, s: &str, max: f32, size: f32) -> Vec<String> {
    let mut out = vec![];
    for para in s.split('\n') {
        let mut line = String::new();
        for w in para.split(' ') {
            let next = if line.is_empty() { w.to_string() } else { format!("{line} {w}") };
            if ui.d.text.width(&next, size, 400) > max && !line.is_empty() {
                out.push(std::mem::replace(&mut line, w.to_string()));
            } else {
                line = next;
            }
        }
        out.push(line);
    }
    out
}
