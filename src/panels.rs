//! The glass around the song: title, browser, tabs, transport, channel rack and the panel that shapes a sound.

use crate::app::*;
use crate::dsp;
use crate::gfx::*;
use crate::menus::Page;
use crate::song::*;
use crate::sounds::{self, Group, PRESETS};
use crate::ui::*;
use std::sync::atomic::Ordering::Relaxed;

const LINE: f32 = 32.0;

/// Part of a zone that shows inside a scrolled box.
fn seen(ui: &mut Ui, r: Rect, inside: Rect, act: Act, tip: &'static str) {
    let c = r.cut(inside);
    if c.w > 2.0 && c.h > 2.0 {
        ui.zone(c, act, tip);
    }
}

impl App {
    pub fn draw_title(&mut self, ui: &mut Ui) {
        let th = ui.th;
        let x = self.g.title;
        let max = self.g.tabs.x - x - 34.0;
        if max < 60.0 {
            return;
        }
        let bars = |len: u32| if len % 16 == 0 { format!("{} bar{}", len / 16, if len > 16 { "s" } else { "" }) } else { format!("{len} steps") };
        let (one, two, page) = match self.view {
            ROLL if !self.song.channels.is_empty() => {
                let p = &self.song.patterns[self.ro.pat];
                (self.song.channels[self.ro.ch].name.clone(), format!("Pattern {}, {}", p.name, bars(p.len)), Page::Voices)
            }
            MIXER => (self.song.name.clone(), format!("{} channel{}", self.song.channels.len(), if self.song.channels.len() == 1 { "" } else { "s" }), Page::Song),
            _ => (self.song.name.clone(), self.state().to_string(), Page::Song),
        };
        let act = Act::Do(Op::Page(page));
        let (hv, _) = ui.feel(act);
        let on = self.menu.as_ref().is_some_and(|m| m.from.y < 60.0 && m.from.x < x + 20.0 && m.from.x > x - 20.0);
        let one = ui.d.short(&one, max - 18.0, 17.0, 700).into_owned();
        let two = ui.d.short(&two, max, 12.0, 400).into_owned();
        let (w1, w2) = (ui.d.text.width(&one, 17.0, 700), ui.d.text.width(&two, 12.0, 400));
        let r = rect(x - 9.0, 13.0, (w1 + 18.0).max(w2) + 18.0, 39.0);
        ui.d.fill(r, th.ink, th.f1 * if on { 1.0 } else { hv }, 12.0);
        ui.d.text(&one, x, 24.2, 17.0, 700, th.ink, 1.0);
        ui.d.icon(Icon::Down, x + w1 + 10.0, 25.0, 12.0, th.ink, mix(0.45, 0.9, hv));
        ui.d.text(&two, x, 41.8, 12.0, 400, th.ink, INK2);
        ui.zone(r, act, "");
    }

