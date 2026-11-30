//! Start/stop/error cues, synthesised once and played from memory (no files, no decoder).
//!
//! Each cue is one or two soft struck notes, like a felt mallet on a wooden bar: a perfect fifth
//! rising to start, falling to stop, two low muted taps for an error. Upper partials die away
//! faster than the fundamental, which is what makes a tap sound physical rather than electronic.
//!
//! Cues play through a small output stream of Vellum's own (the "cue player"), opened when a
//! shortcut goes down and kept open on the microphone's warm policy. A cue then reaches the
//! output within one device period, instead of waiting for Windows to open a fresh stream for
//! every sound as PlaySound does, and cues are mixed, so a stop tap never cuts off a start tap.
//! The stream follows the default output device and is rebuilt when it changes or fails;
//! PlaySound remains for the alarm and as the fallback when no stream can be opened.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};

/// The rate of the WAV buffers PlaySound plays (the alarm, and cues on the fallback path).
const RATE: u32 = 44_100;

/// (frequency Hz, relative amplitude, decay time constant ms)
type Partial = (f32, f32, f32);

struct Note {
    onset_ms: f32,
    partials: &'static [Partial],
}

/// One cue's notes, length and peak (0..1 of full scale).
struct Spec {
    notes: &'static [Note],
    ms: u32,
    peak: f32,
}

/// Render notes into `ms` milliseconds of mono audio at `rate`, peaking at `peak`.
fn synth(notes: &[Note], ms: u32, peak: f32, rate: u32) -> Vec<f32> {
    let n = (rate as u64 * ms as u64 / 1000) as usize;
    let dt = 1.0 / rate as f32;
    let tau = std::f32::consts::TAU;
    let mut buf = vec![0f32; n];
    for note in notes {
        let start = (note.onset_ms / 1000.0 * rate as f32) as usize;
        for &(freq, amp, decay_ms) in note.partials {
            let mut phase = 0f32;
            for (k, s) in buf.iter_mut().enumerate().skip(start) {
                let t = (k - start) as f32 * dt;
                // The struck bar settles 0.5% sharp to true pitch over the first few ms.
                let f = freq * (1.0 + 0.005 * (-t / 0.0025).exp());
                phase = (phase + tau * f * dt) % tau;
                // 4 ms raised-cosine attack: soft, but still a tap.
                let attack = if t < 0.004 { 0.5 - 0.5 * (std::f32::consts::PI * t / 0.004).cos() } else { 1.0 };
                *s += phase.sin() * amp * attack * (-t * 1000.0 / decay_ms).exp();
            }
        }
    }
    // An 8 ms cosine tail to exact zero, so the cue never ends on a click.
    let tail = (rate as usize * 8 / 1000).min(n);
    for i in 0..tail {
        buf[n - tail + i] *= 0.5 + 0.5 * (std::f32::consts::PI * i as f32 / tail as f32).cos();
    }
    let max = buf.iter().fold(0f32, |m, s| m.max(s.abs())).max(1e-6);
    for s in buf.iter_mut() {
        *s = *s / max * peak;
    }
    buf
}

/// The notes as a 44.1 kHz WAV, for PlaySound.
fn render(notes: &[Note], ms: u32, peak: f32) -> Vec<u8> {
    let pcm: Vec<i16> = synth(notes, ms, peak, RATE).iter().map(|s| (s * 32767.0) as i16).collect();
    crate::audio::encode_wav(&pcm, RATE)
}

/// Start: A4 then E5, overlapping, about -21 dBFS.
const START: Spec = Spec {
    notes: &[
        Note { onset_ms: 0.0, partials: &[(440.0, 1.0, 34.0), (880.0, 0.2, 13.0), (1320.0, 0.05, 7.0)] },
        Note { onset_ms: 28.0, partials: &[(659.25, 0.88, 38.0), (1318.5, 0.16, 13.0), (1977.75, 0.03, 6.0)] },
    ],
    ms: 130,
    peak: 0.09,
};

/// Stop: D5 resolving down to A4, a touch quieter than the start, like setting a pen down.
const STOP: Spec = Spec {
    notes: &[
        Note { onset_ms: 0.0, partials: &[(587.33, 0.55, 16.0), (1174.66, 0.09, 7.0)] },
        Note { onset_ms: 22.0, partials: &[(440.0, 0.95, 30.0), (880.0, 0.13, 10.0)] },
    ],
    ms: 110,
    peak: 0.075,
};

