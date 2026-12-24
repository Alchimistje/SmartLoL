<script lang="ts">
  import { onMount } from "svelte";
  import type { DraftWeights, Settings } from "./types";
  import { changeSettings, getSettings, saved } from "./backend.svelte";

  // Sliders for how much each part of the pick score counts. Saved to settings;
  // the backend recomputes the suggestions right away.
  /** `inline`: always open, no toggle (settings page). */
  /** `open` / `custom`: for a toggle button placed elsewhere (`bare` hides the built-in one). */
  let { inline = false, bare = false, open = $bindable(false), custom = $bindable(false) }: {
    inline?: boolean; bare?: boolean; open?: boolean; custom?: boolean;
  } = $props();

  const DEFAULT = { comfort: 1, strength: 1, matchup: 1, synergy: 1, comp: 1 };
  const SLIDERS: { key: "comfort" | "strength" | "matchup" | "synergy" | "comp"; label: string; tip: string }[] = [
    { key: "comfort", label: "My comfort", tip: "Your games, mastery and results on the champion" },
    { key: "strength", label: "Meta strength", tip: "How strong the champion is this patch, and blind-pick risk" },
    { key: "matchup", label: "Matchups", tip: "Counters against the enemies already picked" },
    { key: "synergy", label: "Synergy", tip: "How well it pairs with your picked allies" },
    { key: "comp", label: "Team comp", tip: "Damage mix and range balance" },
  ];

  let settings = $state<Settings | null>(null);
  let timer: ReturnType<typeof setTimeout> | undefined;

  onMount(async () => {
    settings = await getSettings();
    settings.draftWeights ??= { ...DEFAULT, poolOnly: false } as DraftWeights;
  });

  const w = $derived((settings?.draftWeights ?? DEFAULT) as DraftWeights);
  // The same switch is in Settings → Champion pool: both show what is stored.
  const poolOnly = $derived(saved.settings?.draftWeights?.poolOnly ?? false);
  const changed = $derived(
    (Object.keys(DEFAULT) as (keyof typeof DEFAULT)[]).some((k) => w[k] !== DEFAULT[k]),
  );
  $effect(() => {
    custom = changed;
  });

  let error = $state("");
  const change = (f: (cur: DraftWeights) => DraftWeights) =>
    changeSettings((cur) => (cur.draftWeights = f(cur.draftWeights)))
      .then(() => (error = ""), (e) => (error = String(e)));

  function save() {
    clearTimeout(timer);
    // Only the five weights: the comfort curve and the pool switch are changed elsewhere too.
    timer = setTimeout(() => {
      const { comfort, strength, matchup, synergy, comp } = w;
      void change((cur) => ({ ...cur, comfort, strength, matchup, synergy, comp }));
    }, 150);
  }
  function set(k: keyof typeof DEFAULT, v: number) {
    if (!settings) return;
    settings.draftWeights = { ...w, [k]: v };
    save();
  }
  function reset() {
    if (!settings) return;
    settings.draftWeights = { ...w, ...DEFAULT };
    save();
  }
  const fmt = (x: number) => (x === 0 ? "off" : `${x.toFixed(x % 1 ? 2 : 0).replace(/0$/, "")}×`);
</script>

<div class="tune">
  {#if !inline && !bare}
    <button class="toggle" class:on={changed} onclick={() => (open = !open)} aria-expanded={open}>
      {open ? "Hide weights" : changed ? "Weights (custom)" : "Weights"}
    </button>
  {/if}
  {#if (open || inline) && settings}
    <div class="body" class:inline>
      {#each SLIDERS as s (s.key)}
        <label class="sl" title={s.tip}>
          <span class="lbl">{s.label}</span>
          <input
            type="range"
            min="0"
            max={s.key === "comfort" ? 3 : 2}
            step="0.25"
            value={w[s.key]}
            oninput={(e) => set(s.key, Number(e.currentTarget.value))}
          />
          <span class="v num">{fmt(w[s.key])}</span>
        </label>
      {/each}
      <label class="pool" title="Your flagged champions per lane (Settings), else 3+ games in the role or 50k+ mastery">
        <input type="checkbox" checked={poolOnly} onchange={(e) => { const on = e.currentTarget.checked; void change((cur) => ({ ...cur, poolOnly: on })); }} />
        Only champions I play
      </label>
      {#if changed}<button class="reset" onclick={reset}>Reset to measured</button>{/if}
      {#if error}<p class="err">{error}</p>{/if}
    </div>
  {/if}
</div>

<style>
  .toggle {
    background: transparent;
    border-color: transparent;
    color: var(--muted);
    padding: 2px 6px;
    font-weight: 500;
  }
  .toggle.on {
    color: var(--gold);
  }
  .body {
    margin: var(--s2) 0 var(--s3);
    padding: var(--s3);
    border: 1px solid var(--line);
    border-radius: 6px;
    display: grid;
    gap: 6px;
  }
  .body.inline {
    border: 0;
    padding: 0;
    margin: 0;
  }
  .sl {
    display: grid;
    grid-template-columns: 104px 1fr 38px;
    align-items: center;
    gap: var(--s2);
    font-size: var(--fs-sm);
  }
  .lbl {
    color: var(--muted);
  }
  input[type="range"] {
    width: 100%;
    padding: 0;
    border: 0;
    background: transparent;
    accent-color: var(--gold);
  }
  .v {
    text-align: right;
  }
  .pool {
    display: flex;
    align-items: center;
    gap: var(--s2);
    font-size: var(--fs-sm);
    margin-top: 2px;
  }
  .pool input {
    width: auto;
    accent-color: var(--gold);
  }
  .reset {
    justify-self: start;
    margin-top: 2px;
  }
</style>
