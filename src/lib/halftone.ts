/** A clip made of level and upright steps, for showing part of a sheet of halftone dots: column
 *  `c` runs from `x0 + c * pitch` to the next column, and from `tops[c]` down to `bottoms[c]`
 *  (equal for a column that shows nothing). One sheet of fixed dots under one of these costs one
 *  gradient however many columns it has; an element a column, each with gradients of its own,
 *  cost Blink's style heap several megabytes on Home.
 *
 *  Neighbours at the same height share one step, so a smooth outline is a short path (the browser
 *  keeps several copies of it: the style's, the painter's, the attribute's text).
 *
 *  The element that takes one of these must set `transition: none`. Easing between two of them
 *  builds an object for every number on every frame, and Reduced motion's global 1ms transition
 *  would start that on any change. */
export function stepClip(x0: number, pitch: number, tops: number[], bottoms: number[]): string {
  const n = tops.length;
  if (!n) return "none";
  let d = `M${x0} ${tops[0]}`;
  for (let c = 1; c < n; c++) if (tops[c] !== tops[c - 1]) d += `H${x0 + c * pitch}V${tops[c]}`;
  d += `H${x0 + n * pitch}V${bottoms[n - 1]}`;
  for (let c = n - 1; c > 0; c--) if (bottoms[c - 1] !== bottoms[c]) d += `H${x0 + c * pitch}V${bottoms[c - 1]}`;
  return `path("${d}H${x0}Z")`;
}
