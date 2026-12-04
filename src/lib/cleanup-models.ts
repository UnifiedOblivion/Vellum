/** Cleanup models measured on Vellum's own cleanup prompts, for the picker in Settings › Models.
 *
 *  Measured 4 Dec 2026 through OpenRouter (docs/research/model-test/concise-table-2026-12-04.json):
 *  seven made-up long dictations (256 words on
 *  average), each cleaned in five styles (Standard and Polished, with and without "Restated
 *  points" and the concise tone), 35 runs a model. A second model checked each result against
 *  the points the dictation made.
 *
 *  - `ms`: median wait for the cleaned text.
 *  - `per1000`: US dollars for 1,000 cleanups of that length, at the price charged on the day.
 *  - `cut`: how much shorter the result was than what was said, over all 35 runs.
 *  - `kept`: share of the dictations' points still in the result (305 points in all).
 *
 *  Prices and speeds change; these are a guide to how the models differ, not a quote. */
export interface MeasuredModel {
  id: string;
  name: string;
  ms: number;
  per1000: number;
  cut: number;
  kept: number;
}

export const MEASURED_ON = "4 Dec 2026";
/** The model a new install starts with (settings.rs DEFAULT_CLEANUP_MODEL). */
export const DEFAULT_CLEANUP_MODEL = "z-ai/glm-5.3-flash";

export const CLEANUP_MODELS: MeasuredModel[] = [
  { id: "z-ai/glm-5.3-flash", name: "GLM 5.3 Flash", ms: 1013, per1000: 0.21, cut: 20, kept: 97 },
  { id: "deepseek/deepseek-v4.1-flash", name: "DeepSeek V4.1 Flash", ms: 1247, per1000: 0.17, cut: 19, kept: 91 },
  { id: "qwen/qwen3.8-flash", name: "Qwen 3.8 Flash", ms: 4327, per1000: 0.29, cut: 23, kept: 97 },
  { id: "anthropic/claude-haiku-5.5", name: "Claude Haiku 5.5", ms: 1496, per1000: 0.31, cut: 32, kept: 95 },
  { id: "openai/gpt-5.4-nano", name: "GPT-5.4 nano", ms: 1907, per1000: 0.57, cut: 12, kept: 96 },
  { id: "mistralai/mistral-small-2603", name: "Mistral Small 2603", ms: 1778, per1000: 0.24, cut: 23, kept: 90 },
  { id: "google/gemini-3.1-flash-lite", name: "Gemini 3.1 Flash Lite", ms: 896, per1000: 0.61, cut: 32, kept: 88 },
];
