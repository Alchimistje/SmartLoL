<script lang="ts">
  import type { ChampSelectView, ChampSuggestion, DraftAdvice, Loadout, SlotView } from "./types";
  import { champName, importLoadout, isTauri, optionIcons, store, type ImportLine } from "./backend.svelte";
  import Panel from "./Panel.svelte";
  import ChampIcon from "./ChampIcon.svelte";
  import GameIcon from "./GameIcon.svelte";
  import Tips from "./Tips.svelte";
  import DraftChat from "./DraftChat.svelte";
  import TeamComp from "./TeamComp.svelte";

  let { cs, draft }: { cs: ChampSelectView; draft: DraftAdvice | null } = $props();

  const isMock = $derived(store.snap.bundle?.isMock ?? true);

  const ROLE: Record<string, string> = {
    top: "Top", jungle: "Jungle", middle: "Mid", bottom: "Bot", utility: "Support",
  };
  const KIND: Record<string, string> = {
    runes: "Runes", keystone: "Keystone", spells: "Spells", start: "Start", skill_max: "Skills",
    core_path: "Core", core1: "Item 1", core2: "Item 2", core3: "Item 3", boots: "Boots", vs_comp: "Vs comp",
  };
  const role = (r: string) => ROLE[r?.toLowerCase()] ?? (r || "");
  const pct = (x: number) => `${x >= 0 ? "+" : ""}${x.toFixed(1)}`;

  let importing = $state(false);
  let imported = $state<ImportLine[]>([]);
  let importedFor = $state(0);
  const PART: Record<string, string> = { runes: "Runes", spells: "Spells", items: "Item set" };
  async function doImport(championId: number) {
    importing = true;
    try {
      imported = await importLoadout(["runes", "spells", "items"]);
    } catch (e) {
      imported = [{ part: "runes", ok: false, message: String(e) }];
    }
    importedFor = championId;
    importing = false;
  }

  // Plain-text loadout for the duo to copy into their own client (we can only import into mine).
  let copied = $state(false);
  async function copyForDuo(l: Loadout) {
    const lines = [`${l.championName || champName(l.championId)} ${role(l.role)} (SmartLoL)`];
    for (const p of l.picks) lines.push(`${KIND[p.kind] ?? p.kind}: ${p.label}`);
    await navigator.clipboard.writeText(lines.join(String.fromCharCode(10)));
    copied = true;
    setTimeout(() => (copied = false), 2000);
  }

  const guess = (id: number) => draft?.enemyRoles?.find((g) => g.championId === id);
  // Tips refresh when my champion/role or the revealed enemies change.
  const tipsTrigger = $derived.by(() => {
    const me = cs.myTeam.find((p) => p.isMe);
    const champ = me ? me.championId || me.hoverChampionId : 0;
    if (!champ || isMock) return "";
    const enemies = cs.theirTeam.map((p) => p.championId).filter(Boolean).sort((a, b) => a - b);
    return `${champ}|${cs.myRole}|${enemies.join(",")}`;
  });

  // Comp read refreshes when any champion in the draft changes (not on every hover of mine).
  const compTrigger = $derived.by(() => {
    if (isMock && isTauri) return "";
    const ids = (team: SlotView[]) => team.map((p) => p.championId || (p.isMe ? p.hoverChampionId : 0)).join(",");
    const known = [...cs.myTeam, ...cs.theirTeam].filter((p) => p.championId || (p.isMe && p.hoverChampionId)).length;
    return known >= 2 ? `${ids(cs.myTeam)}|${ids(cs.theirTeam)}` : "";
  });

  const action = $derived(
    cs.currentAction
      ? cs.currentAction.isMine
        ? `Your turn to ${cs.currentAction.kind}`
        : `${cs.currentAction.isAlly ? "Ally" : "Enemy"} ${cs.currentAction.kind}`
      : cs.phase,
  );
</script>

