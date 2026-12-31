//! What every command does.

use crate::app::*;
use crate::engine::Cmd;
use crate::gfx::*;
use crate::song::*;
use crate::sounds::{self, PRESETS};
use crate::ui::*;
use std::collections::HashSet;
use std::sync::Arc;

impl App {
    /// Goes on with `op` once the song is safe: asks first when there are changes that would be lost.
    fn guard(&mut self, op: Op) -> bool {
        if !self.dirty() {
            return true;
        }
        self.after = op;
        let name = self.song.name.clone();
        self.ask(&format!("Save the changes to “{name}”?"), "If you don’t save them, they are lost.", &[("Save", Op::SaveFirst), ("Cancel", Op::Dismiss), ("Don’t save", Op::DropChanges)]);
        false
    }

    pub fn run(&mut self, op: Op) {
        self.poke();
        if self.typing != Typing::No && matches!(op, Op::Cut | Op::Copy | Op::Paste | Op::SelectAll | Op::Delete | Op::Undo | Op::Redo | Op::Duplicate | Op::Split | Op::Quantise) {
            self.edit_text(op);
            return;
        }
        if self.typing != Typing::No && matches!(op, Op::New | Op::Demo | Op::Open | Op::Recent(_) | Op::Save | Op::SaveAs | Op::Import | Op::Export | Op::Stems | Op::Quit | Op::OpenPending) {
            self.end_typing(true); // a name that is being typed belongs to the song that is saved
        }
        match op {
            Op::Nothing => {}
            Op::Page(p) => {
                let from = self.ui.as_ref().and_then(|u| u.zones.iter().rev().find(|z| z.act == Act::Do(op)).map(|z| z.r)).unwrap_or(rect(self.w / 2.0, self.h / 2.0, 1.0, 1.0));
                self.open_menu(p, from);
            }
            Op::ClearFind => {
                self.find = Field::default();
                self.list_y = 0.0;
            }

            /* song */
            Op::New => {
                if self.guard(op) {
                    self.replace(Song::blank(), Default::default(), None);
                    self.view_first();
                }
            }
            Op::Demo => {
                if self.guard(op) {
                    self.replace(Song::demo(), Default::default(), None);
                    self.is_demo = true;
                    self.view_first();
                }
            }
            Op::Open => {
                if self.guard(op) {
                    self.wants.push(Want::File(Ask::Open, String::new()));
                }
            }
            Op::Recent(i) => {
                if self.guard(op) {
                    if let Some(p) = self.set.recent.get(i as usize).cloned() {
                        self.open_file(p);
                    }
                }
            }
            Op::Save => match self.path.clone() {
                Some(p) => self.save_to(p),
                None => self.wants.push(Want::File(Ask::Save, self.song.name.clone())),
            },
            Op::SaveAs => self.wants.push(Want::File(Ask::Save, self.song.name.clone())),
            Op::Import => {
                if !self.from_menu {
                    self.spot = ((self.pos / BAR).floor(), usize::MAX);
                }
                self.wants.push(Want::File(Ask::Import, String::new()));
            }
            Op::Export => self.wants.push(Want::File(Ask::Export, self.song.name.clone())),
            Op::Stems => self.wants.push(Want::File(Ask::Stems, self.song.name.clone())),
            Op::Quit => {
                if self.guard(op) {
                    self.close_down();
                    self.wants.push(Want::Quit);
                }
            }
            Op::Rename(t) => self.start_name(t),
            Op::Paint(t, h) => {
                let hue = Hue::ALL[h as usize % 13];
                self.mark();
                match t {
                    Thing::Pattern(i) => self.song.pattern(i as usize).hue = hue,
                    Thing::Channel(i) => self.song.channels[i as usize].hue = hue,
                    Thing::Track(i) => self.song.tracks[i as usize].hue = hue,
                    _ => {}
                }
                self.edited(false);
            }

            /* edit */
            Op::Undo => self.travel(true),
            Op::Redo => self.travel(false),
            Op::Cut => {
                self.copy();
                self.delete();
            }
            Op::Copy => self.copy(),
            Op::Paste => self.paste(),
            Op::Duplicate => self.duplicate(),
            Op::Delete => self.delete(),
            Op::SelectAll => {
                if self.view == ROLL {
                    let ch = self.ro.ch as u16;
                    self.ro.sel = self.song.patterns[self.ro.pat].notes.iter().filter(|n| n.ch == ch).map(|n| n.uid).collect();
                } else if self.view == PLAYLIST {
                    self.li.sel = self.song.clips.iter().map(|c| c.uid).collect();
                }
            }
            Op::Quantise => {
                if self.view == ROLL {
                    self.quantise();
                }
            }
            Op::Split => self.split(),

            /* view */
            Op::View(v) => {
                self.mo.lift.to = 1.0;
                self.lower = self.time + 0.21;
                self.show(v as usize);
            }
            Op::Side => {
                self.mo.side.to = 1.0 - self.mo.side.to;
                self.set.side = self.mo.side.to > 0.5;
                if self.typing == Typing::Search {
                    self.end_typing(true);
                }
            }
            Op::Rack => {
                self.mo.rack.to = 1.0 - self.mo.rack.to;
                self.rack_in[self.view] = self.mo.rack.to > 0.5;
            }
            Op::Look(n) => {
                self.set.look = n;
                self.apply_look(false);
            }
            Op::FlipLook => {
                self.set.look = if self.dark() { 1 } else { 2 };
                self.apply_look(false);
            }
            Op::Solid => self.set.solid = !self.set.solid,
            Op::FullScreen => self.wants.push(Want::FullScreen),
            Op::ZoomIn | Op::ZoomOut => {
                let k = if op == Op::ZoomIn { 1.25 } else { 0.8 };
                let x = (self.g.l + self.w) / 2.0;
                self.zoom(k, x);
            }

            /* playing */
            Op::Play => {
                if self.waiting {
                    self.stop_recording();
                } else {
                    let on = !self.playing;
                    self.play(on);
                    if !on && self.rec {
                        self.stop_recording();
                    }
                }
            }
            Op::ToStart => {
                self.seek(0.0);
                if !self.playing {
                    self.li.sx = 0.0;
                }
                self.follow = true;
            }
            Op::Loop => {
                self.mark();
                self.song.loop_on = !self.song.loop_on;
                self.edited(false);
            }
            Op::LoopHere => {
                let own = self.picked();
                if !own.is_empty() {
                    self.mark();
                    self.song.loop_at = own.iter().map(|c| c.at).fold(f64::MAX, f64::min);
                    self.song.loop_end = own.iter().map(|c| c.end()).fold(0.0, f64::max);
                    self.song.loop_on = true;
                    self.edited(false);
                }
            }
            Op::Metro => {
                self.metro = !self.metro;
                self.plan_old = true;
            }
            Op::Only => {
                self.only = !self.only;
                self.score_old = true;
                if self.only {
                    self.away = self.pos;
                    self.pos = 0.0;
                } else {
                    self.pos = self.away.min(self.end_step() - 1.0);
                }
                let to = self.pos;
                self.seek(to);
            }
            Op::Record => {
                if self.rec { self.stop_recording() } else { self.start_recording() }
            }
            Op::RecNotes | Op::RecMic => {
                let was = self.rec;
                if was {
                    self.stop_recording();
                    if self.playing {
                        self.play(false);
                    }
                }
                self.rec_mic = op == Op::RecMic;
                if was {
                    self.start_recording();
                }
            }
            Op::CountIn => self.set.count_in = !self.set.count_in,
            Op::SnapRec => self.set.snap_rec = !self.set.snap_rec,
            Op::Panic => self.send(Cmd::Hush),

            /* patterns */
            Op::PatNew => {
                self.mark();
                let n = (1..).find(|n| !self.song.patterns.iter().any(|p| p.name == format!("Pattern {n}"))).unwrap();
                let hue = Hue::nth(self.song.patterns.len());
                self.song.patterns.push(Arc::new(Pattern { name: format!("Pattern {n}"), hue, len: 16, notes: vec![] }));
                self.edited(true);
                self.take_pat(self.song.patterns.len() - 1);
            }
            Op::PatPick(i) => self.take_pat(i as usize),
            Op::PatPrev | Op::PatNext => {
                let n = self.song.patterns.len();
                self.take_pat((self.pat + if op == Op::PatNext { 1 } else { n - 1 }) % n);
            }
            Op::PatCopy(i) => {
                self.mark();
                let p = self.twin(i as usize);
                self.edited(true);
                self.take_pat(p);
            }
            Op::PatDelete(i) => {
                self.mark();
                if self.song.patterns.len() > 1 {
                    self.song.remove_pattern(i as usize);
                } else {
                    self.song.pattern(0).notes.clear();
                }
                self.settle();
                self.edited(true);
            }
            Op::PatBars(i, bars) => {
                self.mark();
                let p = self.song.pattern(i as usize);
                p.len = bars as u32 * 16;
                let len = p.len as f32;
                p.notes.retain(|n| n.at < len);
                p.notes.iter_mut().for_each(|n| n.len = n.len.min(len - n.at));
                (self.ro.zoom, self.ro.sx) = (1.0, 0.0);
                self.settle();
                self.edited(true);
            }
            Op::PatDouble(i) => {
                self.mark();
                let p = self.song.pattern(i as usize);
                let len = p.len as f32;
                p.len *= 2;
                let more: Vec<Note> = p.notes.iter().map(|n| Note { at: n.at + len, uid: uid(), ..*n }).collect();
                p.notes.extend(more);
                self.settle();
                self.edited(true);
            }
            Op::RackPage(d) => self.page = (self.page as i32 + d as i32).clamp(0, self.pages() as i32 - 1) as usize,

            /* channels */
            Op::ChEdit(i) => {
                let from = if self.name_r.w > 1.0 { self.name_r } else { rect(self.w - 60.0, 80.0, 30.0, 30.0) };
                self.edit_channel(i as usize, from);
            }
            Op::ChRoll(i) => {
                let p = if self.view == ROLL { self.roll_pat_for(i as usize) } else { self.pat };
                self.open_roll(p, i as usize);
            }
            Op::ChFill(i, n) => {
                self.mark();
                let root = sounds::root(&self.song.channels[i as usize].sound);
                let p = self.song.pattern(self.pat);
                p.notes.retain(|k| k.ch != i);
                let len = p.len;
                p.notes.extend((0..len).step_by(n as usize).map(|s| Note { ch: i, at: s as f32, len: 1.0, pitch: root, vel: if s % 4 == 0 { 0.9 } else { 0.72 }, uid: uid() }));
                self.edited(true);
            }
            Op::ChClear(i) => {
                self.mark();
                self.song.pattern(self.pat).notes.retain(|n| n.ch != i);
                self.edited(true);
            }
            Op::ChCopy(i) => {
                self.mark();
                let mut c = self.song.channels[i as usize].clone();
                c.id = self.song.fresh_id();
                c.name = self.free_name(&c.name);
                c.solo = false;
                self.song.channels.push(c);
                let last = self.song.channels.len() - 1;
                self.song.move_channel(last, i as usize + 1);
                self.ch = i as usize + 1;
                self.edited(true);
            }
            Op::ChMove(i, d) => {
                // steps over channels that the rack does not show
                let rows = self.rack_rows();
                let to = match rows.iter().position(|&r| r == i as usize) {
                    Some(k) if self.view != MIXER => rows.get((k as i32 + d as i32).max(0) as usize).copied(),
                    _ => Some((i as i32 + d as i32).clamp(0, self.song.channels.len() as i32 - 1) as usize),
                };
                if let Some(to) = to.filter(|t| *t != i as usize) {
                    self.mark();
                    self.song.move_channel(i as usize, to);
                    let new = |k: usize| if k == i as usize { to } else if (i as usize) < k && k <= to { k - 1 } else if to <= k && k < i as usize { k + 1 } else { k };
                    (self.ch, self.ro.ch, self.edit) = (new(self.ch), new(self.ro.ch), self.edit.map(new));
                    self.edited(true);
                }
            }
            Op::ChDelete(i) => {
                self.mark();
                if self.edit == Some(i as usize) {
                    self.mo.edit.set(0.0);
                    self.edit = None;
                }
                self.song.remove_channel(i as usize);
                for k in [&mut self.ch, &mut self.ro.ch] {
                    if *k > i as usize {
                        *k -= 1;
                    }
                }
                self.edit = self.edit.map(|e| if e > i as usize { e - 1 } else { e });
                self.settle();
                self.edited(true);
            }
            Op::ChSound(i, k) => {
                self.mark();
                let new = &PRESETS[k as usize];
                let c = &mut self.song.channels[i as usize];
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
                if was != new.root {
                    for p in &mut self.song.patterns {
                        if p.notes.iter().any(|n| n.ch == i && n.pitch == was) {
                            Arc::make_mut(p).notes.iter_mut().filter(|n| n.ch == i && n.pitch == was).for_each(|n| n.pitch = new.root);
                        }
                    }
                }
                self.edited(true);
                self.hear(i as usize, None, 0.85);
            }
            Op::ChReset(i) => {
                self.mark();
                self.song.channels[i as usize].shape = Shape::default();
                self.edited(false);
            }
            Op::Mute(i) => {
                self.mark();
                self.song.channels[i as usize].mute ^= true;
                self.edited(false);
            }
            Op::Solo(i) => {
                self.mark();
                self.song.channels[i as usize].solo ^= true;
                self.edited(false);
            }
            Op::AddSound => {
                self.mo.side.to = 1.0;
                self.set.side = true;
                self.typing = Typing::Search;
                self.find = Field::default();
                self.list_y = 0.0;
                self.wants.push(Want::Typing(true));
            }
            Op::CloseEdit => self.mo.edit.to = 0.0,

            /* playlist */
            Op::TrAdd => {
                self.mark();
                self.need_track(self.song.tracks.len());
                self.edited(false);
                self.show_track(self.song.tracks.len()); // with the line that adds one more
            }
            Op::TrMute(i) => {
                self.mark();
                self.song.tracks[i as usize].mute ^= true;
                self.edited(true);
            }
            Op::TrMove(i, d) => {
                let to = (i as i32 + d as i32).clamp(0, self.song.tracks.len() as i32 - 1) as usize;
                self.mark();
                for c in &self.song.clips {
                    self.li.drift.entry(c.uid).or_insert([c.at as f32, c.track as f32, 0.0]);
                }
                self.song.move_track(i as usize, to);
                self.edited(true);
            }
            Op::TrDelete(i) => {
                if self.song.tracks.len() > 1 {
                    self.mark();
                    self.song.remove_track(i as usize);
                    self.settle();
                    self.edited(true);
                }
            }
            Op::PutPattern(p) => {
                let (bar, track) = self.spot;
                self.put_pattern(p as usize, bar.floor(), track);
                self.set_pat(p as usize);
            }
            Op::PutCurve(ch, param) => {
                self.mark();
                let (bar, track) = self.spot;
                self.need_track(track);
                let c = &self.song.channels[ch as usize];
                let now = match param {
                    Param::Volume => c.vol,
                    Param::Pan => c.pan,
                    Param::Cutoff => c.shape.cut,
                    Param::Room => c.room,
                    Param::Echo => c.shape.echo,
                };
                let first = if param == Param::Cutoff { 0.35 } else { now };
                let clip = Clip { track: track as u16, at: bar.floor(), len: 4.0, off: 0.0, body: Body::Curve { ch, param, pts: vec![[0.0, first], [1.0, now]] }, uid: uid() };
                self.li.sel = [clip.uid].into();
                self.song.clips.push(clip);
                self.edited(true);
            }
            Op::ClipOpen => {
                if let Some(c) = self.picked().first() {
                    match c.body {
                        Body::Pattern(p) => {
                            let ch = self.lead(p as usize);
                            self.open_roll(p as usize, ch);
                        }
                        Body::Audio(ch) | Body::Curve { ch, .. } => self.edit_channel(ch as usize, self.name_r),
                    }
                }
            }
            Op::ClipUnique => {
                self.mark();
                let mut done: Vec<(u16, u16)> = vec![];
                for c in self.picked() {
                    if let Body::Pattern(p) = c.body {
                        let to = match done.iter().find(|d| d.0 == p) {
                            Some(d) => d.1,
                            None => {
                                let t = self.twin(p as usize) as u16;
                                done.push((p, t));
                                t
                            }
                        };
                        if let Some(k) = self.song.clips.iter_mut().find(|k| k.uid == c.uid) {
                            k.body = Body::Pattern(to);
                        }
                        self.pat = to as usize;
                    }
                }
                self.edited(true);
            }
            Op::MarkHere => {
                self.mark();
                let at = self.spot.0;
                self.song.markers.retain(|m| (m.at - at).abs() > 1e-6);
                self.song.markers.push(Marker { at, name: "Part".into() });
                self.song.markers.sort_by(|a, b| a.at.total_cmp(&b.at));
                let i = self.song.markers.iter().position(|m| m.at == at).unwrap_or(0);
                self.edited(false);
                self.name_r = rect(self.bar_x(at), 64.0, 20.0, 26.0);
                self.start_name(Thing::Marker(i as u16));
            }
            Op::MarkDelete(i) => {
                self.mark();
                self.song.markers.remove(i as usize);
                self.edited(false);
            }

            /* piano roll */
            Op::Grid(g) => self.ro.grid = g,
            Op::Scale(s) => {
                self.song.scale = s;
                self.changed();
            }
            Op::Key(k) => {
                self.song.key = k;
                self.changed();
            }
            Op::Ghosts => self.ro.ghosts = !self.ro.ghosts,

            /* devices */
            Op::Output(i) => {
                self.set.output = if i == 0 { None } else { self.outputs.get(i as usize - 1).cloned() };
                self.wants.push(Want::Sound);
            }
            Op::Input(i) => self.set.input = if i == 0 { None } else { self.inputs.get(i as usize - 1).cloned() },
            Op::Frames(n) => {
                self.set.frames = n as u32;
                self.wants.push(Want::Sound);
            }

            /* answers */
            Op::Dismiss => {
                self.mo.ask.to = 0.0;
                self.after = Op::Nothing;
            }
            Op::SaveFirst => {
                self.mo.ask.to = 0.0;
                self.run(Op::Save);
            }
            Op::DropChanges => {
                self.mo.ask.to = 0.0;
                self.saved = self.rev;
                self.go_on();
            }
            Op::Recover => {
                self.mo.ask.to = 0.0;
                self.recover();
            }
            Op::ForgetRecovered => {
                self.mo.ask.to = 0.0;
                self.forget_kept();
            }
            Op::OpenPending => {
                if self.guard(op) {
                    if let Some(p) = self.pending.take() {
                        self.open_file(p);
                    }
                }
            }
            Op::Reveal => {
                self.mo.toast.to = 0.0;
                if let Some(p) = self.shown.clone() {
                    self.wants.push(Want::Reveal(p));
                }
            }
            Op::StopExport => {
                if let Some(j) = &self.job {
                    j.stop();
                }
            }
        }
    }

