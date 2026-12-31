//! The piano roll: the notes of one channel in one pattern, their loudness, and the keys beside them.

use crate::app::*;
use crate::engine::Cmd;
use crate::gfx::*;
use crate::input::{Drag, Mouse};
use crate::song::*;
use crate::ui::*;

pub const LOW: i32 = 12;
pub const HIGH: i32 = 108;
pub const RH: f32 = 20.0;

/// Steps between the lines that notes hold on to, with the name of each.
pub const GRIDS: [(&str, f32); 7] = [("1/4", 4.0), ("1/8", 2.0), ("1/16", 1.0), ("1/32", 0.5), ("1/8 triplet", 4.0 / 3.0), ("1/16 triplet", 2.0 / 3.0), ("Free", 1.0 / 16.0)];

pub const SCALES: [(&str, &[u8]); 10] = [
    ("No scale", &[0, 2, 4, 5, 7, 9, 11]),
    ("Major", &[0, 2, 4, 5, 7, 9, 11]),
    ("Minor", &[0, 2, 3, 5, 7, 8, 10]),
    ("Harmonic minor", &[0, 2, 3, 5, 7, 8, 11]),
    ("Pentatonic", &[0, 2, 4, 7, 9]),
    ("Minor pentatonic", &[0, 3, 5, 7, 10]),
    ("Pelog", &[0, 1, 3, 7, 8]),
    ("Slendro", &[0, 2, 5, 7, 9]),
    ("Hijaz", &[0, 1, 4, 5, 7, 8, 10]),
    ("Blues", &[0, 3, 5, 6, 7, 10]),
];

fn black(k: i32) -> bool {
    matches!(k.rem_euclid(12), 1 | 3 | 6 | 8 | 10)
}

/// Where the roll's parts are: left edge of the notes, top of the loudness lane, width of a step.
#[derive(Clone, Copy)]
pub struct Frame {
    pub x0: f32,
    pub yb: f32,
    pub pw: f32,
    pub len: f32,
}

impl App {
    pub fn roll(&self) -> Frame {
        let x0 = self.g.l + KEYS;
        let len = self.song.patterns[self.ro.pat].len as f32;
        Frame { x0, yb: self.h - 190.0, pw: ((self.w - x0 - 20.0) / len).max(0.5) * self.ro.zoom, len }
    }
    pub fn roll_max(&self) -> (f32, f32) {
        let f = self.roll();
        ((f.len * f.pw - (self.w - f.x0 - 20.0)).max(0.0), ((HIGH - LOW + 1) as f32 * RH - (f.yb - TOP)).max(0.0))
    }
    fn pitch_y(&self, m: f32) -> f32 {
        TOP + (HIGH as f32 - m) * RH - self.ro.ry
    }
    fn pitch_at(&self, y: f32) -> i32 {
        HIGH - ((y - TOP + self.ro.ry) / RH).floor() as i32
    }
    fn step_x(&self, f: &Frame, s: f32) -> f32 {
        f.x0 + s * f.pw - self.ro.sx
    }
    fn step_at(&self, f: &Frame, x: f32) -> f32 {
        (x - f.x0 + self.ro.sx) / f.pw
    }
    pub fn center_roll(&mut self) {
        let ch = self.ro.ch as u16;
        let p = &self.song.patterns[self.ro.pat];
        let own: Vec<f32> = p.notes.iter().filter(|n| n.ch == ch).map(|n| n.pitch as f32).collect();
        let root = self.song.channels.get(self.ro.ch).map_or(60.0, |c| crate::sounds::root(&c.sound) as f32);
        let m = if own.is_empty() { root } else { (own.iter().cloned().fold(f32::MAX, f32::min) + own.iter().cloned().fold(0.0, f32::max)) / 2.0 };
        let seen = self.h - 190.0 - TOP;
        self.ro.ry = ((HIGH as f32 - m) * RH - seen / 2.0 + RH / 2.0).clamp(0.0, self.roll_max().1);
    }
    /// Patterns that sound together with this one: its notes are drawn faintly behind.
    fn company(&self) -> Vec<(usize, f64)> {
        let me = self.ro.pat;
        let Some(c) = self.song.clips.iter().find(|c| c.body == Body::Pattern(me as u16)) else { return vec![] };
        let mut out: Vec<(usize, f64)> = vec![];
        for k in &self.song.clips {
            if let Body::Pattern(p) = k.body {
                if p as usize != me && k.at < c.end() && k.end() > c.at && !out.iter().any(|o| o.0 == p as usize) && !self.song.tracks[k.track as usize].mute {
                    // where the other pattern begins, counted in steps of this one
                    out.push((p as usize, (k.at - c.at) * BAR - k.off + c.off));
                }
            }
        }
        out
    }

