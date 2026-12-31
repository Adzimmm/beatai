//! The Agent's bubble: the round robot in the corner and the chat it opens, drawn with egui over BeatAI's own picture.

use crate::app::{App, Op};
use crate::gfx::Theme;
use crate::ui::Cursor;
use egui::{Color32, CursorIcon, Event as Said, FontData, FontDefinitions, FontFamily, Key, Modifiers, Order, Pos2, ViewportId, ViewportInfo, pos2};
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::event::{ElementState, WindowEvent};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};
use winit::window::Window;

const APP: &str = "BeatAI";
const NEVER: Duration = Duration::from_secs(3600);

/// What the graphics chip gets: shapes over the picture, and the letters and images they need.
#[derive(Default)]
pub struct Layer {
    pub jobs: Vec<egui::ClippedPrimitive>,
    pub new: egui::TexturesDelta,
    pub scale: f32,
}
impl Drop for Layer {
    fn drop(&mut self) {
        self.new.clear();
    }
}

pub struct Bubble {
    ctx: egui::Context,
    /// none when the program runs without a window
    state: Option<egui_winit::State>,
    info: ViewportInfo,
    pub layer: Layer,
    /// it wants to be drawn again then
    pub next: Option<Instant>,
    pub due: bool,
    at: Pos2,
    /// the button went down on it, so the release is its own too
    held: bool,
    cursor: CursorIcon,
    dark: Option<bool>,
    fresh: u32,
}

impl Bubble {
    pub fn new(window: Option<&Window>) -> Bubble {
        let ctx = egui::Context::default();
        ctx.set_fonts(fonts(0));
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        let state = window.map(|w| egui_winit::State::new(ctx.clone(), ViewportId::ROOT, w, Some(w.scale_factor() as f32), None, Some(8192)));
        Bubble { ctx, state, info: ViewportInfo::default(), layer: Layer::default(), next: None, due: true, at: pos2(-1e3, -1e3), held: false, cursor: CursorIcon::Default, dark: None, fresh: 0 }
    }

    /// Is this place on the robot or on the open chat?
    fn over(&self, p: Pos2) -> bool {
        self.ctx.layer_id_at(p).is_some_and(|l| l.order != Order::Background)
    }
    /// The keys go into the chat.
    pub fn typing(&self) -> bool {
        self.ctx.egui_wants_keyboard_input() || adzim_agent::typing()
    }
    /// The pointer over it, when it is there.
    pub fn cursor(&self) -> Option<Cursor> {
        (self.held || self.over(self.at)).then_some(match self.cursor {
            CursorIcon::Text => Cursor::Text,
            CursorIcon::Grab => Cursor::Grab,
            CursorIcon::Grabbing => Cursor::Grabbing,
            CursorIcon::ResizeHorizontal => Cursor::Sideways,
            CursorIcon::ResizeVertical => Cursor::Upright,
            _ => Cursor::Arrow,
        })
    }
    /// Gives the keys back to the song.
    pub fn let_go(&self) {
        self.ctx.memory_mut(|m| {
            if let Some(f) = m.focused() {
                m.surrender_focus(f);
            }
        });
    }

