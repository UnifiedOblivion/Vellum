<script lang="ts">
  import type { Stats } from "../lib/api";
  import ActivityPlot, { type Day } from "./ActivityPlot.svelte";
  import HourDial from "./HourDial.svelte";
  import AppBadge from "./AppBadge.svelte";

  /** Home's Activity card. Top: today's words against your usual day, then the words-a-day reeds
   *  with their 7-day average (scrub them for any day). Below: when in the day you dictate, and a
   *  short ledger (best day, usual day, days dictated, where the words go, all time). Every view
   *  is computed here from get_stats; nothing polls, the card redraws when Home refreshes after a
   *  dictation. */
  let { stats }: { stats: Stats | null } = $props();

  const MAX = 84; // twelve weeks of reeds at most
  const MIN = 14; // a new user still sees a fortnight

  const key = (d: Date) => `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
  const ready = $derived(!!stats);
  const daily = $derived(stats?.daily ?? []);

  /** The last MAX days, oldest first, with the empty days filled in. */
  const all = $derived.by(() => {
    const map = new Map(daily);
    const out: Day[] = [];
    const today = new Date();
    today.setHours(12, 0, 0, 0);
    for (let i = MAX - 1; i >= 0; i--) {
      const d = new Date(today);
      d.setDate(today.getDate() - i);
      const k = key(d);
      out.push({ key: k, date: d, words: map.get(k) ?? 0 });
    }
    return out;
  });
  // The window grows with your history, in whole weeks: a fortnight for a new user, up to twelve
  // weeks, so a first week draws a rising field instead of a spike at the edge of an empty quarter.
  const span = $derived.by(() => {
    const first = daily.reduce<string | null>((m, [k, w]) => (w > 0 && (!m || k < m) ? k : m), null);
    if (!first) return MIN;
    const [y, m, d] = first.split("-").map(Number);
    const since = Math.round((all[MAX - 1].date.getTime() - new Date(y, m - 1, d, 12).getTime()) / 86_400_000);
    return Math.min(MAX, Math.max(MIN, Math.ceil((since + 1 + 4) / 7) * 7));
  });
  const days = $derived(all.slice(MAX - span));
  /** A true 7-day average (an empty day counts as nothing said), so a quiet weekend dips. */
  const avg = $derived(
    days.map((_, i) => {
      const end = MAX - span + i;
      let s = 0;
      for (let k = Math.max(0, end - 6); k <= end; k++) s += all[k].words;
      return s / 7;
    }),
  );
  const spanLabel = $derived(span <= 21 ? `Last ${span} days` : `Last ${span / 7} weeks`);
  const hasAny = $derived(days.some((d) => d.words > 0));
  const today = $derived(all[MAX - 1].words);

  // ---------- the ledger ----------
  /** Your usual day: the mean of the days you dictated in the four weeks before today. */
  const usual = $derived.by(() => {
    const prior = all.slice(MAX - 29, MAX - 1).filter((d) => d.words > 0);
    return prior.length ? prior.reduce((a, d) => a + d.words, 0) / prior.length : 0;
  });
  const best = $derived(days.reduce<Day | null>((b, d) => (d.words > 0 && (!b || d.words > b.words) ? d : b), null));
  const active = $derived(days.filter((d) => d.words > 0).length);
  const windowWords = $derived(days.reduce((a, d) => a + d.words, 0));
  const month = $derived(all.slice(MAX - 30).reduce((a, d) => a + d.words, 0));
  const apps = $derived((stats?.apps ?? []).filter((a) => a.words > 0));
  const share = (w: number) => (month ? Math.min(100, Math.round((w / month) * 100)) : 0);

  const fmt = (v: number) => Math.round(v).toLocaleString();
  const dayName = (d: Date) =>
    key(d) === all[MAX - 1].key ? "Today" : d.toLocaleDateString(undefined, { weekday: "short", day: "numeric", month: "short" });

  const note = $derived.by(() => {
    if (!ready) return "";
    if (!hasAny) return "No dictations yet";
    if (today > 0 && usual > 0) {
      const pct = Math.round((today / usual - 1) * 100);
      if (pct >= 5) return `${pct}% above your usual ${fmt(usual)} words`;
      if (pct > -5) return "On pace with your usual day";
      return `So far today. Usual day: ${fmt(usual)} words`;
    }
    if (usual > 0) return `Usual day: ${fmt(usual)} words`;
    if (today > 0) return daily.filter(([, w]) => w > 0).length === 1 ? "Your first day of dictation" : "Your first words in four weeks";
    return `Last dictated ${best ? dayName(best.date) : "a while ago"}`;
  });

  const summary = $derived(
    !ready
      ? ""
      : !hasAny
        ? "No dictations yet."
        : `${spanLabel}: ${fmt(windowWords)} words on ${active} ${active === 1 ? "day" : "days"}.` +
          (best ? ` Best day ${dayName(best.date)}, ${fmt(best.words)} words.` : "") +
          ` Today ${fmt(today)} words.`,
  );

  // The entrance plays once, when the numbers first arrive (each time Home is shown).
  let enter = $state(false);
  $effect(() => {
    if (ready) enter = true;
  });
</script>

<section class="folio activity" aria-labelledby="activity-h" aria-describedby="activity-sum">
  <div class="folio-head">
    <h2 class="folio-title" id="activity-h">Activity</h2>
    <div class="panel-aside"><span class="span num">{spanLabel}</span></div>
  </div>
  <p class="sr" id="activity-sum">{summary}</p>

  <div class="top">
    <ActivityPlot {days} {avg} {ready} {hasAny} {note} {enter} />
  </div>

  <div class="foot">
    <HourDial hours={stats?.hours ?? []} {ready} {enter} />
    {#if ready && hasAny}
      <dl class="ledger">
        {#if best}
          <div class="lrow">
            <dt>Best day</dt>
            <dd><b class="num">{fmt(best.words)}</b><span>{dayName(best.date)}</span></dd>
          </div>
        {/if}
        {#if usual > 0}
          <div class="lrow" title="Usual day" data-tip-desc="Average words per active day over the previous four weeks.">
            <dt>Usual day</dt>
            <dd><b class="num">{fmt(usual)}</b><span>words</span></dd>
          </div>
        {/if}
        <div class="lrow">
          <dt>Days dictated</dt>
          <dd><b class="num">{active}</b><span class="num">of the last {span}</span></dd>
        </div>
        {#if apps.length}
          <div
            class="lrow"
            title="Top app"
            data-tip-desc={apps.map((a) => `${a.app} ${share(a.words)}%`).join(" · ") + " of words over the last 30 days."}
          >
            <dt>Top app</dt>
            <dd class="app"><b><AppBadge app={apps[0].app} process={apps[0].process} /></b><span class="num">{share(apps[0].words)}%</span></dd>
          </div>
        {/if}
        <div class="lrow" title="All time" data-tip-desc="{fmt(stats?.totalWords ?? 0)} words across {fmt(stats?.totalDictations ?? 0)} dictations.">
          <dt>All time</dt>
          <dd><b class="num">{fmt(stats?.totalWords ?? 0)}</b><span>words</span></dd>
        </div>
      </dl>
    {:else if ready}
      <p class="ledger-empty">
        After a few days of dictation, this shows your best day, daily average, active days, and top apps.
      </p>
    {/if}
  </div>
</section>

<style>
  .activity {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .span {
    color: var(--text-3);
    font: 500 var(--t-xs) / 1.2 var(--face-ui);
    padding-right: 6px;
  }
  .sr {
    position: absolute;
    width: 1px;
    height: 1px;
    margin: -1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  .top {
    padding: 14px 16px 12px;
  }

  /* ---------- the foot: the dial beside the ledger, under one hairline ---------- */
  .foot {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    align-items: center;
    gap: 18px;
    margin-top: auto;
    padding: 10px 16px 12px 8px;
    border-top: 1px solid var(--border-subtle);
  }
  .ledger {
    margin: 0;
  }
  .lrow {
    display: grid;
    grid-template-columns: 92px minmax(0, 1fr);
    align-items: center;
    gap: 10px;
    min-height: 30px;
  }
  .lrow + .lrow {
    border-top: 1px solid var(--border-subtle);
  }
  dt {
    color: var(--text-3);
    font: 500 var(--t-xs) / 1.2 var(--face-ui);
  }
  dd {
    display: flex;
    align-items: baseline;
    gap: 7px;
    min-width: 0;
    margin: 0;
    color: var(--text-3);
    font: 450 var(--t-xs) / 1.2 var(--face-ui);
  }
  dd b {
    flex: none;
    color: var(--text);
    font: 600 13px / 1.2 var(--face-ui);
    letter-spacing: -0.005em;
  }
  dd span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  dd.app {
    align-items: center;
  }
  dd.app b {
    display: inline-flex;
    min-width: 0;
    flex: 0 1 auto;
    overflow: hidden;
  }
  .ledger-empty {
    max-width: 34ch;
    margin: 0;
    color: var(--text-3);
    font: 450 var(--t-xs) / 1.5 var(--face-ui);
  }
</style>