    /// Runs what was waiting for the song to be saved.
    pub fn go_on(&mut self) {
        let op = std::mem::replace(&mut self.after, Op::Nothing);
        self.run(op);
    }

    fn view_first(&mut self) {
        if self.view != PLAYLIST {
            self.show(PLAYLIST);
        }
        self.center_roll();
    }

    /// Chooses a pattern, and shows it when the piano roll is open.
    fn take_pat(&mut self, p: usize) {
        self.set_pat(p);
        if self.view == ROLL && p != self.ro.pat {
            let has = self.song.patterns[p].notes.iter().any(|n| n.ch as usize == self.ro.ch);
            let ch = if has || self.song.patterns[p].notes.is_empty() { self.ro.ch } else { self.lead(p) };
            self.open_roll(p, ch);
        }
    }
    /// The pattern to show for a channel: this one if it plays there, else the first where it does.
    fn roll_pat_for(&self, ch: usize) -> usize {
        let plays = |p: &Arc<Pattern>| p.notes.iter().any(|n| n.ch as usize == ch);
        if plays(&self.song.patterns[self.ro.pat]) {
            return self.ro.pat;
        }
        let best = self.song.patterns.iter().enumerate().max_by_key(|(_, p)| p.notes.iter().filter(|n| n.ch as usize == ch).count());
        best.filter(|(_, p)| plays(p)).map_or(self.ro.pat, |b| b.0)
    }
    /// A copy of a pattern, with a name of its own.
    fn twin(&mut self, i: usize) -> usize {
        let mut p = (*self.song.patterns[i]).clone();
        p.notes.iter_mut().for_each(|n| n.uid = uid());
        let names: HashSet<String> = self.song.patterns.iter().map(|p| p.name.clone()).collect();
        p.name = numbered(&p.name, |n| names.contains(n));
        self.song.patterns.push(Arc::new(p));
        self.song.patterns.len() - 1
    }
    pub fn free_name(&self, name: &str) -> String {
        numbered(name, |n| self.song.channels.iter().any(|c| c.name == n))
    }

