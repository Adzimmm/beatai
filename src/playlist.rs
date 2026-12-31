//! The playlist: clips on tracks, the ruler above them, and everything done to them by hand.

use crate::app::*;
use crate::gfx::*;
use crate::input::{Drag, Mouse};
use crate::song::*;
use crate::sounds;
use crate::ui::*;

/// Notes of a pattern as they are drawn small: step, length, height from the top, thickness.
pub fn mini(p: &Pattern) -> Vec<[f32; 4]> {
    let mut chs: Vec<u16> = p.notes.iter().map(|n| n.ch).collect();
    chs.sort_unstable();
    chs.dedup();
    let many = chs.len() > 1;
    let lo = p.notes.iter().map(|n| n.pitch).min().unwrap_or(0) as f32;
    let hi = p.notes.iter().map(|n| n.pitch).max().unwrap_or(0) as f32;
    let span = hi - lo + 1.0;
    let rows = if many { chs.len() as f32 } else { span.max(5.0) };
    p.notes
        .iter()
        .map(|n| {
            let y = if many { chs.binary_search(&n.ch).unwrap_or(0) as f32 } else { hi - n.pitch as f32 + (rows - span) / 2.0 };
            [n.at, n.len, y / rows, 1.0 / rows]
        })
        .collect()
}

impl App {
    pub fn bar_x(&self, bar: f64) -> f32 {
        self.g.l + HEAD + (bar * self.li.zx as f64) as f32 - self.li.sx
    }
    pub fn bar_at(&self, x: f32) -> f64 {
        ((x - self.g.l - HEAD + self.li.sx) / self.li.zx) as f64
    }
    pub fn lane_at(&self, y: f32) -> i32 {
        ((y - TOP + self.li.sy) / self.li.th).floor() as i32
    }
    /// The step that clips move in, in bars.
    pub fn snap(&self) -> f64 {
        match self.li.zx {
            z if z >= 220.0 => 1.0 / 16.0,
            z if z >= 40.0 => 0.25,
            z if z >= 20.0 => 0.5,
            _ => 1.0,
        }
    }
    pub fn list_max(&self) -> (f32, f32) {
        let lane = self.w - self.g.l - HEAD;
        let end = (self.song.end() as f32 + 8.0) * self.li.zx;
        let tall = (self.song.tracks.len() as f32 + 1.0) * self.li.th + 90.0 - (self.h - TOP);
        ((end - lane * 0.4).max(0.0), tall.max(0.0))
    }
    /// Brings a track into view when it is above or below what can be seen.
    pub fn show_track(&mut self, t: usize) {
        let (y, tall) = (TOP - self.li.sy + t as f32 * self.li.th, self.li.th);
        let low = self.h - 92.0; // the glass below covers the rest
        let by = if y < TOP { y - TOP } else { (y + tall - low).max(0.0) };
        if by != 0.0 {
            self.li.to_y = Some(self.li.sy + by);
        }
    }
    pub fn clip(&self, uid: u32) -> Option<&Clip> {
        self.song.clips.iter().find(|c| c.uid == uid)
    }
    /// What a clip is called.
    pub fn clip_name(&self, c: &Clip) -> String {
        match &c.body {
            Body::Pattern(p) => self.song.patterns[*p as usize].name.clone(),
            Body::Audio(ch) => self.song.channels[*ch as usize].name.clone(),
            Body::Curve { ch, param, .. } => format!("{} {}", self.song.channels[*ch as usize].name, param.name().to_lowercase()),
        }
    }
    fn clip_hue(&self, c: &Clip) -> Rgb {
        match &c.body {
            Body::Pattern(p) => self.song.patterns[*p as usize].hue,
            Body::Audio(ch) => self.song.channels[*ch as usize].hue,
            Body::Curve { .. } => self.song.tracks[c.track as usize].hue,
        }
        .rgb()
    }
    fn clip_spot(&self, c: &Clip) -> [f32; 3] {
        self.li.drift.get(&c.uid).copied().unwrap_or([c.at as f32, c.track as f32, 0.0])
    }

