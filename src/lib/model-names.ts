import type { ModelInfo, ModelSlot, SpeechModel } from "./api";
import { CLEANUP_MODELS } from "./cleanup-models";

/** Built-in friendly names for Vellum's known defaults and common prior defaults, used immediately
 *  before any network model catalog loads (or offline). Matches Settings › Models and Assistant › Voice. */
const KNOWN_MODELS: Record<string, string> = {
  ...Object.fromEntries(CLEANUP_MODELS.map((m) => [m.id, m.name])),
  "cohere/transcribe-2": "Transcribe 2",
  "cohere/transcribe-2-nano": "Transcribe 2 Nano",
  "mistralai/voxtral-mini-transcribe-3-0": "Voxtral Mini Transcribe 3",
  "nvidia/nemotron-3.5-transcribe": "Nemotron 3.5 Transcribe",
  "openai/gpt-4o-mini-transcribe": "GPT-4o mini Transcribe",
  "openai/gpt-4o-transcribe": "GPT-4o Transcribe",
  "openai/whisper-1": "Whisper",
  "speechify/simba-3.5": "Simba 3.5",
  "openai/gpt-4o-mini-tts": "GPT-4o mini TTS",
  "microsoft/mai-voice-2.1-flash": "MAI Voice 2.1 Flash",
  "deepgram/aura-2": "Aura 2",
  "x-ai/grok-voice-tts-1.0": "Grok Voice TTS 1.0",
  "elevenlabs/eleven-flash-v2.5": "Eleven Flash v2.5",
  "mistralai/voxtral-mini-tts-3-0": "Voxtral Mini TTS 3",
  "eleven_v4_turbo": "Natural (Eleven v4 Turbo)",
  "eleven_flash_v2_5": "Fastest (Eleven Flash v2.5)",
};

export function friendlyModelName(id: string, slot: ModelSlot, sttModels: ModelInfo[] = [], speechModels: SpeechModel[] = []): string {
  const trimmed = id.trim();
  if (!trimmed) {
    return slot === "speechBackup" ? "No backup" : "None";
  }
  if (slot === "speech" || slot === "speechBackup") {
    const found = sttModels.find((m) => m.id === trimmed);
    if (found) return found.name.replace(/^[^:]+:\s*/, "");
  }
  if (slot === "voice") {
    const found = speechModels.find((m) => m.id === trimmed);
    if (found) return found.name;
  }
  return KNOWN_MODELS[trimmed] ?? trimmed;
}
