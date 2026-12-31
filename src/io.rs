//! Sound devices: the loudspeaker, the microphone and MIDI keyboards.

use crate::dsp::Frame;
use crate::engine::{Desk, Engine, Shared, pair};
use crate::record::Mark;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, Device, ErrorKind, FromSample, SampleFormat, SizedSample, Stream, StreamConfig};
use rtrb::{Consumer, Producer, RingBuffer};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Tells the window that something happened on another thread.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

fn name(d: &Device) -> Option<String> {
    d.description().ok().map(|n| n.name().trim().to_string()).filter(|n| !n.is_empty())
}

/// The names of the sound outputs and inputs that are connected.
pub fn devices() -> (Vec<String>, Vec<String>) {
    let host = cpal::default_host();
    let list = |d: Vec<Device>| {
        let mut v: Vec<String> = d.iter().filter_map(name).collect();
        v.dedup();
        v.truncate(24);
        v
    };
    (list(host.output_devices().map(|d| d.collect()).unwrap_or_default()), list(host.input_devices().map(|d| d.collect()).unwrap_or_default()))
}

/// Very small numbers slow a processor down; silence should cost nothing.
fn no_denormals() {
    #[cfg(target_arch = "aarch64")]
    unsafe {
        let mut f: u64;
        std::arch::asm!("mrs {}, fpcr", out(reg) f);
        f |= 1 << 24;
        std::arch::asm!("msr fpcr, {}", in(reg) f);
    }
    #[cfg(target_arch = "x86_64")]
    unsafe {
        let mut m: u32 = 0;
        std::arch::asm!("stmxcsr [{}]", in(reg) &mut m);
        m |= 0x8040;
        std::arch::asm!("ldmxcsr [{}]", in(reg) &m);
    }
}

/* ───────── output ───────── */

pub struct Output {
    /// none when there is nothing to hear it with
    stream: Option<Stream>,
    /// the device is gone or was set up anew; it has to be opened again
    pub broken: Arc<AtomicBool>,
}
impl Output {
    pub fn silent(&self) -> bool {
        self.stream.is_none()
    }
}
impl Drop for Output {
    fn drop(&mut self) {
        self.broken.store(true, Relaxed); // ends the silent engine
    }
}

/// Is there a loudspeaker at all?
pub fn has_output() -> bool {
    cpal::default_host().default_output_device().is_some()
}

/// Keeps the song moving while there is no loudspeaker.
pub fn silence(midi: &Socket) -> (Output, Desk) {
    let (mut engine, desk) = pair(48000.0);
    engine.set_midi(midi.plug());
    let broken = Arc::new(AtomicBool::new(false));
    let end = broken.clone();
    let _ = std::thread::Builder::new().name("silence".into()).spawn(move || {
        let mut buf: Vec<Frame> = vec![[0.0; 2]; 480];
        let mut next = Instant::now();
        while !end.load(Relaxed) {
            engine.render(&mut buf);
            next += Duration::from_millis(10);
            let now = Instant::now();
            if next > now { std::thread::sleep(next - now) } else { next = now }
        }
    });
    (Output { stream: None, broken }, desk)
}

pub fn open_output(want: Option<&str>, frames: u32, midi: &Socket, wake: Wake) -> Result<(Output, Desk), String> {
    let host = cpal::default_host();
    let named = want.and_then(|w| host.output_devices().ok()?.find(|d| name(d).as_deref() == Some(w)));
    let dev = named.or_else(|| host.default_output_device()).ok_or("No loudspeaker or headphones were found.")?;
    let conf = dev.default_output_config().map_err(|e| format!("The sound output cannot be used: {e}"))?;
    let rate = conf.sample_rate() as f32;
    let mut last = String::new();
    for size in [BufferSize::Fixed(frames), BufferSize::Default] {
        let (mut engine, desk) = pair(rate);
        engine.set_midi(midi.plug());
        let c = StreamConfig { channels: conf.channels(), sample_rate: conf.sample_rate(), buffer_size: size };
        let broken = Arc::new(AtomicBool::new(false));
        let (b, w) = (broken.clone(), wake.clone());
        let fail = move |e: cpal::Error| {
            #[cfg(feature = "drive")]
            crate::puppet::ERRORS.fetch_add(1, Relaxed);
            if matches!(e.kind(), ErrorKind::DeviceNotAvailable | ErrorKind::StreamInvalidated | ErrorKind::BackendError | ErrorKind::Other) {
                b.store(true, Relaxed);
                w();
            }
        };
        let got = match conf.sample_format() {
            SampleFormat::F32 => speak::<f32>(&dev, c, engine, desk.shared.clone(), fail),
            SampleFormat::F64 => speak::<f64>(&dev, c, engine, desk.shared.clone(), fail),
            SampleFormat::I16 => speak::<i16>(&dev, c, engine, desk.shared.clone(), fail),
            SampleFormat::I32 => speak::<i32>(&dev, c, engine, desk.shared.clone(), fail),
            SampleFormat::I24 => speak::<cpal::I24>(&dev, c, engine, desk.shared.clone(), fail),
            f => return Err(format!("The sound output uses a format BeatAI does not know ({f}).")),
        };
        match got.and_then(|s| s.play().map(|_| s)) {
            Ok(s) => return Ok((Output { stream: Some(s), broken }, desk)),
            Err(e) => last = e.to_string(),
        }
    }
    Err(format!("The sound output cannot be used: {last}"))
}