    pub fn draw_playlist(&mut self, ui: &mut Ui) {
        let th = ui.th;
        let (l, w, h, lh, bw) = (self.g.l, self.w, self.h, self.li.th, self.li.zx);
        let x0 = l + HEAD;
        let y0 = TOP - self.li.sy;
        let n = self.song.tracks.len();
        let lanes = n + 3;
        let lane = |i: usize| if i & 1 == 1 { th.l1 } else { th.l0 };
        for i in 0..lanes {
            let y = y0 + i as f32 * lh;
            ui.d.b(0.0, y, w, lh + 0.5, lane(i), 1.0, 0.0);
            if let Some(t) = self.song.tracks.get(i) {
                ui.d.b(0.0, y, w, lh + 0.5, t.hue.rgb(), th.wash, 0.0);
            }
        }
        let tall = lanes as f32 * lh;
        let b0 = self.bar_at(0.0).floor().max(0.0) as i64;
        let b1 = self.bar_at(w).ceil() as i64;
        let every = if bw < 34.0 { 4 } else if bw < 58.0 { 2 } else { 1 };
        for b in b0..=b1 {
            if bw < 10.0 && b % 4 != 0 {
                continue;
            }
            let x = self.bar_x(b as f64);
            ui.d.b(x, y0, 1.0, tall, th.ink, if b % 4 == 0 { th.g0 } else { th.g1 }, 0.0);
            if bw > 44.0 {
                for k in 1..4 {
                    ui.d.b(self.bar_x(b as f64 + k as f64 / 4.0), y0, 1.0, tall, th.ink, th.g2, 0.0);
                }
            }
            if bw > 200.0 {
                for k in (1..16).filter(|k| k % 4 != 0) {
                    ui.d.b(self.bar_x(b as f64 + k as f64 / 16.0), y0, 1.0, tall, th.ink, th.g2 * 0.6, 0.0);
                }
            }
        }

        let minis: Vec<Vec<[f32; 4]>> = self.song.patterns.iter().map(|p| mini(p)).collect();
        for front in [false, true] {
            for c in &self.song.clips {
                if self.li.sel.contains(&c.uid) == front {
                    let [at, tr, z] = self.clip_spot(c);
                    let (x, y, cw) = (self.bar_x(at as f64), y0 + tr * lh, c.len as f32 * bw);
                    if x < w && x + cw > 0.0 && y < h && y + lh > 0.0 {
                        self.draw_clip(ui, c, &minis, rect(x, y, cw, lh), z, x0);
                    }
                }
            }
        }
        self.draw_take(ui, y0);
        if let Some((bar, t, name, long)) = self.carried_to() {
            let r = rect(self.bar_x(bar), y0 + t as f32 * lh, (long as f32 * bw).max(8.0), lh);
            ui.d.b(r.x + 1.0, r.y + 1.5, r.w - 2.0, r.h - 3.0, th.ink, 0.12, 9.0);
            ui.d.ring(r.x + 1.0, r.y + 1.5, r.w - 2.0, r.h - 3.0, th.ink, 0.8, 9.0, 1.5);
            ui.d.text(&name, r.x + 10.0, r.y + 12.5, 11.0, 600, th.ink, 0.9);
        }
        if let Drag::Marquee { x: mx, y: my, .. } = self.drag {
            let (ax, ay) = (self.bar_x(mx as f64), y0 + my * lh);
            let (bx, by) = ui.at;
            let r = rect(ax.min(bx), ay.min(by), (ax - bx).abs(), (ay - by).abs());
            ui.d.fill(r, th.ink, 0.08, 6.0);
            ui.d.ring(r.x, r.y, r.w, r.h, th.ink, 0.5, 6.0, 1.0);
        }

        let px = self.bar_x(self.pos / BAR);
        if !self.only {
            ui.d.b(px - 0.75, TOP - 6.0, 1.5, h, th.ink, 1.0, 0.7);
        }

        // clips dissolve under the track names, and stay visible below the browser's glass
        for i in 0..lanes {
            let y = y0 + i as f32 * lh;
            ui.d.fade(l - 18.0, y, 18.0, lh + 0.5, lane(i), 0.0, 0.93, false);
            ui.d.b(l, y, HEAD - 34.0, lh + 0.5, lane(i), 0.93, 0.0);
            ui.d.fade(l + HEAD - 34.0, y, 40.0, lh + 0.5, lane(i), 0.93, 0.0, false);
            let my = y + lh / 2.0;
            let shown = y + lh > TOP;
            if let Some(t) = self.song.tracks.get(i) {
                let (act, name) = (Act::Do(Op::TrMute(i as u16)), Act::Name(0x8000 | i as u16));
                let (hv, k) = ui.feel(act);
                let s = 9.0 * k * (1.0 + 0.2 * hv);
                if t.mute { ui.d.ring(l + 20.5 - s / 2.0, my - s / 2.0, s, s, th.ink, 0.5 + 0.3 * hv, s / 2.0, 1.5) } else { ui.d.dot(l + 20.5, my, s, t.hue.rgb(), 1.0) }
                ui.d.fit(&t.name, l + 34.0, my, HEAD - 42.0, 13.0, 600, th.ink, if t.mute { 0.5 } else { 1.0 });
                if shown {
                    ui.zone(rect(l, y.max(TOP), 32.0, y + lh - y.max(TOP)), act, "Mute this track");
                    ui.zone(rect(l + 32.0, y.max(TOP), HEAD - 40.0, y + lh - y.max(TOP)), name, "");
                }
            } else if i == n {
                let act = Act::Do(Op::TrAdd);
                let (hv, k) = ui.feel(act);
                ui.d.icon_k(Icon::Plus, l + 20.5, my, 15.0, k, th.ink, mix(0.55, 1.0, hv));
                ui.d.text("Add track", l + 34.0, my, 13.0, 500, th.ink, mix(0.55, 1.0, hv));
                if shown {
                    ui.zone(rect(l, y.max(TOP), HEAD - 8.0, y + lh - y.max(TOP)), act, "");
                }
            }
        }

        // the ruler
        ui.d.b(l, 0.0, w, TOP - 8.0, th.bg, 0.96, 0.0);
        ui.d.fade(l, TOP - 8.0, w, 12.0, th.bg, 0.96, 0.0, true);
        if l > 1.0 {
            ui.d.fade(l - 18.0, 0.0, 18.0, TOP, th.bg, 0.0, 0.96, false);
        }
        let ry = 77.0;
        let near = |x: f32| ui.hot == Some(Act::Canvas) && (ui.at.1 - ry).abs() < 14.0 && (ui.at.0 - x).abs() < 8.0;
        let (s, e) = (self.bar_x(self.song.loop_at), self.bar_x(self.song.loop_end));
        if self.song.loop_on {
            ui.d.clip(rect(x0 - 10.0, 0.0, w, h), 0.0, 0.0);
            ui.d.b(s, ry - 12.0, e - s, 24.0, th.ink, 0.085, 8.0);
            for (x, inside) in [(s, 3.0), (e, -5.0)] {
                let on = near(x) || matches!(self.drag, Drag::LoopEdge { end } if end == (x == e));
                ui.d.b(x + inside, ry - 5.0, 2.0, 10.0, th.ink, if on { 0.9 } else { 0.25 }, 1.0);
            }
            ui.d.unclip();
        }
        let widths: Vec<f32> = self.song.markers.iter().map(|m| ui.d.text.width(&m.name, 11.0, 700)).collect();
        for b in b0..=b1 {
            let x = self.bar_x(b as f64);
            if x < l + 40.0 || b % every != 0 {
                continue;
            }
            let hidden = self.song.markers.iter().zip(&widths).any(|(m, mw)| b as f64 >= m.at && x < self.bar_x(m.at) + 34.0 + mw || (b as f64) < m.at && x + 22.0 > self.bar_x(m.at) + 6.0);
            if !hidden {
                ui.d.text(&(b + 1).to_string(), x + 6.0, ry, 11.0, 500, th.ink, 0.6 * smooth(x0 - 60.0, x0 - 6.0, x));
            }
        }
        for (i, m) in self.song.markers.iter().enumerate() {
            let x = self.bar_x(m.at);
            if x > l + 40.0 && x < w {
                let a = smooth(x0 - 60.0, x0 - 6.0, x);
                let nw = ui.d.text(&(m.at.floor() as i64 + 1).to_string(), x + 6.0, ry, 11.0, 700, th.ink, a);
                let tw = ui.d.text(&m.name, x + 11.0 + nw, ry, 11.0, 700, th.ink, a);
                if a > 0.5 {
                    ui.zone(rect(x + 8.0, ry - 11.0, nw + tw + 6.0, 22.0), Act::Name(0x4000 | i as u16), "");
                }
            }
        }
    }