    /// Adds a sound from the browser: to the rack, or to the playlist when it is one long stretch.
    pub fn add_sound(&mut self, s: Src) {
        match s {
            Src::Preset(i) => {
                self.mark();
                let p = &PRESETS[i as usize];
                let ch = self.song.add_preset(p.name);
                self.ch = ch;
                self.edited(true);
                if p.kind.ambient() {
                    let bar = (self.pos / BAR).floor();
                    let t = self.free_track(bar, bar + 4.0);
                    self.put_audio(ch, bar, t);
                    self.tell(format!("“{}” is in the playlist, at bar {}.", p.name, bar as u32 + 1));
                } else {
                    self.show_rack();
                    self.rack_y = 1e6;
                }
                self.hear(ch, None, 0.85);
            }
            Src::Audio(ch) => {
                self.mark();
                let bar = (self.pos / BAR).floor();
                let t = self.free_track(bar, bar + 1.0);
                self.put_audio(ch as usize, bar, t);
                self.tell(format!("“{}” is in the playlist, at bar {}.", self.song.channels[ch as usize].name, bar as u32 + 1));
            }
        }
    }
    pub fn show_rack(&mut self) {
        if self.h > 560.0 {
            self.mo.rack.to = 1.0;
            self.rack_in[self.view] = true;
        }
    }
    /// Where a sound carried from the browser would land.
    pub fn carried_to(&self) -> Option<(f64, usize, String, f64)> {
        let c = self.carry.filter(|c| c.out)?;
        if self.view != PLAYLIST {
            return None;
        }
        let (x, y) = self.seen_at;
        if x < self.g.l + HEAD || y < TOP || (self.mo.rack.v > 0.5 && self.g.rack.has(x, y)) || y > self.h - 80.0 && self.g.dock.grow(8.0).has(x, y) {
            return None;
        }
        let bar = (self.bar_at(x) / self.snap()).floor().max(0.0) * self.snap();
        let long = match c.src {
            Src::Preset(i) => if PRESETS[i as usize].kind.ambient() { 4.0 } else { 1.0 },
            Src::Audio(i) => self.song.channels.get(i as usize).and_then(|c| self.sample_of(&c.sound)).map_or(4.0, |s| s.secs() / self.song.step_secs() / BAR),
        };
        Some((bar, self.lane_at(y).clamp(0, self.song.tracks.len() as i32) as usize, self.src_name(c.src).0, long))
    }

