<script lang="ts">
  import type { Snapshot } from "./types";
  import Panel from "./Panel.svelte";
  import Pool from "./Pool.svelte";

  let { snap }: { snap: Snapshot } = $props();

  const pos = (p: string) => (p ? p.toLowerCase() : "-");
</script>

{#if !snap.lcuConnected}
  <Panel title="League client">
    <p>Not connected. Start the League client; SmartLoL connects automatically.</p>
    <p class="muted">Uses the official local client API (lockfile) only.</p>
  </Panel>
{:else}
  <Panel title="Account">
    {#if snap.me}
      <div class="me">{snap.me} <span class="n">lvl {snap.meLevel}</span></div>
    {:else}
      <div class="muted">Waiting for login…</div>
    {/if}
    <div class="muted">Phase: {snap.phase || "None"}</div>
  </Panel>

  <Panel title="Party">
    {#if snap.party.members.length === 0}
      <div class="muted">No lobby yet.</div>
    {:else}
      <ul>
        {#each snap.party.members as m (m.riotId)}
          <li class:me={m.isMe} class:duo={!m.isMe}>
            {m.riotId}{m.isLeader ? " ★" : ""}
            <span class="n">{pos(m.firstPosition)} / {pos(m.secondPosition)}</span>
          </li>
        {/each}
      </ul>
      <div class="n">queue {snap.party.queueId}</div>
    {/if}
  </Panel>
{/if}

{#if snap.pool.length}
  <Pool pool={snap.pool} />
{/if}

<Panel title="Stats bundle">
  {#if snap.bundle}
    <div>{snap.bundle.source}</div>
    {#if snap.bundle.isMock}
      <div class="n">mock data until a bundle is synced</div>
    {:else}
      <div class="n">
        {snap.bundle.games} games · built {new Date(snap.bundle.builtTs * 1000).toLocaleString()} ·
        {snap.bundle.hasProfile ? "profile loaded" : "no profile yet"}
      </div>
    {/if}
  {:else}
    <div class="muted">Not loaded.</div>
  {/if}
</Panel>

<style>
  ul {
    list-style: none;
    margin: 0 0 4px;
    padding: 0;
  }
  li {
    padding: 2px 0;
  }
</style>
