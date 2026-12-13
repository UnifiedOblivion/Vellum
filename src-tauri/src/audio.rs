//! Microphone capture on a dedicated thread (cpal streams are not Send).
//!
//! The stream can stay "warm" between dictations. While warm, a short ring buffer keeps the
//! last ~400 ms of audio so the first syllable spoken while the hotkey is still going down
//! is never lost. While cold, the device is fully closed and the Windows mic indicator is off.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use parking_lot::Mutex;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const TARGET_RATE: u32 = 16_000;
const PREROLL_MS: u32 = 400;

#[derive(Default)]
struct Shared {
    recording: AtomicBool,
    buf: Mutex<Vec<f32>>,
    ring: Mutex<VecDeque<f32>>,
    /// f32 bits of the latest RMS level (0..1).
    level: AtomicU32,
    rate: AtomicU32,
    error: Mutex<Option<String>>,
}

enum Cmd {
    Start(Option<String>, Sender<Result<u32, String>>),
    Stop(Sender<Recording>),
    Cancel,
    Cool,
}

pub struct Recording {
    /// Mono samples at TARGET_RATE.
    pub samples: Vec<i16>,
    pub duration_ms: u64,
    pub peak: f32,
}

#[derive(Clone)]
pub struct Audio {
    tx: Sender<Cmd>,
    shared: Arc<Shared>,
}

impl Audio {
    pub fn spawn() -> Self {
        let (tx, rx) = channel();
        let shared = Arc::new(Shared::default());
        let s2 = shared.clone();
        std::thread::Builder::new()
            .name("vellum-audio".into())
            .spawn(move || audio_thread(rx, s2))
            .expect("spawn audio thread");
        Self { tx, shared }
    }

    /// Begin recording. Returns the time the stream took to open (0 when already warm).
    pub fn start(&self, device: Option<String>) -> Result<u32, String> {
        let (rtx, rrx) = channel();
        self.tx.send(Cmd::Start(device, rtx)).map_err(|e| e.to_string())?;
        rrx.recv_timeout(Duration::from_secs(3)).map_err(|_| "Microphone did not respond".to_string())?
    }

    /// End the recording at this instant, from the caller's thread: audio after this point goes
    /// to the pre-roll ring instead (so the stop cue is never in it). `stop()` then collects what
    /// was recorded; until it does, nothing is lost.
    pub fn halt(&self) {
        self.shared.recording.store(false, Ordering::Release);
    }

    pub fn stop(&self) -> Option<Recording> {
        let (rtx, rrx) = channel();
        self.tx.send(Cmd::Stop(rtx)).ok()?;
        rrx.recv_timeout(Duration::from_secs(3)).ok()
    }

    pub fn cancel(&self) {
        let _ = self.tx.send(Cmd::Cancel);
    }

    /// Close the device (mic indicator off).
    pub fn cool(&self) {
        let _ = self.tx.send(Cmd::Cool);
    }

    /// Length of the recording so far in 16 kHz samples; equals the length `stop()` will return
    /// for the same audio. Reads one integer under the lock, so it is cheap to call every tick.
    pub fn len16(&self) -> usize {
        let len = self.shared.buf.lock().len();
        resampled_len(len, self.shared.rate.load(Ordering::Relaxed).max(1), TARGET_RATE)
    }

    /// Samples `a..b` of the recording so far as 16 kHz i16 (no gain change), for transcribing a
    /// finished chunk while the user keeps talking. Bit-identical to the same range of `stop()`'s
    /// output, and copies only the raw audio that range needs, so the cost stays flat however long
    /// the recording runs.
    pub fn segment16(&self, a: usize, b: usize) -> Vec<i16> {
        let rate = self.shared.rate.load(Ordering::Relaxed).max(1);
        let ratio = rate as f64 / TARGET_RATE as f64;
        let w = filter_width(ratio);
        let (window, first, len) = {
            let buf = self.shared.buf.lock();
            let len = buf.len();
            let first = ((a as f64 * ratio) as usize).saturating_sub(w).min(len);
            let last = ((b as f64 * ratio) as usize + 2).min(len);
            (buf[first..last.max(first)].to_vec(), first, len)
        };
        let b = b.min(resampled_len(len, rate, TARGET_RATE));
        resample_range_i16(&window, first, len, ratio, a.min(b), b)
    }

    /// The loudest level (RMS of one device buffer, 0..1) since the last call. Holding the peak
    /// means a 40 ms tick never misses a syllable that fell between two reads.
    pub fn level(&self) -> f32 {
        f32::from_bits(self.shared.level.swap(0, Ordering::Relaxed))
    }