    /* ───────── names ───────── */

    fn start_name(&mut self, t: Thing) {
        if t == Thing::Song && !self.from_menu {
            self.name_r = rect(self.g.title, 13.0, 120.0, 39.0);
        }
        self.name = Field::with(&self.name_of(t));
        self.typing = Typing::Name(t);
        self.wants.push(Want::Typing(true));
    }
    /// Leaves the text field; `keep` takes over what was typed.
    pub fn end_typing(&mut self, keep: bool) {
        let was = std::mem::replace(&mut self.typing, Typing::No);
        if was == Typing::No {
            return;
        }
        self.wants.push(Want::Typing(false));
        self.poke();
        let Typing::Name(t) = was else { return };
        let s = self.name.text.trim().to_string();
        if !keep || s.is_empty() || s == self.name_of(t) {
            return;
        }
        if t == Thing::Tempo {
            if let Ok(v) = s.replace(',', ".").parse::<f32>() {
                self.mark();
                self.song.bpm = v.clamp(20.0, 300.0);
                self.edited(false);
            }
            return;
        }
        self.mark();
        let have = |i: u16, n: usize| (i as usize) < n;
        match t {
            Thing::Song => self.song.name = s,
            Thing::Pattern(i) if have(i, self.song.patterns.len()) => self.song.pattern(i as usize).name = s,
            Thing::Channel(i) if have(i, self.song.channels.len()) => self.song.channels[i as usize].name = s,
            Thing::Track(i) if have(i, self.song.tracks.len()) => self.song.tracks[i as usize].name = s,
            Thing::Marker(i) if have(i, self.song.markers.len()) => self.song.markers[i as usize].name = s,
            _ => {}
        }
        self.edited(false);
    }

