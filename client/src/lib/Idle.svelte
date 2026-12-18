<script lang="ts">
  import type { Snapshot } from "./types";
  import Panel from "./Panel.svelte";
  import Pool from "./Pool.svelte";
  import Tips from "./Tips.svelte";

  let { snap }: { snap: Snapshot } = $props();

  // Queue tips: in the lobby/queue with a main role picked and a real bundle.
  const QUEUE_PHASES = ["Lobby", "Matchmaking", "ReadyCheck"];
  const queueTrigger = $derived.by(() => {
    if (!snap.lcuConnected || snap.bundle?.isMock !== false || !QUEUE_PHASES.includes(snap.phase)) return "";
    const role = snap.party.members.find((m) => m.isMe)?.firstPosition ?? "";
    return ["TOP", "JUNGLE", "MIDDLE", "BOTTOM", "UTILITY"].includes(role.toUpperCase()) ? `queue|${role}` : "";
  });

  const pos = (p: string) =>
    p ? p.toLowerCase().replace("utility", "support").replace("middle", "mid").replace("bottom", "bot") : "–";
</script>

{#if !snap.lcuConnected}
  <Panel title="League client">
    <p>Not connected. Start the League client; SmartLoL connects automatically.</p>
    <p class="n">Uses the official local client API (lockfile) only.</p>
  </Panel>
{:else}
  <Panel title="Account">
    {#if snap.me}
      <div class="account">
        <span class="riot">{snap.me}</span>
        <span class="chip">lvl {snap.meLevel}</span>
      </div>
    {:else}
      <div class="muted">Waiting for login…</div>
    {/if}
    <div class="n">Phase: {snap.phase || "None"}</div>
  </Panel>

  <Panel title="Party">
    {#if snap.party.members.length === 0}
      <div class="muted">No lobby yet.</div>
    {:else}
      <ul class="rows">
        <!-- By position: the client can send members before their names, so names may repeat (""). -->
        {#each snap.party.members as m, i (i)}
          <li class="row party">
            <span class="dot" class:me={m.isMe} class:duo={!m.isMe}>●</span>
            <span class="name">{m.riotId || "–"}{m.isLeader ? " ★" : ""}</span>
            <span class="n">{pos(m.firstPosition)} / {pos(m.secondPosition)}</span>
          </li>
        {/each}
      </ul>
      <div class="n foot">queue {snap.party.queueId}</div>
    {/if}
  </Panel>
{/if}

{#if queueTrigger}
  <Tips trigger={queueTrigger} title="While you queue" />
{/if}

{#if snap.pool.length}
  <Pool pool={snap.pool} />
{/if}

<Panel title="Stats bundle">
  {#if snap.bundle}
    {#if snap.bundle.isMock}
      <div>{snap.bundle.source}</div>
      <div class="n">mock data until a bundle is synced</div>
    {:else}
      <div class="tiles">
        <div class="tile"><span class="label">Patch</span><span class="value">{snap.bundle.patch}</span></div>
        <div class="tile"><span class="label">Games</span><span class="value">{(snap.bundle.games / 1000).toFixed(1)}k</span></div>
        <div class="tile"><span class="label">Profile</span><span class="value">{snap.bundle.hasProfile ? "✓" : "–"}</span></div>
      </div>
      <div class="n foot">built {new Date(snap.bundle.builtTs * 1000).toLocaleString()} · {snap.bundle.source}</div>
      {#if snap.plant?.ownCrawledTs}
        <div class="n">your games checked {Math.max(0, Math.round((Date.now() / 1000 - snap.plant.ownCrawledTs) / 60))} min ago · new games reach Review within ~1 h</div>
      {/if}
    {/if}
  {:else}
    <div class="muted">Not loaded.</div>
  {/if}
</Panel>

<style>
  .account {
    display: flex;
    align-items: center;
    margin-bottom: var(--s1);
  }
  .riot {
    font-size: var(--fs-lg);
    font-weight: 700;
    color: var(--me);
  }
  .party {
    grid-template-columns: auto minmax(0, 1fr) auto;
  }
  .dot {
    font-size: 10px;
  }
  .foot {
    word-break: break-all;
  }
</style>