fn speak<T: SizedSample + FromSample<f32>>(dev: &Device, c: StreamConfig, mut engine: Engine, shared: Arc<Shared>, fail: impl FnMut(cpal::Error) + Send + 'static) -> Result<Stream, cpal::Error> {
    const MOST: usize = 4096;
    let ch = c.channels as usize;
    let mut buf: Vec<Frame> = vec![[0.0; 2]; MOST];
    let mut late = 0f32;
    #[cfg(feature = "drive")]
    let mut before: Option<Instant> = None;
    dev.build_output_stream::<T, _, _>(
        c,
        move |out: &mut [T], info| {
            no_denormals();
            #[cfg(feature = "drive")]
            let began = Instant::now();
            let t = info.timestamp();
            let l = t.playback.duration_since(t.callback).as_secs_f32().min(0.5);
            late = if late == 0.0 { l } else { late + (l - late) * 0.05 };
            shared.late.store(late.to_bits(), Relaxed);
            for part in out.chunks_mut(MOST * ch) {
                let n = part.len() / ch;
                engine.render(&mut buf[..n]);
                for (o, f) in part.chunks_exact_mut(ch).zip(&buf) {
                    if ch == 1 {
                        o[0] = T::from_sample((f[0] + f[1]) * 0.5);
                    } else {
                        o.fill(T::EQUILIBRIUM);
                        (o[0], o[1]) = (T::from_sample(f[0]), T::from_sample(f[1]));
                    }
                }
                #[cfg(feature = "drive")]
                if crate::puppet::live() {
                    use crate::puppet::*;
                    let top = buf[..n].iter().flatten().fold(f32::from_bits(LOUD.load(Relaxed)), |a, v| a.max(v.abs()));
                    LOUD.store(top.to_bits(), Relaxed);
                    part.fill(T::EQUILIBRIUM); // tests are silent
                }
            }
            #[cfg(feature = "drive")]
            {
                use crate::puppet::*;
                let long = (out.len() / ch) as f32 / c.sample_rate as f32;
                CALLS.fetch_add(1, Relaxed);
                BUFFER.store((out.len() / ch) as u32, Relaxed);
                HEAVY.fetch_max((began.elapsed().as_secs_f32() / long * 1000.0) as u32, Relaxed);
                if let Some(b) = before.replace(began) {
                    PAUSE.fetch_max(((began - b).as_secs_f32() / long * 1000.0) as u32, Relaxed);
                }
            }
        },
        fail,
        None,
    )
}

/* ───────── microphone ───────── */

/// The open microphone, its rate, its sound, and marks that say where the song was.
pub type Heard = (Stream, f32, Consumer<Frame>, Consumer<Mark>);

pub fn open_mic(want: Option<&str>, shared: Arc<Shared>) -> Result<Heard, String> {
    let host = cpal::default_host();
    let named = want.and_then(|w| host.input_devices().ok()?.find(|d| name(d).as_deref() == Some(w)));
    let dev = named.or_else(|| host.default_input_device()).ok_or("No microphone was found. Connect one and try again.")?;
    let conf = dev.default_input_config().map_err(|e| refused(&e))?;
    let rate = conf.sample_rate() as f32;
    // the window empties this many times a second; the room is for when it is busy
    let (tx, rx) = RingBuffer::new((rate * 20.0) as usize);
    let (mtx, mrx) = RingBuffer::new(8192);
    let c = StreamConfig { channels: conf.channels(), sample_rate: conf.sample_rate(), buffer_size: BufferSize::Default };
    let s = match conf.sample_format() {
        SampleFormat::F32 => listen::<f32>(&dev, c, tx, mtx, shared),
        SampleFormat::F64 => listen::<f64>(&dev, c, tx, mtx, shared),
        SampleFormat::I16 => listen::<i16>(&dev, c, tx, mtx, shared),
        SampleFormat::I32 => listen::<i32>(&dev, c, tx, mtx, shared),
        SampleFormat::I24 => listen::<cpal::I24>(&dev, c, tx, mtx, shared),
        SampleFormat::U8 => listen::<u8>(&dev, c, tx, mtx, shared),
        f => return Err(format!("The microphone uses a format BeatAI does not know ({f}).")),
    };
    let s = s.and_then(|s| s.play().map(|_| s)).map_err(|e| refused(&e))?;
    Ok((s, rate, rx, mrx))
}

