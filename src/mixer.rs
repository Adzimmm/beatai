//! The mixer: one strip for every channel, and one for the whole song.

use crate::app::*;
use crate::gfx::*;
use crate::song::*;
use crate::ui::*;

const PITCH: f32 = 80.0;
const SW: f32 = 58.0;

impl App {
    fn mix_frame(&self) -> (f32, f32, f32) {
        (self.g.l + 48.0 - self.mx, TOP + 76.0, self.h - 176.0)
    }
    pub fn mix_max(&self) -> f32 {
        (self.g.l + 48.0 + (self.song.channels.len() as f32 + 1.0) * PITCH + 40.0 - self.w).max(0.0)
    }
    fn strip_x(&self, i: usize) -> f32 {
        self.mix_frame().0 + i as f32 * PITCH + if i == self.song.channels.len() { 18.0 } else { 0.0 }
    }

    pub fn draw_mixer(&mut self, ui: &mut Ui) {
        let th = ui.th;
        let (w, h, l) = (self.w, self.h, self.g.l);
        let (x0, y0, y1) = self.mix_frame();
        let sh = y1 - y0;
        ui.d.b(0.0, 0.0, w, h, th.l1, 1.0, 0.0);
        for (db, p) in [("0", 0.8), ("−6", pos_of(0.501)), ("−12", pos_of(0.251)), ("−24", pos_of(0.063)), ("−48", pos_of(0.004))] {
            let y = y1 - p * sh;
            ui.d.b(0.0, y, w, 1.0, th.ink, if db == "0" { 0.2 } else { 0.07 }, 0.0);
            ui.d.text_at(db, x0 - 14.0, y, 11.0, 500, th.ink, 0.62, 1.0);
        }
        let n = self.song.channels.len();
        let any = self.song.channels.iter().any(|c| c.solo);
        for i in 0..=n {
            let x = self.strip_x(i);
            if x > w || x + SW < -20.0 {
                continue;
            }
            let mx = x + SW / 2.0;
            let master = i == n;
            let c = self.song.channels.get(i);
            let (vol, off) = c.map_or((self.song.master, false), |c| (c.vol, c.mute || any && !c.solo));
            let col = c.map_or(th.ink, |c| c.hue.rgb());
            let a = if off { 0.3 } else { 1.0 };
            ui.d.b(x, y0, SW, sh, th.bg, 1.0, 16.0);
            ui.d.b(x, y0, SW, sh, th.ink, if self.ch == i && !master { 0.12 } else { 0.07 }, 16.0);
            let fy = y1 - vol * sh;
            ui.d.b(x, fy, SW, y1 - fy, col, if master { 0.16 } else { 0.36 } * a, 14.0);
            if master {
                for k in 0..2 {
                    let q = pos_of(self.main[k]) * sh;
                    ui.d.b(x + k as f32 * (SW / 2.0 + 1.0), y1 - q, SW / 2.0 - 1.0, q, col, 0.9, 12.0);
                }
            } else {
                let q = pos_of(self.levels.get(i).copied().unwrap_or(0.0)) * sh;
                if q > 2.0 {
                    ui.d.b(x, y1 - q, SW, q, col, a, 14.0);
                }
            }
            let fader = if master { Dial::Master } else { Dial::Vol(i as u16) };
            ui.zone(rect(x - 8.0, y0 - 14.0, SW + 16.0, sh + 20.0), Act::Dial(fader), "");
            if let Some(c) = c {
                let i = i as u16;
                let ky = TOP + 26.0;
                for (kx, d, name) in [(mx - 15.5, Dial::Pan(i), "Pan"), (mx + 15.5, Dial::Room(i), "Room")] {
                    let (hv, _) = ui.feel(Act::Dial(d));
                    ui.knob(kx, ky, 12.0, 3.2, d.get(&self.song), d.both(), if off { th.ink } else { col }, a);
                    ui.d.dot(kx, ky, 4.0 * hv, th.ink, hv * 0.6);
                    ui.d.text_at(name, kx, ky + 23.0, 11.0, 500, th.ink, mix(0.68, 1.0, hv), 0.5);
                    ui.zone(rect(kx - 15.5, ky - 18.0, 31.0, 50.0), Act::Dial(d), "");
                }
                for (k, (t, on, op, tip)) in [("M", c.mute, Op::Mute(i), "Mute"), ("S", c.solo, Op::Solo(i), "Solo")].into_iter().enumerate() {
                    let bx = mx - 27.0 + k as f32 * 28.0;
                    let (hv, _) = ui.feel(Act::Do(op));
                    ui.d.b(bx, y1 + 10.0, 26.0, 22.0, th.ink, if on { 1.0 } else { mix(0.1, 0.2, hv) }, 8.0);
                    ui.d.text_at(t, bx + 13.0, y1 + 21.0, 11.0, 700, if on { th.bg } else { th.ink }, if on { 1.0 } else { 0.8 }, 0.5);
                    ui.zone(rect(bx - 1.0, y1 + 8.0, 28.0, 26.0), Act::Do(op), tip);
                }
                let r = rect(x - 9.0, y1 + 37.0, SW + 18.0, 23.0);
                let (hv, _) = ui.feel(Act::Name(i));
                ui.d.fill(r, th.ink, if self.ch == i as usize { th.f1 } else { th.f1 * hv }, 11.0);
                // “Kompang anak” becomes “K. anak”, so two drums can still be told apart
                let mut s = c.name.clone();
                if let (true, Some((a, b))) = (ui.d.text.width(&s, 12.0, 600) > SW + 10.0, c.name.split_once(' ')) {
                    s = format!("{}. {}", a.chars().next().unwrap_or(' '), b.trim());
                }
                let s = ui.d.short(&s, SW + 10.0, 12.0, 600).into_owned();
                ui.d.text_at(&s, mx, y1 + 48.0, 12.0, 600, th.ink, if off { 0.5 } else { 1.0 }, 0.5);
                ui.zone(r, Act::Name(i), "Double-click to shape the sound");
            } else {
                ui.d.text_at("Master", mx, y1 + 21.0, 12.0, 600, th.ink, 1.0, 0.5);
            }
        }
        ui.d.b(l, 0.0, w, TOP - 8.0, th.l1, 0.97, 0.0);
    }

