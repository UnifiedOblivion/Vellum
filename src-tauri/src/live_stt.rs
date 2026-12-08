//! Word-by-word live dictation preview while the user is still speaking.
//!
//! Two engines, zero extra processes and zero new crate dependencies:
//! - Optional Deepgram Nova-3 WebSocket (`wss://api.deepgram.com/v1/listen`) when the user saves
//!   their own Deepgram API key in Settings › Account (sub-200 ms studio-grade interim streaming).
//! - Built-in Windows 11 WinRT `SpeechRecognizer` continuous dictation session (`$0`, local,
//!   word-by-word hypotheses while speaking) when no Deepgram key is configured.
//!
//! Both engines drive only the live preview while holding the shortcut. On release, Vellum still
//! transcribes the complete recording through OpenRouter STT + cleanup so final pasted text never
//! loses accuracy or picks up mid-sentence pause breaks.

use crate::audio::Audio;
use base64::Engine;
use parking_lot::Mutex;
use rustls::pki_types::ServerName;
use rustls::{ClientConfig, RootCertStore};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Once};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;

static RUSTLS_INIT: Once = Once::new();

fn ensure_rustls_provider() {
    RUSTLS_INIT.call_once(|| {
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}

/// Active live preview stream; dropping or calling `stop()` tears it down immediately.
pub struct LiveSession {
    stop: Arc<AtomicBool>,
    task: Option<tokio::task::JoinHandle<()>>,
}

impl LiveSession {
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(t) = self.task.take() {
            t.abort();
        }
    }
}

impl Drop for LiveSession {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Start a live word-by-word preview stream for the active recording.
/// Uses Deepgram WebSocket if `deepgram_key` is present, otherwise Windows native speech.
pub fn start(
    audio: Audio,
    language: String,
    keyterms: Vec<String>,
    deepgram_key: Option<String>,
    on_text: impl Fn(String) + Send + Sync + 'static,
) -> LiveSession {
    let stop = Arc::new(AtomicBool::new(false));
    let on_text: Arc<dyn Fn(String) + Send + Sync> = Arc::new(on_text);
    let stop_c = stop.clone();

    let task = if let Some(key) = deepgram_key.filter(|k| !k.trim().is_empty()) {
        tokio::spawn(async move {
            if let Err(e) = run_deepgram(audio, key, language.clone(), keyterms, stop_c.clone(), on_text.clone()).await {
                if !stop_c.load(Ordering::Acquire) {
                    log::warn!("Deepgram live preview ended ({e}); falling back to Windows speech");
                    spawn_windows_speech(language, stop_c, on_text);
                }
            }
        })
    } else {
        spawn_windows_speech(language, stop_c, on_text);
        tokio::spawn(async {})
    };

    LiveSession { stop, task: Some(task) }
}

/// Strip trailing pause periods/commas while the speaker is still talking so pausing mid-sentence
/// does not insert a premature period in the live preview.
fn strip_pause_end(s: &str) -> &str {
    s.trim().trim_end_matches(|c| matches!(c, '.' | ',' | ';' | ' '))
}

/// Lowercase the leading character of a continuation phrase unless it is a pronoun ("I", "I'm"...)
/// or an acronym ("API", "SQL", "HTTP").
fn lowercase_continuation(s: &str) -> String {
    let s = s.trim();
    if s.is_empty() {
        return String::new();
    }
    let first_word = s.split_whitespace().next().unwrap_or("");
    let letters: String = first_word.chars().filter(|c| c.is_alphabetic()).collect();
    if letters == "I" || first_word.starts_with("I'") || first_word.starts_with("I\u{2019}") {
        return s.to_string();
    }
    if letters.len() >= 2 && letters.chars().all(|c| c.is_uppercase()) {
        return s.to_string();
    }
    let mut chars = s.chars();
    match chars.next() {
        Some(c) if c.is_uppercase() => {
            let mut out = String::with_capacity(s.len());
            for lc in c.to_lowercase() {
                out.push(lc);
            }
            out.push_str(chars.as_str());
            out
        }
        _ => s.to_string(),
    }
}

/// Join finalized speech phrases and an active interim hypothesis into one continuous live sentence
/// without inserting mid-sentence periods when the speaker pauses briefly.
pub fn join_live_phrases(committed: &[String], interim: &str) -> String {
    let mut parts: Vec<String> = Vec::with_capacity(committed.len() + 1);
    for (idx, raw) in committed.iter().enumerate() {
        let cleaned = strip_pause_end(raw);
        if cleaned.is_empty() {
            continue;
        }
        if parts.is_empty() && idx == 0 {
            parts.push(cleaned.to_string());
        } else if parts.is_empty() {
            parts.push(cleaned.to_string());
        } else {
            let prev_ends_strong = parts.last().is_some_and(|p| p.ends_with('?') || p.ends_with('!'));
            if prev_ends_strong {
                parts.push(cleaned.to_string());
            } else {
                parts.push(lowercase_continuation(cleaned));
            }
        }
    }
    let interim_clean = strip_pause_end(interim);
    if !interim_clean.is_empty() {
        if parts.is_empty() {
            parts.push(interim_clean.to_string());
        } else {
            let prev_ends_strong = parts.last().is_some_and(|p| p.ends_with('?') || p.ends_with('!'));
            if prev_ends_strong {
                parts.push(interim_clean.to_string());
            } else {
                parts.push(lowercase_continuation(interim_clean));
            }
        }
    }
    parts.join(" ")
}

// ---------------------------------------------------------------------------------------------
// Windows 11 native WinRT SpeechRecognizer (free, local, word-by-word hypotheses)
// ---------------------------------------------------------------------------------------------

fn spawn_windows_speech(language: String, stop: Arc<AtomicBool>, on_text: Arc<dyn Fn(String) + Send + Sync>) {
    let _ = std::thread::Builder::new().name("vellum-live-speech".into()).spawn(move || {
        if let Err(e) = run_windows_speech(&language, &stop, on_text) {
            if !stop.load(Ordering::Acquire) {
                log::info!("Windows live speech preview skipped: {e}");
            }
        }
    });
}

fn run_windows_speech(language: &str, stop: &Arc<AtomicBool>, on_text: Arc<dyn Fn(String) + Send + Sync>) -> windows::core::Result<()> {
    use windows::Foundation::TypedEventHandler;
    use windows::Globalization::Language;
    use windows::Media::SpeechRecognition::{
        SpeechContinuousRecognitionResultGeneratedEventArgs, SpeechContinuousRecognitionSession,
        SpeechRecognitionHypothesisGeneratedEventArgs, SpeechRecognizer,
    };
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    struct ComGuard;
    impl Drop for ComGuard {
        fn drop(&mut self) {
            unsafe { CoUninitialize() };
        }
    }
    let _com = ComGuard;

    if stop.load(Ordering::Acquire) {
        return Ok(());
    }

    let recognizer = if language != "auto" && !language.trim().is_empty() {
        Language::CreateLanguage(&windows::core::HSTRING::from(language))
            .ok()
            .and_then(|lang| SpeechRecognizer::Create(&lang).ok())
            .map(Ok)
            .unwrap_or_else(SpeechRecognizer::new)?
    } else {
        SpeechRecognizer::new()?
    };

    // Compile the built-in dictation grammar (fast, local). Fails with 0x80045509 if Windows
    // Speech privacy is disabled, which we handle gracefully without disrupting dictation.
    let compiled = recognizer.CompileConstraintsAsync()?.get()?;
    if compiled.Status()?.0 != 0 {
        return Ok(());
    }
    if stop.load(Ordering::Acquire) {
        let _ = recognizer.Close();
        return Ok(());
    }

    let committed = Arc::new(Mutex::new(Vec::<String>::new()));

    // Word-by-word live hypotheses (~150–250 ms while talking).
    let hyp_committed = committed.clone();
    let hyp_stop = stop.clone();
    let hyp_cb = on_text.clone();
    let hyp_token = recognizer.HypothesisGenerated(&TypedEventHandler::<SpeechRecognizer, SpeechRecognitionHypothesisGeneratedEventArgs>::new(
        move |_sender, args| {
            if hyp_stop.load(Ordering::Acquire) {
                return Ok(());
            }
            if let Some(args) = args {
                if let Ok(h) = args.Hypothesis() {
                    if let Ok(text) = h.Text() {
                        let interim = text.to_string_lossy();
                        let joined = {
                            let c = hyp_committed.lock();
                            join_live_phrases(&c, &interim)
                        };
                        if !joined.is_empty() {
                            hyp_cb(joined);
                        }
                    }
                }
            }
            Ok(())
        },
    ))?;

    let session = recognizer.ContinuousRecognitionSession()?;
    let res_committed = committed.clone();
    let res_stop = stop.clone();
    let res_cb = on_text;
    let res_token = session.ResultGenerated(&TypedEventHandler::<
        SpeechContinuousRecognitionSession,
        SpeechContinuousRecognitionResultGeneratedEventArgs,
    >::new(move |_sender, args| {
        if res_stop.load(Ordering::Acquire) {
            return Ok(());
        }
        if let Some(args) = args {
            if let Ok(res) = args.Result() {
                if let Ok(text) = res.Text() {
                    let phrase = text.to_string_lossy();
                    if !phrase.trim().is_empty() {
                        let joined = {
                            let mut c = res_committed.lock();
                            c.push(phrase);
                            join_live_phrases(&c, "")
                        };
                        if !joined.is_empty() {
                            res_cb(joined);
                        }
                    }
                }
            }
        }
        Ok(())
    }))?;

    session.StartAsync()?.get()?;

    while !stop.load(Ordering::Acquire) {
        std::thread::sleep(Duration::from_millis(40));
    }

    let _ = session.CancelAsync().and_then(|op| op.get());
    let _ = session.RemoveResultGenerated(res_token);
    let _ = recognizer.RemoveHypothesisGenerated(hyp_token);
    let _ = recognizer.Close();
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Deepgram Nova-3 real-time WebSocket streaming (BYOK, zero extra crate dependencies)
// ---------------------------------------------------------------------------------------------

fn encode_ws_frame(opcode: u8, payload: &[u8], mask_key: [u8; 4]) -> Vec<u8> {
    let mut frame = Vec::with_capacity(payload.len() + 14);
    frame.push(0x80 | (opcode & 0x0f));
    let len = payload.len();
    if len < 126 {
        frame.push(0x80 | (len as u8));
    } else if len <= 65535 {
        frame.push(0x80 | 126);
        frame.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        frame.push(0x80 | 127);
        frame.extend_from_slice(&(len as u64).to_be_bytes());
    }
    frame.extend_from_slice(&mask_key);
    for (i, &b) in payload.iter().enumerate() {
        frame.push(b ^ mask_key[i & 3]);
    }
    frame
}

async fn read_ws_frame<R: AsyncRead + Unpin>(r: &mut R) -> Result<(u8, Vec<u8>), String> {
    let mut hdr = [0u8; 2];
    r.read_exact(&mut hdr).await.map_err(|e| e.to_string())?;
    let opcode = hdr[0] & 0x0f;
    let masked = (hdr[1] & 0x80) != 0;
    let mut len = (hdr[1] & 0x7f) as u64;
    if len == 126 {
        let mut b = [0u8; 2];
        r.read_exact(&mut b).await.map_err(|e| e.to_string())?;
        len = u16::from_be_bytes(b) as u64;
    } else if len == 127 {
        let mut b = [0u8; 8];
        r.read_exact(&mut b).await.map_err(|e| e.to_string())?;
        len = u64::from_be_bytes(b);
    }
    if len > 2 * 1024 * 1024 {
        return Err("WebSocket frame too large".into());
    }
    let mask = if masked {
        let mut m = [0u8; 4];
        r.read_exact(&mut m).await.map_err(|e| e.to_string())?;
        Some(m)
    } else {
        None
    };
    let mut payload = vec![0u8; len as usize];
    if len > 0 {
        r.read_exact(&mut payload).await.map_err(|e| e.to_string())?;
    }
    if let Some(m) = mask {
        for (i, b) in payload.iter_mut().enumerate() {
            *b ^= m[i & 3];
        }
    }
    Ok((opcode, payload))
}

fn pseudo_mask(seq: u64) -> [u8; 4] {
    let v = (seq.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407) >> 32) as u32;
    v.to_le_bytes()
}

fn url_encode_query(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

async fn run_deepgram(
    audio: Audio,
    key: String,
    language: String,
    keyterms: Vec<String>,
    stop: Arc<AtomicBool>,
    on_text: Arc<dyn Fn(String) + Send + Sync>,
) -> Result<(), String> {
    ensure_rustls_provider();
    let mut roots = RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let cfg = ClientConfig::builder().with_root_certificates(roots).with_no_client_auth();
    let connector = TlsConnector::from(Arc::new(cfg));

    let tcp = tokio::time::timeout(Duration::from_secs(5), TcpStream::connect(("api.deepgram.com", 443)))
        .await
        .map_err(|_| "Deepgram connect timed out".to_string())?
        .map_err(|e| format!("Deepgram TCP connect failed: {e}"))?;
    let _ = tcp.set_nodelay(true);
    let server = ServerName::try_from("api.deepgram.com").map_err(|e| e.to_string())?;
    let mut tls = tokio::time::timeout(Duration::from_secs(5), connector.connect(server, tcp))
        .await
        .map_err(|_| "Deepgram TLS timed out".to_string())?
        .map_err(|e| format!("Deepgram TLS failed: {e}"))?;

    let mut path = String::from(
        "/v1/listen?model=nova-3&encoding=linear16&sample_rate=16000&channels=1&interim_results=true&smart_format=true&punctuate=true&endpointing=false",
    );
    if language != "auto" && !language.trim().is_empty() {
        path.push_str("&language=");
        path.push_str(&url_encode_query(language.trim()));
    } else {
        path.push_str("&language=multi");
    }
    for term in keyterms.iter().take(25) {
        let t = term.trim();
        if !t.is_empty() && t.len() <= 40 {
            path.push_str("&keyterm=");
            path.push_str(&url_encode_query(t));
        }
    }

    let nonce_raw = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(42);
    let ws_key = base64::engine::general_purpose::STANDARD.encode(nonce_raw.to_le_bytes());
    let req = format!(
        "GET {path} HTTP/1.1\r\n\
         Host: api.deepgram.com\r\n\
         Upgrade: websocket\r\n\
         Connection: Upgrade\r\n\
         Sec-WebSocket-Key: {ws_key}\r\n\
         Sec-WebSocket-Version: 13\r\n\
         Authorization: Token {}\r\n\r\n",
        key.trim()
    );
    tls.write_all(req.as_bytes()).await.map_err(|e| e.to_string())?;
    tls.flush().await.map_err(|e| e.to_string())?;

    // Read HTTP 101 Switching Protocols response headers.
    let mut resp = Vec::with_capacity(512);
    let mut byte = [0u8; 1];
    while resp.len() < 8192 {
        tls.read_exact(&mut byte).await.map_err(|e| e.to_string())?;
        resp.push(byte[0]);
        if resp.ends_with(b"\r\n\r\n") {
            break;
        }
    }
    let status_line = String::from_utf8_lossy(&resp).lines().next().unwrap_or("").to_string();
    if !status_line.contains("101") {
        return Err(format!("Deepgram rejected handshake: {status_line}"));
    }

    let (mut reader, mut writer) = tokio::io::split(tls);
    let stop_r = stop.clone();
    let committed = Arc::new(Mutex::new(Vec::<String>::new()));
    let committed_r = committed.clone();

    let read_task = tokio::spawn(async move {
        while !stop_r.load(Ordering::Acquire) {
            let Ok((opcode, payload)) = read_ws_frame(&mut reader).await else { break };
            if opcode == 0x8 {
                break;
            }
            if opcode != 0x1 {
                continue;
            }
            let Ok(v) = serde_json::from_slice::<serde_json::Value>(&payload) else { continue };
            if v["type"].as_str() != Some("Results") {
                continue;
            }
            let transcript = v["channel"]["alternatives"][0]["transcript"].as_str().unwrap_or("").trim();
            let is_final = v["is_final"].as_bool().unwrap_or(false);
            if transcript.is_empty() {
                continue;
            }
            let joined = {
                let mut c = committed_r.lock();
                if is_final {
                    c.push(transcript.to_string());
                    join_live_phrases(&c, "")
                } else {
                    join_live_phrases(&c, transcript)
                }
            };
            if !joined.is_empty() {
                on_text(joined);
            }
        }
    });

    // Stream newly captured 16 kHz PCM frames every ~80 ms.
    let mut cursor: usize = 0;
    let mut seq: u64 = 1;
    let mut interval = tokio::time::interval(Duration::from_millis(80));
    while !stop.load(Ordering::Acquire) {
        interval.tick().await;
        let len = audio.len16();
        if len > cursor {
            let pcm = audio.segment16(cursor, len);
            cursor = len;
            if !pcm.is_empty() {
                let mut bytes = Vec::with_capacity(pcm.len() * 2);
                for s in pcm {
                    bytes.extend_from_slice(&s.to_le_bytes());
                }
                let frame = encode_ws_frame(0x2, &bytes, pseudo_mask(seq));
                seq += 1;
                if writer.write_all(&frame).await.is_err() {
                    break;
                }
            }
        }
    }

    // Politely close stream.
    let close_msg = encode_ws_frame(0x1, br#"{"type":"CloseStream"}"#, pseudo_mask(seq));
    let _ = writer.write_all(&close_msg).await;
    let close_frame = encode_ws_frame(0x8, &[], pseudo_mask(seq + 1));
    let _ = writer.write_all(&close_frame).await;
    let _ = writer.flush().await;
    read_task.abort();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_phrases_continue_across_pauses_without_mid_sentence_periods() {
        let committed = vec!["I wanted to go.".to_string(), "To the store today.".to_string()];
        assert_eq!(join_live_phrases(&committed, "Before noon."), "I wanted to go to the store today before noon");
    }

    #[test]
    fn live_phrases_keep_pronoun_i_and_acronyms_capitalized() {
        let committed = vec!["First let's check.".to_string(), "I think API keys work.".to_string()];
        assert_eq!(join_live_phrases(&committed, "SQL is ready"), "First let's check I think API keys work SQL is ready");
    }

    #[test]
    fn live_phrases_preserve_capitalization_after_question_mark() {
        let committed = vec!["Are we ready?".to_string()];
        assert_eq!(join_live_phrases(&committed, "Yes let's ship."), "Are we ready? Yes let's ship");
    }

    #[tokio::test]
    async fn ws_frame_round_trips_small_and_medium_payloads() {
        for len in [0usize, 12, 125, 126, 2048] {
            let data: Vec<u8> = (0..len).map(|i| (i % 251) as u8).collect();
            let encoded = encode_ws_frame(0x2, &data, [0x12, 0x34, 0x56, 0x78]);
            let mut cursor = std::io::Cursor::new(encoded);
            let (op, decoded) = read_ws_frame(&mut cursor).await.unwrap();
            assert_eq!(op, 0x2);
            assert_eq!(decoded, data);
        }
    }
}