    /// The latest stream error, if the device failed since the stream was (re)built. Left in
    /// place so the next Start knows to rebuild the stream.
    pub fn last_error(&self) -> Option<String> {
        self.shared.error.lock().clone()
    }
}

pub fn list_devices() -> Vec<String> {
    let host = cpal::default_host();
    host.input_devices()
        .map(|it| it.filter_map(|d| d.name().ok()).collect())
        .unwrap_or_default()
}

fn find_device(name: &Option<String>) -> Option<cpal::Device> {
    let host = cpal::default_host();
    if let Some(n) = name {
        if let Ok(mut it) = host.input_devices() {
            if let Some(d) = it.find(|d| d.name().map(|x| &x == n).unwrap_or(false)) {
                return Some(d);
            }
        }
        log::warn!("input device {n:?} not found, using default");
    }
    host.default_input_device()
}

/// Warm but not recording, a buffer still has two jobs: the pre-roll ring (the first syllable
/// spoken as the shortcut goes down) and the level, whose peak the first tick of a recording
/// reads. Both reuse memory they already hold, so neither allocates once the ring is full.
fn push_samples(shared: &Shared, mono: &[f32]) {
    if mono.is_empty() {
        return;
    }
    let sum: f32 = mono.iter().map(|s| s * s).sum();
    let rms = (sum / mono.len() as f32).sqrt();
    // Non-negative f32 bit patterns order like the floats, so an integer max is a float max.
    if rms.is_finite() {
        shared.level.fetch_max(rms.to_bits(), Ordering::Relaxed);
    }
    if shared.recording.load(Ordering::Acquire) {
        shared.buf.lock().extend_from_slice(mono);
    } else {
        let cap = (shared.rate.load(Ordering::Relaxed) * PREROLL_MS / 1000) as usize;
        let mut ring = shared.ring.lock();
        ring.extend(mono.iter().copied());
        let excess = ring.len().saturating_sub(cap);
        if excess > 0 {
            ring.drain(..excess);
        }
    }
}

/// Mix one device buffer down to mono into `out`, which each stream's callback keeps and reuses:
/// once it has grown to the device's buffer size, the callback (about 100 a second, warm or
/// recording) allocates nothing. Specialized 1- and 2-channel paths avoid generic chunk division.
fn downmix<T: Copy>(data: &[T], channels: usize, to_f32: impl Fn(T) -> f32, out: &mut Vec<f32>) {
    out.clear();
    match channels {
        0 => {}
        1 => out.extend(data.iter().map(|&s| to_f32(s))),
        2 => out.extend(data.chunks_exact(2).map(|f| (to_f32(f[0]) + to_f32(f[1])) * 0.5)),
        _ => {
            let inv = 1.0 / channels as f32;
            out.extend(data.chunks_exact(channels).map(|f| f.iter().map(|&s| to_f32(s)).sum::<f32>() * inv));
        }
    }
}

fn build_stream(device: &cpal::Device, shared: Arc<Shared>) -> Result<cpal::Stream, String> {
    let cfg = device.default_input_config().map_err(|e| e.to_string())?;
    let channels = cfg.channels() as usize;
    shared.rate.store(cfg.sample_rate().0, Ordering::Relaxed);
    let err_shared = shared.clone();
    let err_fn = move |e: cpal::StreamError| {
        log::error!("audio stream error: {e}");
        *err_shared.error.lock() = Some(e.to_string());
    };
    let stream_cfg: cpal::StreamConfig = cfg.clone().into();
    // Room for a typical device buffer (10 ms of 48 kHz) from the start; a larger one grows it once.
    let mut mono: Vec<f32> = if channels == 1 && matches!(cfg.sample_format(), cpal::SampleFormat::F32) {
        Vec::new()
    } else {
        Vec::with_capacity(1024)
    };
    let stream = match cfg.sample_format() {
        cpal::SampleFormat::F32 if channels == 1 => device.build_input_stream(
            &stream_cfg,
            move |data: &[f32], _| {
                // Mono float32 mics feed straight into the buffer with zero intermediate copy.
                push_samples(&shared, data);
            },
            err_fn,
            None,
        ),
        cpal::SampleFormat::F32 => device.build_input_stream(
            &stream_cfg,
            move |data: &[f32], _| {
                downmix(data, channels, |s| s, &mut mono);
                push_samples(&shared, &mono);
            },
            err_fn,
            None,
        ),
        cpal::SampleFormat::I16 => device.build_input_stream(
            &stream_cfg,
            move |data: &[i16], _| {
                downmix(data, channels, |s| s as f32 / 32768.0, &mut mono);
                push_samples(&shared, &mono);
            },
            err_fn,
            None,
        ),
        cpal::SampleFormat::U16 => device.build_input_stream(
            &stream_cfg,
            move |data: &[u16], _| {
                downmix(data, channels, |s| (s as f32 - 32768.0) / 32768.0, &mut mono);
                push_samples(&shared, &mono);
            },
            err_fn,
            None,
        ),
        other => return Err(format!("unsupported sample format {other:?}")),
    }
    .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    Ok(stream)
}

