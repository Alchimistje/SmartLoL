<script lang="ts">
  import RoleIcon from "./RoleIcon.svelte";
  import { onMount } from "svelte";
  import type { AlertLine, PatchAlerts } from "./types";
  import { changeSettings, getSettings, optionIcons } from "./backend.svelte";
  import ChampIcon from "./ChampIcon.svelte";
  import GameIcon from "./GameIcon.svelte";

  let { alerts }: { alerts: PatchAlerts } = $props();
  let dismissed = $state<string | null>(null);
  let loaded = $state(false);

  onMount(async () => {
    dismissed = await getSettings().then((s) => s.dismissedAlertPatch, () => null);
    loaded = true;
  });

  async function dismiss() {
    const patch = alerts.newPatch;
    // Gone right away; a failed save only means it's back after a restart.
    dismissed = patch;
    await changeSettings((cur) => (cur.dismissedAlertPatch = patch)).catch(() => {});
  }

  // One row per champion and role: its strength change plus any build changes.
  type Row = { key: string; first: AlertLine; delta: number | null; changes: AlertLine[] };
  const rows = $derived.by(() => {
    const by = new Map<string, Row>();
    for (const l of alerts.lines) {
      const key = `${l.owner}|${l.championId}|${l.role}`;
      const r = by.get(key) ?? { key, first: l, delta: null, changes: [] };
      if (l.kind.startsWith("best_")) r.changes.push(l);
      else if (l.deltaWp != null) r.delta = l.deltaWp;
      by.set(key, r);
    }
    return [...by.values()];
  });

  const KIND: Record<string, string> = {
    core1: "item 1", core2: "item 2", core3: "item 3", core_path: "core", boots: "boots", start: "start",
    spells: "spells", keystone: "keystone", runes: "keystone", skill_max: "skills", vs_comp: "vs comp",
  };
  const kindOf = (l: AlertLine) => l.kind.replace(/^best_/, "");
  // Rune pages draw as their keystone; everything else as its ids in order.
  const icons = (kind: string, option: string) =>
    kind === "runes"
      ? optionIcons("keystone", option.split("|")[0]?.split(":")[1]?.split(",")[0] ?? "")
      : optionIcons(kind, option);
  const pts = (x: number) => `${x > 0 ? "+" : x < 0 ? "−" : ""}${Math.abs(x).toFixed(1)}`;
</script>

{#snippet side(kind: string, option: string, title: string)}
  {@const srcs = kind === "skill_max" ? [] : icons(kind, option)}
  {#if srcs.length}
    <span class="ic">{#each srcs as src, i (i)}<GameIcon {src} size={22} {title} />{/each}</span>
  {:else}
    <span class="txt">{kind === "skill_max" ? option.split("").join(" › ") : option}</span>
  {/if}
{/snippet}

{#if loaded && rows.length && dismissed !== alerts.newPatch}
  <aside>
    <div class="head">
      <b>Patch {alerts.newPatch}</b>
      <span class="n">your champions since {alerts.oldPatch}</span>
      <button class="x" title="Hide until the next patch" aria-label="Dismiss" onclick={dismiss}>×</button>
    </div>
    <ul>
      {#each rows as r (r.key)}
        <li>
          <ChampIcon id={r.first.championId} size={32} title={r.first.championName} />
          <span class="who">
            <span class="name">{r.first.championName}</span>
            <span class="meta"><RoleIcon role={r.first.role} size={13} />{#if r.first.owner !== "me"}<span class="chip duo">duo</span>{/if}</span>
          </span>
          <span class="changes">
            {#each r.changes as c, i (i)}
              {@const k = kindOf(c)}
              <span class="change" title={c.text}>
                <span class="k">{KIND[k] ?? k}</span>
                <span class="old">{@render side(k, c.old, c.text)}</span>
                <span class="arrow">→</span>
                {@render side(k, c.new, c.text)}
              </span>
            {/each}
          </span>
          {#if r.delta != null}
            <span class="val" class:neg={r.delta < 0} title="Change in win-probability points since {alerts.oldPatch}">{pts(r.delta)}</span>
          {:else}
            <span></span>
          {/if}
        </li>
      {/each}
    </ul>
  </aside>
{/if}

<style>
  aside {
    border: 1px solid color-mix(in srgb, var(--gold) 45%, transparent);
    border-radius: 8px;
    padding: var(--s2) var(--s3);
    margin-bottom: var(--s3);
    background: color-mix(in srgb, var(--gold) 6%, var(--panel));
  }
  .head {
    display: flex;
    align-items: baseline;
    gap: var(--s2);
    margin-bottom: var(--s1);
  }
  .head b {
    color: var(--gold);
  }
  .x {
    margin-left: auto;
    border: none;
    background: none;
    color: var(--muted);
    font-size: var(--fs-lg);
    line-height: 1;
    padding: 0 var(--s1);
  }
  .x:hover {
    color: var(--text);
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  li {
    display: grid;
    grid-template-columns: auto minmax(5.5em, auto) minmax(0, 1fr) auto;
    gap: var(--s2);
    align-items: center;
    padding: 4px 0;
  }
  li + li {
    border-top: 1px solid var(--line);
  }
  .who {
    display: flex;
    flex-direction: column;
    line-height: 1.2;
  }
  .name {
    font-weight: 600;
    white-space: nowrap;
  }
  .meta {
    display: flex;
    align-items: center;
    gap: var(--s1);
    color: var(--muted);
  }
  .meta .chip {
    margin-left: 0;
  }
  .changes {
    display: flex;
    flex-wrap: wrap;
    gap: var(--s1) var(--s3);
    min-width: 0;
  }
  .change {
    display: inline-flex;
    align-items: center;
    gap: var(--s1);
  }
  .k {
    font-size: var(--fs-xs);
    color: var(--muted);
    margin-right: 2px;
  }
  .ic {
    display: inline-flex;
    gap: 2px;
  }
  .old {
    opacity: 0.45;
    filter: grayscale(0.7);
  }
  .arrow {
    color: var(--muted);
    font-size: var(--fs-xs);
  }
  .txt {
    font-size: var(--fs-xs);
  }
  .val {
    font-size: var(--fs-lg);
  }
</style>
