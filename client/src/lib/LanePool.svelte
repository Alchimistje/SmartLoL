<script lang="ts">
  // Flag the champions I play per lane. With "Only suggest these" on, draft picks for that
  // lane come only from this list. Suggestions come from my games and mastery.
  import { onMount } from "svelte";
  import type { ComfortRow, Settings } from "./types";
  import { changeSettings, comfortRows, getSettings, saved, store } from "./backend.svelte";
  import Panel from "./Panel.svelte";
  import ChampIcon from "./ChampIcon.svelte";
  import RoleIcon from "./RoleIcon.svelte";
  import Info from "./Info.svelte";
  import { laneName } from "./roles";

  const LANES = ["TOP", "JUNGLE", "MIDDLE", "BOTTOM", "UTILITY"];
  let lane = $state("MIDDLE");
  let s = $state<Settings | null>(null);
  let rows = $state<ComfortRow[]>([]);
  let query = $state("");
  let error = $state("");

  onMount(async () => {
    s = await getSettings();
  });
  $effect(() => {
    const l = lane;
    comfortRows(l).then((r) => {
      if (l === lane) rows = r;
    }).catch(() => (rows = []));
  });

  const picked = $derived(s?.pool[lane] ?? []);
  // One simple, sturdy pick for a lane I only get by autofill (the coaches' advice: keep one, not five).
  const SIMPLE: Record<string, number[]> = {
    TOP: [75, 36, 34], JUNGLE: [56, 32, 59], MIDDLE: [90, 45, 34], BOTTOM: [147, 45, 21, 202], UTILITY: [37, 267, 143, 89],
  };
  const simple = $derived(picked.length ? [] : SIMPLE[lane]);
  const suggestions = $derived(rows.filter((r) => !picked.includes(r.championId)).slice(0, 6));
  const results = $derived.by(() => {
    const q = query.trim().toLowerCase();
    if (!q) return [];
    return Object.entries(store.champions)
      .map(([id, name]) => ({ id: Number(id), name }))
      .filter((c) => c.id > 0 && c.name.toLowerCase().includes(q) && !picked.includes(c.id))
      .sort((a, b) => a.name.localeCompare(b.name))
      .slice(0, 12);
  });

  async function persist(f: (cur: Settings) => void) {
    try {
      // Starts from what's stored, so the other settings panels' unsaved edits aren't written.
      s = await changeSettings(f);
      error = "";
    } catch (e) {
      error = String(e);
    }
  }
  /** Changes the stored list of the lane shown now (two quick clicks both count). */
  const setLane = (f: (ids: number[]) => number[]) => {
    const l = lane;
    return persist((cur) => (cur.pool = { ...cur.pool, [l]: f(cur.pool[l] ?? []) }));
  };
  const add = (id: number) => {
    void setLane((ids) => (ids.includes(id) ? ids : [...ids, id]));
    query = "";
  };
  const remove = (id: number) => setLane((ids) => ids.filter((x) => x !== id));
  const toggle = (on: boolean) => persist((cur) => (cur.draftWeights = { ...cur.draftWeights, poolOnly: on }));
  const name = (id: number) => store.champions[id] ?? rows.find((r) => r.championId === id)?.championName ?? `#${id}`;
  const k = (n: number) => (n >= 1000 ? `${Math.round(n / 1000)}k` : String(n));
</script>

