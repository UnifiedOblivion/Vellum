<script lang="ts" module>
  const MODS = new Set(["Ctrl", "Win", "Alt", "Shift"]);
  /** Tone names for each shortcut setting, so a chord carries its action's colour. */
  export const TONE = {
    dictateHotkey: "dictate",
    handsFreeHotkey: "handsfree",
    commandHotkey: "edit",
    askHotkey: "ask",
    pasteLastHotkey: "paste",
  } as const;
  export type Tone = (typeof TONE)[keyof typeof TONE];
</script>

<script lang="ts">
  let {
    keys,
    size = "md",
    tone,
    down = [],
    plus = false,
  }: {
    keys: string[];
    size?: "sm" | "md" | "lg";
    tone?: Tone;
    /** Keys drawn pressed (held right now). */
    down?: string[];
    /** Put a "+" between keys. */
    plus?: boolean;
  } = $props();
</script>

<span class="keys" class:sm={size === "sm"} class:lg={size === "lg"} data-tone={tone} aria-label={keys.join(" + ")} role="img">
  {#each keys as k, i (k + i)}
    {#if plus && i > 0}<span class="plus" aria-hidden="true">+</span>{/if}
    <kbd class="key" class:mod={MODS.has(k)} class:char={k.length === 1} class:down={down.includes(k)} aria-hidden="true">
      {#if k === "Win"}
        <svg viewBox="0 0 12 12" fill="currentColor" aria-hidden="true"
          ><rect x="0.5" y="0.5" width="4.8" height="4.8" rx="0.6" /><rect x="6.7" y="0.5" width="4.8" height="4.8" rx="0.6" /><rect
            x="0.5"
            y="6.7"
            width="4.8"
            height="4.8"
            rx="0.6"
          /><rect x="6.7" y="6.7" width="4.8" height="4.8" rx="0.6" /></svg
        >
        {#if size !== "sm"}<span>Win</span>{/if}
      {:else}{k}{/if}
    </kbd>
  {/each}
</span>