    /// Whether the song is safely on disk, in a word or two.
    pub fn state(&self) -> &'static str {
        match (&self.path, self.dirty()) {
            (None, false) if self.is_demo => "Demo song",
            (None, _) => "Not saved yet",
            (_, true) => "Edited",
            _ => "Saved",
        }
    }

    /* ───────── browser ───────── */

    pub fn draw_side(&mut self, ui: &mut Ui) {
        let th = ui.th;
        let sv = self.mo.side.v.max(0.0);
        let s1 = sv.min(1.0);
        let m = Melt {
            r: self.g.side_b.to(self.g.side, sv),
            round: mix(20.0, 22.0, sv),
            frost: mix(0.8, 1.0, s1),
            tint: std::array::from_fn(|i| mix(th.plate[i], th.panel[i], s1)),
        };
        ui.d.glass(&[m], if sv > 0.5 { PANEL } else { PILL }, &th, Look::default());
        if sv > 0.4 {
            let r = self.g.side;
            ui.zone(r, Act::List, "");
            ui.d.fade = smooth(0.55, 0.98, sv);
            let q = rect(r.x + 10.0, r.y + 52.0, r.w - 20.0, 34.0);
            let on = self.typing == Typing::Search;
            ui.d.fill(q, th.ink, if on { th.f2 } else { th.f1 }, 17.0);
            ui.d.icon(Icon::Find, q.x + 18.0, q.y + 17.0, 16.0, th.ink, INK2);
            let mut f = std::mem::take(&mut self.find);
            let full = !f.text.is_empty();
            ui.zone(q, Act::Search, "");
            ui.field(&mut f, rect(q.x + 34.0, q.y, q.w - 34.0 - if full { 30.0 } else { 12.0 }, q.h), 13.0, 400, on, "Search sounds", 1.0);
            self.find = f;
            if full {
                let c = rect(q.right() - 30.0, q.y + 4.0, 26.0, 26.0);
                ui.button(c, Icon::Close, 13.0, Act::Do(Op::ClearFind), false, 0.8, "Clear");
            }
            self.draw_list(ui, rect(r.x + 10.0, r.y + 94.0, r.w - 20.0, r.h - 104.0));
            ui.d.fade = 1.0;
        }
        ui.button(self.g.side_b, Icon::Side, 20.0, Act::Do(Op::Side), false, 1.0, "Sounds (B)");
    }

    fn draw_list(&mut self, ui: &mut Ui, r: Rect) {
        let th = ui.th;
        let q = self.find.text.trim().to_lowercase();
        ui.d.clip(r, 28.0, 0.0);
        let mut y = r.y - self.list_y;
        let mut any = false;
        let own: Vec<u16> = (0..self.song.channels.len() as u16).filter(|&i| matches!(self.song.channels[i as usize].sound, Sound::Audio(_)) && (q.is_empty() || self.song.channels[i as usize].name.to_lowercase().contains(&q))).collect();
        let mut groups: Vec<(&str, Vec<(Src, String, Rgb)>)> = vec![];
        if !own.is_empty() {
            groups.push(("Audio in this song", own.into_iter().map(|i| (Src::Audio(i), self.song.channels[i as usize].name.clone(), self.song.channels[i as usize].hue.rgb())).collect()));
        }
        for g in Group::ALL {
            let all = g.name().to_lowercase().contains(&q);
            let v: Vec<_> = PRESETS.iter().enumerate().filter(|(_, p)| p.group == g && (all || p.name.to_lowercase().contains(&q))).map(|(i, p)| (Src::Preset(i as u8), p.name.to_string(), p.hue.rgb())).collect();
            if !v.is_empty() {
                groups.push((g.name(), v));
            }
        }
        for (name, rows) in groups {
            ui.d.text(name, r.x + 10.0, y + 19.8, 12.0, 600, th.ink, INK2);
            y += 31.6;
            for (src, name, hue) in rows {
                any = true;
                let line = rect(r.x, y, r.w, LINE);
                if line.bottom() > r.y && line.y < r.bottom() {
                    let ((h1, k), (h2, k2)) = (ui.feel(Act::Hear(src)), ui.feel(Act::Add(src)));
                    let hv = h1.max(h2);
                    ui.d.fill(line, th.ink, th.f1 * hv, 10.0);
                    ui.d.dot(r.x + 14.5, y + 16.0, 9.0 * (1.0 + (1.0 - k) * 5.0), hue, 1.0);
                    ui.d.fit(&name, r.x + 29.0, y + 16.0, r.w - 64.0, 13.0, 400, th.ink, 1.0);
                    ui.d.icon_k(Icon::Plus, r.right() - 16.0, y + 16.0, 15.0, k2, th.ink, mix(0.4, 1.0, hv));
                    seen(ui, line, r, Act::Hear(src), "");
                    seen(ui, rect(r.right() - 32.0, y, 32.0, LINE), r, Act::Add(src), if matches!(src, Src::Audio(_)) { "Put in the playlist" } else { "Add to the rack" });
                }
                y += LINE;
            }
        }
        if !any {
            let mut ly = y + 24.0;
            for s in ["No sound has that name.", "Try “gong” or “drums”."] {
                ui.d.text(s, r.x + 10.0, ly, 13.0, 400, th.ink, INK2);
                ly += 18.0;
            }
            y = ly;
        }
        if q.is_empty() {
            y += 8.0;
            let line = rect(r.x, y, r.w, LINE);
            let act = Act::Do(Op::Import);
            let (hv, k) = ui.feel(act);
            ui.d.fill(line, th.ink, th.f1 * hv, 10.0);
            ui.d.icon_k(Icon::Wave, r.x + 14.5, y + 16.0, 16.0, k, th.ink, 0.9);
            ui.d.text("Import audio…", r.x + 29.0, y + 16.0, 13.0, 400, th.ink, 1.0);
            seen(ui, line, r, act, "");
            y += LINE;
        }
        ui.d.unclip();
        self.list_h = (y + self.list_y - r.y + 24.0 - r.h).max(0.0);
        self.list_y = self.list_y.clamp(0.0, self.list_h);
    }

    /* ───────── top ───────── */

    pub fn draw_tabs(&mut self, ui: &mut Ui) {
        let th = ui.th;
        let r = self.g.tabs;
        let sw = (r.w - 8.0) / 3.0;
        let up = self.mo.lift.v.clamp(0.0, 1.0);
        ui.d.b(r.x + 4.0 + self.mo.tab.v * sw, r.y + 4.0, sw, r.h - 8.0, th.ink, th.pill * (1.0 - up * 0.8), 16.0);
        for (i, (ic, name)) in [(Icon::List, "Playlist"), (Icon::Roll, "Piano roll"), (Icon::Mixer, "Mixer")].into_iter().enumerate() {
            let (cx, cy) = (r.x + 4.0 + (i as f32 + 0.5) * sw, r.y + r.h / 2.0);
            let a = mix(0.74, 1.0, 1.0 - (self.mo.tab.v - i as f32).abs().min(1.0));
            let tw = ui.d.text.width(name, 13.0, 600);
            let x = cx - (tw + 24.0) / 2.0;
            ui.d.icon(ic, x + 9.0, cy, 18.0, th.ink, a);
            ui.d.text(name, x + 24.0, cy, 13.0, 600, th.ink, a);
        }
        ui.zone(r, Act::Tabs, "");
    }

    pub fn draw_acts(&mut self, ui: &mut Ui) {
        let r = self.g.acts;
        ui.zone(r, Act::Wall, "");
        let at = |i: f32| rect(r.right() - 40.0 * (i + 1.0), r.y, 40.0, 40.0);
        if r.w > 100.0 {
            ui.button(at(2.0), Icon::Undo, 20.0, Act::Do(Op::Undo), false, if self.past.is_empty() { 0.35 } else { 1.0 }, "Undo");
            ui.button(at(1.0), Icon::Redo, 20.0, Act::Do(Op::Redo), false, if self.future.is_empty() { 0.35 } else { 1.0 }, "Redo");
        }
        ui.button(at(0.0), Icon::Theme, 20.0, Act::Do(Op::FlipLook), false, 1.0, "Light or dark");
    }

    /* ───────── transport and rack ───────── */

    /// Channels that are played with notes, in the order of the rack.
    pub fn rack_rows(&self) -> Vec<usize> {
        let noted: std::collections::HashSet<u16> = self.song.patterns.iter().flat_map(|p| p.notes.iter().map(|n| n.ch)).collect();
        (0..self.song.channels.len()).filter(|&i| noted.contains(&(i as u16)) || self.in_rack(i)).collect()
    }
    /// Weather and long recordings are clips in the playlist, not rows of steps.
    pub fn in_rack(&self, i: usize) -> bool {
        let s = &self.song.channels[i].sound;
        !sounds::is_ambient(s) && !(matches!(s, Sound::Audio(_)) && self.sample_of(s).is_none_or(|s| s.secs() > 6.0))
    }
    pub fn rack_tall(&self) -> f32 {
        ((self.rack_rows().len() as f32 + 1.0) * LINE + 8.0).min(252.0)
    }
    pub fn rack_max(&self) -> f32 {
        ((self.rack_rows().len() as f32 + 1.0) * LINE + 8.0 - self.rack_tall()).max(0.0)
    }

    pub fn draw_bottom(&mut self, ui: &mut Ui) {
        let th = ui.th;
        let g = self.g;
        let rs = self.mo.rack.v.max(0.0);
        let mut set = vec![Melt { r: g.dock, round: 28.0, frost: 0.8, tint: th.plate }, Melt { r: g.rack_b, round: 28.0, frost: 0.8, tint: th.plate }];
        if self.mo.rec.v > 0.01 {
            set.push(Melt { r: g.tag, round: 20.0, frost: 0.8, tint: th.hot });
        }
        let (vx, vy) = (self.mo.rack_x.d, self.mo.rack_y.d);
        let flow = (self.mo.rack.d.abs() * 0.12 + self.mo.rec.d.abs() * 0.1 + (vx.abs() + vy.abs()) * 0.0006).clamp(0.0, 1.0);
        if rs > 0.004 {
            let mut q = g.rack_b.to(g.rack, rs);
            let (sx, sy) = ((vx * 0.000035).abs().min(0.03), (vy * 0.000035).abs().min(0.03));
            q = rect(q.x - sx * q.w / 2.0, q.y - sy * q.h / 2.0, q.w * (1.0 + sx), q.h * (1.0 + sy));
            set.push(Melt { r: q, round: mix(28.0, 24.0, rs.min(1.0)), frost: 1.0, tint: th.panel });
        }
        ui.d.glass(&set, PANEL, &th, Look { reach: mix(9.0, 34.0, flow), sh: 0.9, ..Default::default() });
        self.draw_dock(ui);
        ui.button(g.rack_b, Icon::Rack, 20.0, Act::Do(Op::Rack), false, 1.0, "Channel rack (R)");
        if rs > 0.4 {
            ui.d.fade = smooth(0.55, 0.98, rs);
            self.draw_rack(ui);
            ui.d.fade = 1.0;
        }
    }

    fn draw_dock(&mut self, ui: &mut Ui) {
        let th = ui.th;
        let r = self.g.dock;
        let (x, y, cy) = (r.x, r.y, r.y + 28.0);
        let boot = self.mo.boot.v.clamp(0.0, 1.0);
        ui.zone(r, Act::Wall, "");
        ui.d.fade = boot;
        let at = |cx: f32| rect(x + cx - 20.0, cy - 20.0, 40.0, 40.0);
        ui.button(at(30.0), Icon::Prev, 20.0, Act::Do(Op::ToStart), false, 1.0, "Back to the start (Return)");

        let play = Act::Do(Op::Play);
        let (hv, k) = ui.feel(play);
        let s = 42.0 * k * (1.0 + 0.04 * hv);
        ui.d.dot(x + 78.0, cy, s, th.ink, 1.0);
        ui.d.icon_k(if self.playing { Icon::Pause } else { Icon::Play }, x + 78.0, cy, 20.0, k, th.bg, 1.0);
        ui.zone(rect(x + 57.0, cy - 21.0, 42.0, 42.0), play, "Play or pause (Space)");

        let rec = Act::Do(Op::Record);
        let (hv, k) = ui.feel(rec);
        ui.d.dot(x + 126.0, cy, 40.0 * k, th.ink, if self.rec { th.f2 } else { th.f1 * hv });
        ui.d.icon_k(Icon::Rec, x + 126.0, cy, 20.0, k, REC, 1.0);
        ui.zone(at(126.0), rec, "Record");
        ui.button(at(168.0), Icon::Loop, 20.0, Act::Do(Op::Loop), self.song.loop_on, 1.0, "Loop (L)");

        let st = self.pos.max(0.0) as u64;
        ui.d.num(&format!("{}.{}.{}", st / 16 + 1, st / 4 % 4 + 1, st % 4 + 1), x + 204.0, y + 20.8, 21.0, 600, th.ink, 1.0, 0.0);
        let secs = self.pos.max(0.0) * self.song.step_secs();
        ui.d.num(&format!("{}:{:04.1}", (secs / 60.0) as u64, secs % 60.0), x + 204.0, y + 39.0, 11.0, 400, th.ink, INK2, 0.0);
        ui.zone(rect(x + 192.0, y + 8.0, 104.0, 40.0), Act::Lcd, "Bar, beat and step");

        let (hv, _) = ui.feel(Act::Bpm);
        ui.d.b(x + 304.0, cy - 20.5, 58.0, 41.0, th.ink, th.f1 * hv, 12.0);
        ui.d.num(&self.name_of(Thing::Tempo), x + 312.0, y + 20.9, 17.0, 600, th.ink, 1.0, 0.0);
        ui.d.text("BPM", x + 312.0, y + 37.6, 11.0, 400, th.ink, INK2);
        ui.zone(rect(x + 304.0, y + 7.0, 58.0, 42.0), Act::Bpm, "Drag to change the tempo, double-click to type it");
        ui.button(at(384.0), Icon::Metro, 20.0, Act::Do(Op::Metro), self.metro, 1.0, "Metronome (M)");
        for i in 0..2 {
            let my = y + 21.0 + i as f32 * 9.0;
            ui.d.b(x + 414.0, my, 74.0, 5.0, th.ink, th.f1, 2.5);
            let v = pos_of(self.main[i]);
            if v > 0.01 {
                ui.d.b(x + 414.0, my, 74.0 * v, 5.0, if self.main[i] > 0.955 { REC } else { th.ink }, 1.0, 2.5);
            }
        }
        // the red drop beside the transport says what is being recorded
        let a = smooth(0.5, 0.95, self.mo.rec.v) * boot;
        if a > 0.01 {
            ui.d.fade = a;
            let t = self.g.tag;
            let label = if self.desk.shared.counting.load(Relaxed) { "Ready…" } else if self.rec_mic { "Mic" } else { "Notes" };
            let tw = ui.d.text.width(label, 13.0, 600);
            let lx = t.x + (t.w - tw - 14.0) / 2.0;
            ui.d.text(label, lx, t.y + 20.0, 13.0, 600, WHITE, 1.0);
            ui.d.icon(Icon::Down, lx + tw + 9.0, t.y + 20.5, 12.0, WHITE, 0.9);
            ui.zone(t, Act::Do(Op::Page(Page::Record)), "What to record");
        }
        ui.d.fade = 1.0;
    }

    fn draw_rack(&mut self, ui: &mut Ui) {
        let th = ui.th;
        let r = self.g.rack;
        ui.zone(r, Act::RackList, "");
        ui.zone(rect(r.x, r.y, r.w, 48.0), Act::RackBar, "");
        let cy = r.y + 28.0;
        ui.d.text("Channel rack", r.x + 18.0, cy, 14.0, 700, th.ink, 1.0);
        let mut xr = r.right() - 14.0;
        ui.button(rect(xr - 32.0, cy - 16.0, 32.0, 32.0), Icon::Close, 16.0, Act::Do(Op::Rack), false, 1.0, "Close");
        xr -= 38.0;
        // swing
        let act = Act::Dial(Dial::Swing);
        let (hv, _) = ui.feel(act);
        let tw = ui.d.text.width("Swing", 13.0, 400);
        ui.knob(xr - 17.0, cy, 11.0, 3.0, self.song.swing, false, th.ink, 1.0);
        ui.d.text("Swing", xr - 36.0 - tw, cy, 13.0, 400, th.ink, mix(INK2, 1.0, hv));
        ui.zone(rect(xr - 42.0 - tw, cy - 15.0, tw + 42.0, 30.0), act, "");
        xr -= tw + 54.0;
        // which pattern
        let p = &self.song.patterns[self.pat];
        let name = ui.d.short(&p.name, 130.0, 13.0, 600).into_owned();
        let nw = (ui.d.text.width(&name, 13.0, 600) + 16.0).max(76.0);
        let pill = rect(xr - nw - 56.0, cy - 15.0, nw + 56.0, 30.0);
        let (hv, _) = ui.feel(Act::Do(Op::Page(Page::Pattern)));
        ui.d.fill(pill, th.ink, th.f1, 15.0);
        ui.d.b(pill.x + 28.0, pill.y + 2.0, nw, 26.0, th.ink, th.f1 * hv, 9.0);
        ui.d.text_at(&name, pill.x + pill.w / 2.0, cy, 13.0, 600, th.ink, 1.0, 0.5);
        for (x, i, op, tip) in [(pill.x, Icon::Left, Op::PatPrev, "Previous pattern"), (pill.right() - 28.0, Icon::Right, Op::PatNext, "Next pattern")] {
            let (hv, k) = ui.feel(Act::Do(op));
            ui.d.icon_k(i, x + 14.0, cy, 14.0, k, th.ink, mix(0.8, 1.0, hv));
            ui.zone(rect(x, pill.y, 28.0, 30.0), Act::Do(op), tip);
        }
        ui.zone(rect(pill.x + 28.0, pill.y, nw, 30.0), Act::Do(Op::Page(Page::Pattern)), "Choose or change the pattern");
        xr = pill.x - 6.0;
        ui.button(rect(xr - 32.0, cy - 16.0, 32.0, 32.0), Icon::Only, 17.0, Act::Do(Op::Only), self.only, 1.0, "Play only this pattern (P)");
        xr -= 38.0;
        let pages = self.pages();
        if pages > 1 {
            let label = format!("Bars {}–{}", self.page * 2 + 1, self.page * 2 + 2);
            let tw = ui.d.text.width(&label, 12.0, 500);
            let q = rect(xr - tw - 52.0, cy - 15.0, tw + 52.0, 30.0);
            if q.x > r.x + 112.0 {
                ui.d.text(&label, q.x + 26.0, cy, 12.0, 500, th.ink, INK2);
                for (x, i, op, off) in [(q.x, Icon::Left, Op::RackPage(-1), self.page == 0), (q.right() - 26.0, Icon::Right, Op::RackPage(1), self.page + 1 >= pages)] {
                    let (_, k) = ui.feel(Act::Do(op));
                    ui.d.icon_k(i, x + 13.0, cy, 13.0, k, th.ink, if off { 0.25 } else { 0.9 });
                    ui.zone(rect(x, q.y, 26.0, 30.0), Act::Do(op), "");
                }
            }
        }

        // rows
        let rows = self.rack_rows();
        self.rack_y = self.rack_y.clamp(0.0, self.rack_max());
        let list = rect(r.x + 6.0, r.y + 48.0, r.w - 12.0, self.rack_tall());
        ui.d.clip(list, if self.rack_max() > 0.5 { 14.0 } else { 0.0 }, 0.0);
        let pat = self.song.patterns[self.pat].clone();
        let now = self.local(self.pat);
        let per = self.per_page();
        let first = self.page * per;
        let count = (pat.len as usize - first).min(per);
        let (x, sx) = (r.x + 14.0, r.x + 228.0);
        let sw = r.right() - 14.0 - sx;
        let gap = if per > 16 { 3.0 } else { 4.0 };
        let cell = (sw + gap) / per as f32;
        for (i, &ci) in rows.iter().enumerate() {
            let y = list.y + i as f32 * LINE - self.rack_y;
            if y > list.bottom() || y + LINE < list.y {
                continue;
            }
            let c = &self.song.channels[ci];
            let (id, hue, my) = (ci as u16, c.hue.rgb(), y + 15.0);
            let (hv, k) = ui.feel(Act::Led(id));
            if c.mute { ui.d.ring(x + 11.0 - 4.5, my - 4.5, 9.0, 9.0, th.ink, INK2, 4.5, 1.5) } else { ui.d.dot(x + 11.0, my, 9.0 * k * (1.0 + 0.2 * hv), hue, 1.0) }
            seen(ui, rect(x, y + 1.0, 26.0, 28.0), list, Act::Led(id), "Mute");
            let (hv, _) = ui.feel(Act::Name(id));
            ui.d.b(x + 30.0, y + 2.0, 116.0, 26.0, th.ink, if ci == self.ch { th.f2 } else { th.f1 * hv }, 9.0);
            ui.d.fit(&c.name, x + 39.0, my, 100.0, 13.0, 500, th.ink, if c.mute { 0.5 } else { 1.0 });
            seen(ui, rect(x + 28.0, y, 122.0, 30.0), list, Act::Name(id), "");
            for (kx, d) in [(x + 165.0, Dial::Pan(id)), (x + 195.0, Dial::Vol(id))] {
                let (hv, _) = ui.feel(Act::Dial(d));
                ui.knob(kx, my, 11.0, 3.0, d.get(&self.song), d.both(), hue, 1.0);
                ui.d.dot(kx, my, 4.0 * hv, th.ink, 0.6 * hv);
                seen(ui, rect(kx - 14.0, y, 29.0, 30.0), list, Act::Dial(d), "");
            }
            let root = sounds::root(&c.sound);
            let own = pat.notes.iter().filter(|n| n.ch == id);
            if own.clone().all(|n| n.pitch == root && n.at.fract() == 0.0 && n.len <= 1.0) {
                let mut vel = [0.0f32; 32];
                for n in own {
                    let s = n.at as usize;
                    if s >= first && s < first + 32 {
                        vel[s - first] = n.vel;
                    }
                }
                let here = now.map(|v| v as usize);
                for s in 0..count {
                    let act = Act::Steps(id, (first + s) as u16);
                    let (hv, k) = ui.feel(act);
                    let w = cell - gap;
                    let (bx, by) = (sx + s as f32 * cell, y + 3.0);
                    let (kw, kh) = (w * k, 24.0 * k);
                    let (qx, qy) = (bx + (w - kw) / 2.0, by + (24.0 - kh) / 2.0);
                    let round = 7f32.min(w * 0.36);
                    if vel[s] > 0.0 {
                        // louder steps are more of their own colour
                        let v = 0.4 + 0.6 * vel[s];
                        let (base, ab) = (if th.dark > 0.5 { BLACK } else { WHITE }, mix(0.5, 0.376, th.dark));
                        let a = v + (1.0 - v) * ab;
                        ui.d.b(qx, qy, kw, kh, std::array::from_fn(|i| (hue[i] * v + base[i] * (1.0 - v) * ab) / a), a, round);
                    } else {
                        let f = if (first + s) / 4 % 2 == 1 { th.f2 } else { th.f1 };
                        ui.d.b(qx, qy, kw, kh, th.ink, f + 0.08 * hv, round);
                    }
                    if here == Some(first + s) {
                        ui.d.ring(qx, qy, kw, kh, th.ink, 1.0, round, 1.5);
                    }
                    seen(ui, rect(bx - gap / 2.0, y, cell, 30.0), list, act, "");
                }
            } else {
                let act = Act::Mini(id);
                let (hv, _) = ui.feel(act);
                ui.d.b(sx, y + 3.0, sw, 24.0, th.ink, th.f1 + (th.f2 - th.f1) * hv, 7.0);
                let (lo, hi) = own.clone().fold((127u8, 0u8), |a, n| (a.0.min(n.pitch), a.1.max(n.pitch)));
                let rh = 18.0 / ((hi - lo + 1) as f32).max(6.0);
                let (col, k) = (blend(th.ink, hue, 0.78), sw / pat.len as f32);
                for n in own {
                    ui.d.b(sx + (n.at + 0.08) * k, y + 6.0 + (hi - n.pitch) as f32 * rh, ((n.len - 0.16) * k).max(1.5), rh.max(3.0), col, 1.0, 1.0);
                }
                if let Some(s) = now {
                    ui.d.b(sx + s as f32 * k, y + 3.0, 1.5, 24.0, th.ink, 0.9, 0.7);
                }
                seen(ui, rect(sx, y, sw, 30.0), list, act, "Open in the piano roll");
            }
        }
        let y = list.y + rows.len() as f32 * LINE - self.rack_y;
        let act = Act::Do(Op::AddSound);
        let (hv, k) = ui.feel(act);
        ui.d.b(x, y + 2.0, 146.0, 26.0, th.ink, th.f1 * hv, 9.0);
        ui.d.icon_k(Icon::Plus, x + 11.0, y + 15.0, 15.0, k, th.ink, mix(0.6, 1.0, hv));
        ui.d.text("Add a sound", x + 39.0, y + 15.0, 13.0, 500, th.ink, mix(0.72, 1.0, hv));
        seen(ui, rect(x, y, 148.0, 30.0), list, act, "");
        ui.d.unclip();
    }

    /* ───────── the shape of a sound ───────── */

    pub fn edit_channel(&mut self, i: usize, from: Rect) {
        if i < self.song.channels.len() {
            if self.edit.is_none() {
                self.edit_from = from;
                self.mo.edit.set(0.0);
            }
            self.edit = Some(i);
            self.ch = i;
            self.mo.edit.to = 1.0;
            self.poke();
        }
    }

    /// Loudness of the channel's filter and equaliser at a frequency, in dB.
    fn tone_db(sh: &Shape, f: f32) -> f32 {
        let mut d = 0.0;
        for (k, g) in [sh.low, sh.mid, sh.high].into_iter().enumerate() {
            if g != 0.0 {
                let (kind, at, q) = dsp::EQ_AT[k];
                d += dsp::eq_db(kind, at, q, g, f);
            }
        }
        if sh.cut < 0.995 {
            let x = f / (90.0 * (sh.cut * 7.8).exp2());
            d -= 10.0 * ((1.0 - x * x).powi(2) + (x / 0.95).powi(2)).log10();
        }
        d
    }

    pub fn draw_edit(&mut self, ui: &mut Ui) {
        let Some(i) = self.edit else { return };
        let ev = self.mo.edit.v;
        if ev < 0.01 && self.mo.edit.to == 0.0 {
            self.edit = None;
            return;
        }
        let th = ui.th;
        let r = self.g.edit;
        let m = Melt { r: self.edit_from.to(r, ev.max(0.0)), round: mix(13.0, 24.0, ev.clamp(0.0, 1.0)), frost: 1.0, tint: th.panel };
        ui.d.glass(&[m], PANEL, &th, Look { a: smooth(0.0, 0.25, ev), ..Default::default() });
        if ev < 0.4 {
            return;
        }
        ui.d.fade = smooth(0.55, 0.98, ev);
        ui.zone(r, Act::Inspector, "");
        let c = self.song.channels[i].clone();
        let (id, hue) = (i as u16, c.hue.rgb());
        let x = r.x + 18.0;
        ui.d.dot(x + 4.5, r.y + 28.0, 9.0, hue, 1.0);
        ui.d.fit(&c.name, x + 20.0, r.y + 28.0, r.w - 100.0, 15.0, 700, th.ink, 1.0);
        ui.button(rect(r.right() - 46.0, r.y + 12.0, 32.0, 32.0), Icon::Close, 16.0, Act::Do(Op::CloseEdit), false, 1.0, "Close");

        // what it is made from
        let kind = match &c.sound {
            Sound::Preset(n) => sounds::find(n).name.to_string(),
            Sound::Audio(id) => self.audio.get(id).map_or("Audio".into(), |a| a.name.clone()),
        };
        let mut bx = x;
        for (label, op, more) in [(kind, Op::Page(Page::Sound(id)), matches!(c.sound, Sound::Preset(_))), ("Piano roll".into(), Op::ChRoll(id), false)] {
            let act = if more || label == "Piano roll" { Act::Do(op) } else { Act::Wall };
            let label = ui.d.short(&label, 130.0, 13.0, 500).into_owned();
            let tw = ui.d.text.width(&label, 13.0, 500);
            let (hv, _) = ui.feel(act);
            let q = rect(bx, r.y + 52.0, tw + if more { 44.0 } else { 26.0 }, 28.0);
            ui.d.fill(q, th.ink, th.f1 + (th.f2 - th.f1) * hv, 14.0);
            ui.d.text(&label, bx + 13.0, r.y + 66.0, 13.0, 500, th.ink, 1.0);
            if more {
                ui.d.icon(Icon::Down, q.right() - 17.0, r.y + 66.5, 12.0, th.ink, 0.7);
            }
            ui.zone(q, act, "");
            bx = q.right() + 8.0;
        }

        // its tone, drawn as a curve that can be pulled
        let g = rect(x, r.y + 92.0, r.w - 36.0, 104.0);
        ui.d.fill(g, th.ink, th.f1 * 0.8, 14.0);
        ui.d.clip(g, 0.0, 0.0);
        let fx = |f: f32| g.x + 8.0 + (f / 40.0).log2() / 9.0 * (g.w - 16.0);
        let gy = |d: f32| g.y + g.h / 2.0 - d / 24.0 * (g.h / 2.0);
        for f in [100.0, 1000.0, 10000.0] {
            ui.d.b(fx(f), g.y, 1.0, g.h, th.ink, 0.1, 0.0);
        }
        ui.d.b(g.x, gy(0.0) - 0.5, g.w, 1.0, th.ink, 0.16, 0.0);
        let n = 88;
        let mut last: Option<(f32, f32)> = None;
        for k in 0..=n {
            let px = g.x + g.w * k as f32 / n as f32;
            let f = 40.0 * ((px - g.x - 8.0) / (g.w - 16.0) * 9.0).exp2();
            let y = gy(Self::tone_db(&c.shape, f).clamp(-40.0, 26.0));
            ui.d.b(px, y, g.w / n as f32 + 0.3, (g.bottom() - y).max(0.0), hue, 0.2, 0.0);
            if let Some((lx, ly)) = last {
                ui.d.line(lx, ly, px, y, 2.2, hue, 1.0);
            }
            last = Some((px, y));
        }
        ui.d.unclip();
        for (k, (d, f, db)) in [(Dial::Low(id), 130.0, c.shape.low), (Dial::Mid(id), 1000.0, c.shape.mid), (Dial::High(id), 6000.0, c.shape.high)].into_iter().enumerate() {
            let act = Act::EqDot(k as u8);
            let (hv, _) = ui.feel(act);
            let held = matches!(ui.held, Some(Act::EqDot(h)) if h == k as u8);
            let (px, py) = (fx(f), gy(db));
            ui.d.dot(px, py, 13.0 + 3.0 * hv, th.ink, 1.0);
            ui.d.dot(px, py, 7.0, th.bg, 1.0);
            ui.zone(rect(px - 26.0, g.y, 52.0, g.h), act, "");
            if held {
                self.say_at(rect(px - 8.0, py - 10.0, 16.0, 16.0), format!("{} {}", d.name(), d.say(&self.song)));
            }
        }

        let rows = [
            [Dial::Vol(id), Dial::Pan(id), Dial::Room(id), Dial::Echo(id)],
            [Dial::Tune(id), Dial::Attack(id), Dial::Release(id), Dial::Cut(id)],
            [Dial::Drive(id), Dial::Squeeze(id), Dial::Drive(u16::MAX), Dial::Drive(u16::MAX)],
        ];
        let cw = (r.w - 24.0) / 4.0;
        for (j, row) in rows.into_iter().enumerate() {
            for (k, d) in row.into_iter().enumerate().filter(|(_, d)| d.channel() != Some(u16::MAX)) {
                let (cx, cy) = (r.x + 12.0 + (k as f32 + 0.5) * cw, r.y + 230.0 + j as f32 * 70.0);
                let (hv, _) = ui.feel(Act::Dial(d));
                ui.knob(cx, cy, 16.0, 4.0, d.get(&self.song), d.both(), hue, 1.0);
                ui.d.dot(cx, cy, 5.0 * hv, th.ink, hv * 0.6);
                ui.d.text_at(d.name(), cx, cy + 28.0, 11.0, 500, th.ink, mix(INK2, 1.0, hv), 0.5);
                ui.zone(rect(cx - cw / 2.0, cy - 22.0, cw, 60.0), Act::Dial(d), "");
            }
        }
        // put everything back
        let act = Act::Do(Op::ChReset(id));
        if c.shape != Shape::default() {
            let (hv, _) = ui.feel(act);
            let q = rect(r.x + 12.0 + 2.0 * cw + 14.0, r.y + 356.0, 2.0 * cw - 28.0, 28.0);
            ui.d.fill(q, th.ink, th.f1 + (th.f2 - th.f1) * hv, 14.0);
            ui.d.text_at("Reset shape", q.x + q.w / 2.0, q.y + 14.0, 13.0, 500, th.ink, 1.0, 0.5);
            ui.zone(q, act, "");
        }
        ui.d.fade = 1.0;
    }
}
