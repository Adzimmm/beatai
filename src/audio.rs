//! Audio as data: reading files, writing WAV, and the outline that is drawn for a clip.

use crate::dsp::Frame;
use std::io::Cursor;
use std::sync::Arc;

/// frames summed into one point of the outline
const GRAIN: usize = 128;
/// longest piece of audio that is read into memory
pub const MAX_MINUTES: f64 = 20.0;
/// the endings of files that can be read
pub const KINDS: &[&str] = &["wav", "mp3", "flac", "m4a", "aac", "ogg", "oga", "aif", "aiff", "aifc", "caf", "mp4"];

pub struct Sample {
    pub rate: f32,
    pub data: Vec<Frame>,
    /// repeats without a seam (the built-in ambience)
    pub looped: bool,
    outline: Vec<f32>,
    loudest: f32,
}

impl Sample {
    pub fn new(rate: f32, data: Vec<Frame>, looped: bool) -> Sample {
        let outline: Vec<f32> = data.chunks(GRAIN).map(|c| c.iter().fold(0f32, |a, f| a.max(f[0].abs()).max(f[1].abs()))).collect();
        let loudest = outline.iter().cloned().fold(1e-4, f32::max);
        Sample { rate, data, looped, outline, loudest }
    }
    pub fn secs(&self) -> f64 {
        self.data.len() as f64 / self.rate as f64
    }
    /// The sound at a place between frames, or nothing past the end.
    #[inline]
    pub fn at(&self, p: f64) -> Option<Frame> {
        let n = self.data.len();
        if n < 4 || p < 0.0 {
            return if n < 4 { None } else { Some([0.0; 2]) };
        }
        let p = if self.looped { p % n as f64 } else { p };
        let i = p as usize;
        if i >= n {
            return None;
        }
        let f = (p - i as f64) as f32;
        let get = |k: usize| -> Frame {
            if k < n { self.data[k] } else if self.looped { self.data[k - n] } else { [0.0; 2] }
        };
        let (b, c, d) = (get(i), get(i + 1), get(i + 2));
        let a = if i > 0 { self.data[i - 1] } else if self.looped { self.data[n - 1] } else { b };
        let mut o = [0.0; 2];
        for k in 0..2 {
            let m = 0.5 * (c[k] - a[k]);
            let q = a[k] - 2.5 * b[k] + 2.0 * c[k] - 0.5 * d[k];
            let r = 0.5 * (d[k] - a[k]) + 1.5 * (b[k] - c[k]);
            o[k] = ((r * f + q) * f + m) * f + b[k];
        }
        Some(o)
    }
    /// Height (0..1, against its own loudest moment) of the outline between two times in seconds.
    pub fn height(&self, from: f64, to: f64) -> f32 {
        let n = self.outline.len();
        if n == 0 {
            return 0.0;
        }
        let k = self.rate as f64 / GRAIN as f64;
        let (mut a, mut b) = ((from.max(0.0) * k) as usize, (to.max(0.0) * k).ceil() as usize);
        if self.looped {
            (a, b) = (a % n, a % n + (b.saturating_sub(a)).max(1));
        }
        let b = b.max(a + 1);
        // a long stretch is sampled, not read in full
        let hop = ((b - a) / 24).max(1);
        let mut top = 0f32;
        let mut i = a;
        while i < b {
            let v = if self.looped { self.outline[i % n] } else { self.outline.get(i).copied().unwrap_or(0.0) };
            top = top.max(v);
            i += hop;
        }
        top / self.loudest
    }
}

