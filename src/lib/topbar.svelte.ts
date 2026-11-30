import type { Snippet } from "svelte";

/** What the open page puts in the window's top bar: its primary control(s), drawn at the right of
 *  the bar, and an optional count beside the page's name in the breadcrumb.
 *
 *  A page declares it with <PageActions> (components/PageActions.svelte) anywhere in its markup;
 *  the top bar (components/TitleBar.svelte) renders whichever page claimed it last. Each claim
 *  carries its owner, so a page that is leaving can only take down its own controls, never the
 *  ones the next page has already put up, whichever order the two run in. */
export type TopbarClaim = {
  owner: symbol;
  /** Rendered in the top bar; it keeps the page's own scope, so the page styles it. */
  actions?: Snippet;
  /** Shown as a small figure after the page's name (e.g. how many dictations are listed). */
  count?: string | number | null;
  /** The figure's accessible name ("7 dictations"). */
  countLabel?: string;
  /** A third level after the page's name, for a page with parts of its own (Settings' section):
   *  the breadcrumb then reads "System / Settings / General". */
  crumb?: string;
};

class Topbar {
  current = $state.raw<TopbarClaim | null>(null);

  claim(c: TopbarClaim) {
    this.current = c;
  }

  release(owner: symbol) {
    if (this.current?.owner === owner) this.current = null;
  }
}

export const topbar = new Topbar();
