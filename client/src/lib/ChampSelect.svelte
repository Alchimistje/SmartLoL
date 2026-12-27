<script lang="ts">
  import RoleIcon from "./RoleIcon.svelte";
  import type { ChampSelectView, ChampSuggestion, DraftAdvice, Loadout, LoadoutPick, SlotView } from "./types";
  import RunePage from "./RunePage.svelte";
  import { champName, champSelectAct, chooseLoadout, draftUi, importLoadout, pickedBranch, isTauri, optionIcons, store } from "./backend.svelte";
  import Panel from "./Panel.svelte";
  import ChampIcon from "./ChampIcon.svelte";
  import GameIcon from "./GameIcon.svelte";
  import BuildKey from "./BuildKey.svelte";
  import VsBadge from "./VsBadge.svelte";
  import BuildPath from "./BuildPath.svelte";
  import Tips from "./Tips.svelte";
  import DraftChat from "./DraftChat.svelte";
  import TeamComp from "./TeamComp.svelte";
  import DraftWeightsControl from "./DraftWeights.svelte";
  import DifficultyLine from "./Difficulty.svelte";
  import Lanes from "./Lanes.svelte";
  import { byLane, LANES } from "./roles";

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

  function shown(l: Loadout, p: LoadoutPick): LoadoutPick {
    const [sel, opts] = p.kind === "runes" ? [draftUi.runes[l.championId], l.runeOptions] : p.kind === "spells" ? [draftUi.spells[l.championId], l.spellOptions] : [undefined, []];
    return (sel && opts.find((o) => o.option === sel)) || (p.kind === "runes" && followed(l)) || p;
  }
  function choose(l: Loadout, o: LoadoutPick) {
    if (o.kind === "runes") draftUi.runes[l.championId] = o.option;
    else draftUi.spells[l.championId] = o.option;
    const saved = chooseLoadout(l.championId, o.kind === "runes" ? { runes: o.option } : { spells: o.option });
    // Spells go to the client on the click itself; a rune page waits for lock-in or Import.
    if (o.kind === "spells") void saved.then(() => setSpells());
  }
  let spellMsg = $state("");
  async function setSpells() {
    if (!canAct) return;
    try {
      const r = (await importLoadout(["spells"]))[0];
      spellMsg = r.ok ? "" : `Spells not set: ${r.message}`;
    } catch (e) {
      spellMsg = `Spells not set: ${e}`;
    }
  }
  /** The client has exactly this pair on D and F (either way round). */
  const mySpells = $derived.by(() => {
    const me = cs.myTeam.find((p) => p.isMe);
    return me ? [me.spell1Id, me.spell2Id].sort((a, b) => a - b).join("+") : "";
  });
  const inClient = (o: LoadoutPick) => o.option.split("+").map(Number).sort((a, b) => a - b).join("+") === mySpells;
  // A clicked 1st item brings its own rune shares and its most played keystone (same rule as the import).
  const branch = $derived(pickedBranch(draft?.build));
  const branchItem = $derived(draft?.build?.steps.find((s) => s.kind === "item1")?.options.find((o) => o.itemId === branch?.itemId)?.itemName);
  const branchFor = (l: Loadout) => (branch && draft?.build?.championId === l.championId && draft.build.role === l.role ? branch : undefined);
  function followed(l: Loadout): LoadoutPick | undefined {
    for (const k of branchFor(l)?.keystones ?? []) {
      const o = l.runeOptions.find((o) => keystoneOf(o.option) === k.keystone);
      if (o) return o;
    }
  }
  function runeShare(l: Loadout, o: LoadoutPick): string {
    const b = branchFor(l);
    if (!b?.keystones.length) return share(o.share);
    const k = b.keystones.find((k) => k.keystone === keystoneOf(o.option));
    return k ? share(k.share) : "<1%";
  }
  const keystoneOf = (option: string) => Number(option.split("|")[0]?.split(":")[1]?.split(",")[0] ?? 0);
  const spellNames = (label: string) => label.split(" + ").join(" and ");
  const share = (x: number) => `${Math.round(x * 100)}%`;

  let importing = $state(false);
  // (also filled by the import on lock-in, see Settings)
  const imported = $derived(draftUi.imported);
  const importedFor = $derived(draftUi.importedFor);
  const PART: Record<string, string> = { runes: "Runes", spells: "Spells", items: "Item set" };
  async function doImport(championId: number) {
    importing = true;
    try {
      draftUi.imported = await importLoadout(["runes", "spells", "items"]);
    } catch (e) {
      draftUi.imported = [{ part: "runes", ok: false, message: String(e) }];
    }
    draftUi.importedFor = championId;
    importing = false;
  }

  // Clicking a pick hovers it in the client; clicking a ban hovers it on my ban turn, and
  // the Ban button locks that ban. Picks are never locked from here (Riot policy).
  const canAct = $derived(store.snap.lcuConnected && !(isMock && isTauri));
  const myBanTurn = $derived(!!cs.currentAction?.isMine && cs.currentAction.kind === "ban");
  let banning = $state(false);
  let actMsg = $state<{ kind: "pick" | "ban"; text: string; bad: boolean } | null>(null);
  async function act(championId: number, kind: "pick" | "ban", lock = false) {
    if (!canAct) return;
    if (kind === "pick" && cs.myLocked) return;
    if (kind === "ban" && !myBanTurn) {
      actMsg = cs.bansLeft && banPhase ? { kind, text: "Not your turn to ban", bad: false } : null;
      return;
    }
    if (lock) banning = true;
    try {
      const r = await champSelectAct(championId, kind, lock);
      actMsg = lock ? { kind, text: `${champName(championId)} ${r}`, bad: false } : kind === "ban" ? { kind, text: "Not banned yet: press the button to lock it", bad: false } : null;
    } catch (e) {
      actMsg = { kind, text: String(e), bad: true };
    } finally {
      if (lock) banning = false;
    }
  }

  // Plain-text loadout for the duo to copy into their own client (we can only import into mine).
  let copied = $state<"" | "Copied ✓" | "Couldn't copy">("");
  async function copyForDuo(l: Loadout) {
    const lines = [`${l.championName || champName(l.championId)} ${role(l.role)} (SmartLoL)`];
    for (const p of l.picks) lines.push(`${KIND[p.kind] ?? p.kind}: ${p.label}`);
    copied = await navigator.clipboard.writeText(lines.join("\n")).then(() => "Copied ✓" as const, () => "Couldn't copy" as const);
    setTimeout(() => (copied = ""), 2000);
  }

  const guess = (id: number) => draft?.enemyRoles?.find((g) => g.championId === id);
  // Both teams always read top, jungle, mid, bot, support (enemies by their predicted lane).
  const allies = $derived(byLane(cs.myTeam, (p) => p.role));
  const foes = $derived(byLane(cs.theirTeam, (p) => (p.championId ? guess(p.championId)?.role : null)));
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

  // Champion whose reason shows under each grid. Mine follow what I hover in the client.
  let pickSel = $state(0);
  let banSel = $state(0);
  let duoSel = $state(0);
  const myHover = $derived(cs.myTeam.find((p) => p.isMe)?.hoverChampionId ?? 0);
  $effect(() => {
    if (myHover) pickSel = myHover;
  });
  $effect(() => {
    if (cs.myBanHover) banSel = cs.myBanHover;
  });
  let weightsOpen = $state(false);
  let weightsCustom = $state(false);

  // While bans run they come first; with none left to make, the ban list is over.
  const banPhase = $derived(cs.currentAction?.kind === "ban");
  const bansOver = $derived(!banPhase && !cs.bansLeft);
  // Before anyone shows a champion there is no comp or lane to read: the duo panel fills that column.
  const hasRead = $derived(!!draft?.comp || !!draft?.lanes?.length || !!draft?.curve);
  // The Build panel already lists these.
  const IN_BUILD = ["start", "core_path", "core1", "core2", "core3", "boots", "vs_comp"];

  // Once my champion is locked, my matchups take the place of the pick and ban lists.
  const myChamp = $derived(cs.myLocked ? (cs.myTeam.find((p) => p.isMe)?.championId ?? 0) : 0);

  const PHASE: Record<string, string> = { PLANNING: "Show your pick", BAN_PICK: "Bans and picks", FINALIZATION: "Final setup", GAME_STARTING: "Game starting" };
  const action = $derived(
    cs.currentAction
      ? cs.currentAction.isMine
        ? `Your turn to ${cs.currentAction.kind}`
        : `${cs.currentAction.isAlly ? "Ally" : "Enemy"} ${cs.currentAction.kind}`
      : (PHASE[cs.phase] ?? "Champion select"),
  );