    pub fn draw_roll(&mut self, ui: &mut Ui) {
        let th = ui.th;
        let f = self.roll();
        let (l, w, h) = (self.g.l, self.w, self.h);
        let Frame { x0, yb, pw, len } = f;
        let pat = self.song.patterns[self.ro.pat].clone();
        let Some(chn) = self.song.channels.get(self.ro.ch).cloned() else {
            ui.d.b(0.0, 0.0, w, h, th.l1, 1.0, 0.0);
            ui.d.text_at("Add a sound to write notes for it.", (l + w) / 2.0, h / 2.0, 15.0, 500, th.ink, INK2, 0.5);
            return;
        };
        let (col, ink) = (chn.hue.rgb(), deep(chn.hue.rgb()));
        let now = self.local(self.ro.pat).map(|v| v as f32);
        let mut lit = self.lit;

        // rows; the notes of the scale are lighter
        let scale = SCALES[self.song.scale as usize % SCALES.len()].1;
        let key = if self.song.scale == 0 { 0 } else { self.song.key as i32 };
        ui.d.clip(rect(0.0, TOP - 20.0, w, yb - TOP + 20.0), 0.0, 0.0);
        for m in LOW..=HIGH {
            let y = self.pitch_y(m as f32);
            if y > yb || y + RH < TOP - 20.0 {
                continue;
            }
            let inside = scale.contains(&((m - key).rem_euclid(12) as u8));
            ui.d.b(0.0, y, w, RH + 0.5, if inside { th.l0 } else { th.l1 }, 1.0, 0.0);
            if !inside {
                ui.d.b(0.0, y, w, RH + 0.5, th.ink, th.scale * 0.7, 0.0);
            }
            if (m - key).rem_euclid(12) == 0 {
                ui.d.b(0.0, y + RH - 0.5, w, 1.0, th.ink, 0.16, 0.0);
            }
        }
        let grid = GRIDS[self.ro.grid as usize].1;
        let fine = if grid < 1.0 && grid * pw > 7.0 { grid } else if grid > 1.0 && grid.fract() != 0.0 { grid } else { 1.0 };
        let (s0, s1) = ((self.step_at(&f, x0 - 80.0) / fine).floor().max(0.0) as i32, (self.step_at(&f, w).min(len) / fine).ceil() as i32);
        for i in s0..=s1 {
            let s = i as f32 * fine;
            if s > len {
                break;
            }
            let on = |k: f32| (s / k - (s / k).round()).abs() < 1e-3;
            let a = if on(16.0) { th.g0 * 1.3 } else if on(4.0) { th.g1 } else { th.g2 };
            if a > th.g2 || pw * fine > 5.0 {
                ui.d.b(self.step_x(&f, s), TOP - 10.0, 1.0, yb - TOP + 10.0, th.ink, a, 0.0);
            }
        }
        let end = self.step_x(&f, len);
        ui.d.b(end, TOP - 10.0, (w - end).max(0.0), yb, th.bg, 0.6, 0.0);

        // what else sounds at the same time
        if self.ro.ghosts {
            let mut ghost = |at: f32, n: &Note, c: Rgb| {
                let (x, nw, y) = (self.step_x(&f, at) + 0.5, n.len.min(len - at) * pw - 1.0, self.pitch_y(n.pitch as f32) + 2.5);
                if at >= 0.0 && at < len && y < yb && y > TOP - 40.0 {
                    ui.d.b(x, y, nw, RH - 5.0, c, 0.1, 5.0);
                    ui.d.ring(x, y, nw, RH - 5.0, c, 0.42, 5.0, 1.0);
                }
            };
            for n in pat.notes.iter().filter(|n| n.ch as usize != self.ro.ch) {
                ghost(n.at, n, self.song.channels[n.ch as usize].hue.rgb());
            }
            for (p, from) in self.company() {
                let q = &self.song.patterns[p];
                let ql = q.len as f64;
                let mut lap = from.rem_euclid(ql) - ql;
                while lap < len as f64 {
                    for n in &q.notes {
                        let root = crate::sounds::root(&self.song.channels[n.ch as usize].sound);
                        // plain steps say nothing about pitch
                        if n.pitch != root || q.notes.iter().any(|o| o.ch == n.ch && o.pitch != root) {
                            ghost((lap + n.at as f64) as f32, n, self.song.channels[n.ch as usize].hue.rgb());
                        }
                    }
                    lap += ql;
                }
            }
        }

        for n in pat.notes.iter().filter(|n| n.ch as usize == self.ro.ch) {
            let [at, pitch] = self.ro.drift.get(&n.uid).copied().unwrap_or([n.at, n.pitch as f32]);
            let (x, y, nw) = (self.step_x(&f, at), self.pitch_y(pitch), n.len * pw - 1.0);
            let on = now.is_some_and(|s| s >= n.at && s < n.at + n.len);
            if on {
                lit[n.pitch as usize & 127] = true;
                ui.d.soft(x - 3.0, y - 2.0, nw + 6.0, RH + 4.0, col, 0.34, 9.0, 9.0);
            }
            ui.d.b(x + 0.5, y + 1.0, nw, RH - 2.0, col, mix(0.62, 1.0, n.vel), 6.0);
            if on || self.ro.sel.contains(&n.uid) {
                ui.d.ring(x + 0.5, y + 1.0, nw, RH - 2.0, th.ink, 1.0, 6.0, 1.6);
            }
            if nw > 28.0 {
                ui.d.text(&pitch_name(n.pitch), x + 7.0, y + RH / 2.0, 11.0, 600, ink, 0.95);
            }
        }
        if let Drag::Marquee { x: mx, y: my, .. } = self.drag {
            let (ax, ay) = (self.step_x(&f, mx), TOP + my - self.ro.ry);
            let r = rect(ax.min(ui.at.0), ay.min(ui.at.1), (ax - ui.at.0).abs(), (ay - ui.at.1).abs());
            ui.d.fill(r, th.ink, 0.08, 6.0);
            ui.d.ring(r.x, r.y, r.w, r.h, th.ink, 0.5, 6.0, 1.0);
        }
        if let Some(s) = now {
            ui.d.b(self.step_x(&f, s) - 0.75, TOP - 8.0, 1.5, yb - TOP + 8.0, th.ink, 1.0, 0.7);
        }
        ui.d.unclip();

        // keys
        let kw = KEYS - 8.0;
        ui.d.clip(rect(0.0, TOP - 14.0, w, yb - TOP + 14.0), 0.0, 0.0);
        ui.d.b(l, TOP - 14.0, kw, h, th.kw, 1.0, 0.0);
        for m in LOW..=HIGH {
            let y = self.pitch_y(m as f32);
            if y > yb || y + RH < TOP - 30.0 {
                continue;
            }
            if lit[m as usize] && !black(m) {
                let (up, dn) = (if black(m + 1) { RH / 2.0 } else { 0.0 }, if black(m - 1) { RH / 2.0 } else { 0.0 });
                ui.d.b(l, y - up, kw, RH + up + dn, col, 1.0, 3.0);
            }
            if matches!(m % 12, 0 | 5) {
                ui.d.b(l, y + RH - 0.5, kw, 1.0, th.kb, 0.3, 0.0);
            }
            if black(m) {
                ui.d.b(l, y + RH / 2.0 - 0.5, kw, 1.0, th.kb, 0.3, 0.0);
            }
        }
        for m in LOW..=HIGH {
            let y = self.pitch_y(m as f32);
            if y > yb || y + RH < TOP - 30.0 {
                continue;
            }
            if black(m) {
                ui.d.b(l - 6.0, y + 1.0, kw * 0.6 + 6.0, RH - 2.0, if lit[m as usize] { col } else { th.kb }, 1.0, 4.0);
            }
            let named = if self.song.scale == 0 { m % 12 == 0 } else { (m - key).rem_euclid(12) == 0 || (m - key).rem_euclid(12) == 7 };
            if named && !black(m) {
                ui.d.text_at(&pitch_name(m as u8), l + kw - 7.0, y + RH / 2.0, 11.0, 500, th.kb, 0.85, 1.0);
            }
        }
        ui.d.fade(l + kw, TOP - 14.0, 9.0, h, BLACK, 0.16, 0.0, false);
        ui.d.unclip();

        // loudness
        ui.d.b(0.0, yb, w, h, th.bg, 1.0, 0.0);
        ui.d.b(0.0, yb, w, 1.0, th.ink, 0.14, 0.0);
        ui.d.text("Velocity", l + 14.0, yb + 20.0, 12.0, 500, th.ink, 0.7);
        ui.d.clip(rect(x0 - 6.0, yb, w, h), 0.0, 0.0);
        let mut s = 0.0;
        while s <= len {
            ui.d.b(self.step_x(&f, s), yb, 1.0, 104.0, th.ink, if s % 16.0 == 0.0 { th.g1 } else { th.g2 }, 0.0);
            s += 4.0;
        }
        for n in pat.notes.iter().filter(|n| n.ch as usize == self.ro.ch) {
            let at = self.ro.drift.get(&n.uid).map_or(n.at, |d| d[0]);
            let (x, v) = (self.step_x(&f, at), n.vel * 78.0);
            let a = if self.ro.sel.is_empty() || self.ro.sel.contains(&n.uid) { 1.0 } else { 0.4 };
            ui.d.b(x, yb + 96.0 - v, 3.0, v, col, a, 1.5);
            ui.d.dot(x + 1.5, yb + 96.5 - v, 9.0, col, a);
        }
        ui.d.unclip();

        // the ruler
        ui.d.b(l, 0.0, w, TOP - 8.0, th.bg, 0.97, 0.0);
        ui.d.fade(l, TOP - 8.0, w, 12.0, th.bg, 0.97, 0.0, true);
        ui.d.clip(rect(x0 - 2.0, 0.0, w, TOP), 0.0, 0.0);
        for b in 0..(len / 16.0).ceil() as i32 {
            ui.d.text(&(b + 1).to_string(), self.step_x(&f, b as f32 * 16.0) + 6.0, 77.0, 11.0, 700, th.ink, 1.0);
        }
        ui.d.unclip();
        // which lines notes hold on to
        let r = rect(l + 6.0, 64.0, 62.0, 26.0);
        let act = Act::Do(Op::Page(crate::menus::Page::Roll));
        let (hv, k) = ui.feel(act);
        ui.d.fill(r, th.ink, th.f1 + (th.f2 - th.f1) * hv, 13.0);
        let name = GRIDS[self.ro.grid as usize].0.split(' ').next().unwrap();
        let label = if name.len() == GRIDS[self.ro.grid as usize].0.len() { name.to_string() } else { format!("{name}T") };
        let tw = ui.d.text.width(&label, 12.0, 600);
        ui.d.text(&label, r.x + (r.w - tw - 13.0) / 2.0, 77.0, 12.0, 600, th.ink, 1.0);
        ui.d.icon_k(Icon::Down, r.x + (r.w + tw - 13.0) / 2.0 + 8.0, 77.5, 11.0, k, th.ink, 0.7);
        ui.zone(r, act, "Grid, scale and tools");
    }

