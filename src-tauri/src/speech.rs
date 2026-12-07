//! The assistant's voice: a streaming PCM player, text-to-speech through OpenRouter (the default,
//! on the OpenRouter key) or ElevenLabs (the user's own key), and the Windows voice as the
//! fallback when the chosen one has no key or fails.
//!
//! Both cloud platforms stream raw PCM, which goes straight into the player's queue, so speech
//! starts with the first packet (about 160–330 ms after the request on a home connection). Each
//! finished sentence of the model's answer is sent as soon as it is complete, so the voice starts
//! long before the answer is.
//!
//! The output device is opened on first use and closed again after a few seconds of silence, so an
//! idle Vellum holds no audio stream.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};

/// Everything in the queue is mono at this rate; the device callback resamples.
pub const RATE: u32 = 24_000;
/// Close the output device after this long with nothing to play.
const CLOSE_AFTER: Duration = Duration::from_secs(4);
/// A stop fades over this many samples (10 ms) instead of clicking.
const FADE: usize = 240;
/// ElevenLabs accepts speaking rates up to this; anything faster is time-stretched here.
const ELEVEN_MAX_SPEED: f32 = 1.2;

/// Output gain for the voice (f32 bits), set from the assistant's volume slider.
static VOLUME: AtomicU32 = AtomicU32::new(0x3D4C_CCCD); // 0.05, the default 50%

/// The gain at 100% on the slider. ElevenLabs speaks near full scale, which was far too loud:
/// 5% of the old straight 0–1 range sounded right (owner, 2026-11-27), so that is now 50%.
const MAX_GAIN: f32 = 0.2;

/// The gain for a slider level (0–1). Squared, so equal steps on the slider sound like roughly
/// equal steps in loudness; 50% plays at 0.05 of full scale and 100% at 0.2 (12 dB louder).
pub fn gain(level: f32) -> f32 {
    MAX_GAIN * level.clamp(0.0, 1.0).powi(2)
}

/// The slider level that plays at `gain`, for settings saved when the slider was the gain itself.
pub fn level_for_gain(gain: f32) -> f32 {
    (gain.max(0.0) / MAX_GAIN).sqrt().min(1.0)
}

/// Set the voice's loudness from the slider level (0–1).
pub fn set_volume(level: f32) {
    VOLUME.store(gain(level).to_bits(), Ordering::Relaxed);
}

fn volume() -> f32 {
    f32::from_bits(VOLUME.load(Ordering::Relaxed))
}

struct Shared {
    queue: Mutex<VecDeque<f32>>,
    /// Bumped by every stop: pushes for an older utterance are dropped.
    generation: AtomicU64,
    last_sound: Mutex<Instant>,
}

static SHARED: Lazy<Arc<Shared>> =
    Lazy::new(|| Arc::new(Shared { queue: Mutex::new(VecDeque::new()), generation: AtomicU64::new(0), last_sound: Mutex::new(Instant::now()) }));

static WAKE: Lazy<Mutex<mpsc::Sender<()>>> = Lazy::new(|| {
    let (tx, rx) = mpsc::channel::<()>();
    std::thread::Builder::new().name("vellum-voice".into()).spawn(move || device_thread(rx)).expect("voice thread");
    Mutex::new(tx)
});

/// The generation an utterance must carry for its audio to play.
pub fn generation() -> u64 {
    SHARED.generation.load(Ordering::Acquire)
}

/// Queue PCM for playback. Dropped when a stop happened after `gen` was taken.
pub fn push(gen: u64, pcm: &[i16]) {
    if gen != generation() || pcm.is_empty() {
        return;
    }
    {
        let mut q = SHARED.queue.lock();
        q.extend(pcm.iter().map(|&s| s as f32 / 32768.0));
    }
    let _ = WAKE.lock().send(());
}

/// Stop speaking now (barge-in, Esc, close). Fades the next 10 ms out and drops the rest.
pub fn stop() {
    SHARED.generation.fetch_add(1, Ordering::AcqRel);
    let mut q = SHARED.queue.lock();
    let keep = q.len().min(FADE);
    q.truncate(keep);
    for (i, s) in q.iter_mut().enumerate() {
        *s *= 1.0 - i as f32 / FADE as f32;
    }
}

/// Wait until everything queued for `gen` has played (or a stop superseded it).
pub async fn drained(gen: u64) {
    loop {
        if gen != generation() || SHARED.queue.lock().is_empty() {
            // Let the device play out its last buffer.
            tokio::time::sleep(Duration::from_millis(60)).await;
            return;
        }
        tokio::time::sleep(Duration::from_millis(40)).await;
    }
}

/// Set by the output stream when its device disappears; the voice thread then drops that stream
/// and what was queued for it, so a waiting answer finishes instead of hanging on audio that can't
/// play. The next sound opens the new default device.
static OUTPUT_LOST: AtomicBool = AtomicBool::new(false);