    fn draw_clip(&self, ui: &mut Ui, c: &Clip, minis: &[Vec<[f32; 4]>], r: Rect, z: f32, x0: f32) {
        let th = ui.th;
        let (x, y, w, h) = (r.x, r.y, r.w, r.h);
        let col = self.clip_hue(c);
        let ink = deep(col);
        let track = &self.song.tracks[c.track as usize];
        let off = match &c.body {
            Body::Audio(ch) => self.song.channels[*ch as usize].mute,
            _ => false,
        };
        let a = if track.mute || off { 0.28 } else { 1.0 };
        let sel = self.li.sel.contains(&c.uid);
        if z > 0.01 {
            ui.d.soft(x, y + 8.0 * z, w, h, BLACK, 0.34 * z, 12.0, 16.0);
        }
        ui.d.b(x + 1.0, y + 1.5, w - 2.0, h - 3.0, col, a, 9.0);
        let (top, bh) = (y + 20.0, h - 27.0);
        let bw = self.li.zx;
        let (left, right) = ((x + 1.0).max(-8.0), (x + w - 2.0).min(self.w + 8.0));
        match &c.body {
            Body::Pattern(p) => {
                let pat = &self.song.patterns[*p as usize];
                let (st, len) = (bw / 16.0, pat.len as f32);
                let start = x - c.off as f32 * st;
                let mut k = ((left - start) / (len * st)).floor().max(0.0);
                while start + k * len * st < right {
                    for [s, n, ny, nh] in &minis[*p as usize] {
                        let nx = start + (k * len + s) * st;
                        if nx >= right || nx < x - 0.5 || nx + n * st < left {
                            continue;
                        }
                        ui.d.b(nx + 1.0, top + ny * bh, (n * st - 1.0).min(right - nx - 2.0).max(1.6), (nh * bh - 1.0).max(2.0), ink, 0.78 * a, 1.4);
                    }
                    k += 1.0;
                    // a hair line where the pattern begins again
                    let sx = start + k * len * st;
                    if sx < right - 4.0 && len * st > 24.0 {
                        ui.d.b(sx, y + 5.0, 1.0, 10.0, ink, 0.3 * a, 0.0);
                    }
                }
            }
            Body::Audio(ch) => {
                let chn = &self.song.channels[*ch as usize];
                if let Some(s) = self.sample_of(&chn.sound) {
                    let my = top + bh / 2.0;
                    let q = bw / 16.0 / (bw / 16.0 / 3.4).round().max(1.0);
                    let secs = self.song.step_secs() * BAR / bw as f64;
                    let rate = ((chn.shape.tune / 12.0) as f64).exp2();
                    // bars stay where they are in the clip while it scrolls
                    let mut i = ((left - x) / q).floor().max(1.0);
                    while x + i * q < right - 2.0 {
                        let t = (c.off + (i * q) as f64 * secs) * rate;
                        let v = (s.height(t, t + q as f64 * secs * rate) * bh * 0.5).max(1.0);
                        ui.d.b(x + i * q, my - v, 1.9, v * 2.0, ink, 0.7 * a, 1.0);
                        i += 1.0;
                    }
                } else {
                    ui.d.fit("Audio is missing", x + 9.0, top + bh / 2.0, w - 18.0, 11.0, 500, ink, 0.8);
                }
            }
            Body::Curve { pts, .. } => {
                let mut q = (left - x).max(3.0);
                while x + q < right - 2.0 {
                    let v = curve(pts, q / w) * bh;
                    ui.d.b(x + q, top + bh - v, 2.0, v, ink, 0.2 * a, 0.0);
                    q += 2.0;
                }
                let (mut q, mut last) = ((left - x).max(3.0), None);
                while x + q < right - 1.0 {
                    let p = (x + q, top + bh - curve(pts, q / w) * bh);
                    if let Some((lx, ly)) = last {
                        ui.d.line(lx, ly, p.0, p.1, 2.4, ink, 0.95 * a);
                    }
                    last = Some(p);
                    q += 4.0;
                }
                if sel || pts.len() == 1 {
                    for p in pts {
                        let (px, py) = (x + (p[0] * w).clamp(6.0, w - 6.0), top + bh - p[1] * bh);
                        ui.d.dot(px, py, 10.0, ink, a);
                        ui.d.dot(px, py, 5.0, WHITE, a);
                    }
                }
            }
        }
        let name = self.clip_name(c);
        let tw = ui.d.text.width(&name, 11.0, 600);
        let tx = (x + 9.0).max((x0 + 8.0).min(x + w - tw - 9.0));
        let na = 0.95 * a * smooth(x0 - 26.0, x0 + 2.0, tx);
        if na > 0.01 {
            if w > tw + 14.0 {
                ui.d.text(&name, tx, y + 11.5, 11.0, 600, ink, na);
            } else if w > 26.0 {
                ui.d.fit(&name, x + 7.0, y + 11.5, w - 11.0, 11.0, 600, ink, na);
            }
        }
        if sel {
            ui.d.ring(x, y + 0.5, w, h - 1.0, th.ink, 1.0, 10.0, 2.0);
        }
    }

