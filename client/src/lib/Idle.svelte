<script lang="ts">
  import { isOlder } from "./patch";
  import type { Snapshot } from "./types";
  import Panel from "./Panel.svelte";
  import Pool from "./Pool.svelte";
  import SessionNote from "./SessionNote.svelte";
  import Tips from "./Tips.svelte";
  import RoleIcon from "./RoleIcon.svelte";
  import { clock } from "./clock.svelte";

  let { snap }: { snap: Snapshot } = $props();

  // Queue tips: in the lobby/queue with a main role picked and a real bundle.
  const QUEUE_PHASES = ["Lobby", "Matchmaking", "ReadyCheck"];
  const queueTrigger = $derived.by(() => {
    if (!snap.lcuConnected || snap.bundle?.isMock !== false || !QUEUE_PHASES.includes(snap.phase)) return "";
    const role = snap.party.members.find((m) => m.isMe)?.firstPosition ?? "";
    return ["TOP", "JUNGLE", "MIDDLE", "BOTTOM", "UTILITY"].includes(role.toUpperCase()) ? `queue|${role}` : "";
  });

  const QUEUE: Record<number, string> = { 420: "Solo/Duo", 440: "Flex", 400: "Normal Draft", 430: "Blind", 450: "ARAM", 490: "Quickplay", 700: "Clash" };
  const PHASE: Record<string, string> = { Lobby: "In lobby", Matchmaking: "In queue", ReadyCheck: "Match found", None: "Idle" };
  // The lobby lists me first, then the rest; without a lobby, still show my account.
  const members = $derived(
    snap.party.members.length
      ? [...snap.party.members].sort((a, b) => Number(b.isMe) - Number(a.isMe))
      : [{ riotId: snap.me ?? "", isMe: true, isLeader: false, firstPosition: "", secondPosition: "" }],
  );
  const minsAgo = (ts: number) => Math.max(0, Math.round((clock.now / 1000 - ts) / 60));
</script>

{#if !snap.lcuConnected}
  <Panel title="League client">
    <p>Not connected. Start the League client; SmartLoL connects automatically.</p>
    <p class="n">Uses the official local client API (lockfile) only.</p>
  </Panel>
{:else}
  <section class="who">
    <ul>
      <!-- By position: the client can send members before their names, so names may repeat (""). -->
      {#each members as m, i (i)}
        <li class:me={m.isMe}>
          <span class="dot" class:me={m.isMe} class:duo={!m.isMe}></span>
          <span class="name">{m.riotId || (m.isMe ? "Waiting for login…" : "–")}</span>
          {#if m.isMe && snap.meLevel}<span class="chip">lvl {snap.meLevel}</span>{/if}
          {#if m.isLeader}<span class="lead" title="Party leader">★</span>{/if}
          <span class="roles" title="Role preferences">
            {#if m.firstPosition}<RoleIcon role={m.firstPosition} size={15} />{/if}
            {#if m.secondPosition}<RoleIcon role={m.secondPosition} size={13} />{/if}
          </span>
        </li>
      {/each}
    </ul>
    <span class="state n">
      {PHASE[snap.phase || "None"] ?? snap.phase}{#if snap.party.members.length && snap.party.queueId}&nbsp;· {QUEUE[snap.party.queueId] ?? `queue ${snap.party.queueId}`}{/if}
    </span>
  </section>
{/if}

<SessionNote />

{#if queueTrigger}
  <Tips trigger={queueTrigger} title="While you queue" />
{/if}

{#if snap.pool.length}
  <Pool pool={snap.pool} />
{/if}

<footer class="n">
  {#if !snap.bundle}
    Stats bundle not loaded.
  {:else if snap.bundle.isMock}
    {snap.bundle.source} · sample data until a bundle is synced
  {:else}
    <span title="{snap.bundle.source} · built {new Date(snap.bundle.builtTs * 1000).toLocaleString()}">
      Patch {snap.bundle.patch} · {(snap.bundle.games / 1000).toFixed(0)}k games{#if !snap.bundle.hasProfile}&nbsp;· no profile yet{/if}{#if isOlder(snap.bundle.patch, snap.gamePatch)}&nbsp;· the game is on {snap.gamePatch}, new items and runes follow in a day or two{/if}</span
    >{#if snap.plant?.ownCrawledTs}&nbsp;· your games checked {minsAgo(snap.plant.ownCrawledTs)} min ago{/if}
  {/if}
</footer>

<style>
  .who {
    display: flex;
    align-items: flex-start;
    gap: var(--s3);
    padding: var(--s1) 0 var(--s3);
  }
  .who ul {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .who li {
    display: flex;
    align-items: center;
    gap: var(--s2);
    min-width: 0;
  }
  .dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    flex: none;
    background: var(--duo);
  }
  .dot.me {
    background: var(--me);
  }
  .name {
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  li.me .name {
    font-size: var(--fs-lg);
  }
  li .chip {
    margin-left: 0;
  }
  .lead {
    color: var(--gold);
    font-size: var(--fs-xs);
  }
  .roles {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    color: var(--muted);
  }
  .state {
    margin-left: auto;
    white-space: nowrap;
    padding-top: 3px;
  }
  footer {
    border-top: 1px solid var(--line);
    padding-top: var(--s2);
    margin-top: var(--s2);
  }
</style>