{#snippet slot(p: SlotView, ally: boolean)}
  {@const id = p.championId || p.hoverChampionId}
  <li class="slot" class:me={p.isMe} class:duo={p.isDuo} class:enemy={!ally} class:hover={!p.championId && !!p.hoverChampionId}>
    <ChampIcon {id} size={40} />
    <span class="who">
      <span class="cname">{id ? champName(id) : "—"}</span>
      <span class="n">
        {#if p.isMe}<b class="me">You</b>{:else if p.isDuo}<b class="duo">Duo</b>{/if}
        {#if ally}{role(p.role)}{:else if guess(p.championId)}{@const g = guess(p.championId)!}<span title="predicted lane">{role(g.role)}{g.prob < 0.9 ? ` ${Math.round(g.prob * 100)}%` : ""}</span>{/if}
      </span>
    </span>
  </li>
{/snippet}

<div class="status">
  <span class="action">{action}</span>
  {#if cs.myRole}<span class="chip me">{role(cs.myRole)}</span>{/if}
</div>

<div class="teams">
  <div class="team">
    <h2>Your team</h2>
    <ul>{#each cs.myTeam as p (p.cellId)}{@render slot(p, true)}{/each}</ul>
    {#if cs.myBans.length || cs.myBanHover}
      <div class="bans icons">
        {#each cs.myBans as b (b)}<ChampIcon id={b} size={24} dim title="Banned: {champName(b)}" />{/each}
        {#if cs.myBanHover}<ChampIcon id={cs.myBanHover} size={24} dim title="Ban hover: {champName(cs.myBanHover)}" />{/if}
      </div>
    {/if}
  </div>
  <div class="team">
    <h2>Enemy team</h2>
    <ul>{#each cs.theirTeam as p (p.cellId)}{@render slot(p, false)}{/each}</ul>
    {#if cs.theirBans.length}
      <div class="bans icons">
        {#each cs.theirBans as b (b)}<ChampIcon id={b} size={24} dim title="Banned: {champName(b)}" />{/each}
      </div>
    {/if}
  </div>
</div>

{#snippet suggestions(list: ChampSuggestion[], showRole: boolean)}
  {#if list.length}
    <ol class="rows">
      {#each list as s (s.championId)}
        <li class="row">
          <ChampIcon id={s.championId} />
          <div>
            <div class="name">{s.championName}{#if showRole && s.role}<span class="chip">{role(s.role)}</span>{/if}</div>
            <div class="sub">{s.reason}</div>
          </div>
          <div class="end">
            <span class="val" class:neg={s.deltaWp < 0}>{pct(s.deltaWp)}%</span>
            <span class="n">n={s.sampleSize}</span>
          </div>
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

{#if draft?.comp}
  <TeamComp comp={draft.comp} trigger={compTrigger} placeholder={isMock} />
{/if}

<DraftChat disabled={isMock && isTauri} />

<Panel title="Loadout" placeholder={isMock}>
  {#if draft?.loadout}
    {@const l = draft.loadout}
    <div class="focus">
      <ChampIcon id={l.championId} size={56} />
      <div>
        <div class="fname">{l.championName || champName(l.championId)}</div>
        <div class="n">{role(l.role)} · n={l.sampleSize}</div>
      </div>
    </div>
    <ul class="rows">
      {#each l.picks as p (p.kind)}
        {@const icons = optionIcons(p.kind, p.option)}
        <li class="row loadout">
          <span class="kind">{KIND[p.kind] ?? p.kind}</span>
          <div>
            {#if icons.length}
              <div class="icons">{#each icons as src, i (i)}<GameIcon {src} title={p.label} />{/each}</div>
              <div class="sub">{p.label}</div>
            {:else}
              <div class="label">{p.label}</div>
            {/if}
          </div>
          <div class="end">
            <span class="val" class:neg={p.wpa < 0}>{pct(p.wpa)}</span>
            <span class="n">{(p.winRate * 100).toFixed(0)}% · n={p.games}</span>
          </div>
        </li>
      {/each}
    </ul>
    <div class="foot">
      <button
        class="primary"
        disabled={isMock || importing || !store.snap.lcuConnected}
        title={isMock ? "Needs a real stats bundle" : "Adds a SmartLoL rune page and item set and sets your spells. Replaces only earlier SmartLoL pages."}
        onclick={() => doImport(l.championId)}>{importing ? "Importing…" : "Import to client"}</button>
      <span class="n">values = WPA, win-probability points</span>
    </div>
    {#if imported.length && importedFor === l.championId}
      <ul class="imported">
        {#each imported as r (r.part)}
          <li class:bad={!r.ok}><b>{r.ok ? "✓" : "✗"} {PART[r.part]}</b> <span class="n">{r.message}</span></li>
        {/each}
      </ul>
    {/if}
  {:else}
    <div class="muted">Hover or pick a champion.</div>
  {/if}
</Panel>

{#if draft?.duo}
  {@const d = draft.duo}
  <Panel title="Duo" placeholder={isMock}>
    <div class="focus">
      <ChampIcon id={d.championId} size={48} />
      <div>
        <div class="fname">{d.championId ? champName(d.championId) : "No pick yet"}{#if d.locked}<span class="chip">locked</span>{/if}</div>
        <div class="n">{d.riotId ?? "Duo"} · {role(d.role)}</div>
      </div>
    </div>
    {#if d.swap}<p class="swap">{d.swap}</p>{/if}
    {#if d.pairs.length}
      <div class="sub-h">Best pairs (you + duo)</div>
      <ul class="rows">
        {#each d.pairs as pr (pr.meChampionId * 10000 + pr.duoChampionId)}
          <li class="row pair">
            <div class="pairicons"><ChampIcon id={pr.meChampionId} size={32} /><ChampIcon id={pr.duoChampionId} size={32} /></div>
            <div>
              <div class="name">{champName(pr.meChampionId)} + {champName(pr.duoChampionId)}</div>
              <div class="sub">synergy {pct(pr.synergyPp)}</div>
            </div>
            <div class="end"><span class="val" class:neg={pr.deltaWp < 0}>{pct(pr.deltaWp)}</span><span class="n">together</span></div>
          </li>
        {/each}
      </ul>
    {/if}
    {#if !d.locked && d.picks.length}
      <div class="sub-h">Picks for duo</div>
      {@render suggestions(d.picks.slice(0, 5), false)}
    {/if}
    {#if d.loadout}
      {@const l = d.loadout}
      <div class="sub-h">Duo loadout</div>
      <ul class="rows">
        {#each l.picks.filter((p) => ["runes", "spells", "core_path", "vs_comp", "boots"].includes(p.kind)) as p (p.kind)}
          {@const icons = optionIcons(p.kind, p.option)}
          <li class="row loadout">
            <span class="kind">{KIND[p.kind] ?? p.kind}</span>
            <div>
              {#if icons.length}<div class="icons">{#each icons as src, i (i)}<GameIcon {src} title={p.label} />{/each}</div>{/if}
              <div class="sub">{p.label}</div>
            </div>
            <div class="end"><span class="val" class:neg={p.wpa < 0}>{pct(p.wpa)}</span><span class="n">n={p.games}</span></div>
          </li>
        {/each}
      </ul>
      <div class="foot">
        <button onclick={() => copyForDuo(l)}>{copied ? "Copied ✓" : "Copy for duo"}</button>
        <span class="n">paste it in party chat; they import it themselves</span>
      </div>
    {/if}
  </Panel>
{/if}

{#if tipsTrigger}
  <Tips trigger={tipsTrigger} />
{/if}

<Panel title="Ban suggestions" placeholder={isMock}>
  {@render suggestions(draft?.bans ?? [], true)}
</Panel>

{#if draft?.scout}
  {@const sc = draft.scout}
  <Panel title="Enemy comp" placeholder={isMock}>
    <div class="tiles">
      <div class="tile"><span class="label">AD</span><span class="value">{sc.mix.ad}</span></div>
      <div class="tile"><span class="label">AP</span><span class="value">{sc.mix.ap}</span></div>
      <div class="tile"><span class="label">Tank</span><span class="value">{sc.mix.tank}</span></div>
      <div class="tile"><span class="label">Utility</span><span class="value">{sc.mix.utility}</span></div>
    </div>
    <ul class="rows scout">
      {#each sc.enemies as e (e.championId)}
        <li class="row">
          <ChampIcon id={e.championId} size={28} />
          <div>
            <span class="name">{e.championName}</span>
            <span class="n">{role(e.role)} · {e.damage}</span>
          </div>
          <div class="end">
            {#if e.firstItemMin != null}
              <span class="num">1st item ~{Math.round(e.firstItemMin)}′</span>
              <span class="n">n={e.firstItemGames}</span>
            {:else}
              <span class="n">–</span>
            {/if}
          </div>
        </li>
      {/each}
    </ul>
    <div class="n foot">champion averages from the bundle · damage class from champion tags</div>
  </Panel>
{/if}

{#if !isMock && store.snap.bundle}
  <div class="n meta">
    patch {store.snap.bundle.patch} · {store.snap.bundle.games} games{store.snap.bundle.hasProfile ? " · profile" : ""} · {store.snap.draftMs.toFixed(1)} ms
  </div>
{/if}

<style>
  .swap {
    color: var(--gold);
    font-weight: 600;
    margin: var(--s2) 0;
  }
  .sub-h {
    margin: var(--s3) 0 var(--s1);
    font-size: var(--fs-sm);
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--muted);
  }
  .pairicons {
    display: flex;
    gap: 2px;
  }
  .status {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: var(--s1) var(--s1) var(--s3);
  }
  .action {
    font-size: var(--fs-lg);
    font-weight: 700;
    color: var(--gold);
  }
  .teams {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: var(--s3);
    margin-bottom: var(--s3);
  }
  .team {
    background: var(--panel);
    border: 1px solid var(--line);
    border-radius: 10px;
    padding: var(--s3);
    min-width: 0;
  }
  .team h2 {
    margin-bottom: var(--s2);
  }
  .team:last-child h2 {
    text-align: right;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .slot {
    display: flex;
    align-items: center;
    gap: var(--s2);
    padding: var(--s1);
    border-radius: 8px;
    min-width: 0;
  }
  .slot + .slot {
    margin-top: 2px;
  }
  .slot.enemy {
    flex-direction: row-reverse;
    text-align: right;
  }
  .slot.me {
    background: color-mix(in srgb, var(--me) 14%, transparent);
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--me) 45%, transparent);
  }
  .slot.duo {
    background: color-mix(in srgb, var(--duo) 14%, transparent);
  }
  .slot.hover {
    opacity: 0.6;
    font-style: italic;
  }
  .who {
    display: flex;
    flex-direction: column;
    min-width: 0;
    line-height: 1.25;
  }
  .cname {
    font-weight: 600;
    font-size: var(--fs-sm);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .who b {
    font-weight: 700;
    margin-right: 2px;
  }
  .bans {
    margin-top: var(--s2);
  }
  .team:last-child .bans {
    justify-content: flex-end;
  }
  .focus {
    display: flex;
    align-items: center;
    gap: var(--s3);
    margin-bottom: var(--s2);
  }
  .fname {
    font-size: var(--fs-lg);
    font-weight: 700;
  }
  .loadout {
    grid-template-columns: 64px minmax(0, 1fr) auto;
    align-items: start;
  }
  .kind {
    color: var(--muted);
    font-size: var(--fs-xs);
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    padding-top: 3px;
  }
  .loadout .label {
    font-size: var(--fs-sm);
  }
  .loadout .icons {
    margin-bottom: 2px;
  }
  .loadout .end .val {
    font-size: var(--fs-md);
  }
  .foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--s2);
  }
  .scout {
    margin-top: var(--s2);
  }
  .imported {
    margin-top: var(--s2);
    font-size: var(--fs-sm);
  }
  .imported b {
    color: var(--good);
  }
  .imported .bad b {
    color: var(--enemy);
  }
  .scout .name {
    margin-right: var(--s2);
  }
  .meta {
    text-align: right;
    padding: 0 var(--s1) var(--s2);
  }
</style>