    /// A voice while it is being recorded.
    fn draw_take(&self, ui: &mut Ui, y0: f32) {
        let Some(from) = self.mic.began() else { return };
        if !(self.rec && self.rec_mic && self.playing) {
            return;
        }
        let track = self.free_track(from / BAR, 1e6);
        let (x, h) = (self.bar_x(from / BAR), self.li.th);
        let r = rect(x, y0 + track as f32 * h, self.bar_x(self.pos / BAR) - x, h);
        if r.w < 2.0 {
            return;
        }
        ui.d.b(r.x + 1.0, r.y + 1.5, r.w - 2.0, r.h - 3.0, REC, 0.9, 9.0);
        let (top, bh) = (r.y + 20.0, r.h - 27.0);
        let bars = self.mic.outline((r.w / 3.5) as usize);
        for (i, v) in bars.iter().enumerate() {
            let v = (v * bh * 0.5).max(1.0);
            ui.d.b(r.x + 3.0 + i as f32 * 3.5, top + bh / 2.0 - v, 1.9, v * 2.0, WHITE, 0.85, 1.0);
        }
        ui.d.text("Recording", r.x + 9.0, r.y + 11.5, 11.0, 600, WHITE, smooth(60.0, 90.0, r.w));
    }

    /// The first track with nothing on it between two bars; one past the last if every track is taken.
    pub fn free_track(&self, from: f64, to: f64) -> usize {
        (0..self.song.tracks.len()).find(|&t| self.song.clips.iter().all(|c| c.track as usize != t || c.end() <= from + 1e-6 || c.at >= to - 1e-6)).unwrap_or(self.song.tracks.len())
    }
    pub fn need_track(&mut self, t: usize) {
        while self.song.tracks.len() <= t {
            let n = self.song.tracks.len();
            self.song.tracks.push(Track { name: format!("Track {}", n + 1), hue: Hue::nth(n), mute: false });
        }
    }