    /* ───────── by hand ───────── */

    pub fn grid(&self) -> f32 {
        GRIDS[self.ro.grid as usize].1
    }
    fn hit_note(&self, x: f32, y: f32) -> Option<Note> {
        let f = self.roll();
        let (s, m, ch) = (self.step_at(&f, x), self.pitch_at(y), self.ro.ch as u16);
        // short notes can still be caught
        let slack = 3.0 / f.pw;
        self.song.patterns[self.ro.pat].notes.iter().rev().find(|n| n.ch == ch && n.pitch as i32 == m && s >= n.at && s < n.at + n.len.max(slack)).copied()
    }
    /// 1 near the end of a note, 0 on it.
    pub fn note_grip(&self, x: f32, y: f32) -> Option<bool> {
        let f = self.roll();
        self.hit_note(x, y).map(|n| {
            let left = (n.at + n.len - self.step_at(&f, x)) * f.pw;
            left < 9f32.min(n.len * f.pw / 3.0)
        })
    }
    pub fn picked_notes(&self) -> Vec<Note> {
        self.song.patterns[self.ro.pat].notes.iter().filter(|n| self.ro.sel.contains(&n.uid)).copied().collect()
    }

    pub fn roll_press(&mut self, x: f32, y: f32, m: Mouse) -> Drag {
        let f = self.roll();
        if y < TOP - 8.0 || self.song.channels.is_empty() {
            if y > 58.0 && x > f.x0 - 6.0 {
                self.roll_seek(x);
                return Drag::RollSeek;
            }
            return Drag::None;
        }
        if y > f.yb {
            if x > f.x0 - 8.0 {
                self.mark();
                self.set_vel(x, x, y);
                return Drag::Loudness { x };
            }
            return Drag::None;
        }
        if x < f.x0 {
            let p = self.pitch_at(y).clamp(LOW, HIGH) as u8;
            self.send(Cmd::Down { ch: self.ro.ch, pitch: p, vel: 0.8 });
            return Drag::Keys { ch: self.ro.ch, pitch: p };
        }
        let s = self.step_at(&f, x);
        let hit = self.hit_note(x, y);
        if m.right {
            self.mark();
            self.ro.sel.clear();
            self.erase(hit.map(|n| n.uid));
            return Drag::Erase { any: hit.is_some() };
        }
        if hit.is_none() && (m.shift || m.cmd) {
            if !m.shift {
                self.ro.sel.clear();
            }
            return Drag::Marquee { x: s, y: y - TOP + self.ro.ry, keep: self.ro.sel.clone() };
        }
        if s >= f.len {
            self.ro.sel.clear();
            return Drag::None;
        }
        let g = self.grid();
        if let Some(n) = hit {
            if m.shift {
                if !self.ro.sel.remove(&n.uid) {
                    self.ro.sel.insert(n.uid);
                }
                return Drag::None;
            }
            if !self.ro.sel.contains(&n.uid) {
                self.ro.sel = [n.uid].into();
            }
            (self.ro.vel, self.ro.len) = (n.vel, n.len);
            self.hear(self.ro.ch, Some(n.pitch), n.vel);
            if self.note_grip(x, y) == Some(true) {
                return Drag::NoteEnd { step: s, lead: n.uid, start: self.picked_notes(), moved: false };
            }
            return Drag::Notes { x, y, step: s, pitch: n.pitch as i32, lead: n.uid, start: self.picked_notes(), moved: false, copy: m.alt };
        }
        // a new note
        self.mark();
        let at = ((s / g).floor() * g).min(f.len - g.min(f.len));
        let n = Note { ch: self.ro.ch as u16, at, len: self.ro.len.min(f.len - at), pitch: self.pitch_at(y).clamp(LOW, HIGH) as u8, vel: self.ro.vel, uid: uid() };
        self.song.pattern(self.ro.pat).notes.push(n);
        self.ro.sel = [n.uid].into();
        self.edited(true);
        self.hear(self.ro.ch, Some(n.pitch), n.vel);
        Drag::Notes { x, y, step: s, pitch: n.pitch as i32, lead: n.uid, start: vec![n], moved: true, copy: false }
    }