    /* ───────── clips and notes ───────── */

    fn copy(&mut self) {
        if self.view == ROLL {
            let v = self.picked_notes();
            if !v.is_empty() {
                let from = v.iter().map(|n| n.at).fold(f32::MAX, f32::min);
                self.board = Board::Notes(v, from);
            }
        } else if self.view == PLAYLIST {
            let v = self.picked();
            if !v.is_empty() {
                self.board = Board::Clips(v);
            }
        }
    }

    fn paste(&mut self) {
        match (&self.board, self.view) {
            (Board::Clips(v), PLAYLIST) => {
                let v = v.clone();
                let least = v.iter().map(|c| c.at).fold(f64::MAX, f64::min);
                let top = v.iter().map(|c| c.track).min().unwrap_or(0) as usize;
                let (bar, track) = if self.from_menu { (self.spot.0, self.spot.1) } else { ((self.pos / BAR * 4.0).round() / 4.0, top) };
                self.mark();
                self.li.sel.clear();
                for mut c in v {
                    // what it pointed to may be gone by now
                    let ok = match &c.body {
                        Body::Pattern(p) => (*p as usize) < self.song.patterns.len(),
                        Body::Audio(ch) | Body::Curve { ch, .. } => (*ch as usize) < self.song.channels.len(),
                    };
                    if ok {
                        (c.uid, c.at) = (uid(), c.at - least + bar);
                        let t = c.track as usize - top + track;
                        self.need_track(t);
                        c.track = t as u16;
                        self.li.sel.insert(c.uid);
                        self.song.clips.push(c);
                    }
                }
                self.edited(true);
            }
            (Board::Notes(v, from), ROLL) => {
                let (v, from) = (v.clone(), *from);
                let p = &self.song.patterns[self.ro.pat];
                let (len, ch) = (p.len as f32, self.ro.ch as u16);
                // beside the originals when they are still here, else in the same place
                let here = p.notes.iter().any(|n| v.iter().any(|k| k.uid == n.uid));
                let wide = v.iter().map(|n| n.at + n.len).fold(0.0, f32::max) - from;
                let shift = if here { (wide / 4.0).ceil() * 4.0 } else { 0.0 };
                self.drop_notes(v, shift, ch, len);
            }
            _ => {}
        }
    }
    fn drop_notes(&mut self, v: Vec<Note>, shift: f32, ch: u16, len: f32) {
        let new: Vec<Note> = v.into_iter().map(|n| Note { at: n.at + shift, ch, uid: uid(), ..n }).filter(|n| n.at < len).collect();
        if new.is_empty() {
            self.tell("There is no room left in this pattern. Make it longer first.");
            return;
        }
        self.mark();
        self.ro.sel = new.iter().map(|n| n.uid).collect();
        self.song.pattern(self.ro.pat).notes.extend(new);
        self.edited(true);
    }