</script>

{#snippet portrait(p: SlotView, ally: boolean, place: number)}
  {@const id = p.championId || p.hoverChampionId}
  {@const g = ally ? null : guess(p.championId)}
  {@const who = p.isMe ? "You" : p.isDuo ? "Duo" : ""}
  <li class="port" class:me={p.isMe} class:duo={p.isDuo} class:hover={!p.championId && !!p.hoverChampionId} title={[id ? champName(id) : "", who].filter(Boolean).join(" · ") || undefined}>
    <span class="face">
      <ChampIcon {id} size={52} />
      {#if ally && p.role}
        <span class="lane"><RoleIcon role={p.role} size={14} /></span>
      {:else if g}
        <span class="lane" title="predicted lane: {role(g.role)}, {Math.round(g.prob * 100)}% sure"><RoleIcon role={g.role} size={14} title="predicted lane: {role(g.role)}" />{g.prob < 0.9 ? "?" : ""}</span>
      {:else if !ally && !id && place < LANES.length}
        <span class="lane"><RoleIcon role={LANES[place]} size={14} /></span>
      {/if}
    </span>
    <span class="pn">{id ? champName(id) : who}</span>
  </li>
{/snippet}

{#snippet bans(ids: number[], hover: number)}
  <div class="bans">
    {#each ids as b, i (i)}<ChampIcon id={b} size={24} dim title="Banned: {champName(b)}" />{/each}
    {#if hover}<ChampIcon id={hover} size={24} dim title="Ban hover: {champName(hover)}" />{/if}
  </div>
{/snippet}

{#snippet grid(list: ChampSuggestion[], showRole: boolean, sel: number, set: (id: number) => void, kind: "pick" | "ban" | null = null, hovered = 0)}
  {#if list.length}
    {@const cur = list.find((s) => s.championId === sel) ?? list[0]}
    <ol class="grid">
      {#each list as s (s.championId)}
        <li>
          <button class="tile-btn" class:sel={s === cur} class:hovered={s.championId === hovered} aria-pressed={s === cur} onclick={() => { set(s.championId); if (kind) act(s.championId, kind); }} title={s.reason}>
            <ChampIcon id={s.championId} size={48} />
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
        <button class="primary ban-btn" onclick={() => act(cur.championId, "ban", true)} disabled={banning}>{banning ? "Banning…" : `Lock in ban: ${cur.championName}`}</button>
      {/if}
      {#if actMsg && actMsg.kind === kind}<div class="act" class:bad={actMsg.bad}>{actMsg.text}</div>{/if}
    </div>
  {:else}
    <div class="muted">No suggestions yet: the bundle has too few games for this role.</div>
  {/if}
{/snippet}

{#snippet pickPanel()}
  <Panel title="Picks" owner="me">
    {#snippet aside()}
      <span class="n" title="Win-probability points over an average pick in this draft">win chance, points</span>
      <button class="quiet" class:custom={weightsCustom} aria-expanded={weightsOpen} onclick={() => (weightsOpen = !weightsOpen)}>{weightsCustom ? "Weights (custom)" : "Weights"}</button>
    {/snippet}
    <DraftWeightsControl bare bind:open={weightsOpen} bind:custom={weightsCustom} />
    {#if draft?.difficulty}<DifficultyLine d={draft.difficulty} />{/if}
    {@render grid(draft?.picks ?? [], !cs.myRole, pickSel, (id) => (pickSel = id), "pick", myHover)}
    {#if draft?.myPick && !draft.picks.some((p) => p.championId === draft.myPick?.championId)}
      {@const mp = draft.myPick}
      <div class="mypick">
        <ChampIcon id={mp.championId} size={40} />
        <div>
          <b>{mp.championName}</b> <span class="n">your hover, not in the list · {mp.sampleSize ? `n=${mp.sampleSize}` : "no data"}</span>
          <div class="sub">{mp.reason}</div>
        </div>
        {#if mp.sampleSize}<span class="val" class:neg={mp.deltaWp < 0}>{pct(mp.deltaWp)}</span>{/if}
      </div>
    {/if}
  </Panel>
{/snippet}

{#snippet banPanel()}
  <Panel title="Bans">
    {@render grid(draft?.bans ?? [], true, banSel, (id) => (banSel = id), "ban", cs.myBanHover)}
  </Panel>
{/snippet}

{#snippet duoPanel()}
  {#if draft?.duo}
    {@const d = draft.duo}
    <Panel title="Duo" owner="duo">
      {#snippet aside()}
        <span class="who" title={d.riotId ?? undefined}>
          {#if d.championId}<ChampIcon id={d.championId} size={24} /> {champName(d.championId)}{:else}<span class="n">no pick yet</span>{/if}
          <RoleIcon role={d.role} size={14} />
          {#if d.locked}<span class="n">locked</span>{/if}
        </span>
      {/snippet}
      {#if d.swap}<p class="swap">{d.swap}</p>{/if}
      {#if d.pairs.length}
        <h3>Best pairs, you + duo</h3>
        <ul class="rows">
          {#each d.pairs as pr, i (i)}
            <li class="row pair">
              <div class="pairicons"><ChampIcon id={pr.meChampionId} size={28} /><ChampIcon id={pr.duoChampionId} size={28} /></div>
              <div class="name">{champName(pr.meChampionId)} + {champName(pr.duoChampionId)}</div>
              <span class="n" title="Part of the total that comes from the pairing">synergy {pct(pr.synergyPp)}</span>
              <span class="val" class:neg={pr.deltaWp < 0}>{pct(pr.deltaWp)}</span>
            </li>
          {/each}
        </ul>
      {/if}
      {#if !d.locked && d.picks.length}
        <h3>Picks for duo</h3>
        <div class="duo-grid">{@render grid(d.picks, false, duoSel, (id) => (duoSel = id), null, d.championId)}</div>
      {/if}
      {#if d.loadout}
        {@const l = d.loadout}
        <ul class="rows">
          {#each l.picks.filter((p) => ["runes", "spells", "core_path", "vs_comp", "boots"].includes(p.kind)) as p (p.kind)}
            {@const icons = optionIcons(p.kind, p.option)}
            <li class="row loadout">
              <span class="kind">{KIND[p.kind] ?? p.kind}</span>
              {#if icons.length}
                <div class="icons" title={p.label}>{#each icons as src, i (i)}<GameIcon {src} size={p.kind === "runes" ? 22 : 28} title={p.label} />{/each}{#if p.vs}<VsBadge vs={p.vs} />{/if}</div>
              {:else}<div class="label">{p.label}</div>{/if}
              <div class="end"><span class="val" class:neg={p.wpa < 0}>{pct(p.wpa)}</span><span class="n">n={p.games}</span></div>
            </li>
          {/each}
        </ul>
        <div class="foot row-foot">
          <button onclick={() => copyForDuo(l)}>{copied || "Copy for duo"}</button>
          <span class="n">for party chat</span>
        </div>
      {/if}
    </Panel>
  {/if}
{/snippet}

<div class="cs">
  <div class="strip">
    <div class="team ally">
      <ul>{#each allies as p, i (p.cellId)}{@render portrait(p, true, i)}{/each}</ul>
      {@render bans(cs.myBans, cs.myBanHover)}
    </div>
    <div class="center">
      <span class="action" class:mine={cs.currentAction?.isMine}>{action}</span>
      {#if isMock}<span class="mock">sample data</span>{/if}
    </div>
    <div class="team enemy">
      <ul>{#each foes as p, i (p.cellId)}{@render portrait(p, false, i)}{/each}</ul>
      {@render bans(cs.theirBans, 0)}
    </div>
  </div>

  {#if !cs.onRift}
    <p class="muted off-rift">Draft advice covers Summoner's Rift. For this mode SmartLoL only shows the teams.</p>
  {:else}
  <div class="cols">
    <div class="col">
      {#if myChamp}
        {@const mp = draft?.myPick?.championId === myChamp ? draft.myPick : null}
        {#if draft?.difficulty || mp?.reason}
          <Panel title="Your matchups" owner="me">
            {#snippet aside()}
              {#if mp?.sampleSize}<span class="n">win chance, points</span><span class="val" class:neg={mp.deltaWp < 0} title="Win-chance points over an average pick in this draft">{pct(mp.deltaWp)}</span>{/if}
            {/snippet}
            {#if draft?.difficulty}<DifficultyLine d={draft.difficulty} />{/if}
            {#if mp?.reason}<p class="pick-why">{mp.reason}</p>{/if}
          </Panel>
        {/if}
        {#if tipsTrigger}<Tips trigger={tipsTrigger} keep />{/if}
      {:else}
        {#if banPhase}{@render banPanel()}{/if}
        {@render pickPanel()}
        {#if !banPhase && !bansOver}{@render banPanel()}{/if}
      {/if}
      {#if hasRead}{@render duoPanel()}{/if}

      {#if !isMock && store.snap.bundle}
        <div class="n meta">
          patch {store.snap.bundle.patch} · {store.snap.bundle.games.toLocaleString()} games{store.snap.bundle.hasProfile ? " · your profile" : ""} · {store.snap.draftMs.toFixed(1)} ms
        </div>
      {/if}
    </div>

    <div class="col">
      {#if !hasRead}{@render duoPanel()}{/if}
      {#if draft?.comp}
        <TeamComp comp={draft.comp} trigger={compTrigger} />
      {/if}
      {#if draft?.lanes?.length || draft?.curve}
        <Lanes lanes={draft?.lanes ?? []} curve={draft?.curve ?? null} myRole={cs.myRole} />
      {/if}
      <DraftChat disabled={isMock && isTauri} />
    </div>

    <div class="col">
      <Panel title="Loadout" owner="me">
        {#snippet aside()}
          {#if draft?.loadout}
            {@const l = draft.loadout}
            <span class="who" title="{l.sampleSize} games"><ChampIcon id={l.championId} size={24} /> {l.championName || champName(l.championId)} <RoleIcon role={l.role} size={14} /></span>
            <button
              class="primary"
              disabled={isMock || importing || !store.snap.lcuConnected}
              title={isMock ? "Needs a real stats bundle" : "Adds a SmartLoL rune page (selected) and item set and sets your spells. Replaces earlier SmartLoL pages; with no free slot, your least recently changed page."}
              onclick={() => doImport(l.championId)}>{importing ? "Importing…" : "Import"}</button>
          {/if}
        {/snippet}
        {#if draft?.loadout}
          {@const l = draft.loadout}
          {#if imported.length && importedFor === l.championId}
            <ul class="imported">
              {#each imported as r, i (i)}
                <li class:bad={!r.ok}><b>{r.ok ? "✓" : "✗"} {PART[r.part]}</b> <span class="n">{r.message}</span></li>
              {/each}
            </ul>
          {/if}
          {@const sp0 = l.picks.find((p) => p.kind === "spells")}
          {#if sp0}
            {@const sp = shown(l, sp0)}
            {@const spOpts = l.spellOptions.length ? l.spellOptions : [sp]}
            <div class="spells" role="radiogroup" aria-label="Summoner spells">
              {#each spOpts as o (o.option)}
                {@const on = o.option === sp.option}
                <button class="spell" class:on role="radio" aria-checked={on}
                  title="{o.label} · {pct(o.wpa)} WPA · {(o.winRate * 100).toFixed(0)}% wins · n={o.games}"
                  onclick={() => choose(l, o)}>
                  <span class="pair-icons">{#each optionIcons("spells", o.option) as src, j (j)}<GameIcon {src} size={on ? 48 : 28} title={o.label} />{/each}{#if o.vs}<VsBadge vs={o.vs} size={on ? 22 : 17} />{/if}</span>
                  {#if on}<b class="spell-name">{spellNames(o.label)}</b>{/if}
                  {#if on && canAct}<span class="set" class:yes={inClient(o)}>{inClient(o) ? "✓ set in client" : "click to set"}</span>{/if}
                  {#if o.share}<span class="share">{share(o.share)}{on ? " play this" : ""}</span>{/if}
                </button>
              {/each}
            </div>
            {#if spellMsg}<div class="act bad">{spellMsg}</div>{/if}
          {/if}
          <ul class="rows">
            {#each l.picks.filter((p) => p.kind !== "spells" && p.kind !== "keystone" && !(draft?.build && IN_BUILD.includes(p.kind))) as p0 (p0.kind)}
              {@const p = shown(l, p0)}
              {@const icons = optionIcons(p.kind, p.option)}
              {@const opts = p.kind === "runes" ? l.runeOptions : []}
              <li class="row loadout">
                <span class="kind">{KIND[p.kind] ?? p.kind}</span>
                <div>
                  {#if opts.length > 1}
                    <div class="choices" role="radiogroup" aria-label="Keystone">
                      {#each opts as o, i (i)}
                        {@const on = o.option === p.option}
                        <button class="choice" class:on role="radio" aria-checked={on}
                          title="{o.label} · {pct(o.wpa)} WPA · {(o.winRate * 100).toFixed(0)}% · n={o.games}"
                          onclick={() => choose(l, o)}>
                          <span class="key-icon"><GameIcon src={optionIcons("keystone", String(keystoneOf(o.option)))[0] ?? ""} size={26} title={o.label} />{#if o.vs}<VsBadge vs={o.vs} />{/if}</span>
                          <span class="share">{p.kind === "runes" ? runeShare(l, o) : share(o.share)}</span>
                        </button>
                      {/each}
                    </div>
                    {#if p.kind === "runes" && draft?.build?.branches.length}<div class="n with-item">{branchItem && branchFor(l)?.keystones.length ? `with ${branchItem} first` : "all builds"}</div>{/if}
                  {/if}
                  {#if p.kind === "runes"}
                    <RunePage option={p.option} label={p.label} />
                  {:else if icons.length}
                    <div class="icons" title={p.label}>{#each icons as src, i (i)}<GameIcon {src} title={p.label} />{/each}</div>
                  {:else}
                    <div class="label">{p.label}</div>
                  {/if}
                </div>
                <div class="end">
                  <span class="val" class:neg={p.wpa < 0} title="WPA: win-probability points over the expected result">{pct(p.wpa)}</span>
                  <span class="n">{(p.winRate * 100).toFixed(0)}% · n={p.games}</span>
                </div>
              </li>
            {/each}
          </ul>
          {@const vs = [...l.runeOptions, ...l.spellOptions].find((o) => o.vs)?.vs}
          {#if vs}<div class="n vs-key"><VsBadge {vs} size={14} corner={false} /> picked more vs {vs.championName}</div>{/if}
        {:else}
          <div class="muted">Hover or pick a champion to see runes, spells and build.</div>
        {/if}
      </Panel>

      {#if draft?.build}
        <Panel title="Build" owner="me">
          {#snippet aside()}<BuildKey path={draft.build} />{/snippet}
          <BuildPath path={draft.build} />
        </Panel>
      {/if}

      {#if draft?.scout?.enemies.length}
        <Panel title="Enemy first items">
          {#snippet aside()}<span class="n">average minute</span>{/snippet}
          <ul class="spikes">
            {#each byLane(draft.scout.enemies, (e) => e.role) as e, i (i)}
              <li title="{e.championName} · {role(e.role)} · {e.damage}{e.firstItemMin != null ? ` · ${e.firstItemGames} games` : ''}">
                <ChampIcon id={e.championId} size={40} />
                <b class="num">{e.firstItemMin != null ? `${Math.round(e.firstItemMin)}′` : "–"}</b>
                {#if e.firstItemMin != null}<span class="n">n={e.firstItemGames}</span>{/if}
              </li>
            {/each}
          </ul>
        </Panel>
      {/if}
      {#if tipsTrigger && !myChamp}
        <Tips trigger={tipsTrigger} keep />
      {/if}
    </div>
  </div>
  {/if}
</div>

<style>
  .cs {
    height: 100%;
    display: flex;
    flex-direction: column;
  }

  .off-rift {
    margin: 0;
    padding: var(--s4);
  }

  /* Team strip: allies left, enemies right, the turn in between. */
  .strip {
    display: grid;
    grid-template-columns: 1fr auto 1fr;
    align-items: center;
    gap: var(--s4);
    padding: var(--s2) var(--s4);
    border-bottom: 1px solid var(--line);
    background: linear-gradient(90deg, color-mix(in srgb, var(--ally) 9%, transparent), transparent 35%, transparent 65%, color-mix(in srgb, var(--enemy) 9%, transparent));
  }
  .team {
    display: flex;
    align-items: flex-start;
    gap: var(--s4);
    min-width: 0;
  }
  .team.enemy {
    flex-direction: row-reverse;
  }
  .team ul {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    gap: var(--s2);
  }
  .enemy .bans {
    justify-content: flex-end;
  }
  .port {
    width: 66px;
    display: flex;
    flex-direction: column;
    align-items: center;
    text-align: center;
    min-width: 0;
  }
  .face {
    position: relative;
    display: block;
    line-height: 0;
  }
  /* Lane badge on the portrait's corner, so the name keeps its own line. */
  .lane {
    position: absolute;
    right: -5px;
    bottom: -3px;
    display: flex;
    align-items: center;
    padding: 2px;
    border-radius: 4px;
    background: var(--bg);
    color: var(--muted);
    font-size: 11px;
    line-height: 14px;
  }
  .port.me .lane {
    color: var(--me);
  }
  .port.duo .lane {
    color: var(--duo);
  }
  .ally .port :global(.champ-icon) {
    box-shadow: 0 0 0 1px color-mix(in srgb, var(--ally) 50%, transparent);
  }
  .enemy .port :global(.champ-icon) {
    box-shadow: 0 0 0 1px color-mix(in srgb, var(--enemy) 50%, transparent);
  }
  .port.me :global(.champ-icon) {
    box-shadow: 0 0 0 2px var(--me);
  }
  .port.duo :global(.champ-icon) {
    box-shadow: 0 0 0 2px var(--duo);
  }
  .port.hover :global(.champ-icon),
  .port.hover .pn {
    opacity: 0.5;
  }
  .pn {
    font-family: var(--font-num);
    font-size: var(--fs-sm);
    line-height: 18px;
    height: 18px;
    margin-top: 4px;
    max-width: 100%;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  /* Five bans stack 3 + 2 beside the team instead of taking a row of their own. */
  .bans {
    display: flex;
    flex-wrap: wrap;
    align-content: flex-start;
    gap: 4px;
    width: 80px;
  }
  .center {
    display: flex;
    flex-direction: column;
    align-items: center;
  }
  .action {
    font-family: var(--font-num);
    font-size: var(--fs-lg);
    color: var(--muted);
    white-space: nowrap;
  }
  .action.mine {
    font-size: var(--fs-xl);
    color: var(--gold);
  }
  .ban-btn {
    grid-area: 1 / 2 / 3 / 3;
    align-self: center;
  }
  .act {
    margin-top: var(--s1);
    font-size: var(--fs-xs);
    color: var(--muted);
  }
  .with-item {
    margin-top: var(--s1);
  }
  .pick-why {
    margin: 0;
    color: var(--muted);
    font-size: var(--fs-sm);
    line-height: 1.4;
  }
  .act.bad {
    color: var(--enemy);
  }
  .mypick {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: center;
    gap: var(--s3);
    margin-top: var(--s3);
  }
  .mypick .sub {
    color: var(--muted);
    font-size: var(--fs-sm);
    line-height: 1.4;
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
    container-type: inline-size;
    min-width: 0;
    overflow-y: auto;
    padding: 0 var(--s4) var(--s4);
    scrollbar-width: thin;
    scrollbar-color: var(--line) transparent;
    scrollbar-gutter: stable;
  }
  .col + .col {
    border-left: 1px solid var(--line);
  }

  /* Same title height in every section, so the columns line up. */
  .col > :global(section > header) {
    min-height: 28px;
  }
  .col > :global(section > header button) {
    padding-block: 3px;
  }

  @media (max-width: 1100px) {
    .port {
      width: 62px;
    }
    .team {
      gap: var(--s2);
    }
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
      justify-content: center;
      gap: var(--s3);
    }
    .port {
      width: 58px;
    }
    .team,
    .team.enemy {
      flex-direction: column;
      gap: var(--s2);
    }
    .team.enemy {
      align-items: flex-end;
    }
    .bans {
      width: auto;
    }
    .col {
      scrollbar-gutter: auto;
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
    .team.enemy {
      align-items: flex-start;
    }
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
    grid-template-columns: repeat(6, minmax(0, 1fr));
    gap: var(--s1);
  }
  @container (max-width: 335px) {
    .grid {
      grid-template-columns: repeat(4, minmax(0, 1fr));
    }
  }
  @container (min-width: 700px) {
    .grid {
      grid-template-columns: repeat(auto-fill, 72px);
    }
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
  .tile-btn.hovered :global(.champ-icon) {
    box-shadow: 0 0 0 2px var(--me);
  }
  .duo-grid .tile-btn.hovered :global(.champ-icon) {
    box-shadow: 0 0 0 2px var(--duo);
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
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    column-gap: var(--s3);
    margin-top: var(--s2);
    padding: 0 6px;
  }
  .why-h,
  .why .sub {
    grid-column: 1;
  }
  .why .act {
    grid-column: 1 / -1;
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

  .who {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-weight: 600;
    white-space: nowrap;
  }
  .who + .primary {
    margin-left: var(--s2);
  }
  .quiet {
    padding: 0 0 0 var(--s2);
    background: none;
    border: 0;
    color: var(--text);
    font-size: var(--fs-xs);
  }
  .quiet:hover,
  .quiet.custom {
    color: var(--gold);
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
  /* An option marked for this opponent must stay readable while not chosen. */
  .choice:not(.on):has(:global(.vs-badge)),
  .spell:not(.on):has(:global(.vs-badge)) {
    opacity: 0.85;
  }
  .key-icon,
  .pair-icons,
  .loadout .icons {
    position: relative;
  }
  .key-icon {
    display: inline-flex;
  }
  .loadout .icons {
    width: fit-content;
  }
  .vs-key {
    display: flex;
    align-items: center;
    gap: 5px;
    margin-top: var(--s2);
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
  /* The chosen pair is the largest thing in the panel; the alternatives stay small beside it. */
  .spells {
    display: flex;
    flex-wrap: wrap;
    align-items: stretch;
    gap: var(--s2);
    margin-bottom: var(--s3);
  }
  .spell {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 3px;
    padding: var(--s2);
    background: none;
    border: 1px solid var(--line);
    border-radius: 6px;
  }
  .spell:not(.on) {
    opacity: 0.65;
  }
  .spell:not(.on):hover {
    opacity: 1;
  }
  .spell.on {
    padding: var(--s2) var(--s3);
    border-color: var(--gold);
    background: color-mix(in srgb, var(--gold) 8%, transparent);
  }
  .pair-icons {
    display: flex;
    gap: 3px;
  }
  .spell.on .pair-icons {
    gap: 6px;
  }
  .spell-name {
    font-size: var(--fs-md);
  }
  .set {
    font-size: var(--fs-xs);
    font-weight: 400;
    color: var(--gold);
  }
  .set.yes {
    color: var(--good);
  }
  .spell .share {
    font-weight: 400;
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
  .pair {
    grid-template-columns: auto minmax(0, 1fr) auto 44px;
    padding: 5px 0;
  }
  .pair > .val {
    text-align: right;
  }
  .spikes {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    grid-template-columns: repeat(5, minmax(0, 1fr));
  }
  .spikes li {
    display: flex;
    flex-direction: column;
    align-items: center;
  }
  .spikes b {
    margin-top: 4px;
  }
  .meta {
    padding: var(--s3) 0;
    border-top: 1px solid var(--line);
  }
</style>