    fn roll_seek(&mut self, x: f32) {
        let f = self.roll();
        let s = self.step_at(&f, x).clamp(0.0, f.len - 1.0).round() as f64;
        if self.only && self.pat == self.ro.pat {
            self.seek(s);
        } else if let Some(c) = self.clip_at(self.ro.pat, self.pos).or_else(|| self.song.clips.iter().find(|c| c.body == Body::Pattern(self.ro.pat as u16))) {
            // the same place in the song, inside the clip that is playing or the first one
            let to = c.at * BAR + (s - c.off).rem_euclid(f.len as f64);
            self.seek(to.min(c.end() * BAR - 1.0));
        }
    }

    pub fn erase(&mut self, n: Option<u32>) {
        if let Some(u) = n {
            self.song.pattern(self.ro.pat).notes.retain(|k| k.uid != u);
            self.edited(true);
        }
    }

    /// Sets the loudness of every note between two places.
    fn set_vel(&mut self, xa: f32, xb: f32, y: f32) {
        let f = self.roll();
        let v = ((f.yb + 96.0 - y) / 78.0).clamp(0.05, 1.0);
        let (a, b) = (self.step_at(&f, xa.min(xb)), self.step_at(&f, xa.max(xb)));
        let reach = 7.0 / f.pw;
        let (ch, sel) = (self.ro.ch as u16, self.ro.sel.clone());
        let p = self.song.pattern(self.ro.pat);
        let ok = |n: &Note| n.ch == ch && (sel.is_empty() || sel.contains(&n.uid));
        let mut any = false;
        for n in p.notes.iter_mut().filter(|n| ok(n) && n.at >= a - reach && n.at <= b + reach) {
            n.vel = v;
            any = true;
        }
        if !any && xa == xb {
            // a press between notes takes the nearest one
            let near = p.notes.iter().filter(|n| ok(n)).map(|n| n.at).min_by(|p, q| (p - a).abs().total_cmp(&(q - a).abs()));
            if let Some(at) = near.filter(|at| (at - a).abs() * f.pw < 26.0) {
                p.notes.iter_mut().filter(|n| ok(n) && n.at == at).for_each(|n| n.vel = v);
            }
        }
        self.ro.vel = v;
        self.edited(true);
    }

