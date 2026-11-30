/** Turns the engine's level readings (one per 46.9 ms tick) into bar heights that move like a voice: quick to
 *  rise, slow to fall, and never dead flat. While the speaker pauses, a low carrier ripple keeps
 *  travelling through the bars, so a live recording never looks frozen. */
export type EnvelopeShape = {
  /** Reading that fills the bar (speech RMS sits around 0.02-0.2). */
  ceiling?: number;
  /** Exponent on the normalised reading; lower lifts quiet speech. */
  curve?: number;
  /** Share of the gap closed per reading while rising. */
  attack?: number;
  /** Share of the old height kept per reading while falling. */
  release?: number;
  /** Readings below this count as silence (room hiss stays on the carrier). */
  gate?: number;
};

export class VoiceEnvelope {
  private v = 0;
  private phase = 0;
  private s: Required<EnvelopeShape>;

  constructor(shape: EnvelopeShape = {}) {
    this.s = { ceiling: 0.18, curve: 0.5, attack: 0.65, release: 0.74, gate: 0, ...shape };
  }

  /** One reading in (RMS, 0..1), one bar height out (0..1). */
  next(rms: number): number {
    const r = rms < this.s.gate ? 0 : Math.max(0, rms);
    const target = Math.min(1, Math.pow(r / this.s.ceiling, this.s.curve));
    // Attack fast, release slowly, as a VU meter does.
    this.v = target > this.v ? this.v + (target - this.v) * this.s.attack : this.v * this.s.release + target * (1 - this.s.release);
    this.phase += 0.55;
    const carrier = 0.1 + 0.07 * (0.5 + 0.5 * Math.sin(this.phase));
    return Math.max(this.v, carrier);
  }

  reset() {
    this.v = 0;
    this.phase = 0;
  }
}

/** A row of bars at rest. With the defaults it is the live carrier, frozen; a larger `amp` and
 *  slower `freq` draw a calm voice silhouette for surfaces that wait in plain view. */
export const restingBars = (n: number, lo = 0.1, amp = 0.07, freq = 0.55) =>
  Array.from({ length: n }, (_, i) => {
    const swell = Math.sin((i / (n - 1)) * Math.PI); // taller in the middle, tapering to the ends
    return lo + amp * swell * (0.55 + 0.45 * Math.sin(i * freq) * Math.sin(i * freq * 0.37 + 1.3));
  });