<Panel title="Champion pool">
  {#snippet aside()}<Info text="Flag the champions you play in each lane; two per lane is plenty to climb with. With the switch on, draft picks for a lane come only from your flagged champions there; lanes without any flagged fall back to champions with 3+ games or 50k mastery." />{/snippet}
  {#if s}
    <label class="switch">
      <input type="checkbox" checked={saved.settings?.draftWeights.poolOnly ?? s.draftWeights.poolOnly} onchange={(e) => toggle(e.currentTarget.checked)} />
      Only suggest these in the draft
    </label>

    <div class="lanes" role="tablist" aria-label="Lane">
      {#each LANES as l (l)}
        <button role="tab" aria-selected={lane === l} class:on={lane === l} title={laneName(l)} onclick={() => (lane = l)}>
          <RoleIcon role={l} size={18} />
          {#if (s.pool[l] ?? []).length}<span class="count num">{(s.pool[l] ?? []).length}</span>{/if}
        </button>
      {/each}
    </div>

    <div class="picked">
      {#each picked as id (id)}
        <span class="chip-c">
          <ChampIcon {id} size={28} />
          <span>{name(id)}</span>
          <button class="x" aria-label="Remove {name(id)}" onclick={() => remove(id)}>×</button>
        </span>
      {:else}
        <span class="n">Nothing flagged for {laneName(lane)} yet.</span>
      {/each}
    </div>

    <input class="search" placeholder="Add a champion…" bind:value={query} spellcheck="false" />
    {#if results.length}
      <div class="grid">
        {#each results as c (c.id)}
          <button class="pick" title="Add {c.name}" onclick={() => add(c.id)}>
            <ChampIcon id={c.id} size={32} /><span>{c.name}</span>
          </button>
        {/each}
      </div>
    {/if}

    {#if simple.length}
      <div class="sub">Rarely play {laneName(lane)}? Keep one simple pick for autofill</div>
      <div class="grid">
        {#each simple as id (id)}
          <button class="pick" title="Add {name(id)}" onclick={() => add(id)}><ChampIcon {id} size={32} /><span>{name(id)}</span></button>
        {/each}
      </div>
    {/if}

    {#if suggestions.length}
      <div class="sub">From your games and mastery</div>
      <ul class="sugg">
        {#each suggestions as r (r.championId)}
          <li>
            <ChampIcon id={r.championId} size={28} />
            <span class="nm">{r.championName}</span>
            <span class="n num" title="games in {laneName(lane)} · mastery · games in the last 30 days">
              {r.roleGames} g · {k(r.mastery)} · {r.recentGames} recent
            </span>
            <button onclick={() => add(r.championId)}>Add</button>
          </li>
        {/each}
      </ul>
    {/if}
    {#if error}<p class="err">{error}</p>{/if}
  {/if}
</Panel>

<style>
  .switch {
    display: flex;
    align-items: center;
    justify-content: flex-start;
    gap: var(--s2);
    margin-bottom: var(--s3);
    cursor: pointer;
  }
  .switch input {
    width: auto;
    margin: 0;
  }
  .lanes {
    display: flex;
    gap: var(--s1);
    margin-bottom: var(--s3);
  }
  .lanes button {
    position: relative;
    display: flex;
    align-items: center;
    padding: 4px 10px;
    background: transparent;
    color: var(--muted);
  }
  .lanes button.on {
    color: var(--gold);
    border-color: var(--gold);
  }
  .count {
    position: absolute;
    top: -6px;
    right: -6px;
    min-width: 15px;
    height: 15px;
    padding: 0 3px;
    border-radius: 8px;
    font-size: 10px;
    line-height: 15px;
    text-align: center;
    background: var(--gold);
    color: var(--bg);
  }
  .picked {
    display: flex;
    flex-wrap: wrap;
    gap: var(--s2);
    min-height: 32px;
    margin-bottom: var(--s3);
  }
  .chip-c {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 2px 4px 2px 2px;
    border-radius: 18px;
    background: var(--panel-2);
    font-size: var(--fs-sm);
  }
  .x {
    border: 0;
    background: transparent;
    padding: 0 4px;
    color: var(--muted);
    font-size: 16px;
    line-height: 1;
  }
  .x:hover {
    color: var(--enemy);
  }
  .search {
    width: 100%;
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(96px, 1fr));
    gap: var(--s1);
    margin-top: var(--s2);
  }
  .pick {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 3px;
    background: transparent;
    font-size: var(--fs-xs);
    text-align: left;
  }
  .sub {
    margin: var(--s3) 0 var(--s1);
    color: var(--muted);
    font-size: var(--fs-xs);
  }
  .sugg {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .sugg li {
    display: grid;
    grid-template-columns: 28px minmax(0, 1fr) auto auto;
    align-items: center;
    gap: var(--s2);
    padding: 3px 0;
    font-size: var(--fs-sm);
  }
  .nm {
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .sugg button {
    padding: 1px var(--s2);
  }
  .err {
    color: var(--enemy);
  }
</style>
