//! Letters and icons, drawn once each into a shared atlas.
//! On a Mac the letters are the system's own (San Francisco); elsewhere they are Inter, which comes with the app.

use super::gpu::{ATLAS, Upload};
use std::collections::HashMap;
use std::rc::Rc;
use swash::scale::{Render, ScaleContext, Source};
use swash::shape::ShapeContext;
use swash::zeno::{Cap, Format, Join, Mask, Stroke, Transform, Vector};
use swash::{FontRef, GlyphId};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Icon {
    Side, List, Roll, Mixer, Rack, Prev, Play, Pause, Rec, Loop, Metro, Undo, Redo, Theme, Find, Plus, Close, Left, Right, Down, Check, Wave, Only,
}
impl Icon {
    /// Every arc carries its own letter: the reader of these takes only the first of a run.
    fn path(self) -> &'static str {
        use Icon::*;
        match self {
            Side => "M4.5 4h11A1.5 1.5 0 0 1 17 5.5v9a1.5 1.5 0 0 1-1.5 1.5h-11A1.5 1.5 0 0 1 3 14.5v-9A1.5 1.5 0 0 1 4.5 4zM8 4v12",
            List => "M3 5.5h8M7 10h10M4.5 14.5h7",
            Roll => "M4.5 4h11A1.5 1.5 0 0 1 17 5.5v9a1.5 1.5 0 0 1-1.5 1.5h-11A1.5 1.5 0 0 1 3 14.5v-9A1.5 1.5 0 0 1 4.5 4zM7.7 4v12M12.3 4v12",
            Mixer => "M5 3.5v6M5 14.5v2M10 3.5v1.5M10 9.5v7M15 3.5v7.5M15 15.5v1M3 12h4M8 7.2h4M13 13.2h4",
            Rack => "M3.5 5.5h2.5v2.5h-2.5zM8.75 5.5h2.5v2.5h-2.5zM14 5.5h2.5v2.5h-2.5zM3.5 12h2.5v2.5h-2.5zM8.75 12h2.5v2.5h-2.5zM14 12h2.5v2.5h-2.5z",
            Prev => "M5 5v10M15 5.2v9.6L8 10z",
            Play => "M7 4.6v10.8L15.5 10z",
            Pause => "M7.2 5v10M12.8 5v10",
            Rec => "M10 4.2a5.8 5.8 0 1 0 0 11.6a5.8 5.8 0 0 0 0-11.6z",
            Loop => "M4 9V8.2A3.2 3.2 0 0 1 7.2 5H15M12.6 2.6 15 5l-2.4 2.4M16 11v.8A3.2 3.2 0 0 1 12.8 15H5M7.4 17.4 5 15l2.4-2.4",
            Metro => "M7.6 3.5h4.8l3 13H4.6zM10 12.5l5-7M5.6 12.5h8.8",
            Undo => "M4 8h8a4 4 0 0 1 0 8H8.5M7.2 4.6 3.8 8l3.4 3.4",
            Redo => "M16 8H8a4 4 0 0 0 0 8h3.5M12.8 4.6 16.2 8l-3.4 3.4",
            Theme => "M10 3.2a6.8 6.8 0 1 0 0 13.6a6.8 6.8 0 0 0 0-13.6z",
            Find => "M8.8 3.6a5.2 5.2 0 1 0 0 10.4a5.2 5.2 0 0 0 0-10.4zM12.7 12.7l3.7 3.7",
            Plus => "M10 4.5v11M4.5 10h11",
            Close => "M5.5 5.5l9 9M14.5 5.5l-9 9",
            Left => "M12.5 5l-5 5 5 5",
            Right => "M7.5 5l5 5-5 5",
            Down => "M5.5 7.8l4.5 4.6 4.5-4.6",
            Check => "M4.5 10.6l3.6 3.7 7.4-8.4",
            Wave => "M3 10h1.5M6.500 6.500v7M9.500 3.500v13M12.500 7.500v5M15.500 9v2",
            Only => "M8.6 6.700v6.600L14 10zM16.800 8.400A7 7 0 1 0 17 10",
        }
    }
    fn solid(self) -> bool {
        matches!(self, Icon::Play | Icon::Prev | Icon::Rec | Icon::Rack)
    }
    fn width(self) -> f32 {
        match self {
            Icon::Pause => 3.4,
            _ => 1.7,
        }
    }
}

