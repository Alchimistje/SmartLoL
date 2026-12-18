<script lang="ts">
  import Info from "./Info.svelte";
  import RoleIcon from "./RoleIcon.svelte";
  import type { ChampSelectView, ChampSuggestion, DraftAdvice, Loadout, LoadoutPick, SlotView } from "./types";
  import RunePage from "./RunePage.svelte";
  import { champName, champSelectAct, chooseLoadout, importLoadout, isTauri, onLockImport, optionIcons, store, type ImportLine } from "./backend.svelte";
  import { onDestroy } from "svelte";
  import Panel from "./Panel.svelte";
  import ChampIcon from "./ChampIcon.svelte";
  import GameIcon from "./GameIcon.svelte";
  import BuildPath from "./BuildPath.svelte";
  import Tips from "./Tips.svelte";
  import DraftChat from "./DraftChat.svelte";
  import TeamComp from "./TeamComp.svelte";
  import DraftWeightsControl from "./DraftWeights.svelte";
  import Lanes from "./Lanes.svelte";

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

  // Rune page / spell pair picked per champion in this champ select (default: the best).
  let runeSel = $state<Record<number, string>>({});
  let spellSel = $state<Record<number, string>>({});
  function shown(l: Loadout, p: LoadoutPick): LoadoutPick {
    const [sel, opts] = p.kind === "runes" ? [runeSel[l.championId], l.runeOptions] : p.kind === "spells" ? [spellSel[l.championId], l.spellOptions] : [undefined, []];
    return (sel && opts.find((o) => o.option === sel)) || p;
  }
  function choose(l: Loadout, o: LoadoutPick) {
    if (o.kind === "runes") runeSel[l.championId] = o.option;
    else spellSel[l.championId] = o.option;
    void chooseLoadout(l.championId, o.kind === "runes" ? o.option : null, o.kind === "spells" ? o.option : null);
  }
  const keystoneOf = (option: string) => Number(option.split("|")[0]?.split(":")[1]?.split(",")[0] ?? 0);
  const share = (x: number) => `${Math.round(x * 100)}%`;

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

  // Rune page + item set imported on lock-in (Settings) show like a clicked import.
  let stopLockImport: (() => void) | null = null;
  onLockImport((championId, lines) => {
    imported = lines;
    importedFor = championId;
  }).then((f) => (stopLockImport = f));
  onDestroy(() => stopLockImport?.());

  // Clicking a pick hovers it in the client; clicking a ban hovers it on my ban turn, and
  // the Ban button locks that ban. Picks are never locked from here (Riot policy).
  const canAct = $derived(store.snap.lcuConnected && !(isMock && isTauri));
  const myBanTurn = $derived(!!cs.currentAction?.isMine && cs.currentAction.kind === "ban");
  let actMsg = $state<{ kind: "pick" | "ban"; text: string; bad: boolean } | null>(null);
  async function act(championId: number, kind: "pick" | "ban", lock = false) {
    if (!canAct) return;
    if (kind === "pick" && cs.myLocked) return;
    if (kind === "ban" && !myBanTurn) return;
    try {
      const r = await champSelectAct(championId, kind, lock);
      actMsg = lock ? { kind, text: `${champName(championId)} ${r}`, bad: false } : null;
    } catch (e) {
      actMsg = { kind, text: String(e), bad: true };
    }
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

  // Selected tile in the pick and ban grids (its reason shows under the grid).
  let pickSel = $state(0);
  let banSel = $state(0);
  let duoSel = $state(0);

  const action = $derived(
    cs.currentAction
      ? cs.currentAction.isMine
        ? `Your turn to ${cs.currentAction.kind}`
        : `${cs.currentAction.isAlly ? "Ally" : "Enemy"} ${cs.currentAction.kind}`
      : cs.phase,
  );
</script>

{#snippet portrait(p: SlotView, ally: boolean)}
  {@const id = p.championId || p.hoverChampionId}
  {@const g = ally ? null : guess(p.championId)}
  <li class="port" class:me={p.isMe} class:duo={p.isDuo} class:hover={!p.championId && !!p.hoverChampionId}>
    <ChampIcon {id} size={52} />
    <span class="pn">{id ? champName(id) : "—"}</span>
    <span class="pr">
      {#if p.isMe}<b class="me">You</b>{:else if p.isDuo}<b class="duo">Duo</b>{/if}
      {#if ally}<RoleIcon role={p.role} size={14} />{:else if g}<span title="predicted lane {role(g.role)}"><RoleIcon role={g.role} size={14} title="predicted lane: {role(g.role)}" />{g.prob < 0.9 ? ` ${Math.round(g.prob * 100)}%` : ""}</span>{/if}
    </span>
  </li>
{/snippet}

{#snippet grid(list: ChampSuggestion[], showRole: boolean, sel: number, set: (i: number) => void, size: number, kind: "pick" | "ban" | null = null)}
  {#if list.length}
    {@const cur = list[Math.min(sel, list.length - 1)]}
    <ol class="grid" style="--tile:{size}px">
      {#each list as s, i (s.championId)}
        <li>
          <button class="tile-btn" class:sel={s === cur} onclick={() => { set(i); if (kind) act(s.championId, kind); }} title={s.reason}>
            <ChampIcon id={s.championId} {size} />
            <span class="tn">{s.championName}</span>
            <span class="val" class:neg={s.deltaWp < 0}>{pct(s.deltaWp)}</span>
          </button>
        </li>
      {/each}
    </ol>
    <div class="why">
      <div class="why-h">
        <b>{cur.championName}</b>
        {#if showRole && cur.role}<span class="chip"><RoleIcon role={cur.role} size={13} /></span>{/if}
        <span class="n">n={cur.sampleSize}</span>
      </div>
      <div class="sub">{cur.reason}</div>
      {#if kind === "ban" && myBanTurn && canAct}
        <button class="primary ban-btn" onclick={() => act(cur.championId, "ban", true)}>Ban {cur.championName}</button>
      {/if}
      {#if actMsg && actMsg.kind === kind}<div class="act" class:bad={actMsg.bad}>{actMsg.text}</div>{/if}
    </div>
  {:else}
    <div class="muted">No suggestions yet: the bundle has too few games for this role.</div>
  {/if}
{/snippet}

<div class="cs">
  <div class="strip">
    <div class="team ally">
      <ul>{#each cs.myTeam as p (p.cellId)}{@render portrait(p, true)}{/each}</ul>
      {#if cs.myBans.length || cs.myBanHover}
        <div class="bans">
          {#each cs.myBans as b, i (i)}<ChampIcon id={b} size={22} dim title="Banned: {champName(b)}" />{/each}
          {#if cs.myBanHover}<ChampIcon id={cs.myBanHover} size={22} dim title="Ban hover: {champName(cs.myBanHover)}" />{/if}
        </div>
      {/if}
    </div>
    <div class="center">
      <span class="action">{action}</span>
      {#if cs.myRole}<span class="n">you play <RoleIcon role={cs.myRole} size={14} /></span>{/if}
      {#if isMock}<span class="mock">sample data</span>{/if}
    </div>
    <div class="team enemy">
      <ul>{#each cs.theirTeam as p (p.cellId)}{@render portrait(p, false)}{/each}</ul>
      {#if cs.theirBans.length}
        <div class="bans">
          {#each cs.theirBans as b, i (i)}<ChampIcon id={b} size={22} dim title="Banned: {champName(b)}" />{/each}
        </div>
      {/if}
    </div>
  </div>

  <div class="cols">
    <div class="col">
      <Panel title="Picks" owner="me">
        {#snippet aside()}<span class="n">Δ win probability, pp</span>{/snippet}
        <DraftWeightsControl />
        {@render grid(draft?.picks ?? [], !cs.myRole, pickSel, (i) => (pickSel = i), 56, "pick")}
        {#if draft?.myPick}
          {@const mp = draft?.myPick}
          {@const rank = (draft.picks ?? []).findIndex((p) => p.championId === mp.championId)}
          <div class="mypick" title={mp.reason}>
            <ChampIcon id={mp.championId} size={28} />
            <span><b>{cs.myLocked ? "Your pick" : "Your hover"}: {mp.championName}</b>
              <span class="n">{rank >= 0 ? `#${rank + 1} in the list` : "not in the list"} · {mp.sampleSize ? `n=${mp.sampleSize}` : "no data"}</span></span>
            {#if mp.sampleSize}<span class="val" class:neg={mp.deltaWp < 0}>{pct(mp.deltaWp)}</span>{/if}
          </div>
          {#if rank < 0}<div class="sub mypick-why">{mp.reason}</div>{/if}
        {/if}
      </Panel>
      <Panel title="Bans">
        {@render grid(draft?.bans ?? [], true, banSel, (i) => (banSel = i), 44, "ban")}
      </Panel>
      {#if draft?.duo}
        {@const d = draft.duo}
        <Panel title="Duo" owner="duo">
          <div class="focus">
            <ChampIcon id={d.championId} size={40} />
            <div>
              <div class="fname">{d.championId ? champName(d.championId) : "No pick yet"}{#if d.locked}<span class="chip">locked</span>{/if}</div>
              <div class="n">{d.riotId ?? "Duo"} <RoleIcon role={d.role} size={13} /></div>
            </div>
          </div>
          {#if d.swap}<p class="swap">{d.swap}</p>{/if}
          {#if d.pairs.length}
            <h3>Best pairs, you + duo</h3>
            <ul class="rows">
              {#each d.pairs as pr, i (i)}
                <li class="row pair">
                  <div class="pairicons"><ChampIcon id={pr.meChampionId} size={30} /><ChampIcon id={pr.duoChampionId} size={30} /></div>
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
            <h3>Picks for duo</h3>
            <div class="duo-grid">{@render grid(d.picks, false, duoSel, (i) => (duoSel = i), 44)}</div>
          {/if}
          {#if d.loadout}
            {@const l = d.loadout}
            <h3>Duo loadout</h3>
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
            <div class="foot row-foot">
              <button onclick={() => copyForDuo(l)}>{copied ? "Copied ✓" : "Copy for duo"}</button>
              <span class="n">paste it in party chat; they import it themselves</span>
            </div>
          {/if}
        </Panel>
      {/if}

      {#if !isMock && store.snap.bundle}
        <div class="n meta">
          patch {store.snap.bundle.patch} · {store.snap.bundle.games.toLocaleString()} games{store.snap.bundle.hasProfile ? " · your profile" : ""} · {store.snap.draftMs.toFixed(1)} ms
        </div>
      {/if}
    </div>

    <div class="col">
      {#if draft?.comp}
        <TeamComp comp={draft.comp} trigger={compTrigger} />
      {/if}
      {#if draft?.lanes?.length || draft?.curve}
        <Lanes lanes={draft?.lanes ?? []} curve={draft?.curve ?? null} />
      {/if}
      <DraftChat disabled={isMock && isTauri} />
    </div>

    <div class="col">
      <Panel title="Loadout" owner="me">
        {#if draft?.loadout}
          {@const l = draft.loadout}
          <div class="focus">
            <ChampIcon id={l.championId} size={48} />
            <div>
              <div class="fname">{l.championName || champName(l.championId)}</div>
              <div class="n"><RoleIcon role={l.role} size={13} /> n={l.sampleSize}</div>
            </div>
            <button
              class="primary"
              disabled={isMock || importing || !store.snap.lcuConnected}
              title={isMock ? "Needs a real stats bundle" : "Adds a SmartLoL rune page (selected) and item set and sets your spells. Replaces earlier SmartLoL pages; with no free slot, your least recently changed page."}
              onclick={() => doImport(l.championId)}>{importing ? "Importing…" : "Import to client"}</button>
          </div>
          {#if imported.length && importedFor === l.championId}
            <ul class="imported">
              {#each imported as r (r.part)}
                <li class:bad={!r.ok}><b>{r.ok ? "✓" : "✗"} {PART[r.part]}</b> <span class="n">{r.message}</span></li>
              {/each}
            </ul>
          {/if}
          <ul class="rows">
            {#each l.picks as p0 (p0.kind)}
              {@const p = shown(l, p0)}
              {@const icons = optionIcons(p.kind, p.option)}
              {@const opts = p.kind === "runes" ? l.runeOptions : p.kind === "spells" ? l.spellOptions : []}
              <li class="row loadout">
                <span class="kind">{KIND[p.kind] ?? p.kind}</span>
                <div>
                  {#if opts.length > 1}
                    <div class="choices" role="radiogroup" aria-label={p.kind === "runes" ? "Keystone" : "Summoner spells"}>
                      {#each opts as o, i (i)}
                        {@const on = o.option === p.option}
                        <button class="choice" class:on role="radio" aria-checked={on}
                          title="{o.label} · {pct(o.wpa)} WPA · {(o.winRate * 100).toFixed(0)}% · n={o.games}"
                          onclick={() => choose(l, o)}>
                          {#if p.kind === "runes"}<GameIcon src={optionIcons("keystone", String(keystoneOf(o.option)))[0] ?? ""} size={26} title={o.label} />
                          {:else}{#each optionIcons("spells", o.option) as src, j (j)}<GameIcon {src} size={20} title={o.label} />{/each}{/if}
                          <span class="share">{share(o.share)}</span>
                        </button>
                      {/each}
                    </div>
                  {/if}
                  {#if p.kind === "runes"}
                    <RunePage option={p.option} label={p.label} />
                  {:else if p.kind === "spells" && opts.length > 1}
                    <!-- the choices above already show the pair -->
                  {:else if icons.length}
                    <div class="icons" title={p.label}>{#each icons as src, i (i)}<GameIcon {src} title={p.label} />{/each}</div>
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
          <Info text="values are WPA: win-probability points over the expected result" />
        {:else}
          <div class="muted">Hover or pick a champion to see runes, spells and build.</div>
        {/if}
      </Panel>

      {#if draft?.build}
        <Panel title="Build" owner="me">
          {#snippet aside()}{#if draft.build?.vsComp}<span class="n" title="Options marked ◆ are scored against this enemy comp">◆ vs {draft.build.vsComp}</span>{/if}{/snippet}
          <BuildPath path={draft.build} />
        </Panel>
      {/if}

      {#if tipsTrigger}
        <Tips trigger={tipsTrigger} keep />
      {/if}

      {#if draft?.scout}
        {@const sc = draft.scout}
        <Panel title="Enemy power spikes">
          <ul class="rows scout">
            {#each sc.enemies as e, i (i)}
              <li class="row">
                <ChampIcon id={e.championId} size={28} />
                <div>
                  <span class="name">{e.championName}</span>
                  <span class="n"><RoleIcon role={e.role} size={13} /> {e.damage}</span>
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
        </Panel>
      {/if}
    </div>
  </div>
</div>

<style>
  .cs {
    height: 100%;
    display: flex;
    flex-direction: column;
  }

  /* Team strip: allies left, enemies right, the turn in between. */
  .strip {
    display: grid;
    grid-template-columns: 1fr auto 1fr;
    align-items: start;
    gap: var(--s4);
    padding: var(--s3) var(--s4) var(--s3);
    border-bottom: 1px solid var(--line);
    background: linear-gradient(90deg, color-mix(in srgb, var(--ally) 9%, transparent), transparent 35%, transparent 65%, color-mix(in srgb, var(--enemy) 9%, transparent));
  }
  .team ul {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    gap: var(--s2);
  }
  .enemy ul,
  .enemy .bans {
    justify-content: flex-end;
  }
  .port {
    width: 74px;
    display: flex;
    flex-direction: column;
    align-items: center;
    text-align: center;
    padding-bottom: 4px;
    border-bottom: 2px solid transparent;
    min-width: 0;
  }
  .ally .port :global(.champ-icon) {
    box-shadow: 0 0 0 1px color-mix(in srgb, var(--ally) 50%, transparent);
  }
  .enemy .port :global(.champ-icon) {
    box-shadow: 0 0 0 1px color-mix(in srgb, var(--enemy) 50%, transparent);
  }
  .port.me {
    border-bottom-color: var(--me);
  }
  .port.me :global(.champ-icon) {
    box-shadow: 0 0 0 2px var(--me);
  }
  .port.duo {
    border-bottom-color: var(--duo);
  }
  .port.hover {
    opacity: 0.55;
  }
  .pn {
    font-family: var(--font-num);
    font-size: var(--fs-sm);
    margin-top: 4px;
    max-width: 100%;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .pr {
    font-size: var(--fs-xs);
    color: var(--muted);
    white-space: nowrap;
  }
  .pr b {
    font-weight: 600;
  }
  .bans {
    display: flex;
    gap: 3px;
    margin-top: var(--s2);
  }
  .center {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 2px;
    padding-top: var(--s3);
    min-width: 150px;
  }
  .action {
    font-family: var(--font-num);
    font-size: var(--fs-xl);
    color: var(--gold);
    white-space: nowrap;
  }
  .ban-btn {
    margin-top: var(--s2);
  }
  .act {
    margin-top: var(--s1);
    font-size: var(--fs-xs);
    color: var(--muted);
  }
  .act.bad {
    color: var(--enemy);
  }
  .mypick {
    display: flex;
    align-items: center;
    gap: var(--s2);
    margin-top: var(--s3);
    padding-top: var(--s2);
    border-top: 1px solid var(--line);
  }
  .mypick > span:nth-child(2) {
    display: flex;
    flex-direction: column;
    flex: 1;
  }
  .mypick-why {
    margin-top: var(--s1);
  }
  .mock {
    font-size: var(--fs-xs);
    color: var(--gold);
    opacity: 0.8;
  }

  /* Three columns, each scrolls on its own. */
  .cols {
    flex: 1;
    min-height: 0;
    display: grid;
    grid-template-columns: minmax(300px, 1fr) minmax(340px, 1.25fr) minmax(300px, 1fr);
  }
  .col {
    min-width: 0;
    overflow-y: auto;
    padding: 0 var(--s4) var(--s4);
    scrollbar-width: thin;
    scrollbar-color: var(--line) transparent;
  }
  .col + .col {
    border-left: 1px solid var(--line);
  }

  @media (max-width: 1000px) {
    .cs {
      height: auto;
    }
    .cols {
      display: block;
    }
    .col {
      overflow: visible;
    }
    .col + .col {
      border-left: 0;
      border-top: 1px solid var(--line);
    }
    .strip {
      grid-template-columns: 1fr 1fr;
    }
    .center {
      grid-column: 1 / -1;
      grid-row: 1;
      flex-direction: row;
      gap: var(--s3);
      padding-top: 0;
    }
    .port {
      width: 58px;
    }
    .port :global(.champ-icon) {
      width: 40px !important;
      height: 40px !important;
    }
  }

  @media (max-width: 680px) {
    .strip {
      grid-template-columns: 1fr;
    }
    .enemy ul,
    .enemy .bans {
      justify-content: flex-start;
    }
  }

  /* Pick and ban grids. */
  .grid {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(calc(var(--tile) + 18px), 1fr));
    gap: var(--s1);
  }
  .tile-btn {
    width: 100%;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 2px;
    padding: 6px 2px 4px;
    background: transparent;
    border: 1px solid transparent;
    border-radius: 6px;
    font-weight: 400;
  }
  .tile-btn:hover:not(:disabled) {
    border-color: var(--line);
    background: var(--panel);
  }
  .tile-btn.sel {
    border-color: var(--gold);
    background: color-mix(in srgb, var(--gold) 8%, transparent);
  }
  .duo-grid .tile-btn.sel {
    border-color: var(--duo);
    background: color-mix(in srgb, var(--duo) 10%, transparent);
  }
  .tn {
    font-size: var(--fs-xs);
    color: var(--muted);
    max-width: 100%;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .tile-btn .val {
    font-size: var(--fs-md);
    line-height: 1.1;
  }
  .why {
    margin-top: var(--s3);
    padding-left: var(--s3);
    border-left: 2px solid var(--gold);
  }
  .why-h {
    display: flex;
    align-items: baseline;
    gap: var(--s2);
  }
  .why .chip {
    margin-left: 0;
  }
  .why .sub {
    color: var(--muted);
    font-size: var(--fs-sm);
    line-height: 1.4;
    margin-top: 2px;
  }

  .focus {
    display: flex;
    align-items: center;
    gap: var(--s3);
    margin-bottom: var(--s2);
  }
  .focus .primary {
    margin-left: auto;
  }
  .fname {
    font-family: var(--font-num);
    font-size: var(--fs-lg);
  }
  .swap {
    color: var(--gold);
    font-weight: 600;
    margin: var(--s2) 0;
  }
  .pairicons {
    display: flex;
    gap: 2px;
  }
  .loadout {
    grid-template-columns: 56px minmax(0, 1fr) auto;
    align-items: start;
  }
  .kind {
    color: var(--muted);
    font-size: var(--fs-xs);
    padding-top: 3px;
  }
  .loadout .label {
    font-size: var(--fs-sm);
  }
  .loadout .icons {
    margin-bottom: 2px;
  }
  .choices {
    display: flex;
    flex-wrap: wrap;
    gap: var(--s1);
    margin-bottom: var(--s2);
  }
  .choice {
    display: inline-flex;
    flex-direction: column;
    align-items: center;
    gap: 1px;
    padding: 3px 4px 2px;
    background: none;
    border: 1px solid transparent;
    border-radius: 6px;
    opacity: 0.55;
    cursor: pointer;
  }
  .choice:has(:nth-child(3)) {
    flex-direction: row;
    flex-wrap: wrap;
    justify-content: center;
    max-width: 52px;
  }
  .choice:hover {
    opacity: 0.85;
  }
  .choice.on {
    opacity: 1;
    border-color: var(--gold);
    background: color-mix(in srgb, var(--gold) 8%, transparent);
  }
  .choice:focus-visible {
    outline: 2px solid var(--gold);
    outline-offset: 1px;
  }
  .share {
    width: 100%;
    text-align: center;
    font-size: 11px;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }
  .loadout .end .val {
    font-size: var(--fs-md);
  }
  .row-foot {
    display: flex;
    align-items: center;
    gap: var(--s3);
  }
  .imported {
    list-style: none;
    margin: 0 0 var(--s2);
    padding: 0;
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
    padding: var(--s3) 0;
    border-top: 1px solid var(--line);
  }
</style>