fn audio_thread(rx: Receiver<Cmd>, shared: Arc<Shared>) {
    let mut stream: Option<cpal::Stream> = None;
    let mut stream_device: Option<String> = None;
    let mut started_at = Instant::now();
    while let Ok(cmd) = rx.recv() {
        match cmd {
            Cmd::Start(device, reply) => {
                let t0 = Instant::now();
                // A stream that reported an error (device unplugged, driver reset) is dead even
                // if the device name is unchanged; rebuild it.
                let broken = shared.error.lock().take().is_some();
                if stream.is_none() || stream_device != device || broken {
                    stream = None;
                    shared.ring.lock().clear();
                    match find_device(&device).ok_or_else(|| "No microphone found".to_string()).and_then(|d| build_stream(&d, shared.clone())) {
                        Ok(s) => {
                            stream = Some(s);
                            stream_device = device;
                        }
                        Err(e) => {
                            let _ = reply.send(Err(e));
                            continue;
                        }
                    }
                }
                {
                    let rate = shared.rate.load(Ordering::Relaxed).max(TARGET_RATE) as usize;
                    let mut buf = shared.buf.lock();
                    buf.clear();
                    // Pre-reserve 4 s so short dictations never reallocate under the audio lock;
                    // Stop/Cancel always releases the Vec afterwards.
                    buf.reserve(rate.saturating_mul(4));
                    buf.extend(shared.ring.lock().drain(..));
                }
                shared.recording.store(true, Ordering::Release);
                started_at = Instant::now();
                if reply.send(Ok(t0.elapsed().as_millis() as u32)).is_err() {
                    // The caller timed out and gave up; do not record into a buffer nobody reads.
                    shared.recording.store(false, Ordering::Release);
                    shared.buf.lock().clear();
                }
            }
            Cmd::Stop(reply) => {
                shared.recording.store(false, Ordering::Release);
                let raw = std::mem::take(&mut *shared.buf.lock());
                let rate = shared.rate.load(Ordering::Relaxed).max(1);
                let peak = raw.iter().fold(0f32, |m, s| m.max(s.abs()));
                // No gain here: chunks cut with segment16() must match this sample-for-sample.
                let samples = resample_i16(&raw, rate, TARGET_RATE);
                let _ = reply.send(Recording { samples, duration_ms: started_at.elapsed().as_millis() as u64, peak });
            }
            Cmd::Cancel => {
                shared.recording.store(false, Ordering::Release);
                // Release the buffer, not just empty it: a long hands-free take is tens of MB.
                *shared.buf.lock() = Vec::new();
            }
            Cmd::Cool => {
                if !shared.recording.load(Ordering::Acquire) {
                    stream = None;
                    let mut ring = shared.ring.lock();
                    ring.clear();
                    ring.shrink_to_fit();
                    shared.level.store(0, Ordering::Relaxed);
                }
            }
        }
    }
}

fn to_i16(s: f32) -> i16 {
    (s.clamp(-1.0, 1.0) * 32767.0) as i16
}

fn resampled_len(len: usize, from: u32, to: u32) -> usize {
    if from == to {
        return len;
    }
    (len as f64 / (from as f64 / to as f64)).floor() as usize
}

/// Box low-pass width that puts the cut-off near the target Nyquist (1 when upsampling).
fn filter_width(ratio: f64) -> usize {
    if ratio > 1.0 {
        ratio.round().max(1.0) as usize
    } else {
        1
    }
}

/// Anti-aliased resampling: box low-pass at the target Nyquist, then linear interpolation.
pub fn resample(input: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to || input.is_empty() {
        return input.to_vec();
    }
    let out_len = resampled_len(input.len(), from, to);
    resample_range(input, 0, input.len(), from as f64 / to as f64, 0, out_len)
}

