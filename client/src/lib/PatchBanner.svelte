<script lang="ts">
  import RoleIcon from "./RoleIcon.svelte";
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
      <div>
        <b>Patch {alerts.newPatch}</b>
        <div class="n">changes since {alerts.oldPatch} for champions you play</div>
      </div>
      <button title="Hide until the next patch" onclick={dismiss}>Dismiss</button>
    </div>
    <ul class="rows">
      {#each alerts.lines as l, i (i)}
        <li class="row">
          <ChampIcon id={l.championId} size={28} />
          <div>
            <div class="name">{l.championName} <span class="n"><RoleIcon role={l.role} size={13} /></span>{#if l.owner !== "me"}<span class="chip duo">duo</span>{/if}</div>
            <div class="sub" class:up={(l.deltaWp ?? 0) > 0} class:down={(l.deltaWp ?? 0) < 0}>{l.text}</div>
          </div>
          <span></span>
        </li>
      {/each}
    </ul>
  </aside>
{/if}

<style>
  aside {
    border: 1px solid var(--gold);
    border-radius: 10px;
    padding: var(--s3) var(--s4);
    margin-bottom: var(--s3);
    background: color-mix(in srgb, var(--gold) 8%, var(--panel));
  }
  .head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: var(--s2);
    margin-bottom: var(--s1);
  }
  .head b {
    color: var(--gold);
    font-size: var(--fs-lg);
  }
  .row {
    padding: 6px 0;
  }
  .sub.up {
    color: var(--good);
  }
  .sub.down {
    color: var(--enemy);
  }
</style>