    fn duplicate(&mut self) {
        if self.view == ROLL {
            let v = self.picked_notes();
            if let Some(from) = v.iter().map(|n| n.at).min_by(f32::total_cmp) {
                let wide = v.iter().map(|n| n.at + n.len).fold(0.0, f32::max) - from;
                let (len, ch) = (self.song.patterns[self.ro.pat].len as f32, self.ro.ch as u16);
                self.drop_notes(v, (wide / 4.0).ceil() * 4.0, ch, len);
            }
        } else if self.view == PLAYLIST {
            let v = self.picked();
            if v.is_empty() {
                return;
            }
            self.mark();
            let (a, b) = (v.iter().map(|c| c.at).fold(f64::MAX, f64::min), v.iter().map(|c| c.end()).fold(0.0, f64::max));
            let shift = ((b - a) * 4.0).ceil() / 4.0;
            self.li.sel.clear();
            for mut c in v {
                (c.uid, c.at) = (uid(), c.at + shift);
                self.li.sel.insert(c.uid);
                self.li.drift.insert(c.uid, [(c.at - shift) as f32, c.track as f32, 0.0]);
                self.song.clips.push(c);
            }
            self.edited(true);
        }
    }

    fn delete(&mut self) {
        if self.view == ROLL && !self.ro.sel.is_empty() {
            self.mark();
            let sel = std::mem::take(&mut self.ro.sel);
            self.song.pattern(self.ro.pat).notes.retain(|n| !sel.contains(&n.uid));
            self.edited(true);
        } else if self.view == PLAYLIST && !self.li.sel.is_empty() {
            self.mark();
            let sel = std::mem::take(&mut self.li.sel);
            self.song.clips.retain(|c| !sel.contains(&c.uid));
            self.edited(true);
        }
    }

