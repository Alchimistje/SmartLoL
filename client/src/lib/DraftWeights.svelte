<script lang="ts">
  import { onMount } from "svelte";
  import type { DraftWeights, Settings } from "./types";
  import { getSettings, saveSettings } from "./backend.svelte";

  // Sliders for how much each part of the pick score counts. Saved to settings;
  // the backend recomputes the suggestions right away.
  const DEFAULT: DraftWeights = { comfort: 1, strength: 1, matchup: 1, synergy: 1, comp: 1, poolOnly: false };
  const SLIDERS: { key: Exclude<keyof DraftWeights, "poolOnly">; label: string; tip: string }[] = [
    { key: "comfort", label: "My comfort", tip: "Your games, mastery and results on the champion" },
    { key: "strength", label: "Meta strength", tip: "How strong the champion is this patch, and blind-pick risk" },
    { key: "matchup", label: "Matchups", tip: "Counters against the enemies already picked" },
    { key: "synergy", label: "Synergy", tip: "How well it pairs with your picked allies" },
    { key: "comp", label: "Team comp", tip: "Damage mix, frontline and range balance" },
  ];

  let settings = $state<Settings | null>(null);
  let open = $state(false);
  let timer: ReturnType<typeof setTimeout> | undefined;

  onMount(async () => {
    settings = await getSettings();
    settings.draftWeights ??= { ...DEFAULT };
  });

  const w = $derived(settings?.draftWeights ?? DEFAULT);
  const changed = $derived(
    (Object.keys(DEFAULT) as (keyof DraftWeights)[]).some((k) => w[k] !== DEFAULT[k]),
  );

  function save() {
    clearTimeout(timer);
    timer = setTimeout(async () => {
      if (settings) settings = await saveSettings($state.snapshot(settings));
    }, 150);
  }
  function set(k: keyof DraftWeights, v: number | boolean) {
    if (!settings) return;
    settings.draftWeights = { ...w, [k]: v };
    save();
  }
  function reset() {
    if (!settings) return;
    settings.draftWeights = { ...DEFAULT };
    save();
  }
  const fmt = (x: number) => (x === 0 ? "off" : `${x.toFixed(x % 1 ? 2 : 0).replace(/0$/, "")}×`);
</script>

<div class="tune">
  <button class="toggle" class:on={changed} onclick={() => (open = !open)} aria-expanded={open}>
    {open ? "Hide weights" : changed ? "Weights (custom)" : "Weights"}
  </button>
  {#if open && settings}
    <div class="body">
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
      <label class="pool" title="3+ games in the role, or 50k+ mastery">
        <input type="checkbox" checked={w.poolOnly} onchange={(e) => set("poolOnly", e.currentTarget.checked)} />
        Only champions I play
      </label>
      {#if changed}<button class="reset" onclick={reset}>Reset to measured</button>{/if}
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