fn device_thread(rx: mpsc::Receiver<()>) {
    let mut stream: Option<cpal::Stream> = None;
    loop {
        if OUTPUT_LOST.swap(false, Ordering::AcqRel) && stream.take().is_some() {
            SHARED.queue.lock().clear();
        }
        // With the output closed there is nothing to time out: sleep until audio arrives.
        let got = if stream.is_some() {
            rx.recv_timeout(Duration::from_millis(500))
        } else {
            rx.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected)
        };
        match got {
            Ok(()) => {
                *SHARED.last_sound.lock() = Instant::now();
                if stream.is_none() {
                    match open_output() {
                        Ok(s) => stream = Some(s),
                        Err(e) => {
                            log::warn!("voice output unavailable: {e}");
                            SHARED.queue.lock().clear();
                        }
                    }
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let idle = SHARED.queue.lock().is_empty() && SHARED.last_sound.lock().elapsed() > CLOSE_AFTER;
                if idle {
                    stream = None;
                    // A long answer grew the queue past real time; hand that memory back.
                    SHARED.queue.lock().shrink_to_fit();
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// Linear-interpolating reader from the 24 kHz queue to the device rate.
struct Reader {
    step: f64,
    pos: f64,
    prev: f32,
    cur: f32,
}

impl Reader {
    fn fill(&mut self, out: &mut Vec<f32>, frames: usize) {
        let gain = volume();
        let mut q = SHARED.queue.lock();
        let had = !q.is_empty();
        for _ in 0..frames {
            while self.pos >= 1.0 {
                self.prev = self.cur;
                self.cur = q.pop_front().unwrap_or(0.0);
                self.pos -= 1.0;
            }
            out.push((self.prev + (self.cur - self.prev) * self.pos as f32) * gain);
            self.pos += self.step;
        }
        drop(q);
        if had {
            *SHARED.last_sound.lock() = Instant::now();
        }
    }
}

fn open_output() -> Result<cpal::Stream, String> {
    let host = cpal::default_host();
    let device = host.default_output_device().ok_or("no output device")?;
    let cfg = device.default_output_config().map_err(|e| e.to_string())?;
    let channels = cfg.channels() as usize;
    let mut reader = Reader { step: RATE as f64 / cfg.sample_rate().0 as f64, pos: 1.0, prev: 0.0, cur: 0.0 };
    let mut mono: Vec<f32> = Vec::with_capacity(4096);
    let stream_cfg: cpal::StreamConfig = cfg.clone().into();
    let err = |e: cpal::StreamError| {
        log::warn!("voice output stream error: {e}");
        // The device went away (unplugged, disabled): nothing will drain the queue any more.
        if matches!(e, cpal::StreamError::DeviceNotAvailable) {
            OUTPUT_LOST.store(true, Ordering::Release);
        }
    };
    let stream = match cfg.sample_format() {
        cpal::SampleFormat::F32 => device.build_output_stream(
            &stream_cfg,
            move |data: &mut [f32], _| {
                mono.clear();
                reader.fill(&mut mono, data.len() / channels);
                for (frame, v) in data.chunks_mut(channels).zip(mono.iter()) {
                    frame.fill(*v);
                }
            },
            err,
            None,
        ),
        cpal::SampleFormat::I16 => device.build_output_stream(
            &stream_cfg,
            move |data: &mut [i16], _| {
                mono.clear();
                reader.fill(&mut mono, data.len() / channels);
                for (frame, v) in data.chunks_mut(channels).zip(mono.iter()) {
                    frame.fill((v.clamp(-1.0, 1.0) * 32767.0) as i16);
                }
            },
            err,
            None,
        ),
        other => return Err(format!("unsupported output format {other:?}")),
    }
    .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    Ok(stream)
}

// ---------- speeding up past ElevenLabs' limit ----------

/// Streaming WSOLA time-stretch: plays mono 24 kHz speech `tempo` times faster at the same pitch.
/// Each 20 ms frame is taken about `tempo` hops further along the input, nudged by up to ±5 ms to
/// the spot that best continues the previous frame, and overlap-added with a Hann window.
pub struct Stretcher {
    tempo: f64,
    input: Vec<f32>,
    /// Absolute input position of `input[0]`.
    base: usize,
    /// Where the next frame would ideally start (absolute, fractional).
    next: f64,
    /// Where the previous frame started (absolute); None before the first frame.
    prev: Option<usize>,
    tail: Vec<f32>,
    window: Vec<f32>,
}

const ST_FRAME: usize = 480; // 20 ms
const ST_HOP: usize = ST_FRAME / 2;
const ST_SEEK: usize = 120; // ±5 ms

impl Stretcher {
    pub fn new(tempo: f64) -> Self {
        let window = (0..ST_FRAME).map(|i| (0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / ST_FRAME as f64).cos()) as f32).collect();
        Self { tempo: tempo.clamp(0.5, 3.0), input: vec![], base: 0, next: ST_SEEK as f64, prev: None, tail: vec![0.0; ST_HOP], window }
    }

    fn at(&self, abs: usize) -> f32 {
        self.input[abs - self.base]
    }

    /// Feed samples; returns the stretched samples ready so far.
    pub fn push(&mut self, pcm: &[i16]) -> Vec<i16> {
        self.input.extend(pcm.iter().map(|&s| s as f32));
        let mut out = vec![];
        loop {
            let nominal = self.next.round() as usize;
            let end = self.base + self.input.len();
            // Need the whole search range plus a frame, and the natural continuation of the last frame.
            let natural = self.prev.map(|p| p + ST_HOP);
            if nominal + ST_SEEK + ST_FRAME > end || natural.is_some_and(|n| n + ST_FRAME > end) {
                break;
            }
            let start = match natural {
                None => nominal,
                Some(n) => {
                    let lo = nominal.saturating_sub(ST_SEEK).max(self.base);
                    let (mut best, mut best_score) = (nominal, f32::MIN);
                    for cand in lo..=nominal + ST_SEEK {
                        let mut score = 0.0f32;
                        for i in (0..ST_HOP).step_by(2) {
                            score += self.at(cand + i) * self.at(n + i);
                        }
                        if score > best_score {
                            best_score = score;
                            best = cand;
                        }
                    }
                    best
                }
            };
            for i in 0..ST_HOP {
                out.push((self.tail[i] + self.at(start + i) * self.window[i]).clamp(-32768.0, 32767.0) as i16);
            }
            for i in 0..ST_HOP {
                self.tail[i] = self.at(start + ST_HOP + i) * self.window[ST_HOP + i];
            }
            self.prev = Some(start);
            self.next += ST_HOP as f64 * self.tempo;
            // Drop input nothing will look at again.
            let keep_from = (self.next as usize).saturating_sub(ST_SEEK).min(start + ST_HOP);
            if keep_from > self.base + 4 * ST_FRAME {
                let drop = keep_from - self.base;
                self.input.drain(..drop);
                self.base = keep_from;
            }
        }
        out
    }

    /// The last half-frame, faded out.
    pub fn finish(&mut self) -> Vec<i16> {
        std::mem::take(&mut self.tail).into_iter().map(|s| s.clamp(-32768.0, 32767.0) as i16).collect()
    }
}

// ---------- voices ----------

/// The cloud voice an answer is spoken in. The Windows voice is not a choice: it fills in when
/// there is no key for the chosen platform or the request fails.
#[derive(Clone)]
pub enum Cloud {
    /// OpenRouter's /audio/speech, on the OpenRouter key every Vellum user already has.
    OpenRouter {
        key: String,
        model: String,
        voice: String,
        /// The `speed` range the model accepts (catalog); None: it publishes none.
        speed_range: Option<[f32; 2]>,
    },
    /// ElevenLabs directly, on the user's own key.
    Eleven { key: String, voice_id: String, model: String },
}

#[derive(Clone)]
pub struct Voice {
    /// None: the Windows voice.
    pub cloud: Option<Cloud>,
    /// 0.8–1.5; whatever the platform can't do natively is time-stretched locally.
    pub speed: f32,
    /// 0.0–1.0 output gain.
    pub volume: f32,
}

static HTTP: Lazy<reqwest::Client> = Lazy::new(|| {
    reqwest::Client::builder()
        .pool_idle_timeout(Duration::from_secs(300))
        .tcp_keepalive(Duration::from_secs(30))
        .connect_timeout(Duration::from_secs(5))
        .build()
        .expect("http client")
});

/// When each voice last spoke. A library voice that hasn't been used for a while takes 4–6 s to
/// produce its first audio (measured 2026-11-26); once warm it takes about 0.2 s, and it was
/// still warm after 15 minutes idle (docs/assistant/library/warmth.txt).
static WARM: Lazy<Mutex<std::collections::HashMap<String, Instant>>> = Lazy::new(Default::default);
const WARM_FOR: Duration = Duration::from_secs(15 * 60);

fn mark_warm(voice_id: &str) {
    WARM.lock().insert(voice_id.to_string(), Instant::now());
}

/// Called when Ask goes down: opens the TLS connection, and if an ElevenLabs voice has gone
/// cold, has ElevenLabs load it while the user is still talking (a two-character request, one
/// credit). OpenRouter only gets its connection opened: nothing is spoken, so nothing is billed.
pub fn prewarm(v: Option<Voice>) {
    tokio::spawn(async move {
        match v.and_then(|v| v.cloud) {
            Some(Cloud::OpenRouter { .. }) => {
                crate::openrouter::refresh_speech_models();
                let _ = HTTP.head("https://openrouter.ai/api/v1/models").timeout(Duration::from_secs(5)).send().await;
            }
            Some(Cloud::Eleven { key, voice_id, model }) => {
                let cold = WARM.lock().get(&voice_id).map(|t| t.elapsed() > WARM_FOR).unwrap_or(true);
                if !cold {
                    let _ = HTTP.head("https://api.elevenlabs.io/v1/models").timeout(Duration::from_secs(5)).send().await;
                    return;
                }
                let url = format!("https://api.elevenlabs.io/v1/text-to-speech/{voice_id}/stream?output_format=pcm_24000");
                let body = serde_json::json!({ "text": "Hi", "model_id": model });
                if let Ok(mut r) = HTTP.post(url).header("xi-api-key", key).json(&body).timeout(Duration::from_secs(10)).send().await {
                    while let Ok(Some(_)) = r.chunk().await {}
                    mark_warm(&voice_id);
                }
            }
            // The Windows voice needs no network.
            None => {}
        }
    });
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ElevenAccount {
    pub tier: String,
    pub used: u64,
    pub limit: u64,
}

pub async fn eleven_account(key: &str) -> Result<ElevenAccount, String> {
    let r = HTTP.get("https://api.elevenlabs.io/v1/user/subscription").header("xi-api-key", key).timeout(Duration::from_secs(10)).send().await.map_err(|e| e.to_string())?;
    match r.status().as_u16() {
        200 => {}
        401 => return Err("ElevenLabs rejected your API key (401). Check it in Assistant › Voice.".into()),
        s => return Err(format!("ElevenLabs error {s}")),
    }
    let v: serde_json::Value = r.json().await.map_err(|e| e.to_string())?;
    Ok(ElevenAccount {
        tier: v["tier"].as_str().unwrap_or_default().to_string(),
        used: v["character_count"].as_u64().unwrap_or(0),
        limit: v["character_limit"].as_u64().unwrap_or(0),
    })
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    /// premade | cloned | generated | professional
    pub category: String,
}

/// The voices this ElevenLabs account can use: the default set plus anything the owner added.
/// Always asked fresh; the Assistant page shows its last copy while this runs.
pub async fn eleven_voices(key: &str) -> Result<Vec<VoiceInfo>, String> {
    let r = HTTP.get("https://api.elevenlabs.io/v2/voices?page_size=100").header("xi-api-key", key).timeout(Duration::from_secs(10)).send().await.map_err(|e| e.to_string())?;
    if !r.status().is_success() {
        return Err(format!("ElevenLabs error {}", r.status().as_u16()));
    }
    let v: serde_json::Value = r.json().await.map_err(|e| e.to_string())?;
    let mut out: Vec<VoiceInfo> = v["voices"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|x| {
            let full = x["name"].as_str().unwrap_or_default();
            // Default voices are named "River - Relaxed, Neutral, Informative".
            let (name, desc) = full.split_once(" - ").unwrap_or((full, ""));
            VoiceInfo {
                id: x["voice_id"].as_str().unwrap_or_default().to_string(),
                name: name.trim().to_string(),
                description: desc.trim().to_string(),
                category: x["category"].as_str().unwrap_or_default().to_string(),
            }
        })
        .collect();
    // Voices the owner made first, then everything else by name.
    let own = |v: &VoiceInfo| v.category == "cloned" || v.category == "generated";
    out.sort_by(|a, b| own(b).cmp(&own(a)).then(a.name.cmp(&b.name)));
    Ok(out)
}

/// Speak `text` into the player, streaming. `previous` is the text spoken just before it, which
/// ElevenLabs uses to keep the intonation continuous across sentence requests.
pub async fn speak(v: &Voice, gen: u64, text: &str, previous: &str) -> Result<(), String> {
    let text = for_speech(text);
    if text.trim().is_empty() {
        return Ok(());
    }
    match cloud(v, gen, &text, previous).await {
        None => windows_voice(gen, &text, v.speed).await,
        Some(Ok(())) => Ok(()),
        Some(Err(e)) => {
            // A bad key or an empty account shouldn't silence the assistant.
            log::warn!("{e}; using the Windows voice");
            windows_voice(gen, &text, v.speed).await
        }
    }
}

/// Speak a sample in the chosen voice with no fallback, so a voice that fails says why instead
/// of playing the Windows voice under its name. Without a cloud voice it is the Windows voice.
pub async fn speak_sample(v: &Voice, gen: u64, text: &str) -> Result<(), String> {
    match cloud(v, gen, text, "").await {
        None => windows_voice(gen, text, v.speed).await,
        Some(r) => r,
    }
}

/// The chosen cloud voice; None when there is none.
async fn cloud(v: &Voice, gen: u64, text: &str, previous: &str) -> Option<Result<(), String>> {
    Some(match v.cloud.as_ref()? {
        Cloud::Eleven { key, voice_id, model } => eleven(key, voice_id, model, v.speed, gen, text, previous).await.map_err(|e| format!("ElevenLabs failed ({e})")),
        Cloud::OpenRouter { key, model, voice, speed_range } => {
            openrouter(key, model, voice, *speed_range, v.speed, gen, text).await.map_err(|e| format!("OpenRouter voice failed ({e})"))
        }
    })
}

/// How to reach `speed` on a model that accepts `range`: the `speed` to send (None: send none,
/// the model's normal pace) and the tempo left to stretch on this PC. A speed outside the range
/// is sent as the nearest edge and the rest is stretched; a model with no range gets no speed
/// at all (some reject one), and all of it is stretched.
pub fn speed_plan(speed: f32, range: Option<[f32; 2]>) -> (Option<f32>, f32) {
    if (speed - 1.0).abs() < 0.01 {
        return (None, 1.0);
    }
    let Some([lo, hi]) = range else {
        return (None, speed);
    };
    // Rounded so the number sent is the one checked (f32 1.2 is 1.2000000476...).
    let native = ((speed.clamp(lo, hi) as f64 * 100.0).round() / 100.0) as f32;
    let native = native.clamp(lo, hi);
    let rest = speed / native;
    let rest = if (rest - 1.0).abs() < 0.01 { 1.0 } else { rest };
    if (native - 1.0).abs() < 0.01 {
        return (None, speed);
    }
    (Some(native), rest)
}

/// OpenRouter's /audio/speech: raw PCM, streamed into the player as it arrives.
async fn openrouter(key: &str, model: &str, voice: &str, range: Option<[f32; 2]>, speed: f32, gen: u64, text: &str) -> Result<(), String> {
    let (native, tempo) = speed_plan(speed, range);
    let mut body = serde_json::json!({ "model": model, "input": text, "voice": voice, "response_format": "pcm" });
    if let Some(n) = native {
        body["speed"] = serde_json::json!((n as f64 * 100.0).round() / 100.0);
    }
    let req = crate::openrouter::with_auth(HTTP.post(crate::openrouter::SPEECH_URL), key).json(&body).timeout(Duration::from_secs(30));
    let mut resp = req.send().await.map_err(|e| e.to_string())?;
    let status = resp.status().as_u16();
    if status != 200 {
        let raw = resp.text().await.unwrap_or_default();
        let parsed = serde_json::from_str::<serde_json::Value>(&raw).ok();
        let msg = parsed
            .as_ref()
            .and_then(|v| v["error"]["message"].as_str().map(str::to_string))
            .unwrap_or_else(|| raw.chars().take(200).collect());
        return Err(match status {
            401 => "OpenRouter rejected the API key (401)".into(),
            402 => {
                let meta = parsed.as_ref().map(|v| &v["error"]["metadata"]);
                let limit_source = meta.and_then(|m| m["limit_source"].as_str());
                let reason = meta.and_then(|m| m["reason"].as_str());
                if limit_source == Some("openrouter_in_flight_budget")
                    || reason == Some("in_flight_budget_exhausted")
                    || msg.to_ascii_lowercase().contains("in-flight")
                {
                    "OpenRouter in-flight budget busy (402)".into()
                } else if limit_source == Some("openrouter_key_limit") {
                    "OpenRouter API key limit reached (402)".into()
                } else {
                    "OpenRouter credit is exhausted (402)".into()
                }
            }
            _ => format!("{status}: {msg}"),
        });
    }
    let ct = resp.headers().get(reqwest::header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    let (rate, channels) = pcm_format(&ct);
    let mut decode = PcmDecoder::new(channels);
    let mut resample = (rate != RATE).then(|| Resampler::new(rate, RATE));
    let mut stretch = (tempo != 1.0).then(|| Stretcher::new(tempo as f64));
    let mut started = false;
    loop {
        let chunk = match resp.chunk().await {
            Ok(Some(c)) => c,
            Ok(None) => break,
            // Cut off part-way: keep what played rather than saying it all again in another voice.
            Err(e) if started => {
                log::warn!("OpenRouter voice stream ended early: {e}");
                break;
            }
            Err(e) => return Err(e.to_string()),
        };
        if gen != generation() {
            return Ok(()); // interrupted: stop downloading
        }
        let mut pcm = decode.push(&chunk);
        if let Some(r) = resample.as_mut() {
            pcm = r.push(&pcm);
        }
        if let Some(s) = stretch.as_mut() {
            pcm = s.push(&pcm);
        }
        started |= !pcm.is_empty();
        push(gen, &pcm);
    }
    if let Some(s) = stretch.as_mut() {
        push(gen, &s.finish());
    }
    if !started {
        return Err("no audio returned".into());
    }
    Ok(())
}

/// Sample rate and channel count from a PCM content type such as
/// `audio/pcm;rate=24000;channels=1`. Missing values mean 24 kHz mono, which every model
/// measured returned.
fn pcm_format(content_type: &str) -> (u32, usize) {
    let field = |name: &str| content_type.split(';').find_map(|p| p.trim().strip_prefix(name)?.trim().strip_prefix('=').map(|v| v.trim().to_string()));
    let rate = field("rate").and_then(|v| v.parse::<u32>().ok()).filter(|r| (8_000..=192_000).contains(r)).unwrap_or(RATE);
    let channels = field("channels").and_then(|v| v.parse::<usize>().ok()).filter(|c| (1..=8).contains(c)).unwrap_or(1);
    (rate, channels)
}

/// 16-bit little-endian PCM bytes to mono samples, across chunks that split a sample or a frame.
struct PcmDecoder {
    channels: usize,
    pending: Vec<u8>,
}

impl PcmDecoder {
    fn new(channels: usize) -> Self {
        Self { channels: channels.max(1), pending: Vec::new() }
    }

    fn push(&mut self, bytes: &[u8]) -> Vec<i16> {
        self.pending.extend_from_slice(bytes);
        let frame = 2 * self.channels;
        let whole = self.pending.len() / frame * frame;
        let out = self.pending[..whole]
            .chunks_exact(frame)
            .map(|f| {
                let sum: i32 = f.chunks_exact(2).map(|s| i16::from_le_bytes([s[0], s[1]]) as i32).sum();
                (sum / self.channels as i32) as i16
            })
            .collect();
        self.pending.drain(..whole);
        out
    }
}

/// Streaming linear resampler: keeps its fractional position and the last sample across chunks,
/// so chunk boundaries don't click.
struct Resampler {
    /// Input samples per output sample.
    step: f64,
    /// Position of the next output, measured from `last` (or the chunk's first sample).
    pos: f64,
    last: Option<f32>,
}

impl Resampler {
    fn new(from: u32, to: u32) -> Self {
        Self { step: from as f64 / to as f64, pos: 0.0, last: None }
    }

    fn push(&mut self, input: &[i16]) -> Vec<i16> {
        if input.is_empty() {
            return vec![];
        }
        let v: Vec<f32> = self.last.into_iter().chain(input.iter().map(|&s| s as f32)).collect();
        let mut out = Vec::with_capacity((input.len() as f64 / self.step) as usize + 2);
        while self.pos + 1.0 < v.len() as f64 {
            let i = self.pos as usize;
            let frac = (self.pos - i as f64) as f32;
            out.push((v[i] + (v[i + 1] - v[i]) * frac).round().clamp(-32768.0, 32767.0) as i16);
            self.pos += self.step;
        }
        self.pos -= (v.len() - 1) as f64;
        self.last = v.last().copied();
        out
    }
}

async fn eleven(key: &str, voice_id: &str, model: &str, speed: f32, gen: u64, text: &str, previous: &str) -> Result<(), String> {
    let mut body = serde_json::json!({
        "text": text,
        "model_id": model,
        // Rounded in f64: f32 1.2 serialises as 1.20000004, which ElevenLabs rejects as over 1.2.
        "voice_settings": { "speed": (speed.clamp(0.7, ELEVEN_MAX_SPEED) as f64 * 100.0).round() / 100.0 },
    });
    if !previous.is_empty() {
        body["previous_text"] = serde_json::json!(previous);
    }
    let url = format!("https://api.elevenlabs.io/v1/text-to-speech/{voice_id}/stream?output_format=pcm_24000");
    let mut resp = HTTP.post(url).header("xi-api-key", key).json(&body).timeout(Duration::from_secs(30)).send().await.map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        let status = resp.status().as_u16();
        let msg = resp.text().await.unwrap_or_default();
        return Err(format!("{status}: {}", msg.chars().take(200).collect::<String>()));
    }
    let mut carry: Option<u8> = None;
    let mut pcm: Vec<i16> = Vec::with_capacity(4096);
    // Faster than ElevenLabs allows: it speaks at its top rate and Vellum stretches the rest.
    let mut stretch = (speed > ELEVEN_MAX_SPEED + 0.01).then(|| Stretcher::new((speed / ELEVEN_MAX_SPEED) as f64));
    while let Some(chunk) = resp.chunk().await.map_err(|e| e.to_string())? {
        if gen != generation() {
            return Ok(()); // interrupted: stop downloading
        }
        pcm.clear();
        let mut bytes = chunk.iter().copied();
        if let Some(lo) = carry.take() {
            if let Some(hi) = bytes.next() {
                pcm.push(i16::from_le_bytes([lo, hi]));
            }
        }
        let rest: Vec<u8> = bytes.collect();
        let mut pairs = rest.chunks_exact(2);
        for p in &mut pairs {
            pcm.push(i16::from_le_bytes([p[0], p[1]]));
        }
        if let [odd] = pairs.remainder() {
            carry = Some(*odd);
        }
        match stretch.as_mut() {
            Some(s) => push(gen, &s.push(&pcm)),
            None => push(gen, &pcm),
        }
    }
    if let Some(s) = stretch.as_mut() {
        push(gen, &s.finish());
    }
    mark_warm(voice_id);
    Ok(())
}

/// The Windows voice (OneCore, the same voices as Narrator). No key, no network.
async fn windows_voice(gen: u64, text: &str, speed: f32) -> Result<(), String> {
    let text = text.to_string();
    let wav = tokio::task::spawn_blocking(move || synthesize_windows(&text, speed)).await.map_err(|e| e.to_string())??;
    let (rate, samples) = parse_wav(&wav).ok_or("unreadable Windows voice output")?;
    let pcm: Vec<i16> = if rate == RATE {
        samples
    } else {
        let f: Vec<f32> = samples.iter().map(|&s| s as f32).collect();
        crate::audio::resample(&f, rate, RATE).into_iter().map(|s| s.clamp(-32768.0, 32767.0) as i16).collect()
    };
    push(gen, &pcm);
    Ok(())
}

fn synthesize_windows(text: &str, speed: f32) -> Result<Vec<u8>, String> {
    use windows::core::HSTRING;
    use windows::Media::SpeechSynthesis::SpeechSynthesizer;
    use windows::Storage::Streams::DataReader;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let run = || -> windows::core::Result<Vec<u8>> {
        let synth = SpeechSynthesizer::new()?;
        synth.Options()?.SetSpeakingRate(speed.clamp(0.5, 2.0) as f64)?;
        let stream = synth.SynthesizeTextToStreamAsync(&HSTRING::from(text))?.get()?;
        let size = stream.Size()? as u32;
        let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
        reader.LoadAsync(size)?.get()?;
        let mut buf = vec![0u8; size as usize];
        reader.ReadBytes(&mut buf)?;
        Ok(buf)
    };
    run().map_err(|e| e.to_string())
}

/// (sample rate, mono i16) from a PCM WAV; stereo is mixed down.
fn parse_wav(b: &[u8]) -> Option<(u32, Vec<i16>)> {
    if b.len() < 12 || &b[0..4] != b"RIFF" || &b[8..12] != b"WAVE" {
        return None;
    }
    let (mut rate, mut channels, mut bits) = (0u32, 0u16, 0u16);
    let mut i = 12;
    while i + 8 <= b.len() {
        let id = &b[i..i + 4];
        let len = u32::from_le_bytes(b[i + 4..i + 8].try_into().ok()?) as usize;
        let body = &b[i + 8..(i + 8 + len).min(b.len())];
        if id == b"fmt " && body.len() >= 16 {
            channels = u16::from_le_bytes([body[2], body[3]]);
            rate = u32::from_le_bytes(body[4..8].try_into().ok()?);
            bits = u16::from_le_bytes([body[14], body[15]]);
        } else if id == b"data" {
            if bits != 16 || channels == 0 {
                return None;
            }
            let frames = body.chunks_exact(2 * channels as usize);
            let mono = frames
                .map(|f| {
                    let sum: i32 = f.chunks_exact(2).map(|s| i16::from_le_bytes([s[0], s[1]]) as i32).sum();
                    (sum / channels as i32) as i16
                })
                .collect();
            return Some((rate, mono));
        }
        i += 8 + len + (len & 1);
    }
    None
}

/// Text as it should be read aloud: no markdown marks, links read as their label or "a link".
pub fn for_speech(s: &str) -> String {
    static LINK: Lazy<regex::Regex> = Lazy::new(|| regex::Regex::new(r"\[([^\]]+)\]\([^)]+\)").unwrap());
    static URL: Lazy<regex::Regex> = Lazy::new(|| regex::Regex::new(r"https?://\S+").unwrap());
    static MARKS: Lazy<regex::Regex> = Lazy::new(|| regex::Regex::new(r"(?m)^\s{0,3}(#{1,6}\s+|[-*•]\s+|>\s*)|\*\*|__|`+|\*").unwrap());
    let s = LINK.replace_all(s, "$1");
    let s = URL.replace_all(&s, "a link");
    MARKS.replace_all(&s, "").to_string()
}

// ---------- sentence streaming ----------

/// Cuts a streamed answer into speakable pieces: whole sentences, or a clause once a sentence runs
/// long. The first piece may be short, so the voice starts as early as possible.
#[derive(Default)]
pub struct Sentences {
    buf: String,
    emitted: usize,
}

impl Sentences {
    pub fn push(&mut self, delta: &str) -> Vec<String> {
        self.buf.push_str(delta);
        let mut out = vec![];
        while let Some(cut) = self.cut() {
            let piece: String = self.buf.drain(..cut).collect();
            if !piece.trim().is_empty() {
                out.push(piece.trim().to_string());
                self.emitted += 1;
            }
        }
        out
    }

    pub fn finish(&mut self) -> Option<String> {
        let rest = std::mem::take(&mut self.buf);
        (!rest.trim().is_empty()).then(|| rest.trim().to_string())
    }

    fn cut(&self) -> Option<usize> {
        let min = if self.emitted == 0 { 12 } else { 20 };
        let chars: Vec<(usize, char)> = self.buf.char_indices().collect();
        for (k, &(i, c)) in chars.iter().enumerate() {
            let next = chars.get(k + 1).map(|&(_, n)| n);
            let end = i + c.len_utf8();
            if c == '\n' && end >= 2 {
                return Some(end);
            }
            // A full stop needs the next character to be sure ("3.5" or "e.g." mid-word isn't an end).
            if matches!(c, '.' | '!' | '?' | ';' | ':') && next.map(|n| n.is_whitespace()).unwrap_or(false) && end >= min {
                let word_before = self.buf[..i].rsplit(|ch: char| ch.is_whitespace()).next().unwrap_or("");
                if c == '.' && ["e.g", "i.e", "vs", "Mr", "Mrs", "Ms", "Dr", "St"].contains(&word_before) {
                    continue;
                }
                return Some(end);
            }
            if c == ',' && end >= 140 && next.map(|n| n.is_whitespace()).unwrap_or(false) {
                return Some(end);
            }
        }
        None
    }
}

/// One spoken answer: sentences go in as they are ready and play in order. Ducks other audio
/// while it talks.
pub struct Utterance {
    tx: Option<UnboundedSender<String>>,
    task: tokio::task::JoinHandle<()>,
}

impl Utterance {
    pub fn start(voice: Voice, duck: bool, on_speaking: impl Fn(bool) + Send + 'static) -> Self {
        set_volume(voice.volume);
        let gen = generation();
        let (tx, mut rx) = unbounded_channel::<String>();
        let task = tokio::spawn(async move {
            let mut previous = String::new();
            let mut began = false;
            while let Some(first) = rx.recv().await {
                if gen != generation() {
                    break;
                }
                // Sentences that arrived while the last one was being fetched go in one request:
                // fewer round trips, and better intonation across them.
                let mut text = first;
                while let Ok(more) = rx.try_recv() {
                    text.push(' ');
                    text.push_str(&more);
                }
                if !began {
                    began = true;
                    if duck {
                        tokio::task::spawn_blocking(|| crate::tools::duck(true));
                    }
                    on_speaking(true);
                }
                if let Err(e) = speak(&voice, gen, &text, &previous).await {
                    log::warn!("speech failed: {e}");
                }
                previous = text;
            }
            if began {
                drained(gen).await;
                if duck {
                    tokio::task::spawn_blocking(|| crate::tools::duck(false));
                }
                on_speaking(false);
            }
        });
        Self { tx: Some(tx), task }
    }

    pub fn say(&self, sentence: String) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(sentence);
        }
    }

    /// No more sentences; resolves when the last one has played (or was interrupted).
    pub async fn finish(mut self) {
        self.tx = None;
        let _ = (&mut self.task).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sentences_cut_early_then_whole() {
        let mut s = Sentences::default();
        let mut got = vec![];
        for d in ["It's 11 degrees", " and clear. Rising to", " 14.5 this after", "noon. Want e.g. more? ", "Done"] {
            got.extend(s.push(d));
        }
        got.extend(s.finish());
        // A short sentence waits for the next one rather than going out alone.
        assert_eq!(got, vec!["It's 11 degrees and clear.", "Rising to 14.5 this afternoon.", "Want e.g. more? Done"]);
    }

    #[test]
    fn volume_curve_puts_the_old_5_percent_at_50() {
        assert!((gain(0.5) - 0.05).abs() < 1e-6);
        assert!((gain(1.0) - MAX_GAIN).abs() < 1e-6);
        assert_eq!(gain(0.0), 0.0);
        assert_eq!(gain(2.0), MAX_GAIN, "clamped");
        for l in [0.05, 0.25, 0.5, 0.8, 1.0] {
            assert!((level_for_gain(gain(l)) - l).abs() < 1e-4, "round trip at {l}");
        }
        // The default starting gain is the default 50%.
        assert_eq!(f32::from_bits(0x3D4C_CCCD), 0.05);
    }

    #[test]
    fn speech_text_drops_markdown() {
        assert_eq!(for_speech("**Bold** and `code`, see [the docs](https://x.y) or https://a.b/c"), "Bold and code, see the docs or a link");
        assert_eq!(for_speech("- one\n- two"), "one\ntwo");
    }

    /// Times OpenRouter's speech models on one sentence (twice each: cold, then warm) and writes
    /// docs/assistant/tts-bench.txt. Spends a few cents of OpenRouter credit; plays nothing.
    /// `cargo test --lib speech::tests::openrouter_tts_bench -- --ignored --nocapture`
    #[tokio::test]
    #[ignore]
    async fn openrouter_tts_bench() {
        let key = crate::secrets::get_key().expect("an OpenRouter key in Credential Manager");
        let line = "It's eleven degrees and clear right now, rising to fourteen this afternoon.";
        let models: &[(&str, &str)] = &[
            ("microsoft/mai-voice-2.1-flash", "en-US-Harper:MAI-Voice-2.1-Flash"),
            ("microsoft/mai-voice-2.1", "en-US-Harper:MAI-Voice-2.1"),
            ("x-ai/grok-voice-tts-1.0", "eve"),
            ("google/gemini-3.8-flash-tts", "Kore"),
            ("google/gemini-3.8-flash-lite-tts", "Kore"),
            ("deepgram/aura-2", "aura-2-thalia-en"),
            ("deepgram/flux-tts", "flux-alexis-en"),
            ("hexgrad/kokoro-82m", "af_heart"),
            ("mistralai/voxtral-mini-tts-3-0", "en_paul_neutral"),
            ("elevenlabs/eleven-flash-v2.5", "sarah"),
            ("elevenlabs/eleven-v4-turbo", "sarah"),
            ("speechify/simba-3.5", "alicia"),
            ("canopylabs/orpheus-3b-0.1-ft", "tara"),
        ];
        let mut out = format!("OpenRouter /audio/speech, pcm, {} chars: \"{line}\"\nmodel | voice | run | status | first audio ms | total ms | audio s | content-type\n", line.len());
        for (model, voice) in models {
            for run in ["cold", "warm"] {
                let t0 = Instant::now();
                let body = serde_json::json!({ "model": model, "input": line, "voice": voice, "response_format": "pcm" });
                let r = HTTP
                    .post("https://openrouter.ai/api/v1/audio/speech")
                    .bearer_auth(&key)
                    .header("HTTP-Referer", "https://github.com/UnifiedOblivion/Vellum")
                    .header("X-Title", "Vellum")
                    .json(&body)
                    .timeout(Duration::from_secs(40))
                    .send()
                    .await;
                let row = match r {
                    Err(e) => format!("{model} | {voice} | {run} | error {e} | - | - | - | -"),
                    Ok(mut r) => {
                        let status = r.status().as_u16();
                        let ct = r.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
                        if status != 200 {
                            let msg: String = r.text().await.unwrap_or_default().chars().take(160).collect();
                            format!("{model} | {voice} | {run} | {status} {msg} | - | - | - | {ct}")
                        } else {
                            let (mut first, mut bytes) = (None, 0usize);
                            while let Ok(Some(c)) = r.chunk().await {
                                if !c.is_empty() && first.is_none() {
                                    first = Some(t0.elapsed().as_millis());
                                }
                                bytes += c.len();
                            }
                            let rate = ct.split(';').find_map(|p| p.trim().strip_prefix("rate=")).and_then(|v| v.parse::<f64>().ok()).unwrap_or(24_000.0);
                            format!("{model} | {voice} | {run} | 200 | {} | {} | {:.1} | {ct}", first.unwrap_or(0), t0.elapsed().as_millis(), bytes as f64 / 2.0 / rate)
                        }
                    }
                };
                println!("{row}");
                out.push_str(&row);
                out.push('\n');
            }
        }
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/assistant/tts-bench.txt");
        std::fs::write(&path, out).unwrap();
        println!("wrote {}", path.display());
    }

    /// Plays through the speakers: `cargo test --lib speech::tests::speaks -- --ignored --nocapture`.
    #[tokio::test]
    #[ignore]
    async fn speaks() {
        let openrouter = crate::secrets::get_key().map(|key| Cloud::OpenRouter {
            key,
            model: crate::settings::DEFAULT_OR_SPEECH_MODEL.into(),
            voice: crate::settings::DEFAULT_OR_VOICE.into(),
            speed_range: Some([0.5, 2.0]),
        });
        let eleven = crate::secrets::get_eleven().map(|key| Cloud::Eleven { key, voice_id: crate::settings::DEFAULT_VOICE_ID.into(), model: "eleven_v4_turbo".into() });
        for (label, cloud) in [("openrouter", openrouter), ("elevenlabs", eleven), ("windows", None)] {
            let v = Voice { cloud, speed: 1.0, volume: 0.55 };
            let gen = generation();
            let t0 = Instant::now();
            speak(&v, gen, "Testing Vellum's voice. One, two, three.", "").await.unwrap();
            println!("{label}: fetched in {} ms", t0.elapsed().as_millis());
            drained(gen).await;
            println!("played in {} ms", t0.elapsed().as_millis());
        }
    }

    /// A 200 Hz tone stretched 1.6× comes out 1.6× shorter and still at 200 Hz.
    #[test]
    fn stretch_shortens_without_changing_pitch() {
        let n = RATE as usize * 2;
        let tone: Vec<i16> = (0..n).map(|i| ((i as f64 * 2.0 * std::f64::consts::PI * 200.0 / RATE as f64).sin() * 12000.0) as i16).collect();
        let mut s = Stretcher::new(1.6);
        let mut out = vec![];
        for chunk in tone.chunks(1777) {
            out.extend(s.push(chunk));
        }
        out.extend(s.finish());
        let want = n as f64 / 1.6;
        assert!((out.len() as f64 - want).abs() < want * 0.03, "len {} want {want}", out.len());
        // Count rising zero crossings in the middle second-ish to read the pitch.
        let mid = &out[out.len() / 4..out.len() * 3 / 4];
        let rising = mid.windows(2).filter(|w| w[0] < 0 && w[1] >= 0).count();
        let hz = rising as f64 / (mid.len() as f64 / RATE as f64);
        assert!((hz - 200.0).abs() < 4.0, "pitch {hz} Hz");
        // No hard clicks: the biggest sample-to-sample jump stays near the tone's own slope.
        let jump = mid.windows(2).map(|w| (w[1] as i32 - w[0] as i32).abs()).max().unwrap();
        assert!(jump < 1000, "jump {jump}");
    }

    /// The app's slowest speed, 0.8×, stretches a 200 Hz tone 1.25× longer at the same pitch.
    #[test]
    fn stretch_lengthens_without_changing_pitch() {
        let n = RATE as usize * 2;
        let tone: Vec<i16> = (0..n).map(|i| ((i as f64 * 2.0 * std::f64::consts::PI * 200.0 / RATE as f64).sin() * 12000.0) as i16).collect();
        let mut s = Stretcher::new(0.8);
        let mut out = vec![];
        for chunk in tone.chunks(1777) {
            out.extend(s.push(chunk));
        }
        out.extend(s.finish());
        let want = n as f64 / 0.8;
        assert!((out.len() as f64 - want).abs() < want * 0.03, "len {} want {want}", out.len());
        let mid = &out[out.len() / 4..out.len() * 3 / 4];
        let rising = mid.windows(2).filter(|w| w[0] < 0 && w[1] >= 0).count();
        let hz = rising as f64 / (mid.len() as f64 / RATE as f64);
        assert!((hz - 200.0).abs() < 4.0, "pitch {hz} Hz");
        let jump = mid.windows(2).map(|w| (w[1] as i32 - w[0] as i32).abs()).max().unwrap();
        assert!(jump < 1000, "jump {jump}");
    }

    #[test]
    fn speed_goes_native_inside_the_models_range_and_stretches_the_rest() {
        let close = |(n, t): (Option<f32>, f32), want: (Option<f32>, f32)| {
            assert_eq!(n.map(|x| (x * 100.0).round()), want.0.map(|x| (x * 100.0).round()), "native of {:?}", (n, t));
            assert!((t - want.1).abs() < 1e-3, "tempo {t} want {}", want.1);
        };
        // Normal speed: never send a speed, never stretch.
        close(speed_plan(1.0, Some([0.7, 1.2])), (None, 1.0));
        close(speed_plan(1.0, None), (None, 1.0));
        // Inside the range: all native.
        close(speed_plan(1.5, Some([0.5, 2.0])), (Some(1.5), 1.0));
        close(speed_plan(0.8, Some([0.7, 1.5])), (Some(0.8), 1.0));
        // Past the edge: the edge natively, the rest here.
        close(speed_plan(1.5, Some([0.7, 1.2])), (Some(1.2), 1.25));
        close(speed_plan(0.8, Some([0.9, 1.2])), (Some(0.9), 0.8 / 0.9));
        // No published range (Deepgram, Voxtral): no speed sent, all of it stretched.
        close(speed_plan(1.3, None), (None, 1.3));
        close(speed_plan(0.8, None), (None, 0.8));
        // A range that only allows 1×: nothing to send.
        close(speed_plan(1.3, Some([1.0, 1.0])), (None, 1.3));
    }

    #[test]
    fn pcm_format_reads_the_content_type() {
        assert_eq!(pcm_format("audio/pcm;rate=24000;channels=1"), (24_000, 1));
        assert_eq!(pcm_format("audio/pcm; rate=44100; channels=2"), (44_100, 2));
        assert_eq!(pcm_format("audio/pcm"), (RATE, 1));
        assert_eq!(pcm_format("audio/pcm;rate=nonsense;channels=0"), (RATE, 1));
    }

    #[test]
    fn pcm_decoder_handles_split_samples_and_frames() {
        let samples: Vec<i16> = vec![1000, -2000, 3000, -4000, 5000, 32767, -32768];
        let bytes: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        let mut d = PcmDecoder::new(1);
        let mut out = vec![];
        for c in bytes.chunks(3) {
            out.extend(d.push(c));
        }
        assert_eq!(out, samples);
        // Stereo frames mix down, even when a frame is split across chunks.
        let mut d = PcmDecoder::new(2);
        let mut out = d.push(&[0xE8, 0x03, 0xD0]); // 1000, then half of 2000
        out.extend(d.push(&[0x07, 0x10, 0x00, 0x30, 0x00])); // 2000 | 16, 48
        assert_eq!(out, vec![1500, 32]);
    }

    #[test]
    fn resampler_streams_44k_to_24k_without_seams() {
        let from = 44_100u32;
        let n = from as usize; // one second
        let tone: Vec<i16> = (0..n).map(|i| ((i as f64 * 2.0 * std::f64::consts::PI * 300.0 / from as f64).sin() * 12000.0) as i16).collect();
        let mut r = Resampler::new(from, RATE);
        let mut out = vec![];
        for c in tone.chunks(997) {
            out.extend(r.push(c));
        }
        assert!((out.len() as i64 - RATE as i64).abs() <= 2, "len {}", out.len());
        // Each output sample matches the tone at its own time: no drift or seam at chunk edges.
        for (k, &s) in out.iter().enumerate().step_by(7) {
            let t = k as f64 / RATE as f64;
            let want = (t * 2.0 * std::f64::consts::PI * 300.0).sin() * 12000.0;
            assert!((s as f64 - want).abs() < 60.0, "sample {k}: {s} vs {want}");
        }
        // Same rate is a pass-through.
        let mut same = Resampler::new(RATE, RATE);
        let mut out = same.push(&[1, 2, 3]);
        out.extend(same.push(&[4, 5]));
        assert_eq!(out, vec![1, 2, 3, 4]);
    }

    #[test]
    fn wav_parses_and_mixes_down() {
        let mut w = Vec::new();
        w.extend(b"RIFF\0\0\0\0WAVEfmt ");
        w.extend(16u32.to_le_bytes());
        w.extend(1u16.to_le_bytes());
        w.extend(2u16.to_le_bytes());
        w.extend(22050u32.to_le_bytes());
        w.extend((22050u32 * 4).to_le_bytes());
        w.extend(4u16.to_le_bytes());
        w.extend(16u16.to_le_bytes());
        w.extend(b"data");
        w.extend(8u32.to_le_bytes());
        for s in [100i16, 300, -200, -400] {
            w.extend(s.to_le_bytes());
        }
        assert_eq!(parse_wav(&w), Some((22050, vec![200, -300])));
    }
}
