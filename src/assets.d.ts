// Vite turns an imported image into its URL.
declare module "*.png" {
  const src: string;
  export default src;
}
declare module "*.svg" {
  const src: string;
  export default src;
}
// ...and a font file (the ink layer loads Geist itself, for its canvas).
declare module "*.woff2" {
  const src: string;
  export default src;
}