/// Reads a sound file of any common kind. `ext` helps to recognise it.
pub fn decode(bytes: Arc<[u8]>, ext: &str) -> Result<Sample, String> {
    use symphonia::core::codecs::audio::AudioDecoderOptions;
    use symphonia::core::errors::Error;
    use symphonia::core::formats::{FormatOptions, TrackType, probe::Hint};
    use symphonia::core::io::MediaSourceStream;
    let mss = MediaSourceStream::new(Box::new(Cursor::new(bytes)), Default::default());
    let mut hint = Hint::new();
    hint.with_extension(ext);
    let mut format = symphonia::default::get_probe().probe(&hint, mss, FormatOptions::default(), Default::default()).map_err(|_| "This file is not a sound BeatAI can read.".to_string())?;
    let track = format.default_track(TrackType::Audio).ok_or("This file has no sound in it.")?;
    let id = track.id;
    let params = track.codec_params.as_ref().and_then(|p| p.audio()).ok_or("This file has no sound in it.")?;
    let mut rate = params.sample_rate.unwrap_or(0) as f32;
    let mut dec = symphonia::default::get_codecs().make_audio_decoder(params, &AudioDecoderOptions::default()).map_err(|_| "BeatAI cannot read this kind of sound file.".to_string())?;
    let (mut data, mut buf): (Vec<Frame>, Vec<f32>) = (vec![], vec![]);
    loop {
        let packet = match format.next_packet() {
            Ok(Some(p)) => p,
            Ok(None) | Err(Error::ResetRequired) => break,
            Err(_) if !data.is_empty() => break, // a file that was cut short still plays up to there
            Err(_) => return Err("This sound file is damaged.".into()),
        };
        if packet.track_id != id {
            continue;
        }
        match dec.decode(&packet) {
            Ok(a) => {
                let n = a.spec().channels().count().max(1);
                rate = a.spec().rate() as f32;
                buf.resize(a.samples_interleaved(), 0.0);
                a.copy_to_slice_interleaved(&mut buf);
                data.extend(buf.chunks_exact(n).map(|c| {
                    let (l, r) = (c[0], if n > 1 { c[1] } else { c[0] });
                    [if l.is_finite() { l } else { 0.0 }, if r.is_finite() { r } else { 0.0 }]
                }));
                if rate > 0.0 && data.len() as f64 / rate as f64 > MAX_MINUTES * 60.0 {
                    return Err(format!("This sound is longer than {MAX_MINUTES} minutes."));
                }
            }
            Err(Error::DecodeError(_)) => {}
            Err(_) => break,
        }
    }
    if data.len() < 4 || rate < 1000.0 {
        return Err("This file has no sound in it.".into());
    }
    Ok(Sample::new(rate, data, false))
}

/// A 24-bit stereo WAV file.
pub fn wav(data: &[Frame], rate: u32) -> Vec<u8> {
    let bytes = data.len() * 6;
    let mut o = Vec::with_capacity(44 + bytes);
    o.extend(b"RIFF");
    o.extend((36 + bytes as u32).to_le_bytes());
    o.extend(b"WAVEfmt ");
    o.extend(16u32.to_le_bytes());
    o.extend(1u16.to_le_bytes());
    o.extend(2u16.to_le_bytes());
    o.extend(rate.to_le_bytes());
    o.extend((rate * 6).to_le_bytes());
    o.extend(6u16.to_le_bytes());
    o.extend(24u16.to_le_bytes());
    o.extend(b"data");
    o.extend((bytes as u32).to_le_bytes());
    for v in data.iter().flatten() {
        let i = (v.clamp(-1.0, 1.0) * 8388607.0).round() as i32;
        o.extend(&i.to_le_bytes()[..3]);
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_comes_back_the_same() {
        let src: Vec<Frame> = (0..5000).map(|i| [(i as f32 * 0.03).sin() * 0.8, (i as f32 * 0.011).cos() * 0.4]).collect();
        let s = decode(wav(&src, 44100).into(), "wav").unwrap();
        assert_eq!((s.rate, s.data.len()), (44100.0, 5000));
        for (a, b) in src.iter().zip(&s.data) {
            assert!((a[0] - b[0]).abs() < 1e-5 && (a[1] - b[1]).abs() < 1e-5);
        }
    }

    #[test]
    fn rubbish_is_refused() {
        assert!(decode(vec![7u8; 4000].into(), "mp3").is_err());
        assert!(decode(Vec::new().into(), "wav").is_err());
        assert!(decode(wav(&[], 48000).into(), "wav").is_err());
    }

    #[test]
    fn reading_between_frames() {
        let s = Sample::new(48000.0, (0..64).map(|i| [i as f32, 0.0]).collect(), false);
        assert!((s.at(10.5).unwrap()[0] - 10.5).abs() < 1e-3);
        assert!(s.at(64.0).is_none());
        let l = Sample::new(48000.0, vec![[0.5, 0.5]; 64], true);
        assert_eq!(l.at(1000.25).unwrap()[0], 0.5);
    }
}