fn refused(e: &cpal::Error) -> String {
    if e.kind() == ErrorKind::PermissionDenied {
        return NO_MIC.into();
    }
    format!("The microphone cannot be used: {e}")
}
pub const NO_MIC: &str = if cfg!(target_os = "macos") {
    "BeatAI may not use the microphone. Allow it in System Settings, Privacy & Security, Microphone."
} else {
    "BeatAI may not use the microphone. Allow it in Settings, Privacy & security, Microphone."
};

fn listen<T: SizedSample>(dev: &Device, c: StreamConfig, mut tx: Producer<Frame>, mut marks: Producer<Mark>, shared: Arc<Shared>) -> Result<Stream, cpal::Error>
where
    f32: FromSample<T>,
{
    let ch = c.channels.max(1) as usize;
    let mut n = 0u64;
    dev.build_input_stream::<T, _, _>(
        c,
        move |data: &[T], info| {
            let t = info.timestamp();
            let lag = t.callback.duration_since(t.capture).as_secs_f64().min(0.5);
            let (pos, rate) = shared.now();
            let rolling = rate > 0.0 && shared.playing.load(Relaxed) && !shared.counting.load(Relaxed);
            let _ = marks.push(Mark { frame: n, step: pos - rate * lag, rolling });
            for f in data.chunks_exact(ch) {
                let v = |x: T| <f32 as FromSample<T>>::from_sample_(x);
                if tx.push([v(f[0]), v(f[if ch > 1 { 1 } else { 0 }])]).is_ok() {
                    n += 1;
                }
            }
        },
        |_| {},
        None,
    )
}

/* ───────── MIDI ───────── */

/// Where the keyboards are plugged into the engine.
#[derive(Clone, Default)]
pub struct Socket(Arc<Mutex<Option<Producer<[u8; 3]>>>>);
impl Socket {
    /// A new line to the engine; the old one ends.
    fn plug(&self) -> Consumer<[u8; 3]> {
        let (tx, rx) = RingBuffer::new(1024);
        if let Ok(mut l) = self.0.lock() {
            *l = Some(tx);
        }
        rx
    }
}

/// Every MIDI keyboard that is connected plays the chosen channel.
pub struct Midi {
    pub socket: Socket,
    probe: Option<midir::MidiInput>,
    open: Vec<(String, midir::MidiInputConnection<()>)>,
    wake: Wake,
}

impl Midi {
    pub fn new(wake: Wake) -> Midi {
        Midi { socket: Socket::default(), probe: midir::MidiInput::new("BeatAI").ok(), open: vec![], wake }
    }
    /// Looks for keyboards that came or went. Gives the name of one that is new.
    pub fn look(&mut self) -> Option<String> {
        let probe = self.probe.as_ref()?;
        let ports = probe.ports();
        let ids: Vec<String> = ports.iter().map(|p| p.id()).collect();
        self.open.retain(|o| ids.contains(&o.0));
        let mut new = None;
        for (p, id) in ports.iter().zip(ids) {
            if self.open.iter().any(|o| o.0 == id) {
                continue;
            }
            let Ok(mut m) = midir::MidiInput::new("BeatAI") else { continue };
            m.ignore(midir::Ignore::All);
            let (line, wake) = (self.socket.0.clone(), self.wake.clone());
            let on = move |_: u64, msg: &[u8], _: &mut ()| {
                if msg.len() < 2 || msg[0] < 0x80 || msg[0] >= 0xf0 {
                    return;
                }
                if let Some(l) = line.lock().ok().as_mut().and_then(|l| l.as_mut()) {
                    let _ = l.push([msg[0], msg[1], msg.get(2).copied().unwrap_or(0)]);
                }
                wake();
            };
            if let Ok(c) = m.connect(p, "BeatAI", on, ()) {
                new = probe.port_name(p).ok();
                self.open.push((id, c));
            }
        }
        new
    }
}