    /// The channel whose notes a pattern is about.
    pub fn lead(&self, p: usize) -> usize {
        let pat = &self.song.patterns[p];
        let tuned = pat.notes.iter().find(|n| n.pitch != sounds::root(&self.song.channels[n.ch as usize].sound));
        tuned.or(pat.notes.first()).map_or(self.ch, |n| n.ch as usize)
    }

    /* ───────── by hand ───────── */

    pub fn hit_clip(&self, x: f32, y: f32) -> Option<&Clip> {
        let (b, t) = (self.bar_at(x), self.lane_at(y));
        let on = |c: &&Clip| c.track as i32 == t && b >= c.at && b < c.end();
        self.song.clips.iter().rev().filter(|c| self.li.sel.contains(&c.uid)).find(on).or_else(|| self.song.clips.iter().rev().find(on))
    }
    /// Which part of a clip is under the pointer: its front, its end, or a point of its curve.
    pub fn grip(&self, c: &Clip, x: f32, y: f32) -> Grip {
        let (x0, w) = (self.bar_x(c.at), c.len as f32 * self.li.zx);
        if let Body::Curve { pts, .. } = &c.body {
            if self.li.sel.contains(&c.uid) {
                let (top, bh) = (TOP - self.li.sy + c.track as f32 * self.li.th + 20.0, self.li.th - 27.0);
                let near = pts.iter().enumerate().map(|(i, p)| (i, (x0 + (p[0] * w).clamp(6.0, w - 6.0) - x).hypot(top + bh - p[1] * bh - y))).min_by(|a, b| a.1.total_cmp(&b.1));
                if let Some((i, d)) = near {
                    if d < 10.0 {
                        return Grip::Point(i);
                    }
                }
            }
        }
        let edge = 10f32.min(w / 4.0);
        if x0 + w - x < edge {
            Grip::End
        } else if x - x0 < edge.min(7.0) && w > 24.0 {
            Grip::Front
        } else {
            Grip::Middle
        }
    }

