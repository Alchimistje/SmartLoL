<script lang="ts">
  import { onMount } from "svelte";
  import type { PatchAlerts } from "./types";
  import { getSettings, saveSettings } from "./backend.svelte";
  import ChampIcon from "./ChampIcon.svelte";

  let { alerts }: { alerts: PatchAlerts } = $props();
  let dismissed = $state<string | null>(null);
  let loaded = $state(false);

  onMount(async () => {
    dismissed = (await getSettings()).dismissedAlertPatch;
    loaded = true;
  });

  async function dismiss() {
    const s = await getSettings();
    const saved = await saveSettings({ ...s, dismissedAlertPatch: alerts.newPatch });
    dismissed = saved.dismissedAlertPatch;
  }

  const role = (r: string) => r.toLowerCase().replace("utility", "support").replace("middle", "mid").replace("bottom", "bot");
</script>

{#if loaded && alerts.lines.length && dismissed !== alerts.newPatch}
  <aside>
    <div class="head">
      <b>Patch {alerts.newPatch}</b>
      <span class="n">changes since {alerts.oldPatch} for champions you play</span>
      <button title="Hide until the next patch" onclick={dismiss}>Dismiss</button>
    </div>
    <ul>
      {#each alerts.lines as l, i (i)}
        <li>
          {#if l.owner !== "me"}<span class="who">duo</span>{/if}
          <ChampIcon id={l.championId} size={16} />{l.championName} {role(l.role)}
          <span class:up={(l.deltaWp ?? 0) > 0} class:down={(l.deltaWp ?? 0) < 0}>{l.text}</span>
        </li>
      {/each}
    </ul>
  </aside>
{/if}

<style>
  aside {
    border: 1px solid var(--gold);
    border-radius: 6px;
    padding: 6px 8px;
    margin-bottom: 8px;
    background: color-mix(in srgb, var(--gold) 8%, var(--panel));
  }
  .head {
    display: flex;
    align-items: baseline;
    gap: 6px;
  }
  .head b {
    color: var(--gold);
  }
  .head .n {
    flex: 1;
  }
  .head button {
    padding: 1px 6px;
    font-size: 11px;
  }
  ul {
    margin: 4px 0 0;
    padding-left: 16px;
  }
  .who {
    color: var(--duo);
    font-size: 10px;
    text-transform: uppercase;
    margin-right: 4px;
  }
  .up {
    color: var(--good);
  }
  .down {
    color: var(--enemy);
  }
</style>