    /// The glass that floats on a view: the playhead's bead, or the fader caps.
    pub fn view_glass(&mut self, ui: &mut Ui, t: f32) {
        let th = ui.th;
        if self.view == PLAYLIST && !self.only {
            let x = self.bar_x(self.pos / BAR);
            if x > self.g.l + HEAD - 14.0 && x < self.w + 30.0 {
                let m = Melt { r: rect(x - 11.0, 64.0, 22.0, 26.0), round: 11.0, frost: 0.0, tint: th.clear };
                ui.d.glass(&[m], CAP, &th, Look { a: t, mag: 0.12, ..Default::default() });
            }
        }
        if self.view == MIXER {
            let (_, y0, y1) = self.mix_frame();
            for i in 0..=self.song.channels.len() {
                let x = self.strip_x(i);
                if x > self.w || x + SW < 0.0 {
                    continue;
                }
                let v = self.song.channels.get(i).map_or(self.song.master, |c| c.vol);
                let r = rect(x - 5.0, y1 - v * (y1 - y0) - 15.0, SW + 10.0, 30.0);
                ui.d.glass(&[Melt { r, round: 15.0, frost: 0.0, tint: th.clear }], CAP, &th, Look { a: t, ..Default::default() });
                let (cx, cy) = r.mid();
                ui.d.num(&db_text(v), cx, cy, 12.0, 600, th.ink, t * self.mo.boot.v, 0.5);
            }
        }
    }

    /// The fader position under the pointer.
    pub fn fader_at(&self, y: f32) -> f32 {
        let (_, y0, y1) = self.mix_frame();
        (y1 - y) / (y1 - y0)
    }
    pub fn fader_tall(&self) -> f32 {
        let (_, y0, y1) = self.mix_frame();
        y1 - y0
    }
}