/// Error: two muted woody taps, E4 then B3. Never an alarm buzz.
const ERROR: Spec = Spec {
    notes: &[
        Note { onset_ms: 0.0, partials: &[(329.63, 1.0, 26.0), (659.26, 0.14, 9.0), (494.0, 0.07, 5.0)] },
        Note { onset_ms: 78.0, partials: &[(246.94, 1.0, 36.0), (493.88, 0.11, 11.0)] },
    ],
    ms: 185,
    peak: 0.11,
};

fn wav(spec: &Spec) -> Vec<u8> {
    render(spec.notes, spec.ms, spec.peak)
}

#[cfg(test)]
fn start_cue() -> Vec<u8> {
    wav(&START)
}
#[cfg(test)]
fn stop_cue() -> Vec<u8> {
    wav(&STOP)
}
#[cfg(test)]
fn error_cue() -> Vec<u8> {
    wav(&ERROR)
}

/// Alarm: three bright bell strikes rising through an E major triad, twice, then a breath; two
/// seconds that loop seamlessly. Longer, brighter decays than the cues so it carries across a
/// room, but still struck bars rather than a buzzer. `volume` (0..1) scales the peak.
fn alarm_cue(volume: f32) -> Vec<u8> {
    // Bar partials: the fundamental, a soft octave and a short inharmonic shimmer.
    const E: &[Partial] = &[(659.25, 1.0, 380.0), (1318.5, 0.32, 140.0), (1819.5, 0.12, 50.0)];
    const GS: &[Partial] = &[(830.61, 0.95, 360.0), (1661.2, 0.3, 130.0), (2292.5, 0.1, 45.0)];
    const B: &[Partial] = &[(987.77, 0.92, 520.0), (1975.5, 0.28, 160.0), (2726.2, 0.09, 45.0)];
    render(
        &[
            Note { onset_ms: 0.0, partials: E },
            Note { onset_ms: 150.0, partials: GS },
            Note { onset_ms: 300.0, partials: B },
            Note { onset_ms: 700.0, partials: E },
            Note { onset_ms: 850.0, partials: GS },
            Note { onset_ms: 1000.0, partials: B },
        ],
        2000,
        ALARM_PEAK * volume.clamp(0.05, 1.0),
    )
}

/// Full-volume alarm peak: about -6 dBFS, well above the cues (-21 dBFS) without clipping.
const ALARM_PEAK: f32 = 0.5;

/// The alarm plays from this buffer; it is only replaced after playback has been stopped, so the
/// pointer PlaySound holds stays valid while it loops.
static ALARM: parking_lot::Mutex<Vec<u8>> = parking_lot::Mutex::new(Vec::new());
static RINGING: AtomicBool = AtomicBool::new(false);

/// Ring the alarm at `volume` (0..1). Looped, it rings until `alarm_stop` (or a cue: every cue
/// stops a ringing alarm, as it did when cues also went through PlaySound); otherwise it plays
/// the pattern once, as a preview.
pub fn alarm_start(volume: f32, looped: bool) {
    use windows::Win32::Media::Audio::{SND_FLAGS, SND_LOOP};
    let mut buf = ALARM.lock();
    unsafe {
        let _ = PlaySoundW(PCWSTR::null(), None, SND_FLAGS(0));
    }
    *buf = alarm_cue(volume);
    let flags = SND_MEMORY | SND_ASYNC | SND_NODEFAULT | if looped { SND_LOOP } else { SND_FLAGS(0) };
    RINGING.store(true, Ordering::Release);
    unsafe {
        let _ = PlaySoundW(PCWSTR(buf.as_ptr() as *const u16), None, flags);
    }
}

/// Stop the alarm if it is ringing; leaves other cues alone.
pub fn alarm_stop() {
    let _buf = ALARM.lock();
    if RINGING.swap(false, Ordering::AcqRel) {
        unsafe {
            let _ = PlaySoundW(PCWSTR::null(), None, windows::Win32::Media::Audio::SND_FLAGS(0));
        }
    }
}

static START_WAV: Lazy<Vec<u8>> = Lazy::new(|| wav(&START));
static STOP_WAV: Lazy<Vec<u8>> = Lazy::new(|| wav(&STOP));
static ERROR_WAV: Lazy<Vec<u8>> = Lazy::new(|| wav(&ERROR));

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cue {
    Start,
    Stop,
    Error,
}