    pub fn roll_drag(&mut self, d: Drag, x: f32, y: f32, m: Mouse) -> Drag {
        let f = self.roll();
        let g = if m.cmd { 1.0 / 16.0 } else { self.grid() };
        let s = self.step_at(&f, x);
        match d {
            Drag::RollSeek => {
                self.roll_seek(x);
                Drag::RollSeek
            }
            Drag::Loudness { x: was } => {
                self.set_vel(was, x, y);
                Drag::Loudness { x }
            }
            Drag::Keys { ch, pitch } => {
                let p = self.pitch_at(y).clamp(LOW, HIGH) as u8;
                if p != pitch {
                    self.send(Cmd::Up { ch, pitch });
                    self.send(Cmd::Down { ch, pitch: p, vel: 0.8 });
                }
                Drag::Keys { ch, pitch: p }
            }
            Drag::Erase { any } => {
                let hit = self.hit_note(x, y).map(|n| n.uid);
                self.erase(hit);
                Drag::Erase { any: any || hit.is_some() }
            }
            Drag::Marquee { x: mx, y: my, keep } => {
                let yy = y - TOP + self.ro.ry;
                let (s0, s1) = (mx.min(s), mx.max(s));
                let (p0, p1) = (HIGH as f32 - my.max(yy) / RH, HIGH as f32 + 1.0 - my.min(yy) / RH);
                let ch = self.ro.ch as u16;
                let inside: Vec<u32> = self.song.patterns[self.ro.pat].notes.iter().filter(|n| n.ch == ch && n.at < s1 && n.at + n.len > s0 && (n.pitch as f32) > p0 && (n.pitch as f32) < p1).map(|n| n.uid).collect();
                self.ro.sel = keep.clone();
                self.ro.sel.extend(inside);
                Drag::Marquee { x: mx, y: my, keep }
            }
            Drag::Notes { x: ox, y: oy, step, pitch, mut lead, mut start, mut moved, copy } => {
                if !moved {
                    if (x - ox).abs() + (y - oy).abs() < 4.0 {
                        return Drag::Notes { x: ox, y: oy, step, pitch, lead, start, moved, copy };
                    }
                    self.mark();
                    moved = true;
                    if copy {
                        for n in &mut start {
                            let old = n.uid;
                            n.uid = uid();
                            if old == lead {
                                lead = n.uid;
                            }
                            self.song.pattern(self.ro.pat).notes.push(*n);
                        }
                        self.ro.sel = start.iter().map(|n| n.uid).collect();
                    }
                }
                let least = start.iter().map(|n| n.at).fold(f32::MAX, f32::min);
                let most = start.iter().map(|n| n.at + n.len).fold(0.0, f32::max);
                let ds = (((s - step) / g).round() * g).clamp(-least, (f.len - most).max(-least));
                let (lo, hi) = (start.iter().map(|n| n.pitch).min().unwrap_or(60) as i32, start.iter().map(|n| n.pitch).max().unwrap_or(60) as i32);
                let dp = (self.pitch_at(y) - pitch).clamp(LOW - lo, HIGH - hi);
                let mut heard = None;
                let p = self.song.pattern(self.ro.pat);
                for n in &start {
                    if let Some(k) = p.notes.iter_mut().find(|k| k.uid == n.uid) {
                        let to = (n.at + ds, (n.pitch as i32 + dp) as u8);
                        if (k.at, k.pitch) != to {
                            self.ro.drift.entry(k.uid).or_insert([k.at, k.pitch as f32]);
                            if k.uid == lead && k.pitch != to.1 {
                                heard = Some((to.1, k.vel));
                            }
                            (k.at, k.pitch) = to;
                        }
                    }
                }
                self.edited(true);
                if let Some((p, v)) = heard {
                    self.hear(self.ro.ch, Some(p), v);
                }
                Drag::Notes { x: ox, y: oy, step, pitch, lead, start, moved, copy }
            }
            Drag::NoteEnd { step, lead, start, mut moved } => {
                if !moved && (s - step).abs() * f.pw < 3.0 {
                    return Drag::NoteEnd { step, lead, start, moved };
                }
                if !moved {
                    self.mark();
                    moved = true;
                }
                let Some(n) = start.iter().find(|n| n.uid == lead) else { return Drag::None };
                let end = (((n.at + n.len + s - step) / g).round() * g).max(n.at + g.min(n.len));
                let d = end - n.at - n.len;
                let p = self.song.pattern(self.ro.pat);
                for n in &start {
                    if let Some(k) = p.notes.iter_mut().find(|k| k.uid == n.uid) {
                        k.len = (n.len + d).clamp(g.min(n.len), (f.len - n.at).max(0.0625));
                        if k.uid == lead {
                            self.ro.len = k.len;
                        }
                    }
                }
                self.edited(true);
                Drag::NoteEnd { step, lead, start, moved }
            }
            d => d,
        }
    }