#[derive(Clone, Copy)]
struct Slot {
    uv: [f32; 4],
    /// box in physical pixels, from the pen position on the baseline
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

/// A piece of a word, ready to place: atlas corner, then offset and size in points.
#[derive(Clone, Copy)]
pub struct Quad {
    pub uv: [f32; 4],
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

struct Run {
    glyphs: Vec<(u8, GlyphId, f32)>,
    width: f32,
}

struct Face {
    font: FontRef<'static>,
}

pub struct Text {
    faces: Vec<Face>,
    system: bool,
    spare: Vec<&'static str>,
    shape: ShapeContext,
    scale: ScaleContext,
    runs: HashMap<(u16, u16, bool), HashMap<Box<str>, Rc<Run>>>,
    count: usize,
    glyphs: HashMap<(u8, GlyphId, u16, u16, u8), Option<Slot>>,
    icons: HashMap<(Icon, u16, u8), Slot>,
    pen: (u32, u32, u32),
    pub uploads: Vec<Upload>,
    /// the atlas was wiped, so anything already placed this frame has to be placed again
    pub stale: bool,
    pub dpr: f32,
}

/// Space that San Francisco puts between letters at each size, in points (Apple's published table).
fn tracking(size: f32) -> f32 {
    const T: [f32; 24] = [0.41, 0.37, 0.33, 0.24, 0.17, 0.12, 0.06, 0.0, -0.08, -0.15, -0.23, -0.31, -0.43, -0.44, -0.45, -0.45, -0.36, -0.26, -0.10, 0.07, 0.15, 0.22, 0.29, 0.35];
    let i = (size - 4.0).clamp(0.0, 22.0);
    let k = i as usize;
    T[k] + (T[k + 1] - T[k]) * (i - k as f32)
}

fn face_of(bytes: &'static [u8]) -> Option<FontRef<'static>> {
    FontRef::from_index(bytes, 0)
}

impl Text {
    pub fn new(dpr: f32, bundled: bool) -> Text {
        let mut faces = vec![];
        if cfg!(target_os = "macos") && !bundled {
            if let Ok(b) = std::fs::read("/System/Library/Fonts/SFNS.ttf") {
                if let Some(font) = face_of(b.leak()).filter(|f| f.variations().len() > 0) {
                    faces.push(Face { font });
                }
            }
        }
        let system = !faces.is_empty();
        let inter: [&'static [u8]; 4] = [
            include_bytes!("../../assets/fonts/Inter-Regular.ttf"), include_bytes!("../../assets/fonts/Inter-Medium.ttf"),
            include_bytes!("../../assets/fonts/Inter-SemiBold.ttf"), include_bytes!("../../assets/fonts/Inter-Bold.ttf"),
        ];
        faces.extend(inter.into_iter().map(|b| Face { font: face_of(b).expect("the bundled font is whole") }));
        // for names in other scripts; read only when one turns up
        let spare = if cfg!(target_os = "macos") {
            vec!["/System/Library/Fonts/Supplemental/Arial Unicode.ttf", "/System/Library/Fonts/SFArabic.ttf"]
        } else {
            vec!["C:\\Windows\\Fonts\\seguisym.ttf", "C:\\Windows\\Fonts\\segoeui.ttf", "C:\\Windows\\Fonts\\msyh.ttc", "C:\\Windows\\Fonts\\malgun.ttf"]
        };
        let mut t = Text { faces, system, spare, shape: ShapeContext::new(), scale: ScaleContext::new(), runs: HashMap::new(), count: 0, glyphs: HashMap::new(), icons: HashMap::new(), pen: (1, 1, 0), uploads: vec![], stale: false, dpr };
        t.face_for('♭', 600); // the names of notes need it, so it is not looked for in the middle of a movement
        t
    }

    pub fn set_dpr(&mut self, d: f32) {
        if d != self.dpr {
            self.dpr = d;
            self.wipe();
        }
    }
    /// Forgets every letter that was drawn, so they are drawn and handed over again.
    pub fn wipe(&mut self) {
        self.glyphs.clear();
        self.icons.clear();
        self.pen = (1, 1, 0);
        self.uploads.clear();
        self.stale = true;
    }

    fn inter(&self, weight: u16) -> u8 {
        self.system as u8 + ((weight.clamp(400, 700) - 400) / 100) as u8
    }

    /// The face that has this letter.
    fn face_for(&mut self, c: char, weight: u16) -> u8 {
        let first = if self.system { 0 } else { self.inter(weight) };
        if self.faces[first as usize].font.charmap().map(c) != 0 || c.is_control() {
            return first;
        }
        let base = self.system as usize + 4;
        loop {
            for i in (self.system as usize..self.faces.len()).filter(|&i| i >= base || i == self.inter(weight) as usize) {
                if self.faces[i].font.charmap().map(c) != 0 {
                    return i as u8;
                }
            }
            if self.spare.is_empty() {
                return first;
            }
            let path = self.spare.remove(0);
            if let Some(font) = std::fs::read(path).ok().and_then(|b| face_of(b.leak())) {
                self.faces.push(Face { font });
            }
        }
    }

    fn run(&mut self, s: &str, size: f32, weight: u16, even: bool) -> Rc<Run> {
        let key = ((size * 8.0) as u16, weight, even);
        if let Some(r) = self.runs.get(&key).and_then(|m| m.get(s)) {
            return r.clone();
        }
        let mut run = Run { glyphs: vec![], width: 0.0 };
        let mut parts: Vec<(u8, String)> = vec![];
        for c in s.chars() {
            let f = if c == ' ' { parts.last().map_or_else(|| self.face_for(c, weight), |p| p.0) } else { self.face_for(c, weight) };
            match parts.last_mut() {
                Some(p) if p.0 == f => p.1.push(c),
                _ => parts.push((f, c.to_string())),
            }
        }
        for (f, part) in parts {
            let own = self.system && f == 0;
            let gap = if own { tracking(size) } else if f < self.system as u8 + 4 { -0.006 * size } else { 0.0 };
            let vars: &[(&str, f32)] = if own { &[("wght", weight as f32), ("opsz", size.clamp(17.0, 28.0))] } else { &[] };
            let feats: &[(&str, u16)] = if even { &[("tnum", 1)] } else { &[] };
            let mut sh = self.shape.builder(self.faces[f as usize].font).size(size).variations(vars.iter()).features(feats.iter()).build();
            sh.add_str(&part);
            let (glyphs, width) = (&mut run.glyphs, &mut run.width);
            sh.shape_with(|c| {
                for g in c.glyphs {
                    glyphs.push((f, g.id, *width + g.x));
                    *width += g.advance;
                }
                *width += gap;
            });
        }
        let run = Rc::new(run);
        self.count += 1;
        if self.count > 6000 {
            self.runs.clear();
            self.count = 0;
        }
        self.runs.entry(key).or_default().insert(s.into(), run.clone());
        run
    }

    pub fn width(&mut self, s: &str, size: f32, weight: u16) -> f32 {
        self.run(s, size, weight, false).width
    }

    /// Finds room in the atlas for w × h pixels.
    fn room(&mut self, w: u32, h: u32) -> (u32, u32) {
        let (mut x, mut y, mut row) = self.pen;
        if x + w + 1 > ATLAS {
            (x, y, row) = (1, y + row + 1, 0);
        }
        if y + h + 1 > ATLAS {
            self.wipe();
            (x, y, row) = (1, 1, 0);
        }
        self.pen = (x + w + 1, y, row.max(h));
        (x, y)
    }

    fn put(&mut self, w: u32, h: u32, px: Vec<u8>, x: f32, y: f32) -> Slot {
        let (ax, ay) = self.room(w, h);
        self.uploads.push(Upload { x: ax, y: ay, w, h, px });
        let a = ATLAS as f32;
        Slot { uv: [ax as f32 / a, ay as f32 / a, w as f32 / a, h as f32 / a], x, y, w: w as f32, h: h as f32 }
    }

    /// Places a word with its left edge at `x` and its capitals centred on `y`. Returns its width.
    #[allow(clippy::too_many_arguments)]
    pub fn place(&mut self, s: &str, x: f32, y: f32, size: f32, weight: u16, even: bool, align: f32, out: &mut impl FnMut(Quad)) -> f32 {
        let run = self.run(s, size, weight, even);
        let d = self.dpr;
        let left = (x - run.width * align) * d;
        let cap = if self.system { 0.705 } else { 0.727 };
        let base = ((y + size * cap * 0.5) * d).round();
        let px = (size * d * 8.0) as u16;
        for &(f, id, gx) in &run.glyphs {
            let p = left + gx * d;
            let whole = p.floor();
            let sub = ((p - whole) * 4.0) as u8;
            let key = (f, id, px, weight, sub);
            let slot = match self.glyphs.get(&key) {
                Some(s) => *s,
                None => {
                    let own = self.system && f == 0;
                    let vars: &[(&str, f32)] = if own { &[("wght", weight as f32), ("opsz", size.clamp(17.0, 28.0))] } else { &[] };
                    let mut sc = self.scale.builder(self.faces[f as usize].font).size(size * d).hint(false).variations(vars.iter()).build();
                    let img = Render::new(&[Source::Outline]).format(Format::Alpha).offset(Vector::new(sub as f32 / 4.0 + 0.125, 0.0)).render(&mut sc, id);
                    let slot = img.filter(|i| i.placement.width > 0 && i.placement.height > 0).map(|i| {
                        let p = i.placement;
                        self.put(p.width, p.height, i.data, p.left as f32, -p.top as f32)
                    });
                    self.glyphs.insert(key, slot);
                    slot
                }
            };
            if let Some(s) = slot {
                out(Quad { uv: s.uv, x: (whole + s.x) / d, y: (base + s.y) / d, w: s.w / d, h: s.h / d });
            }
        }
        run.width
    }

    /// Places an icon centred on a point. `size` is the side of its 20-unit box.
    pub fn icon(&mut self, i: Icon, x: f32, y: f32, size: f32, half: bool, out: &mut impl FnMut(Quad)) {
        let d = self.dpr;
        let key = (i, (size * d * 8.0) as u16, half as u8);
        let slot = match self.icons.get(&key) {
            Some(s) => *s,
            None => {
                let k = size * d / 20.0;
                let path = if half { "M10 3.2a6.8 6.8 0 0 1 0 13.6z" } else { i.path() };
                let mut st = Stroke::new(i.width());
                st.cap(Cap::Round).join(Join::Round);
                let t = Some(Transform::scale(k, k));
                let render = |solid: bool| {
                    let mut m = Mask::new(path);
                    if !solid {
                        m.style(st);
                    }
                    m.transform(t).format(Format::Alpha).render()
                };
                // solid icons keep their round-cornered outline, as they did in the preview
                let (mut px, mut p) = render(half);
                if i.solid() && !half {
                    let (q, r) = render(true);
                    for y in 0..r.height as i32 {
                        for x in 0..r.width as i32 {
                            let (a, b) = (x + r.left - p.left, y + r.top - p.top);
                            if a >= 0 && b >= 0 && a < p.width as i32 && b < p.height as i32 {
                                let v = &mut px[(b * p.width as i32 + a) as usize];
                                *v = (*v).max(q[(y * r.width as i32 + x) as usize]);
                            }
                        }
                    }
                }
                if p.width == 0 || p.height == 0 {
                    (px, p.width, p.height) = (vec![0], 1, 1);
                }
                let s = self.put(p.width, p.height, px, p.left as f32, p.top as f32);
                self.icons.insert(key, s);
                s
            }
        };
        let (l, t) = (((x - size / 2.0) * d).round(), ((y - size / 2.0) * d).round());
        out(Quad { uv: slot.uv, x: (l + slot.x) / d, y: (t + slot.y) / d, w: slot.w / d, h: slot.h / d });
    }
}