    /// Cuts the chosen clips in two: at the pressed place, or at the playhead.
    fn split(&mut self) {
        if self.view != PLAYLIST {
            return;
        }
        let secs = self.song.step_secs() * BAR;
        let under = |at: f64| -> Vec<Clip> { self.song.clips.iter().filter(|c| (self.li.sel.is_empty() || self.li.sel.contains(&c.uid)) && at > c.at + 1e-3 && at < c.end() - 1e-3 && !matches!(c.body, Body::Curve { .. })).cloned().collect() };
        let mut at = self.pos / BAR;
        if self.from_menu {
            // the nearest line of the grid, or a finer one when that would miss the clip
            let near = |q: f64| (self.cut / q).round() * q;
            at = [near(self.snap()), near(1.0 / 16.0), self.cut].into_iter().find(|at| !under(*at).is_empty()).unwrap_or(self.cut);
        }
        let own = under(at);
        if own.is_empty() {
            self.tell("Put the playhead inside a chosen clip to split it.");
            return;
        }
        self.mark();
        for c in own {
            let d = at - c.at;
            let mut b = Clip { uid: uid(), at, len: c.len - d, ..c.clone() };
            b.off = match &c.body {
                Body::Pattern(p) => (c.off + d * BAR).rem_euclid(self.song.patterns[*p as usize].len as f64),
                _ => c.off + d * secs,
            };
            if let Some(k) = self.song.clips.iter_mut().find(|k| k.uid == c.uid) {
                k.len = d;
            }
            self.li.sel = [b.uid].into();
            self.song.clips.push(b);
        }
        self.edited(true);
    }