    /// Moves the chosen notes by keys.
    pub fn nudge(&mut self, steps: f32, pitch: i32) {
        let (sel, ch) = (self.ro.sel.clone(), self.ro.ch);
        let len = self.song.patterns[self.ro.pat].len as f32;
        let own = self.picked_notes();
        if own.is_empty() || own.iter().any(|n| n.at + steps < -1e-3 || n.at + steps >= len || !(LOW..=HIGH).contains(&(n.pitch as i32 + pitch))) {
            return;
        }
        self.mark();
        for n in self.song.pattern(self.ro.pat).notes.iter_mut().filter(|n| sel.contains(&n.uid)) {
            self.ro.drift.entry(n.uid).or_insert([n.at, n.pitch as f32]);
            n.at = (n.at + steps).max(0.0);
            n.pitch = (n.pitch as i32 + pitch) as u8;
        }
        self.edited(true);
        if pitch != 0 && !self.playing {
            self.hear(ch, Some((own[0].pitch as i32 + pitch) as u8), own[0].vel);
        }
    }

    /// Moves notes onto the grid: the chosen ones, or all of the channel's.
    pub fn quantise(&mut self) {
        let (g, sel, ch) = (self.grid(), self.ro.sel.clone(), self.ro.ch as u16);
        let len = self.song.patterns[self.ro.pat].len as f32;
        self.mark();
        for n in self.song.pattern(self.ro.pat).notes.iter_mut().filter(|n| n.ch == ch && (sel.is_empty() || sel.contains(&n.uid))) {
            let to = (n.at / g).round() * g;
            let to = if to >= len { to - g } else { to };
            if to != n.at {
                self.ro.drift.entry(n.uid).or_insert([n.at, n.pitch as f32]);
                n.at = to.max(0.0);
            }
        }
        self.edited(true);
    }
}