    /// Hears what happens in the window. True when it was meant for the bubble alone. `busy`: a hand holds something in the song.
    pub fn event(&mut self, w: &Window, e: &WindowEvent, mods: ModifiersState, busy: bool) -> bool {
        let mut mine = false;
        match e {
            WindowEvent::RedrawRequested => return false,
            WindowEvent::CursorMoved { position: p, .. } => {
                let k = w.scale_factor();
                self.at = pos2((p.x / k) as f32, (p.y / k) as f32);
                mine = self.held || !busy && self.over(self.at);
            }
            WindowEvent::CursorLeft { .. } => self.at = pos2(-1e3, -1e3),
            WindowEvent::MouseInput { state: ElementState::Pressed, .. } => {
                mine = self.held || !busy && self.over(self.at);
                self.held = mine;
            }
            WindowEvent::MouseInput { state: ElementState::Released, .. } => mine = std::mem::take(&mut self.held),
            WindowEvent::MouseWheel { .. } | WindowEvent::PinchGesture { .. } => {
                mine = !busy && self.over(self.at);
                if !mine {
                    return false;
                }
            }
            WindowEvent::KeyboardInput { event: k, .. } => {
                let toggle = k.physical_key == PhysicalKey::Code(KeyCode::KeyA) && mods.shift_key() && if cfg!(target_os = "macos") { mods.super_key() } else { mods.control_key() };
                if !self.typing() && !toggle {
                    return false; // keys play notes and give commands, and never wander into the chat
                }
                mine = k.state == ElementState::Pressed; // a note that is held may still be let go
            }
            WindowEvent::Ime(_) => {
                if !self.typing() {
                    return false;
                }
                mine = true;
            }
            _ => {}
        }
        if let Some(s) = &mut self.state {
            self.due |= s.on_window_event(w, e).repaint;
        }
        mine
    }