/// Anti-aliased resampling straight to 16-bit PCM without allocating an intermediate `Vec<f32>`.
/// Bit-identical to `resample(input, from, to).into_iter().map(to_i16).collect()`.
pub fn resample_i16(input: &[f32], from: u32, to: u32) -> Vec<i16> {
    if input.is_empty() {
        return Vec::new();
    }
    if from == to {
        return input.iter().map(|&s| to_i16(s)).collect();
    }
    let out_len = resampled_len(input.len(), from, to);
    resample_range_i16(input, 0, input.len(), from as f64 / to as f64, 0, out_len)
}

/// Output samples `a..b` of resampling a signal of `len` raw samples directly into `Vec<i16>`,
/// given only the raw `window` that starts at raw index `offset`.
fn resample_range_i16(window: &[f32], offset: usize, len: usize, ratio: f64, a: usize, b: usize) -> Vec<i16> {
    if len == 0 || window.is_empty() || a >= b {
        return Vec::new();
    }
    let w = filter_width(ratio);
    let filtered = |k: usize| -> f32 {
        let k = k.min(len - 1);
        let lo = (k + 1).saturating_sub(w);
        let (s, e) = (lo.saturating_sub(offset).min(window.len()), (k + 1 - offset.min(k + 1)).min(window.len()));
        let n = (e - s).max(1);
        window[s..e].iter().sum::<f32>() / n as f32
    };
    let mut out = Vec::with_capacity(b - a);
    for i in a..b {
        let pos = i as f64 * ratio;
        let idx = pos as usize;
        let frac = (pos - idx as f64) as f32;
        let (x, y) = (filtered(idx), filtered(idx + 1));
        out.push(to_i16(x + (y - x) * frac));
    }
    out
}

/// Output samples `a..b` of resampling a signal of `len` raw samples, given only the raw
/// `window` that starts at raw index `offset`. Each filtered sample is summed fresh from its own
/// window, so any range gives the same bits as the whole signal does.
fn resample_range(window: &[f32], offset: usize, len: usize, ratio: f64, a: usize, b: usize) -> Vec<f32> {
    if len == 0 || window.is_empty() || a >= b {
        return Vec::new();
    }
    let w = filter_width(ratio);
    let filtered = |k: usize| -> f32 {
        let k = k.min(len - 1);
        let lo = (k + 1).saturating_sub(w);
        let (s, e) = (lo.saturating_sub(offset).min(window.len()), (k + 1 - offset.min(k + 1)).min(window.len()));
        let n = (e - s).max(1);
        window[s..e].iter().sum::<f32>() / n as f32
    };
    (a..b)
        .map(|i| {
            let pos = i as f64 * ratio;
            let idx = pos as usize;
            let frac = (pos - idx as f64) as f32;
            let (x, y) = (filtered(idx), filtered(idx + 1));
            x + (y - x) * frac
        })
        .collect()
}

/// Peak-normalise quiet audio (whispering, distant mics) up to about -3 dBFS before upload.
pub fn normalize(input: &[i16]) -> Vec<i16> {
    let peak = input.iter().fold(0i32, |m, &s| m.max((s as i32).abs())) as f32 / 32768.0;
    let gain = if peak > 0.0005 && peak < 0.5 { (0.7 / peak).min(12.0) } else { 1.0 };
    if gain == 1.0 {
        return input.to_vec();
    }
    input.iter().map(|&s| ((s as f32 * gain).clamp(-32768.0, 32767.0)) as i16).collect()
}

/// Trim leading and trailing silence (keeps 200 ms of padding). Returns None when all silent.
pub fn trim_silence(samples: &[i16], rate: u32) -> Option<&[i16]> {
    let win = (rate / 50).max(1) as usize; // 20 ms
    let thresh_sq = 500.0_f64 * 500.0_f64; // ~ -36 dBFS
    let energetic = |chunk: &[i16]| {
        let sum: f64 = chunk.iter().map(|&s| (s as f64) * (s as f64)).sum();
        sum > thresh_sq * chunk.len().max(1) as f64
    };
    let first = samples.chunks(win).position(energetic)?;
    let last = samples.chunks(win).rposition(energetic)?;
    let pad = 10; // 200 ms
    let start = first.saturating_sub(pad) * win;
    let end = ((last + 1 + pad) * win).min(samples.len());
    Some(&samples[start..end])
}