    pub fn zoom(&mut self, k: f32, x: f32) {
        match self.view {
            PLAYLIST => {
                let x0 = self.g.l + HEAD;
                let x = x.max(x0);
                let b = (x - x0 + self.li.sx) / self.li.zx;
                self.li.zx = (self.li.zx * k).clamp(6.0, 700.0);
                self.li.sx = (b * self.li.zx - x + x0).clamp(0.0, self.list_max().0);
                self.follow = false;
            }
            ROLL => {
                let f = self.roll();
                let s = (x.max(f.x0) - f.x0 + self.ro.sx) / f.pw;
                self.ro.zoom = (self.ro.zoom * k).clamp(1.0, (f.len / 8.0).max(1.0) * 4.0);
                let pw = self.roll().pw;
                self.ro.sx = (s * pw - x.max(f.x0) + f.x0).clamp(0.0, self.roll_max().0);
            }
            _ => {}
        }
        self.poke();
    }
}

/// “Name 2”, “Name 3” … the first that is not taken.
pub fn numbered(name: &str, taken: impl Fn(&str) -> bool) -> String {
    let base = name.trim_end_matches(|c: char| c.is_ascii_digit()).trim_end();
    let base = if base.is_empty() { name } else { base };
    (2..).map(|n| format!("{base} {n}")).find(|n| !taken(n)).unwrap()
}
