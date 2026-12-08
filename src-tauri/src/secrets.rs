//! API keys live in Windows Credential Manager, never in settings.json.
//! OpenRouter runs dictation and the assistant's model; ElevenLabs is the assistant's voice.

const SERVICE: &str = crate::sandbox::credential_service();
const OPENROUTER: (&str, &str) = ("openrouter", "VELLUM_OPENROUTER_KEY");
const ELEVENLABS: (&str, &str) = ("elevenlabs", "ELEVENLABS_API_KEY");
const DEEPGRAM: (&str, &str) = ("deepgram", "DEEPGRAM_API_KEY");

fn entry(user: &str) -> Option<keyring::Entry> {
    keyring::Entry::new(SERVICE, user).ok()
}

fn get((user, env): (&str, &str)) -> Option<String> {
    if let Some(k) = from_env(env) {
        return Some(k);
    }
    entry(user)?.get_password().ok().filter(|k| !k.is_empty())
}

fn from_env(env: &str) -> Option<String> {
    std::env::var(env).ok().map(|k| k.trim().to_string()).filter(|k| !k.is_empty())
}

fn set((user, _): (&str, &str), key: &str) -> anyhow::Result<()> {
    let e = entry(user).ok_or_else(|| anyhow::anyhow!("Credential Manager unavailable"))?;
    if key.trim().is_empty() {
        let _ = e.delete_credential();
    } else {
        e.set_password(key.trim())?;
    }
    Ok(())
}

fn mask(k: &str) -> String {
    let tail: String = k.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect();
    format!("{}…{}", k.chars().take(8).collect::<String>(), tail)
}

pub fn get_key() -> Option<String> {
    get(OPENROUTER)
}

pub fn set_key(key: &str) -> anyhow::Result<()> {
    set(OPENROUTER, key)
}

/// "sk-or-v1-…abcd" for display.
pub fn masked() -> Option<String> {
    get_key().map(|k| mask(&k))
}

pub fn get_eleven() -> Option<String> {
    get(ELEVENLABS)
}

pub fn set_eleven(key: &str) -> anyhow::Result<()> {
    set(ELEVENLABS, key)
}

pub fn eleven_masked() -> Option<String> {
    get_eleven().map(|k| mask(&k))
}

/// The ElevenLabs key comes from the ELEVENLABS_API_KEY environment variable, which wins over
/// the stored one and can't be removed from inside Vellum.
pub fn eleven_from_env() -> bool {
    from_env(ELEVENLABS.1).is_some()
}

pub fn get_deepgram() -> Option<String> {
    get(DEEPGRAM)
}

pub fn set_deepgram(key: &str) -> anyhow::Result<()> {
    set(DEEPGRAM, key)
}

pub fn deepgram_masked() -> Option<String> {
    get_deepgram().map(|k| mask(&k))
}

pub fn deepgram_from_env() -> bool {
    from_env(DEEPGRAM.1).is_some()
}
