//! Head-to-head test of speech-to-text models on Vellum's own request path (`openrouter::transcribe`,
//! no hedge, so each model is timed alone). The clips are public English recordings with reference
//! transcripts, listed in a manifest (see docs/research/model-test/stt/README.md for how it was
//! made); nothing here reads the user's history or recordings. It spends OpenRouter credit (well
//! under $0.50 a run), so it is ignored by default:
//!
//!   STT_MANIFEST=<path>/manifest.json cargo test --lib stt_bench -- --ignored --nocapture
//!
//! Environment:
//!   BENCH_STT        comma-separated models, instead of `MODELS`
//!   BENCH_ROUNDS     passes over the clips (default 2), so latency has a spread
//!   BENCH_MAX_CALLS  hard stop on calls (default 800)
//!   BENCH_OUT        results file name (default stt-results)
//!   BENCH_USE_DICTIONARY=1  send the user's dictionary terms as the app does (off by default)
//!
//! Results go to docs/research/model-test/<BENCH_OUT>.json; scoring (word error rate) is done
//! afterwards from that file, so it can be re-run with another normaliser for free.

use crate::openrouter::{self as or, SttOptions};
use crate::secrets;
use serde_json::{json, Value};
use std::time::Duration;

const MODELS: &[&str] = &[
    "cohere/transcribe-2",
    "cohere/transcribe-2-nano",
    "mistralai/voxtral-mini-transcribe-3-0",
    "nvidia/nemotron-3.5-transcribe",
    "microsoft/mai-transcribe-2.5",
    "x-ai/grok-stt-2.0",
    "elevenlabs/scribe-v2",
    "google/gemini-3.5-transcribe",
];

fn num(var: &str, default: usize) -> usize {
    std::env::var(var).ok().and_then(|v| v.trim().parse().ok()).unwrap_or(default)
}

fn save(out: &Value) {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/research/model-test");
    std::fs::create_dir_all(&dir).unwrap();
    let name = std::env::var("BENCH_OUT").unwrap_or_else(|_| "stt-results".into());
    std::fs::write(dir.join(format!("{name}.json")), serde_json::to_string_pretty(out).unwrap()).unwrap();
}

#[tokio::test]
#[ignore]
async fn stt_bench() {
    let Ok(manifest_path) = std::env::var("STT_MANIFEST") else {
        println!("set STT_MANIFEST to a clip manifest");
        return;
    };
    let key = secrets::get_key().expect("OpenRouter key in the credential store");
    let clips: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(&manifest_path).unwrap()).unwrap();
    let models: Vec<String> = match std::env::var("BENCH_STT") {
        Ok(v) if !v.trim().is_empty() => v.split(',').map(|m| m.trim().to_string()).filter(|m| !m.is_empty()).collect(),
        _ => MODELS.iter().map(|m| m.to_string()).collect(),
    };
    let cap = num("BENCH_MAX_CALLS", 800);
    // By default no dictionary terms, so no private words leave the PC and no model is helped or
    // hurt by a vocabulary list unrelated to the clips. BENCH_USE_DICTIONARY=1 sends the user's
    // dictionary as the app does, to check that a model doesn't echo the list into its text.
    let keyterms: Vec<String> = if std::env::var("BENCH_USE_DICTIONARY").is_ok_and(|v| v.trim() == "1") {
        crate::settings::load().dictionary.iter().map(|d| d.term.clone()).collect()
    } else {
        vec![]
    };
    let opts = SttOptions { language: "auto", keyterms: &keyterms, zdr: false };
    let mut calls = 0usize;
    let mut rows = vec![];
    let mut out = json!({ "ranAt": chrono::Local::now().to_rfc3339(), "models": models, "manifest": manifest_path, "clips": clips });
    for round in 0..num("BENCH_ROUNDS", 2) {
        for (i, clip) in clips.iter().enumerate() {
            let wav = std::fs::read(clip["file"].as_str().unwrap()).unwrap();
            // Rotate the order so no model always goes first on a cold connection.
            for k in 0..models.len() {
                let model = models[(i + round + k) % models.len()].as_str();
                calls += 1;
                assert!(calls <= cap, "spend cap: more than {cap} calls");
                let r = or::transcribe(&key, model, &wav, &opts, Duration::from_secs(45)).await;
                let row = match r {
                    Ok(t) => {
                        println!("stt {model} {} r{round}: {} ms", clip["id"].as_str().unwrap_or(""), t.ms);
                        json!({ "model": model, "clip": clip["id"], "round": round, "text": t.text, "ms": t.ms, "cost": t.cost, "error": "" })
                    }
                    Err(e) => {
                        println!("stt {model} {} r{round}: error {e}", clip["id"].as_str().unwrap_or(""));
                        json!({ "model": model, "clip": clip["id"], "round": round, "text": "", "ms": 0, "cost": null, "error": e.to_string() })
                    }
                };
                rows.push(row);
            }
        }
        out["rows"] = json!(rows);
        save(&out);
    }
    out["calls"] = json!(calls);
    save(&out);
    println!("{calls} calls");
}