impl Cue {
    fn index(self) -> usize {
        self as usize
    }
    fn wav(self) -> &'static [u8] {
        match self {
            Cue::Start => &START_WAV,
            Cue::Stop => &STOP_WAV,
            Cue::Error => &ERROR_WAV,
        }
    }
}

/// The fallback: PlaySound, which replaces whatever it was playing.
fn play_legacy(cue: Cue) {
    RINGING.store(false, Ordering::Release);
    unsafe {
        let _ = PlaySoundW(PCWSTR(cue.wav().as_ptr() as *const u16), None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT);
    }
}

// ---------- the cue player ----------

/// How long the stream stays open after its last cue when nothing is holding it warm.
const LINGER: Duration = Duration::from_millis(400);

enum Cmd {
    /// Open the stream (or check it still points at the default device) and keep it open.
    Warm,
    /// Close the stream once what is queued has played.
    Cool,
    /// Play a cue, opening the stream if it isn't; `done` is told once the cue is queued.
    Play(Cue, Option<tokio::sync::oneshot::Sender<()>>),
}

/// The Sounds setting. Off: no stream is opened, and the cues that still play (the reminder
/// chime) go through PlaySound as they always did.
static ENABLED: AtomicBool = AtomicBool::new(true);

static CMDS: Lazy<Mutex<mpsc::Sender<Cmd>>> = Lazy::new(|| {
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new().name("vellum-cues".into()).spawn(move || cue_thread(rx)).expect("cue thread");
    Mutex::new(tx)
});

fn send(cmd: Cmd) -> bool {
    CMDS.lock().send(cmd).is_ok()
}

/// A cue playing in the mix.
struct Voice {
    pcm: Arc<[f32]>,
    pos: usize,
}

/// What the device callback reads, and what it reports back.
#[derive(Default)]
struct Mixer {
    voices: Mutex<Vec<Voice>>,
    /// The stream reported an error (device unplugged, driver reset): rebuild it.
    broken: AtomicBool,
    callbacks: AtomicU32,
    /// Frames asked for by the latest callback.
    frames: AtomicU32,
    /// cpal's estimate of callback-to-playback time at the latest callback, in microseconds.
    latency_us: AtomicU32,
}

impl Mixer {
    fn fill<T: Copy>(&self, data: &mut [T], channels: usize, convert: impl Fn(f32) -> T, info: &cpal::OutputCallbackInfo) {
        let frames = data.len() / channels.max(1);
        let ts = info.timestamp();
        if let Some(d) = ts.playback.duration_since(&ts.callback) {
            self.latency_us.store(d.as_micros().min(u32::MAX as u128) as u32, Ordering::Relaxed);
        }
        self.frames.store(frames as u32, Ordering::Relaxed);
        self.callbacks.fetch_add(1, Ordering::Relaxed);
        self.mix(data, channels, convert);
    }

    /// Sum every playing cue into `data` (the same value on each channel) and drop finished ones.
    fn mix<T: Copy>(&self, data: &mut [T], channels: usize, convert: impl Fn(f32) -> T) {
        let mut voices = self.voices.lock();
        if voices.is_empty() {
            data.fill(convert(0.0));
            return;
        }
        for frame in data.chunks_mut(channels.max(1)) {
            let mut v = 0f32;
            for voice in voices.iter_mut() {
                if let Some(s) = voice.pcm.get(voice.pos) {
                    v += s;
                    voice.pos += 1;
                }
            }
            frame.fill(convert(v));
        }
        voices.retain(|v| v.pos < v.pcm.len());
    }
}

/// The cues rendered at a device rate, kept for the next stream at the same rate.
static CUES_AT: Mutex<Option<(u32, [Arc<[f32]>; 3])>> = Mutex::new(None);

fn cues_at(rate: u32) -> [Arc<[f32]>; 3] {
    let mut c = CUES_AT.lock();
    if let Some((r, cues)) = c.as_ref() {
        if *r == rate {
            return cues.clone();
        }
    }
    let at = |s: &Spec| -> Arc<[f32]> { synth(s.notes, s.ms, s.peak, rate).into() };
    let cues = [at(&START), at(&STOP), at(&ERROR)];
    *c = Some((rate, cues.clone()));
    cues
}

struct Output {
    _stream: cpal::Stream,
    device: String,
    rate: u32,
    mixer: Arc<Mixer>,
    cues: [Arc<[f32]>; 3],
}

