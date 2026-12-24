<script lang="ts">
  import { untrack } from "svelte";
  import Info from "./Info.svelte";
  import RoleIcon from "./RoleIcon.svelte";
  import type { TipsResult } from "./types";
  import { draftUi, gameTips, keepPlan } from "./backend.svelte";
  import Panel from "./Panel.svelte";

  /** Changes whenever the champion / role / revealed enemies change; tips refresh after a short pause. */
  /** `keep`: remember these tips so the in-game view can show them. */
  let { trigger, title = "Game plan", keep = false }: { trigger: string; title?: string; keep?: boolean } = $props();

  let result = $state<TipsResult | null>(null);
  let loading = $state(false);
  let error = $state<string | null>(null);
  let seq = 0;

  $effect(() => {
    const t = trigger;
    if (!t) return;
    const my = ++seq;
    // Back from another screen with the same draft: these are still the right ones.
    const seen = untrack(() => draftUi.tips);
    if (seen?.for === t) {
      result = seen.result;
      loading = false;
      error = null;
      return;
    }
    const timer = setTimeout(async () => {
      loading = true;
      error = null;
      try {
        const r = await gameTips();
        if (my !== seq) return;
        result = r;
        error = r.error;
        if (r.tips.length) draftUi.tips = { for: t, result: r };
        if (keep && r.tips.length) keepPlan(r);
      } catch (e) {
        if (my === seq) error = String(e);
      } finally {
        if (my === seq) loading = false;
      }
    }, 1200);
    return () => clearTimeout(timer);
  });

  const role = (r: string) =>
    ({ TOP: "Top", JUNGLE: "Jungle", MIDDLE: "Mid", BOTTOM: "Bot", UTILITY: "Support" })[r] ?? r;
</script>

<Panel {title}>
  {#snippet aside()}
    {#if result?.champion}<span class="n">{result.champion} <RoleIcon role={result.role} size={13} /></span>{/if}
    <Info text="Claude Haiku · bundle numbers + official ability texts · no timers, no player data" />
  {/snippet}
  {#if result?.tips.length}
    <ul class="tips" class:stale={loading}>
      {#each result.tips as t, i (i)}
        <li>
          {#if t.topic}<span class="topic">{t.topic}</span>{/if}
          <span>{t.text}</span>
        </li>
      {/each}
    </ul>
  {/if}
  {#if loading}
    <div class="muted">{result?.tips.length ? "Updating for the new draft…" : "Asking Haiku…"}</div>
  {:else if error}
    <div class="muted">{error}</div>
  {/if}
</Panel>

<style>
  .tips {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: var(--s2);
  }
  .tips.stale {
    opacity: 0.55;
  }
  li {
    display: grid;
    grid-template-columns: 72px minmax(0, 1fr);
    gap: var(--s2);
    font-size: var(--fs-sm);
    line-height: 1.4;
  }
  .topic {
    color: var(--gold);
    font-weight: 600;
  }
</style>