    /// The Mac's menu bar takes the keys of these commands before the window sees them. True when the chat used it.
    pub fn command(&mut self, op: Op) -> bool {
        if !self.typing() {
            return false;
        }
        let Some(s) = &mut self.state else { return false };
        let key = |key, shift| {
            let modifiers = Modifiers { shift, mac_cmd: cfg!(target_os = "macos"), command: true, ctrl: !cfg!(target_os = "macos"), alt: false };
            Said::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }
        };
        let e = match op {
            Op::Cut => Said::Cut,
            Op::Copy => Said::Copy,
            Op::Paste => match s.clipboard_text() {
                Some(t) => Said::Paste(t),
                None => return true,
            },
            Op::SelectAll => key(Key::A, false),
            Op::Undo => key(Key::Z, false),
            Op::Redo => key(Key::Z, true),
            _ => return false,
        };
        s.egui_input_mut().events.push(e);
        self.due = true;
        true
    }

    /// Files were let go over the window. True when the open chat took them.
    pub fn take_drop(&mut self) -> bool {
        let Some(s) = &mut self.state else { return false };
        self.due = true;
        let took = adzim_agent::take_drop(s.egui_input_mut());
        s.egui_input_mut().dropped_files.clear();
        took
    }
    /// While files are carried over the window, the system tells nothing of the pointer: `at` is asked for it.
    pub fn carry(&mut self, at: impl FnOnce() -> Option<(f32, f32)>) {
        let Some(s) = self.state.as_mut().filter(|s| !s.egui_input().hovered_files.is_empty()) else { return };
        if let Some((x, y)) = at() {
            s.egui_input_mut().events.push(Said::PointerMoved(pos2(x, y)));
        }
        self.due = true;
    }

    /// The graphics chip was started anew and has none of the letters.
    pub fn renew(&mut self) {
        self.fresh += 1;
        self.layer.new.clear();
        self.ctx.set_fonts(fonts(self.fresh));
        self.due = true;
    }

    /// Lets it think and makes its shapes for this moment.
    pub fn frame(&mut self, w: &Window, app: &App) {
        self.dress(app);
        let Some(s) = &mut self.state else { return };
        let mut raw = s.take_egui_input(w);
        egui_winit::update_viewport_info(&mut self.info, &self.ctx, w, false);
        raw.viewports.insert(ViewportId::ROOT, self.info.clone());
        let carried = !raw.hovered_files.is_empty();
        let mut out = self.run(raw);
        self.cursor = out.cursor_icon;
        if self.cursor().is_none() {
            // the song has the pointer
            out.cursor_icon = match app.cursor() {
                Cursor::Arrow => CursorIcon::Default,
                Cursor::Grab => CursorIcon::Grab,
                Cursor::Grabbing => CursorIcon::Grabbing,
                Cursor::Sideways => CursorIcon::ResizeHorizontal,
                Cursor::Upright => CursorIcon::ResizeVertical,
                Cursor::Cross => CursorIcon::Crosshair,
                Cursor::Text => CursorIcon::Text,
            };
        }
        if let Some(s) = &mut self.state {
            s.handle_platform_output(w, out);
        }
        if app.typing != crate::app::Typing::No {
            w.set_ime_allowed(true); // a name is being written in the song
        }
        if carried {
            let soon = Instant::now() + Duration::from_millis(40);
            self.next = Some(self.next.map_or(soon, |n| n.min(soon)));
        }
    }

    /// The same without a window, for pictures of the interface.
    #[cfg(feature = "drive")]
    pub fn still(&mut self, app: &App, dpr: f32, now: f64, events: Vec<Said>) {
        self.dress(app);
        let mut raw = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(app.w, app.h))), time: Some(now), events, focused: true, max_texture_side: Some(8192), ..Default::default() };
        raw.viewports.insert(ViewportId::ROOT, ViewportInfo { native_pixels_per_point: Some(dpr), focused: Some(true), ..Default::default() });
        self.run(raw);
    }

    fn run(&mut self, mut raw: egui::RawInput) -> egui::PlatformOutput {
        adzim_agent::take_drop(&mut raw);
        let out = self.ctx.run_ui(raw, |ui| adzim_agent::show(ui.ctx(), APP));
        self.due = false;
        self.next = out.viewport_output.get(&ViewportId::ROOT).map(|v| v.repaint_delay).filter(|d| *d < NEVER).map(|d| Instant::now() + d);
        self.layer.new.append(out.textures_delta);
        self.layer.scale = out.pixels_per_point;
        self.layer.jobs = self.ctx.tessellate(out.shapes, out.pixels_per_point);
        out.platform_output
    }

    /// The colours of BeatAI, light or dark.
    fn dress(&mut self, app: &App) {
        let dark = app.dark();
        if self.dark.replace(dark) == Some(dark) {
            return;
        }
        let th = Theme::at(dark as u8 as f32, true);
        let c = |v: [f32; 3]| Color32::from_rgb((v[0] * 255.0) as u8, (v[1] * 255.0) as u8, (v[2] * 255.0) as u8);
        let ink = |a: f32| c(th.ink).gamma_multiply(a);
        let mut v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
        v.panel_fill = if dark { Color32::from_rgb(0x2a, 0x2a, 0x2d) } else { Color32::from_rgb(0xfb, 0xfb, 0xfd) };
        v.window_fill = v.panel_fill;
        v.extreme_bg_color = if dark { c(th.bg) } else { Color32::WHITE };
        v.override_text_color = Some(ink(if dark { 0.92 } else { 0.9 }));
        v.weak_text_color = Some(ink(0.58));
        v.widgets.noninteractive.bg_stroke.color = ink(0.12);
        v.widgets.inactive.weak_bg_fill = ink(0.07);
        v.widgets.hovered.weak_bg_fill = ink(0.12);
        self.ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
        self.ctx.set_visuals_of(if dark { egui::Theme::Dark } else { egui::Theme::Light }, v);
    }
}

/// Inter, as in the rest of BeatAI, and the system's symbols for what it lacks. Another `no` makes egui send the letters again.
fn fonts(no: u32) -> FontDefinitions {
    let mut f = FontDefinitions::empty();
    f.font_data.insert("Inter".into(), Arc::new(FontData::from_static(include_bytes!("../assets/fonts/Inter-Regular.ttf"))));
    let mut names = vec!["Inter".to_owned()];
    let more: &[&str] = if cfg!(windows) { &["C:\\Windows\\Fonts\\seguisym.ttf"] } else { &["/System/Library/Fonts/Apple Symbols.ttf"] };
    for p in more {
        if let Ok(b) = std::fs::read(p) {
            f.font_data.insert((*p).into(), Arc::new(FontData::from_owned(b)));
            names.push((*p).into());
        }
    }
    for k in [FontFamily::Proportional, FontFamily::Monospace, FontFamily::Name(format!("try {no}").into())] {
        f.families.insert(k, names.clone());
    }
    f
}