impl Output {
    /// A stream on the default output device, playing silence until a cue is queued.
    fn open() -> Result<Output, String> {
        let host = cpal::default_host();
        let device = host.default_output_device().ok_or("no output device")?;
        let name = device.name().unwrap_or_default();
        let cfg = device.default_output_config().map_err(|e| e.to_string())?;
        let rate = cfg.sample_rate().0;
        let channels = cfg.channels() as usize;
        let cues = cues_at(rate);
        let mixer = Arc::new(Mixer::default());
        let m = mixer.clone();
        let m2 = mixer.clone();
        let err = move |e: cpal::StreamError| {
            log::warn!("cue output stream error: {e}");
            m2.broken.store(true, Ordering::Release);
        };
        let stream_cfg: cpal::StreamConfig = cfg.clone().into();
        let stream = match cfg.sample_format() {
            cpal::SampleFormat::F32 => device.build_output_stream(&stream_cfg, move |d: &mut [f32], info| m.fill(d, channels, |v| v, info), err, None),
            cpal::SampleFormat::I16 => {
                device.build_output_stream(&stream_cfg, move |d: &mut [i16], info| m.fill(d, channels, |v| (v.clamp(-1.0, 1.0) * 32767.0) as i16, info), err, None)
            }
            other => return Err(format!("unsupported output format {other:?}")),
        }
        .map_err(|e| e.to_string())?;
        stream.play().map_err(|e| e.to_string())?;
        Ok(Output { _stream: stream, device: name, rate, mixer, cues })
    }

    fn play(&self, cue: Cue) {
        self.mixer.voices.lock().push(Voice { pcm: self.cues[cue.index()].clone(), pos: 0 });
    }

    /// How long until everything queued has played.
    fn remaining(&self) -> Duration {
        let frames = self.mixer.voices.lock().iter().map(|v| v.pcm.len().saturating_sub(v.pos)).max().unwrap_or(0);
        Duration::from_micros(frames as u64 * 1_000_000 / self.rate.max(1) as u64)
    }
}

fn default_output_name() -> Option<String> {
    cpal::default_host().default_output_device().and_then(|d| d.name().ok())
}

/// Make sure `out` is a working stream; with `check_device`, also that it is still on the
/// default output device. Leaves `None` when no stream can be opened.
fn ensure(out: &mut Option<Output>, check_device: bool) {
    if let Some(o) = out.as_ref() {
        let broken = o.mixer.broken.load(Ordering::Acquire);
        let moved = check_device && !broken && default_output_name().is_some_and(|n| n != o.device);
        if !broken && !moved {
            return;
        }
        log::info!("cue output: {}, reopening", if broken { "stream failed" } else { "default device changed" });
        *out = None;
    }
    let t0 = Instant::now();
    match Output::open() {
        Ok(o) => {
            log::info!("cue output opened on {:?} at {} Hz in {} ms", o.device, o.rate, t0.elapsed().as_millis());
            *out = Some(o);
        }
        Err(e) => log::warn!("cue output unavailable, cues use PlaySound: {e}"),
    }
}

/// Owns the stream (cpal streams are not Send). Sleeps on the command channel; the only timed
/// wait is for the one moment the stream is due to close.
fn cue_thread(rx: mpsc::Receiver<Cmd>) {
    let mut out: Option<Output> = None;
    let mut warm = false;
    let mut close_at: Option<Instant> = None;
    loop {
        let cmd = match close_at {
            Some(t) => match rx.recv_timeout(t.saturating_duration_since(Instant::now())) {
                Ok(c) => Some(c),
                Err(mpsc::RecvTimeoutError::Timeout) => None,
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            },
            None => match rx.recv() {
                Ok(c) => Some(c),
                Err(_) => return,
            },
        };
        match cmd {
            None => {
                close_at = None;
                if let Some(o) = &out {
                    let left = o.remaining();
                    if !left.is_zero() {
                        close_at = Some(Instant::now() + left + LINGER);
                        continue;
                    }
                }
                out = None;
            }
            Some(Cmd::Warm) => {
                warm = true;
                close_at = None;
                ensure(&mut out, true);
            }
            Some(Cmd::Cool) => {
                warm = false;
                if let Some(o) = &out {
                    close_at = Some(Instant::now() + o.remaining() + LINGER);
                }
            }
            Some(Cmd::Play(cue, done)) => {
                ensure(&mut out, false);
                match &out {
                    Some(o) => {
                        o.play(cue);
                        if !warm {
                            close_at = Some(Instant::now() + o.remaining() + LINGER);
                        }
                    }
                    None => play_legacy(cue),
                }
                if let Some(d) = done {
                    let _ = d.send(());
                }
            }
        }
    }
}