    pub fn list_press(&mut self, x: f32, y: f32, m: Mouse) -> Drag {
        let x0 = self.g.l + HEAD;
        let bar = self.bar_at(x);
        if y < TOP - 4.0 {
            if y < 58.0 || x < x0 - 10.0 {
                return Drag::None;
            }
            let q = (bar * 4.0).round() / 4.0;
            self.spot = (q.max(0.0), 0);
            if m.right {
                self.open_menu(Page::Ruler, rect(x, y, 1.0, 1.0));
                return Drag::None;
            }
            if self.song.loop_on && !m.shift {
                let (s, e) = (self.bar_x(self.song.loop_at), self.bar_x(self.song.loop_end));
                if (x - e).abs() < 7.0 || (x - s).abs() < 7.0 {
                    self.mark();
                    return Drag::LoopEdge { end: (x - e).abs() <= (x - s).abs() };
                }
            }
            if m.shift {
                self.mark();
                return Drag::LoopNew { from: bar.floor().max(0.0) };
            }
            self.list_seek(x, m.alt);
            return Drag::Seek;
        }
        let lane = self.lane_at(y);
        self.cut = bar;
        self.spot = ((bar / self.snap()).floor() * self.snap(), lane.max(0) as usize);
        let hit = self.hit_clip(x, y).cloned();
        let Some(c) = hit else {
            if m.right {
                self.open_menu(Page::Lane, rect(x, y, 1.0, 1.0));
                return Drag::None;
            }
            if m.twice && (lane as usize) < self.song.tracks.len() {
                self.put_pattern(self.pat, bar.floor(), lane as usize);
                return Drag::None;
            }
            if !m.shift {
                self.li.sel.clear();
            }
            return Drag::Marquee { x: bar as f32, y: (y - TOP + self.li.sy) / self.li.th, keep: self.li.sel.clone() };
        };
        if m.shift && !m.right {
            if !self.li.sel.remove(&c.uid) {
                self.li.sel.insert(c.uid);
            }
        } else if !self.li.sel.contains(&c.uid) {
            self.li.sel = [c.uid].into();
        }
        match &c.body {
            Body::Pattern(p) => {
                self.set_pat(*p as usize);
                if m.twice {
                    let ch = self.lead(*p as usize);
                    self.open_roll(*p as usize, ch);
                    return Drag::None;
                }
            }
            Body::Audio(ch) | Body::Curve { ch, .. } => {
                self.ch = *ch as usize;
                if m.twice && matches!(c.body, Body::Audio(_)) {
                    self.edit_channel(*ch as usize, rect(x, y, 1.0, 1.0));
                    return Drag::None;
                }
            }
        }
        let grip = self.grip(&c, x, y);
        if m.right {
            if let (Grip::Point(i), Body::Curve { pts, .. }) = (grip, &c.body) {
                if pts.len() > 2 {
                    self.mark();
                    self.with_curve(c.uid, |p| {
                        p.remove(i);
                    });
                    return Drag::None;
                }
            }
            self.open_menu(Page::Clip, rect(x, y, 1.0, 1.0));
            return Drag::None;
        }
        if m.twice && matches!(c.body, Body::Curve { .. }) && !matches!(grip, Grip::Point(_)) {
            let t = ((x - self.bar_x(c.at)) / (c.len as f32 * self.li.zx)).clamp(0.0, 1.0);
            let v = self.curve_height(&c, y);
            self.mark();
            let mut at = 0;
            self.with_curve(c.uid, |p| {
                at = p.iter().position(|q| q[0] > t).unwrap_or(p.len());
                p.insert(at, [t, v]);
            });
            return Drag::Point { uid: c.uid, i: at, moved: true };
        }
        match grip {
            Grip::Point(i) => Drag::Point { uid: c.uid, i, moved: false },
            Grip::Middle => Drag::Clips { x, y, bar, lane, lead: c.uid, start: self.picked(), moved: false, copy: m.alt },
            g => Drag::ClipEdge { x, bar, front: matches!(g, Grip::Front), lead: c.uid, start: self.picked(), moved: false },
        }
    }

