//! The built-in sounds. Every one is synthesised by `synth.rs`; nothing here is a recording.

use crate::song::{Hue, Sound};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Group {
    Percussion,
    Gamelan,
    Melodic,
    Drums,
    Synths,
    Ambience,
}

impl Group {
    pub const ALL: [Group; 6] = [Group::Percussion, Group::Gamelan, Group::Melodic, Group::Drums, Group::Synths, Group::Ambience];
    pub fn name(self) -> &'static str {
        match self {
            Group::Percussion => "Percussion",
            Group::Gamelan => "Gamelan",
            Group::Melodic => "Melodic",
            Group::Drums => "Drums",
            Group::Synths => "Synths",
            Group::Ambience => "Ambience",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    /// hand drums: pitch, ring time, slap level, slap brightness
    Skin { f: f32, d: f32, n: f32, b: f32 },
    Kick,
    Snare,
    Clap,
    Hat { d: f32 },
    Tom,
    Shake,
    /// tuned metal: [ratio, level, seconds to fade] for each partial
    Bell(&'static [[f32; 3]]),
    Blow,
    Reed,
    Bow,
    Pluck,
    Keys,
    Bass,
    Sub,
    Lead,
    Pad,
    Rain,
    Crickets,
    Wind,
}

impl Kind {
    /// Holds for as long as the note does (the rest ring and fade by themselves).
    pub fn sustains(self) -> bool {
        matches!(self, Kind::Blow | Kind::Reed | Kind::Bow | Kind::Bass | Kind::Lead | Kind::Pad | Kind::Rain | Kind::Crickets | Kind::Wind)
    }
    /// One note at a time, sliding from the last when they touch.
    pub fn slides(self) -> bool {
        matches!(self, Kind::Blow | Kind::Reed | Kind::Bow | Kind::Lead)
    }
    pub fn ambient(self) -> bool {
        matches!(self, Kind::Rain | Kind::Crickets | Kind::Wind)
    }
}

pub struct Preset {
    pub name: &'static str,
    pub group: Group,
    pub hue: Hue,
    pub kind: Kind,
    /// the pitch a plain step plays; 60 is the natural pitch of an untuned sound
    pub root: u8,
    pub vol: f32,
    pub room: f32,
}

const fn p(name: &'static str, group: Group, hue: Hue, kind: Kind, root: u8, vol: f32, room: f32) -> Preset {
    Preset { name, group, hue, kind, root, vol, room }
}

pub static PRESETS: [Preset; 29] = [
    p("Kompang", Group::Percussion, Hue::Coral, Kind::Skin { f: 196.0, d: 0.19, n: 0.9, b: 1500.0 }, 60, 0.76, 0.12),
    p("Kompang anak", Group::Percussion, Hue::Coral, Kind::Skin { f: 275.0, d: 0.12, n: 0.8, b: 2400.0 }, 60, 0.72, 0.15),
    p("Gendang", Group::Percussion, Hue::Ember, Kind::Skin { f: 92.0, d: 0.42, n: 0.24, b: 640.0 }, 60, 0.76, 0.12),
    p("Rebana ubi", Group::Percussion, Hue::Ember, Kind::Skin { f: 66.0, d: 0.75, n: 0.16, b: 420.0 }, 60, 0.76, 0.14),
    p("Marakas", Group::Percussion, Hue::Ember, Kind::Shake, 60, 0.62, 0.1),
    p("Gong", Group::Gamelan, Hue::Amber, Kind::Bell(&[[1.0, 1.0, 6.0], [1.008, 0.7, 6.0], [1.49, 0.5, 4.0], [2.02, 0.42, 3.2], [2.71, 0.26, 2.2], [3.4, 0.14, 1.4], [4.3, 0.07, 0.8]]), 38, 0.76, 0.4),
    p("Bonang", Group::Gamelan, Hue::Gold, Kind::Bell(&[[1.0, 1.0, 1.1], [1.004, 0.4, 0.9], [2.02, 0.22, 0.5], [2.76, 0.3, 0.38], [5.1, 0.12, 0.16]]), 74, 0.7, 0.32),
    p("Saron", Group::Gamelan, Hue::Lime, Kind::Bell(&[[1.0, 1.0, 1.6], [1.003, 0.35, 1.4], [2.75, 0.34, 0.55], [5.4, 0.2, 0.24], [8.9, 0.1, 0.1]]), 62, 0.7, 0.3),
    p("Kenong", Group::Gamelan, Hue::Amber, Kind::Bell(&[[1.0, 1.0, 2.4], [1.005, 0.4, 2.1], [1.51, 0.4, 1.5], [2.4, 0.3, 0.85], [3.9, 0.15, 0.42]]), 57, 0.72, 0.34),
    p("Seruling", Group::Melodic, Hue::Sky, Kind::Blow, 74, 0.72, 0.42),
    p("Serunai", Group::Melodic, Hue::Sky, Kind::Reed, 74, 0.68, 0.3),
    p("Rebab", Group::Melodic, Hue::Blue, Kind::Bow, 62, 0.68, 0.36),
    p("Gambus", Group::Melodic, Hue::Blue, Kind::Pluck, 50, 0.74, 0.2),
    p("Kick", Group::Drums, Hue::Coral, Kind::Kick, 60, 0.8, 0.0),
    p("Snare", Group::Drums, Hue::Gold, Kind::Snare, 60, 0.74, 0.1),
    p("Clap", Group::Drums, Hue::Pink, Kind::Clap, 60, 0.72, 0.16),
    p("Hi-hat", Group::Drums, Hue::Teal, Kind::Hat { d: 0.075 }, 60, 0.66, 0.03),
    p("Open hat", Group::Drums, Hue::Mint, Kind::Hat { d: 0.5 }, 60, 0.62, 0.05),
    p("Tom", Group::Drums, Hue::Ember, Kind::Tom, 60, 0.74, 0.12),
    p("Bass", Group::Synths, Hue::Teal, Kind::Bass, 38, 0.74, 0.0),
    p("Sub", Group::Synths, Hue::Violet, Kind::Sub, 33, 0.76, 0.0),
    p("Keys", Group::Synths, Hue::Mint, Kind::Keys, 60, 0.72, 0.18),
    p("Lead", Group::Synths, Hue::Pink, Kind::Lead, 69, 0.66, 0.22),
    p("Tali", Group::Synths, Hue::Violet, Kind::Pad, 62, 0.7, 0.32),
    p("Hujan", Group::Ambience, Hue::Green, Kind::Rain, 60, 0.62, 0.08),
    p("Cengkerik", Group::Ambience, Hue::Mint, Kind::Crickets, 60, 0.58, 0.25),
    p("Angin", Group::Ambience, Hue::Mist, Kind::Wind, 60, 0.6, 0.18),
    p("Ombak", Group::Ambience, Hue::Sky, Kind::Wind, 48, 0.6, 0.12),
    p("Ceng-ceng", Group::Gamelan, Hue::Gold, Kind::Hat { d: 1.1 }, 55, 0.58, 0.24),
];

pub fn get(name: &str) -> Option<&'static Preset> {
    PRESETS.iter().find(|p| p.name == name)
}

/// The preset with this name, or the kick for a name from a newer version.
pub fn find(name: &str) -> &'static Preset {
    get(name).unwrap_or(&PRESETS[13])
}

/// The pitch a plain step plays on this sound.
pub fn root(s: &Sound) -> u8 {
    match s {
        Sound::Preset(n) => find(n).root,
        Sound::Audio(_) => 60,
    }
}

/// Plays as a stretch of audio in the playlist, not as notes.
pub fn is_ambient(s: &Sound) -> bool {
    matches!(s, Sound::Preset(n) if find(n).kind.ambient())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_are_unique_and_found() {
        for (i, a) in PRESETS.iter().enumerate() {
            assert!(PRESETS.iter().skip(i + 1).all(|b| b.name != a.name), "{} twice", a.name);
            assert_eq!(find(a.name).name, a.name);
        }
        assert_eq!(find("no such sound").name, "Kick");
    }
}