/// Follow the Sounds setting. Turning it off closes the stream once any cue has played.
pub fn set_enabled(on: bool) {
    if ENABLED.swap(on, Ordering::AcqRel) && !on {
        send(Cmd::Cool);
    }
}

/// A shortcut went down: open the output now, alongside the microphone, so the start tap has a
/// running stream to go into. Held open until `cool`.
pub fn warm() {
    if ENABLED.load(Ordering::Acquire) {
        send(Cmd::Warm);
    }
}

/// The warm window is over: close the output once what is queued has played.
pub fn cool() {
    send(Cmd::Cool);
}

fn play(cue: Cue, done: Option<tokio::sync::oneshot::Sender<()>>) {
    // A cue stops a ringing alarm, as it did when both went through PlaySound (a reminder that
    // goes off over an alarm replaces it).
    alarm_stop();
    if !ENABLED.load(Ordering::Acquire) || !send(Cmd::Play(cue, done)) {
        play_legacy(cue);
    }
}

pub fn start() {
    play(Cue::Start, None);
}
pub fn stop() {
    play(Cue::Stop, None);
}
pub fn error() {
    play(Cue::Error, None);
}

/// Play `cue` and return once it is in the output stream (opening the stream first when it is
/// closed), so whatever is shown next lands with the sound. Gives up waiting after 300 ms.
pub async fn play_synced(cue: Cue) {
    let (tx, rx) = tokio::sync::oneshot::channel();
    play(cue, Some(tx));
    let _ = tokio::time::timeout(Duration::from_millis(300), rx).await;
}