    /// The chosen clips as they are now.
    pub fn picked(&self) -> Vec<Clip> {
        self.song.clips.iter().filter(|c| self.li.sel.contains(&c.uid)).cloned().collect()
    }
    fn curve_height(&self, c: &Clip, y: f32) -> f32 {
        let (top, bh) = (TOP - self.li.sy + c.track as f32 * self.li.th + 20.0, self.li.th - 27.0);
        ((top + bh - y) / bh).clamp(0.0, 1.0)
    }
    pub fn with_curve(&mut self, uid: u32, f: impl FnOnce(&mut Vec<[f32; 2]>)) {
        if let Some(Body::Curve { pts, .. }) = self.song.clips.iter_mut().find(|c| c.uid == uid).map(|c| &mut c.body) {
            f(pts);
            self.edited(true);
        }
    }
    pub fn list_seek(&mut self, x: f32, free: bool) {
        let bar = self.bar_at(x).max(0.0);
        let to = if free { (bar * 16.0).round() } else { (bar * 4.0).round() * 4.0 };
        if to != self.pos || self.playing {
            self.seek(to);
        }
    }

    /// Follows the pointer while clips, edges or points are held. Gives the drag back for the next move.
    pub fn list_drag(&mut self, d: Drag, x: f32, y: f32, m: Mouse) -> Drag {
        let bar = self.bar_at(x);
        let q = if m.cmd { 1.0 / 16.0 } else { self.snap() };
        let round = |v: f64| (v / q).round() * q;
        match d {
            Drag::Seek => {
                self.list_seek(x, m.alt);
                Drag::Seek
            }
            Drag::LoopEdge { end } => {
                let b = round(bar.max(0.0));
                if end { self.song.loop_end = b.max(self.song.loop_at + q) } else { self.song.loop_at = b.min(self.song.loop_end - q) }
                self.edited(false);
                Drag::LoopEdge { end }
            }
            Drag::LoopNew { from } => {
                let b = round(bar.max(0.0));
                (self.song.loop_at, self.song.loop_end) = if b > from { (from, b) } else { (b.min(from), from + q) };
                self.song.loop_on = true;
                self.edited(false);
                Drag::LoopNew { from }
            }
            Drag::Marquee { x: mx, y: my, keep } => {
                let lane = (y - TOP + self.li.sy) / self.li.th;
                let (b0, b1) = ((mx as f64).min(bar), (mx as f64).max(bar));
                let (t0, t1) = (my.min(lane).floor() as i32, my.max(lane).floor() as i32);
                self.li.sel = keep.clone();
                self.li.sel.extend(self.song.clips.iter().filter(|c| c.at < b1 && c.end() > b0 && (t0..=t1).contains(&(c.track as i32))).map(|c| c.uid));
                Drag::Marquee { x: mx, y: my, keep }
            }
            Drag::Clips { x: ox, y: oy, bar: b0, lane: l0, mut lead, mut start, mut moved, copy } => {
                if !moved {
                    if (x - ox).abs() + (y - oy).abs() < 5.0 {
                        return Drag::Clips { x: ox, y: oy, bar: b0, lane: l0, lead, start, moved, copy };
                    }
                    self.mark();
                    moved = true;
                    if copy {
                        for c in &mut start {
                            let old = c.uid;
                            c.uid = uid();
                            if old == lead {
                                lead = c.uid;
                            }
                            self.song.clips.push(c.clone());
                        }
                        self.li.sel = start.iter().map(|c| c.uid).collect();
                    }
                    self.li.lifted = true;
                    for c in &start {
                        self.li.drift.entry(c.uid).or_insert([c.at as f32, c.track as f32, 0.0]);
                    }
                }
                let Some(first) = start.iter().find(|c| c.uid == lead) else { return Drag::None };
                let least = start.iter().map(|c| c.at).fold(f64::MAX, f64::min);
                let db = (round(first.at + bar - b0) - first.at).max(-least);
                let (lo, hi) = (start.iter().map(|c| c.track).min().unwrap_or(0) as i32, start.iter().map(|c| c.track).max().unwrap_or(0) as i32);
                let dt = (self.lane_at(y) - l0).clamp(-lo, self.song.tracks.len() as i32 - 1 - hi);
                for c in &start {
                    if let Some(k) = self.song.clips.iter_mut().find(|k| k.uid == c.uid) {
                        (k.at, k.track) = (c.at + db, (c.track as i32 + dt) as u16);
                        self.li.drift.entry(c.uid).or_insert([k.at as f32, k.track as f32, 0.0]);
                    }
                }
                self.edited(true);
                Drag::Clips { x: ox, y: oy, bar: b0, lane: l0, lead, start, moved, copy }
            }
            Drag::ClipEdge { x: ox, bar: b0, front, lead, start, mut moved } => {
                if !moved && (x - ox).abs() < 3.0 {
                    return Drag::ClipEdge { x: ox, bar: b0, front, lead, start, moved };
                }
                if !moved {
                    self.mark();
                    moved = true;
                }
                let Some(first) = start.iter().find(|c| c.uid == lead).cloned() else { return Drag::None };
                let side = if front { first.at } else { first.end() };
                let d = round(side + bar - b0) - side;
                for c in &start {
                    let bars = self.trim(c, front, d, q);
                    if let Some(k) = self.song.clips.iter_mut().find(|k| k.uid == c.uid) {
                        (k.at, k.len, k.off) = bars;
                    }
                }
                self.edited(true);
                Drag::ClipEdge { x: ox, bar: b0, front, lead, start, moved }
            }
            Drag::Point { uid, i, mut moved } => {
                let Some(c) = self.clip(uid).cloned() else { return Drag::None };
                if !moved {
                    self.mark();
                    moved = true;
                }
                let t = ((x - self.bar_x(c.at)) / (c.len as f32 * self.li.zx)).clamp(0.0, 1.0);
                let v = self.curve_height(&c, y);
                self.with_curve(uid, |p| {
                    let lo = if i == 0 { 0.0 } else { p[i - 1][0] + 0.002 };
                    let hi = if i + 1 == p.len() { 1.0 } else { p[i + 1][0] - 0.002 };
                    p[i] = [t.clamp(lo, hi.max(lo)), v];
                });
                Drag::Point { uid, i, moved }
            }
            d => d,
        }
    }

