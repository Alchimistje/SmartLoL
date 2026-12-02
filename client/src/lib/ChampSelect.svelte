<script lang="ts">
  import type { ChampSelectView, ChampSuggestion, DraftAdvice, SlotView } from "./types";
  import { champName, store } from "./backend.svelte";
  import Panel from "./Panel.svelte";
  import ChampIcon from "./ChampIcon.svelte";

  let { cs, draft }: { cs: ChampSelectView; draft: DraftAdvice | null } = $props();

  const isMock = $derived(store.snap.bundle?.isMock ?? true);

  const ROLE: Record<string, string> = {
    top: "Top", jungle: "Jgl", middle: "Mid", bottom: "Bot", utility: "Sup",
  };
  const KIND: Record<string, string> = {
    runes: "Runes", keystone: "Keystone", spells: "Spells", start: "Start", skill_max: "Skills",
    core_path: "Core", core1: "Item 1", core2: "Item 2", core3: "Item 3", boots: "Boots",
  };
  const role = (r: string) => ROLE[r] ?? (r || "");
  const pct = (x: number) => `${x >= 0 ? "+" : ""}${x.toFixed(1)}%`;

  const action = $derived(
    cs.currentAction
      ? cs.currentAction.isMine
        ? `Your turn to ${cs.currentAction.kind}`
        : `${cs.currentAction.isAlly ? "Ally" : "Enemy"} ${cs.currentAction.kind}`
      : cs.phase,
  );
</script>