/// 16-bit mono PCM WAV.
pub fn encode_wav(samples: &[i16], rate: u32) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut v = Vec::with_capacity(44 + data_len as usize);
    v.extend_from_slice(b"RIFF");
    v.extend_from_slice(&(36 + data_len).to_le_bytes());
    v.extend_from_slice(b"WAVEfmt ");
    v.extend_from_slice(&16u32.to_le_bytes());
    v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&rate.to_le_bytes());
    v.extend_from_slice(&(rate * 2).to_le_bytes());
    v.extend_from_slice(&2u16.to_le_bytes());
    v.extend_from_slice(&16u16.to_le_bytes());
    v.extend_from_slice(b"data");
    v.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        v.extend_from_slice(&s.to_le_bytes());
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resample_length() {
        let x = vec![0.0f32; 48_000];
        assert_eq!(resample(&x, 48_000, 16_000).len(), 16_000);
        assert_eq!(resample(&x, 16_000, 16_000).len(), 48_000);
        assert_eq!(resample_i16(&x, 48_000, 16_000).len(), 16_000);
        assert_eq!(resample_i16(&x, 16_000, 16_000).len(), 48_000);
    }

    #[test]
    fn resample_i16_matches_f32_pipeline_bit_for_bit() {
        for &(rate, n) in &[(48_000u32, 9_607usize), (44_100, 8_821), (16_000, 3_200), (8_000, 1_601)] {
            let raw: Vec<f32> = (0..n).map(|i| ((i as f32 * 0.29).sin() * 0.85) + ((i % 5) as f32 - 2.0) * 0.04).collect();
            let expected: Vec<i16> = resample(&raw, rate, TARGET_RATE).into_iter().map(to_i16).collect();
            assert_eq!(resample_i16(&raw, rate, TARGET_RATE), expected, "mismatch at {rate} Hz");
        }
    }

    #[test]
    fn segment_matches_whole() {
        for &(rate, n) in &[(48_000u32, 96_007usize), (44_100, 88_211), (16_000, 32_000), (8_000, 16_001)] {
            let raw: Vec<f32> = (0..n).map(|i| ((i as f32 * 0.37).sin() * 0.6) + ((i % 7) as f32 - 3.0) * 0.01).collect();
            let whole = resample(&raw, rate, TARGET_RATE);
            let ratio = rate as f64 / TARGET_RATE as f64;
            let w = filter_width(ratio);
            for &(a, b) in &[(0usize, 100usize), (1234, 9876), (whole.len() - 50, whole.len())] {
                let first = ((a as f64 * ratio) as usize).saturating_sub(w);
                let last = ((b as f64 * ratio) as usize + 2).min(raw.len());
                let seg = resample_range(&raw[first..last], first, raw.len(), ratio, a, b);
                assert_eq!(seg.len(), b - a);
                for (i, s) in seg.iter().enumerate() {
                    assert_eq!(s.to_bits(), whole[a + i].to_bits(), "rate {rate} sample {}", a + i);
                }
            }
        }
    }

    #[test]
    fn downmix_averages_channels_into_the_same_buffer() {
        let mut out = Vec::with_capacity(4);
        downmix(&[0.5f32, -0.5, 1.0, 0.0], 2, |s| s, &mut out);
        assert_eq!(out, vec![0.0, 0.5]);
        let (ptr, cap) = (out.as_ptr(), out.capacity());
        // The next buffer lands in the same memory, with nothing left over from the last one.
        downmix(&[16384i16, 16384, -32768, -32768], 2, |s| s as f32 / 32768.0, &mut out);
        assert_eq!(out, vec![0.5, -1.0]);
        assert_eq!((out.as_ptr(), out.capacity()), (ptr, cap));
        downmix(&[32768u16], 1, |s| (s as f32 - 32768.0) / 32768.0, &mut out);
        assert_eq!(out, vec![0.0]);
    }

    #[test]
    fn trim_all_silent_is_none() {
        assert!(trim_silence(&vec![0i16; 16_000], 16_000).is_none());
    }

    #[test]
    fn trim_keeps_speech() {
        let mut s = vec![0i16; 32_000];
        for x in s[16_000..17_600].iter_mut() {
            *x = 8000;
        }
        let t = trim_silence(&s, 16_000).unwrap();
        assert!(t.len() >= 1_600 && t.len() < 10_000);
    }

    #[test]
    fn wav_header() {
        let w = encode_wav(&[0, 1, 2], 16_000);
        assert_eq!(&w[0..4], b"RIFF");
        assert_eq!(w.len(), 44 + 6);
    }
}