    /// Where a clip begins, how long it is and where it starts inside, after one edge moved `d` bars.
    fn trim(&self, c: &Clip, front: bool, d: f64, q: f64) -> (f64, f64, f64) {
        let secs = self.song.step_secs() * BAR;
        let limit = match &c.body {
            Body::Audio(ch) => {
                let ch = &self.song.channels[*ch as usize];
                self.sample_of(&ch.sound).filter(|s| !s.looped).map(|s| s.secs() / ((ch.shape.tune / 12.0) as f64).exp2() / secs)
            }
            _ => None,
        };
        let least = q.min(c.len);
        if !front {
            let most = limit.map_or(1e6, |l| (l - c.off / secs).max(least));
            return (c.at, (c.len + d).clamp(least, most), c.off);
        }
        let d = d.clamp(-c.at, c.len - least);
        match &c.body {
            Body::Pattern(p) => {
                let len = self.song.patterns[*p as usize].len as f64;
                (c.at + d, c.len - d, (c.off + d * BAR).rem_euclid(len))
            }
            Body::Audio(_) if limit.is_some() => {
                let d = d.max(-c.off / secs);
                (c.at + d, c.len - d, (c.off + d * secs).max(0.0))
            }
            _ => (c.at + d, c.len - d, c.off),
        }
    }

    /// Puts a pattern into the song, as long as the pattern is.
    pub fn put_pattern(&mut self, p: usize, bar: f64, track: usize) {
        self.mark();
        self.need_track(track);
        let len = (self.song.patterns[p].len as f64 / BAR).max(0.25);
        let c = Clip { track: track as u16, at: bar.max(0.0), len, off: 0.0, body: Body::Pattern(p as u16), uid: uid() };
        self.li.sel = [c.uid].into();
        self.song.clips.push(c);
        self.edited(true);
    }
    /// Puts a channel's own audio into the song.
    pub fn put_audio(&mut self, ch: usize, bar: f64, track: usize) {
        self.need_track(track);
        let secs = self.song.step_secs() * BAR;
        let sound = self.song.channels[ch].sound.clone();
        self.grow_nature(&sound);
        let len = self.sample_of(&sound).filter(|s| !s.looped).map_or(4.0, |s| s.secs() / secs);
        let c = Clip { track: track as u16, at: bar.max(0.0), len: len.max(1.0 / 16.0), off: 0.0, body: Body::Audio(ch as u16), uid: uid() };
        self.li.sel = [c.uid].into();
        self.show_track(track);
        self.song.clips.push(c);
        self.edited(true);
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Grip {
    Front,
    Middle,
    End,
    Point(usize),
}

use crate::menus::Page;