/// Build the buffers and start the cue thread ahead of the first dictation.
pub fn preload() {
    Lazy::force(&START_WAV);
    Lazy::force(&STOP_WAV);
    Lazy::force(&ERROR_WAV);
    Lazy::force(&CMDS);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn samples(wav: &[u8]) -> Vec<i16> {
        wav[44..].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect()
    }

    #[test]
    fn cues_are_quiet_and_end_silent() {
        for (wav, peak) in [(start_cue(), 0.09), (stop_cue(), 0.075), (error_cue(), 0.11)] {
            let s = samples(&wav);
            let max = s.iter().map(|v| v.unsigned_abs()).max().unwrap() as f32 / 32767.0;
            assert!((max - peak).abs() < 0.002, "peak {max} vs {peak}");
            assert!(s.last().unwrap().unsigned_abs() < 40, "ends on a click");
            assert!(s[0].unsigned_abs() < 40, "starts on a click");
        }
    }

    #[test]
    fn cues_at_the_device_rate_match_the_wav() {
        for rate in [44_100u32, 48_000, 96_000] {
            for spec in [&START, &STOP, &ERROR] {
                let pcm = synth(spec.notes, spec.ms, spec.peak, rate);
                assert_eq!(pcm.len(), (rate as u64 * spec.ms as u64 / 1000) as usize);
                let max = pcm.iter().fold(0f32, |m, s| m.max(s.abs()));
                assert!((max - spec.peak).abs() < 1e-4, "peak {max} at {rate} Hz");
                assert!(pcm[0].abs() < 0.001 && pcm.last().unwrap().abs() < 0.001, "clicks at {rate} Hz");
            }
        }
    }

    #[test]
    fn a_stop_mixes_over_a_start_instead_of_cutting_it() {
        let m = Mixer::default();
        let start: Arc<[f32]> = vec![0.25f32; 100].into();
        let stop: Arc<[f32]> = vec![0.5f32; 30].into();
        m.voices.lock().push(Voice { pcm: start, pos: 0 });
        let mut out = vec![0f32; 2 * 40];
        let fill = |m: &Mixer, out: &mut Vec<f32>| m.mix(out.as_mut_slice(), 2, |v| v);
        fill(&m, &mut out);
        assert!(out.iter().all(|&v| v == 0.25), "start plays on both channels");
        m.voices.lock().push(Voice { pcm: stop, pos: 0 });
        fill(&m, &mut out);
        assert!(out[..60].iter().all(|&v| v == 0.75), "stop sums over the start");
        assert!(out[60..].iter().all(|&v| v == 0.25), "start carries on after the stop ends");
        assert_eq!(m.voices.lock().len(), 1);
        fill(&m, &mut out);
        assert!(m.voices.lock().is_empty(), "finished voices leave the mix");
    }

    #[test]
    fn alarm_follows_volume_and_loops_without_a_click() {
        for volume in [1.0, 0.5, 0.2] {
            let s = samples(&alarm_cue(volume));
            assert_eq!(s.len(), 44_100 * 2);
            let max = s.iter().map(|v| v.unsigned_abs()).max().unwrap() as f32 / 32767.0;
            assert!((max - ALARM_PEAK * volume).abs() < 0.003, "peak {max} at volume {volume}");
            // Both ends at rest, so the loop seam is silent.
            assert!(s.last().unwrap().unsigned_abs() < 40 && s[0].unsigned_abs() < 40);
        }
        // Out-of-range volumes are clamped, never silent or clipped.
        let quiet = samples(&alarm_cue(0.0));
        assert!(quiet.iter().any(|v| v.unsigned_abs() > 500));
    }

    fn ms(d: Duration) -> f64 {
        d.as_secs_f64() * 1000.0
    }

    /// The default output's engine period, and the latency and buffer a shared stream with the
    /// default buffer gets on it, as WASAPI reports them.
    fn print_device_timing() {
        use windows::Win32::Media::Audio::{eConsole, eRender, IAudioClient, IMMDeviceEnumerator, MMDeviceEnumerator, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_EVENTCALLBACK};
        use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED};
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).expect("device enumerator");
            let dev = en.GetDefaultAudioEndpoint(eRender, eConsole).expect("default render endpoint");
            let client: IAudioClient = dev.Activate(CLSCTX_ALL, None).expect("audio client");
            let (mut def, mut min) = (0i64, 0i64);
            client.GetDevicePeriod(Some(&mut def), Some(&mut min)).expect("device period");
            println!("WASAPI device period: default {:.2} ms, minimum {:.2} ms", def as f64 / 10_000.0, min as f64 / 10_000.0);
            let fmt = client.GetMixFormat().expect("mix format");
            let rate = (*fmt).nSamplesPerSec;
            match client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_EVENTCALLBACK, 0, 0, fmt, None) {
                Ok(()) => {
                    let latency = client.GetStreamLatency().map(|l| l as f64 / 10_000.0).unwrap_or(f64::NAN);
                    let frames = client.GetBufferSize().unwrap_or(0);
                    println!(
                        "shared stream, default buffer: stream latency {latency:.2} ms, buffer {frames} frames ({:.2} ms at {rate} Hz)",
                        frames as f64 * 1000.0 / rate as f64
                    );
                }
                Err(e) => println!("shared stream test initialise failed: {e}"),
            }
            CoTaskMemFree(Some(fmt as *const _));
        }
    }

    /// Finds when a tap first reaches the output mix, from a loopback capture of the device.
    #[derive(Default)]
    struct Probe {
        armed: AtomicBool,
        onset: Mutex<Option<Instant>>,
        /// Loudest sample seen while not armed.
        baseline: Mutex<f32>,
        packets: AtomicU32,
    }

    const ONSET: f32 = 0.001;

    impl Probe {
        fn feed(&self, d: &[f32], channels: usize, rate: f64) {
            let now = Instant::now();
            self.packets.fetch_add(1, Ordering::Relaxed);
            if !self.armed.load(Ordering::Acquire) {
                let m = d.iter().fold(0f32, |m, s| m.max(s.abs()));
                let mut b = self.baseline.lock();
                *b = b.max(m);
                return;
            }
            let mut onset = self.onset.lock();
            if onset.is_some() {
                return;
            }
            let frames = d.len() / channels.max(1);
            if let Some(i) = d.iter().position(|s| s.abs() > ONSET) {
                // The packet arrived now; its frame `i / channels` is this far behind its end.
                let back = (frames - i / channels.max(1)) as f64 / rate;
                *onset = Some(now - Duration::from_secs_f64(back));
            }
        }
    }

    /// Before/after for the start tap: from the call until the tap is in the output mix, through
    /// PlaySound (before) and through the cue player with its stream warm (after), timed with a
    /// loopback capture of the default output. Also opens and closes the player's stream three
    /// times without sound, for its open time, time to first callback and callback size. Plays
    /// two start taps at their normal quiet level.
    ///
    /// `cargo test --lib sounds::tests::cue_latency -- --ignored --exact --nocapture`
    #[test]
    #[ignore]
    fn cue_latency() {
        print_device_timing();
        let t = Instant::now();
        let name = default_output_name();
        println!("default output {name:?}, looked up in {:.2} ms (the device check on each key down)", ms(t.elapsed()));

        // The player's stream, cold: open, first callback, callback size, cpal's latency estimate.
        for run in 1..=3 {
            let t = Instant::now();
            let o = Output::open().expect("cue output");
            let open = t.elapsed();
            while o.mixer.callbacks.load(Ordering::Relaxed) == 0 && t.elapsed() < Duration::from_secs(2) {
                std::thread::sleep(Duration::from_micros(200));
            }
            let first = t.elapsed();
            std::thread::sleep(Duration::from_millis(200));
            let frames = o.mixer.frames.load(Ordering::Relaxed);
            println!(
                "player cold open #{run}: stream open {:.1} ms, first callback {:.1} ms after the open began; {} frames per callback ({:.2} ms at {} Hz); cpal callback->playback estimate {:.2} ms; {} callbacks in 200 ms",
                ms(open),
                ms(first),
                frames,
                frames as f64 * 1000.0 / o.rate as f64,
                o.rate,
                o.mixer.latency_us.load(Ordering::Relaxed) as f64 / 1000.0,
                o.mixer.callbacks.load(Ordering::Relaxed)
            );
        }

        // Loopback capture of the default output, to see when each tap reaches the mix.
        let dev = cpal::default_host().default_output_device().expect("output device");
        let cfg = dev.default_output_config().expect("output config");
        let (rate, channels) = (cfg.sample_rate().0 as f64, cfg.channels() as usize);
        let probe = Arc::new(Probe::default());
        let p = probe.clone();
        let stream_cfg: cpal::StreamConfig = cfg.clone().into();
        let loopback = match cfg.sample_format() {
            cpal::SampleFormat::F32 => dev.build_input_stream(&stream_cfg, move |d: &[f32], _| p.feed(d, channels, rate), |e| eprintln!("loopback error: {e}"), None),
            other => panic!("loopback timing expects an f32 mix format, got {other:?}"),
        }
        .expect("loopback capture");
        loopback.play().expect("loopback start");
        std::thread::sleep(Duration::from_millis(500));
        let baseline = *probe.baseline.lock();
        println!("loopback: {} packets in 500 ms before the first tap, loudest sample {baseline:.5}", probe.packets.load(Ordering::Relaxed));
        if baseline > ONSET / 2.0 {
            println!("WARNING: something else is playing; tap onsets below are unreliable");
        }

        let measure = |label: &str, play: &dyn Fn()| {
            *probe.onset.lock() = None;
            probe.armed.store(true, Ordering::Release);
            let t0 = Instant::now();
            play();
            let call = t0.elapsed();
            std::thread::sleep(Duration::from_millis(800));
            probe.armed.store(false, Ordering::Release);
            match *probe.onset.lock() {
                Some(o) => println!("{label}: call returned in {:.2} ms; tap in the output mix {:.1} ms after the call", ms(call), ms(o.saturating_duration_since(t0))),
                None => println!("{label}: call returned in {:.2} ms; tap NOT seen in the loopback (volume or device?)", ms(call)),
            }
        };

        measure("before (PlaySound)", &|| play_legacy(Cue::Start));
        set_enabled(true);
        warm();
        std::thread::sleep(Duration::from_millis(600));
        measure("after (cue player, stream warm)", &|| start());
        cool();
        std::thread::sleep(Duration::from_millis(700));
        drop(loopback);
    }

    /// `VELLUM_SOUND_OUT=<dir> cargo test --lib sounds` writes the cues out for listening.
    #[test]
    fn dump_for_listening() {
        if let Ok(dir) = std::env::var("VELLUM_SOUND_OUT") {
            let d = std::path::Path::new(&dir);
            std::fs::write(d.join("start.wav"), start_cue()).unwrap();
            std::fs::write(d.join("stop.wav"), stop_cue()).unwrap();
            std::fs::write(d.join("error.wav"), error_cue()).unwrap();
            std::fs::write(d.join("alarm.wav"), alarm_cue(1.0)).unwrap();
        }
    }
}