{#snippet slotRow(p: SlotView, ally: boolean)}
  <li class:me={p.isMe} class:duo={p.isDuo} class:enemy={!ally}>
    <span class="role">{ally ? role(p.role) : ""}</span>
    {#if p.championId}
      <span class="champ"><ChampIcon id={p.championId} />{champName(p.championId)}</span>
    {:else if p.hoverChampionId}
      <span class="champ hover"><ChampIcon id={p.hoverChampionId} />{champName(p.hoverChampionId)}</span>
    {:else}
      <span class="champ muted">…</span>
    {/if}
    {#if p.isMe}<span class="who">you</span>{:else if p.isDuo}<span class="who">duo</span>{/if}
  </li>
{/snippet}

<div class="bar">
  <span>{action}</span>
  {#if cs.myRole}<span class="n">you: {role(cs.myRole)}</span>{/if}
</div>

<div class="teams">
  <Panel title="Your team">
    <ul>
      {#each cs.myTeam as p (p.cellId)}{@render slotRow(p, true)}{/each}
    </ul>
    <div class="bans">
      <span class="n">bans</span>
      {#each cs.myBans as b (b)}<span class="ban"><ChampIcon id={b} size={16} />{champName(b)}</span>{/each}
      {#if cs.myBanHover}<span class="ban hover"><ChampIcon id={cs.myBanHover} size={16} />{champName(cs.myBanHover)}</span>{/if}
    </div>
  </Panel>
  <Panel title="Enemy team">
    <ul>
      {#each cs.theirTeam as p (p.cellId)}{@render slotRow(p, false)}{/each}
    </ul>
    <div class="bans">
      <span class="n">bans</span>
      {#each cs.theirBans as b (b)}<span class="ban"><ChampIcon id={b} size={16} />{champName(b)}</span>{/each}
    </div>
  </Panel>
</div>

{#snippet suggestions(list: ChampSuggestion[], showRole: boolean)}
  {#if list.length}
    <ol>
      {#each list as s (s.championId)}
        <li>
          <span><ChampIcon id={s.championId} />{s.championName}</span>
          {#if showRole && s.role}<span class="n">{role(s.role.toLowerCase())}</span>{/if}
          <b class="num" class:neg={s.deltaWp < 0}>{pct(s.deltaWp)}</b>
          <span class="n">n={s.sampleSize}</span>
          <div class="why">{s.reason}</div>
        </li>
      {/each}
    </ol>
  {:else}
    <div class="muted">No suggestions (not enough games in the bundle).</div>
  {/if}
{/snippet}

<Panel title="Pick suggestions" placeholder={isMock}>
  {@render suggestions(draft?.picks ?? [], !cs.myRole)}
</Panel>

<Panel title="Ban suggestions" placeholder={isMock}>
  {@render suggestions(draft?.bans ?? [], true)}
</Panel>

{#if draft?.scout}
  {@const sc = draft.scout}
  <Panel title="Enemy comp" placeholder={isMock}>
    <div class="mix">
      Damage mix: <b>{sc.mix.ad} AD</b> · <b>{sc.mix.ap} AP</b>{#if sc.mix.tank} · {sc.mix.tank} tank{/if}{#if sc.mix.utility} · {sc.mix.utility} utility{/if}
    </div>
    <table class="scout">
      <tbody>
        {#each sc.enemies as e (e.championId)}
          <tr>
            <td><ChampIcon id={e.championId} />{e.championName}</td>
            <td class="n">{role(e.role.toLowerCase())}</td>
            <td class="n">{e.damage}</td>
            <td class="num">{#if e.firstItemMin != null}1st item ~{Math.round(e.firstItemMin)} min <span class="n">n={e.firstItemGames}</span>{:else}<span class="n">–</span>{/if}</td>
          </tr>
        {/each}
      </tbody>
    </table>
    <div class="n">champion averages from the bundle · damage class from champion tags</div>
  </Panel>
{/if}

<Panel title="Loadout" placeholder={isMock}>
  {#if draft?.loadout}
    {@const l = draft.loadout}
    <div>
      <ChampIcon id={l.championId} size={28} /><b>{l.championName || champName(l.championId)}</b>
      <span class="n">{role(l.role.toLowerCase())} · n={l.sampleSize}</span>
    </div>
    <dl>
      {#each l.picks as p (p.kind)}
        <dt>{KIND[p.kind] ?? p.kind}</dt>
        <dd>
          {p.label}
          <span class="n">
            <b class="num" class:neg={p.wpa < 0}>{pct(p.wpa)}</b> WPA · {(p.winRate * 100).toFixed(0)}% WR · n={p.games}
          </span>
        </dd>
      {/each}
    </dl>
    <button disabled title="Comes later: user-clicked import into the client, never automatic">Import to client</button>
  {:else}
    <div class="muted">Hover or pick a champion.</div>
  {/if}
</Panel>

{#if !isMock && store.snap.bundle}
  <div class="n foot">
    patch {store.snap.bundle.patch} · {store.snap.bundle.games} games{store.snap.bundle.hasProfile ? " · profile" : ""} · {store.snap.draftMs.toFixed(1)} ms
  </div>
{/if}

<style>
  .bar {
    display: flex;
    justify-content: space-between;
    margin-bottom: 8px;
    color: var(--gold);
  }
  .teams {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 6px;
  }
  ul,
  ol {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  ol {
    counter-reset: n;
  }
  ol li {
    counter-increment: n;
    padding: 2px 0;
  }
  ol li::before {
    content: counter(n) ".";
    color: var(--muted);
    margin-right: 4px;
  }
  ul li {
    display: flex;
    gap: 4px;
    align-items: baseline;
    padding: 2px 3px;
    border-radius: 3px;
    white-space: nowrap;
    overflow: hidden;
  }
  li.me {
    background: color-mix(in srgb, var(--me) 14%, transparent);
  }
  li.duo {
    background: color-mix(in srgb, var(--duo) 14%, transparent);
  }
  .role {
    width: 26px;
    flex: none;
    color: var(--muted);
    font-size: 11px;
  }
  .champ {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .hover {
    font-style: italic;
    opacity: 0.7;
  }
  .who {
    margin-left: auto;
    font-size: 10px;
    text-transform: uppercase;
  }
  li.me .who {
    color: var(--me);
  }
  li.duo .who {
    color: var(--duo);
  }
  .bans {
    display: flex;
    flex-wrap: wrap;
    gap: 3px;
    margin-top: 6px;
    align-items: baseline;
  }
  .ban {
    font-size: 11px;
    text-decoration: line-through;
    color: var(--muted);
  }
  b.num {
    color: var(--good);
    font-weight: 600;
  }
  b.num.neg {
    color: var(--enemy);
  }
  .why {
    font-size: 11px;
    color: var(--muted);
    margin-left: 14px;
  }
  .foot {
    text-align: right;
  }
  dl {
    display: grid;
    grid-template-columns: 52px 1fr;
    gap: 2px 6px;
    margin: 6px 0;
  }
  dt {
    color: var(--muted);
  }
  dd {
    margin: 0;
  }
  .mix {
    margin-bottom: 4px;
  }
  table.scout {
    width: 100%;
    border-collapse: collapse;
  }
  table.scout td {
    padding: 1px 3px;
  }
  table.scout td.num {
    text-align: right;
    white-space: nowrap;
  }
</style>
