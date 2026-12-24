<script lang="ts">
  import Info from "./Info.svelte";
  import RoleIcon from "./RoleIcon.svelte";
  import type { ChampOption, CurvePoint, Fight, MatchupReport, MyRecord } from "./types";
  import Panel from "./Panel.svelte";
  import ChampIcon from "./ChampIcon.svelte";
  import { matchupNav, matchupReport } from "./backend.svelte";
  import { daysAgo } from "./clock.svelte";

  // Lane matchup detail: one champion against one lane opponent. Patch numbers come from everyone's
  // games (shrunk towards both champions' usual lanes when the matchup is rare); the record is mine.
  const start = matchupNav.target ?? { role: "", me: 0, enemy: 0 };
  let role = $state(start.role);
  let me = $state(start.me);
  let enemy = $state(start.enemy);
  let rep = $state<MatchupReport | null>(null);
  let failed = $state("");
  let seq = 0;
  let resolved = "";

  async function load(key: string) {
    const my = ++seq;
    let r: MatchupReport;
    try {
      r = await matchupReport({ role, me, enemy });
    } catch (e) {
      if (my === seq) failed = String(e);
      return;
    }
    if (my !== seq) return;
    rep = r;
    failed = "";
    // adopt the defaults the backend picked without loading again
    resolved = `${r.role}|${r.me}|${r.enemy}`;
    if (key !== resolved) {
      role = r.role;
      me = r.me;
      enemy = r.enemy;
    }
  }
  $effect(() => {
    const key = `${role}|${me}|${enemy}`;
    if (key !== resolved) load(key);
  });

  function setRole(r: string) {
    role = r;
    me = 0;
    enemy = 0;
  }

  const ROLES: [string, string][] = [["TOP", "Top"], ["JUNGLE", "Jungle"], ["MIDDLE", "Mid"], ["BOTTOM", "Bot"], ["UTILITY", "Support"]];
  const sgn = (x: number, d = 0) => `${x > 0 ? "+" : x < 0 ? "−" : ""}${Math.abs(x).toFixed(d)}`;
  const pct = (x: number) => `${Math.round(x * 100)}%`;
  const wl = (r: MyRecord) => `${r.wins}–${r.games - r.wins}`;
  const wr = (r: MyRecord) => (r.games ? Math.round((r.wins / r.games) * 100) : 0);
  const date = (ms: number) => new Date(ms).toLocaleDateString(undefined, { day: "numeric", month: "short", year: "numeric" });
  const ago = (ms: number) => {
    const d = daysAgo(ms);
    return d <= 0 ? "today" : d === 1 ? "yesterday" : d < 60 ? `${d} days ago` : date(ms);
  };
  const played = (opts: ChampOption[]) => opts.filter((o) => o.games > 0);
  const others = (opts: ChampOption[]) => [...opts.filter((o) => o.games === 0)].sort((a, b) => a.name.localeCompare(b.name));

  // Gold curve chart geometry
  const W = 520;
  const H = 180;
  const PAD = { l: 44, r: 10, t: 10, b: 22 };
  function scale(pts: CurvePoint[], usual: CurvePoint[]) {
    const all = [...pts, ...usual];
    const minM = Math.min(...all.map((p) => p.minute));
    const maxM = Math.max(...all.map((p) => p.minute));
    const top = Math.max(400, ...all.map((p) => Math.abs(p.gd)));
    const lim = Math.ceil(top / 200) * 200;
    const x = (m: number) => PAD.l + ((m - minM) / Math.max(1, maxM - minM)) * (W - PAD.l - PAD.r);
    const y = (g: number) => PAD.t + ((lim - g) / (2 * lim)) * (H - PAD.t - PAD.b);
    return { x, y, lim, minM, maxM };
  }
  const path = (pts: CurvePoint[], x: (m: number) => number, y: (g: number) => number) =>
    pts.map((p, i) => `${i ? "L" : "M"}${x(p.minute).toFixed(1)},${y(p.gd).toFixed(1)}`).join(" ");
  const area = (pts: CurvePoint[], x: (m: number) => number, y: (g: number) => number) =>
    pts.length ? `${path(pts, x, y)} L${x(pts[pts.length - 1].minute).toFixed(1)},${y(0).toFixed(1)} L${x(pts[0].minute).toFixed(1)},${y(0).toFixed(1)} Z` : "";

  // snippet text (snippets don't see the `rep` null check)
  const laneAside = $derived.by(() => {
    const n = Math.max(rep?.fight?.games ?? 0, rep?.forecast?.games ?? 0);
    return n ? `${n} games of this matchup` : "estimated from both champions";
  });
  const enemyName = $derived(rep?.enemyName ?? "");
  const roleLabel = $derived(ROLES.find((r) => r[0] === rep?.role)?.[1] ?? rep?.role ?? "");

  const verdict = (f: Fight) => {
    const d = f.killFirst - f.deathFirst;
    if (Math.abs(d) < 0.04) return "Early kills go either way.";
    return d > 0 ? "You usually draw first blood in this lane." : "They usually draw first blood in this lane.";
  };
</script>

<div class="bar">
  <div class="roles" role="group" aria-label="Role">
    {#each ROLES as [r, label] (r)}
      <button class:active={role === r} onclick={() => setRole(r)} title={label} aria-label={label}>{#if r}<RoleIcon role={r} size={18} title={label} />{:else}{label}{/if}</button>
    {/each}
  </div>
  {#if rep}
    <label class="pick">
      {#if me}<ChampIcon id={me} size={30} />{/if}
      <select bind:value={me} aria-label="Your champion">
        <option value={0} disabled>Your champion</option>
        {#if played(rep.myChampions).length}
          <optgroup label="Played in this role">
            {#each played(rep.myChampions) as c (c.id)}<option value={c.id}>{c.name} ({c.games})</option>{/each}
          </optgroup>
        {/if}
        <optgroup label="Others">
          {#each others(rep.myChampions) as c (c.id)}<option value={c.id}>{c.name}</option>{/each}
        </optgroup>
      </select>
    </label>
    <span class="vs">vs</span>
    <label class="pick">
      {#if enemy}<ChampIcon id={enemy} size={30} />{/if}
      <select bind:value={enemy} aria-label="Lane opponent">
        <option value={0} disabled>Lane opponent</option>
        {#if played(rep.enemyChampions).length}
          <optgroup label="Faced in this role">
            {#each played(rep.enemyChampions) as c (c.id)}<option value={c.id}>{c.name} ({c.games})</option>{/each}
          </optgroup>
        {/if}
        <optgroup label="Others">
          {#each others(rep.enemyChampions) as c (c.id)}<option value={c.id}>{c.name}</option>{/each}
        </optgroup>
      </select>
    </label>
  {/if}
</div>

{#if !rep}
  <p class="muted">{failed || "Loading…"}</p>
{:else}
  {#if rep.note}<p class="muted note">{rep.note}</p>{/if}
  <div class="cols">
    <div>
      <Panel title="The lane this patch">
        {#snippet aside()}<span class="n">{laneAside}</span>{/snippet}
        {#if rep.winChance !== null}
          <div class="headline">
            <span class="num big" class:good={rep.winChance >= 0.5} class:neg={rep.winChance < 0.5}>{pct(rep.winChance)}</span>
            <span class="n">
              win chance from this lane alone
              {#if rep.counterPp !== null && Math.abs(rep.counterPp) >= 0.5}
                · the matchup itself is worth {sgn(rep.counterPp, 1)} points
              {/if}
            </span>
          </div>
        {/if}
        {#if rep.forecast}
          {@const f = rep.forecast}
          <div class="split">
            <div><span class="k">Gold at 15</span><b class="num" class:neg={f.gd15 < 0}>{sgn(f.gd15)}</b></div>
            <div><span class="k">CS</span><b class="num" class:neg={f.csd15 < 0}>{sgn(f.csd15, 1)}</b></div>
            <div><span class="k">XP</span><b class="num" class:neg={f.xpd15 < 0}>{sgn(f.xpd15)}</b></div>
            <div><span class="k">Ahead at 15</span><b class="num plain">{pct(f.ahead15)}</b></div>
          </div>
        {/if}
        {#if rep.fight}
          {@const f = rep.fight}
          {@const u = rep.fightUsual}
          <h3>Kills before {rep.laneEndMin} min</h3>
          <div class="duel" aria-label="First kill between you">
            <span class="seg us" style="width:{f.killFirst * 100}%" title="{rep.meName} kills first">{f.killFirst >= 0.12 ? pct(f.killFirst) : ""}</span>
            <span class="seg none" style="width:{Math.max(0, 1 - f.killFirst - f.deathFirst) * 100}%" title="No kill between you">{1 - f.killFirst - f.deathFirst >= 0.15 ? `${pct(1 - f.killFirst - f.deathFirst)} none` : ""}</span>
            <span class="seg them" style="width:{f.deathFirst * 100}%" title="{rep.enemyName} kills first">{f.deathFirst >= 0.12 ? pct(f.deathFirst) : ""}</span>
          </div>
          <div class="legend-row n"><span>{rep.meName} kills first</span><span>{rep.enemyName} kills first</span></div>
          <p class="verdict">{verdict(f)}</p>
          <table>
            <thead><tr><th></th><th class="r">This matchup</th>{#if u}<th class="r">{rep.meName} usually</th>{/if}</tr></thead>
            <tbody>
              <tr><td>Solo kills per game</td><td class="r num">{f.soloKills.toFixed(2)}</td>{#if u}<td class="r num n">{u.soloKills.toFixed(2)}</td>{/if}</tr>
              <tr><td>Solo deaths per game</td><td class="r num">{f.soloDeaths.toFixed(2)}</td>{#if u}<td class="r num n">{u.soloDeaths.toFixed(2)}</td>{/if}</tr>
              <tr><td>You get first blood</td><td class="r num">{pct(f.firstBlood)}</td>{#if u}<td class="r num n">{pct(u.firstBlood)}</td>{/if}</tr>
              <tr><td>You give first blood</td><td class="r num">{pct(f.firstBloodDied)}</td>{#if u}<td class="r num n">{pct(u.firstBloodDied)}</td>{/if}</tr>
            </tbody>
          </table>
        {/if}
      </Panel>

      {#if rep.curve.length}
        {@const s = scale(rep.curve, rep.curveUsual)}
        <Panel title="Gold difference by minute">
          {#snippet aside()}<span class="n"><span class="key me"></span>vs {enemyName} <span class="key usual"></span>vs anyone</span>{/snippet}
          <svg viewBox="0 0 {W} {H}" class="chart" role="img" aria-label="Gold difference to {rep.enemyName} by minute">
            {#each [-s.lim, -s.lim / 2, 0, s.lim / 2, s.lim] as g (g)}
              <line x1={PAD.l} x2={W - PAD.r} y1={s.y(g)} y2={s.y(g)} class:zero={g === 0} class="grid" />
              <text x={PAD.l - 6} y={s.y(g) + 4} class="ylab">{g === 0 ? "0" : sgn(g)}</text>
            {/each}
            {#each rep.curve as p (p.minute)}
              <text x={s.x(p.minute)} y={H - 6} class="xlab">{p.minute}</text>
            {/each}
            <clipPath id="above"><rect x="0" y="0" width={W} height={s.y(0)} /></clipPath>
            <clipPath id="below"><rect x="0" y={s.y(0)} width={W} height={H} /></clipPath>
            <path d={area(rep.curve, s.x, s.y)} class="area us" clip-path="url(#above)" />
            <path d={area(rep.curve, s.x, s.y)} class="area them" clip-path="url(#below)" />
            {#if rep.curveUsual.length}<path d={path(rep.curveUsual, s.x, s.y)} class="line usual" />{/if}
            <path d={path(rep.curve, s.x, s.y)} class="line me" />
            {#each rep.curve as p (p.minute)}
              <circle cx={s.x(p.minute)} cy={s.y(p.gd)} r="3" class="pt" class:neg={p.gd < 0}>
                <title>{p.minute} min: {sgn(p.gd)} gold{p.games ? ` (${p.games} games)` : " (estimated)"}</title>
              </circle>
            {/each}
          </svg>
          <Info text="Your gold minus your lane opponent's, this patch. Above the line you're ahead." />
        </Panel>
      {/if}
    </div>

    <div>
      <Panel title={rep.enemyName ? `You vs ${rep.enemyName}` : "Your record"}>
        {#if rep.record.games === 0}
          <p class="muted">{rep.enemyName ? `No stored games against ${rep.enemyName} in this role yet.` : "Pick a lane opponent."}</p>
        {:else}
          <div class="headline">
            <span class="num big">{wl(rep.record)}</span>
            <span class="wr num">{wr(rep.record)}%</span>
            <span class="n">in {rep.record.games} game{rep.record.games === 1 ? "" : "s"}{rep.recordWith.games && rep.recordWith.games !== rep.record.games ? `, ${wl(rep.recordWith)} on ${rep.meName}` : ""}</span>
          </div>
          {#if rep.record.timelineGames}
            <div class="split">
              {#if rep.record.gd15 !== null}<div><span class="k">Your gold at 15</span><b class="num" class:neg={rep.record.gd15 < 0}>{sgn(rep.record.gd15)}</b></div>{/if}
              <div><span class="k">Kills on them</span><b class="num plain">{rep.record.laneKills?.toFixed(1)}</b></div>
              <div><span class="k">Deaths to them</span><b class="num plain">{rep.record.laneDeaths?.toFixed(1)}</b></div>
              <span class="n">per game before {rep.laneEndMin} min, {rep.record.timelineGames} with a timeline</span>
            </div>
          {/if}
          <table class="recent">
            <thead><tr><th colspan="2">Last games</th><th></th><th class="r">Gold at 15</th><th class="r">K / D vs them</th><th></th></tr></thead>
            <tbody>
              {#each rep.recent as g (g.matchId)}
                <tr>
                  <td class="ic"><ChampIcon id={g.championId} size={22} /></td>
                  <td>{g.championName}</td>
                  <td><span class="res" class:w={g.win}>{g.win ? "Win" : "Loss"}</span></td>
                  <td class="r num" class:good={(g.gd15 ?? 0) > 0} class:bad={(g.gd15 ?? 0) < 0}>{g.gd15 === null ? "–" : sgn(g.gd15)}</td>
                  <td class="r num">{g.laneKills === null ? "–" : `${g.laneKills} / ${g.laneDeaths}`}</td>
                  <td class="n">{ago(g.startTs)}</td>
                </tr>
              {/each}
            </tbody>
          </table>
        {/if}
      </Panel>

      <Panel title="Opponents you've faced most">
        {#snippet aside()}<span class="n">{roleLabel}, all stored games</span>{/snippet}
        {#if rep.faced.length === 0}
          <p class="muted">No stored games in this role.</p>
        {:else}
          <table>
            <thead><tr><th colspan="2">Opponent</th><th class="r">Games</th><th class="r">W–L</th><th class="r">Win %</th><th class="r">Gold at 15</th><th>Last</th></tr></thead>
            <tbody>
              {#each rep.faced as f (f.enemyId)}
                <tr class="pickable" class:sel={f.enemyId === enemy} onclick={() => (enemy = f.enemyId)}
                  title="Show {f.enemyName}">
                  <td class="ic"><ChampIcon id={f.enemyId} size={22} /></td>
                  <td>{f.enemyName}</td>
                  <td class="r num">{f.record.games}</td>
                  <td class="r num">{wl(f.record)}</td>
                  <td class="r num" class:good={wr(f.record) >= 55 && f.record.games >= 3} class:bad={wr(f.record) <= 45 && f.record.games >= 3}>{wr(f.record)}%</td>
                  <td class="r num n">{f.record.gd15 === null ? "–" : sgn(f.record.gd15)}</td>
                  <td class="n">{ago(f.lastTs)}</td>
                </tr>
              {/each}
            </tbody>
          </table>
        {/if}
      </Panel>
    </div>
  </div>
{/if}

<style>
  .bar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--s3);
    padding-bottom: var(--s3);
  }
  .roles {
    display: inline-flex;
    gap: 2px;
  }
  .roles button {
    padding: 3px 10px;
  }
  .roles button.active {
    border-color: var(--gold);
    color: var(--gold);
  }
  .pick {
    display: inline-flex;
    align-items: center;
    gap: var(--s2);
  }
  select {
    width: auto;
    max-width: 220px;
    padding: 3px var(--s2);
  }
  .vs {
    color: var(--muted);
  }
  .note {
    margin: 0 0 var(--s2);
  }
  .cols {
    display: grid;
    grid-template-columns: minmax(380px, 1fr) minmax(380px, 1fr);
    gap: 0 var(--s5);
    align-items: start;
  }
  @media (max-width: 900px) {
    .cols {
      grid-template-columns: 1fr;
    }
  }
  .headline {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: var(--s3);
    margin-bottom: var(--s2);
  }
  .big {
    font-size: var(--fs-xl);
    font-weight: 700;
    white-space: nowrap;
  }
  .big.good {
    color: var(--good);
  }
  .big.neg {
    color: var(--enemy);
  }
  .wr {
    font-size: var(--fs-lg);
    color: var(--gold);
    font-weight: 600;
  }
  .split {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: var(--s2) 28px;
    padding: var(--s2) 0;
    border-top: 1px solid var(--line);
  }
  .split > div {
    display: flex;
    align-items: baseline;
    gap: var(--s2);
  }
  .k {
    color: var(--muted);
    font-size: var(--fs-sm);
  }
  b.num {
    color: var(--good);
  }
  b.num.neg {
    color: var(--enemy);
  }
  b.num.plain {
    color: var(--text);
  }
  h3 {
    margin: var(--s3) 0 var(--s2);
    font-size: var(--fs-sm);
    font-weight: 500;
    color: var(--muted);
  }
  .duel {
    display: flex;
    height: 20px;
    border-radius: 4px;
    overflow: hidden;
    font-size: var(--fs-xs);
    line-height: 20px;
  }
  .seg {
    white-space: nowrap;
    overflow: hidden;
    text-align: center;
    color: var(--bg);
    font-weight: 600;
  }
  .seg.us {
    background: color-mix(in srgb, var(--me) 80%, transparent);
  }
  .seg.them {
    background: color-mix(in srgb, var(--enemy) 80%, transparent);
  }
  .seg.none {
    background: color-mix(in srgb, var(--muted) 18%, transparent);
    color: var(--muted);
    font-weight: 400;
  }
  .legend-row {
    display: flex;
    justify-content: space-between;
    margin-top: 2px;
  }
  .verdict {
    margin: var(--s2) 0;
  }
  table {
    width: 100%;
    border-collapse: collapse;
    font-size: var(--fs-sm);
  }
  th {
    text-align: left;
    font-weight: 500;
    color: var(--muted);
    font-size: var(--fs-xs);
    padding: 0 6px 4px;
    white-space: nowrap;
  }
  td {
    padding: 3px 6px;
    border-top: 1px solid var(--line);
    white-space: nowrap;
  }
  .r {
    text-align: right;
  }
  .ic {
    width: 26px;
    padding-right: 0;
  }
  td.good {
    color: var(--good);
  }
  td.bad {
    color: var(--enemy);
  }
  .recent {
    margin-top: var(--s2);
  }
  .res {
    font-size: var(--fs-xs);
    color: var(--enemy);
  }
  .res.w {
    color: var(--good);
  }
  .pickable {
    cursor: pointer;
  }
  .pickable:hover td {
    background: var(--panel-2);
  }
  .pickable.sel td {
    background: color-mix(in srgb, var(--me) 12%, transparent);
  }
  .chart {
    width: 100%;
    height: auto;
    display: block;
  }
  .grid {
    stroke: var(--line);
    stroke-width: 1;
  }
  .grid.zero {
    stroke: var(--muted);
  }
  .ylab,
  .xlab {
    fill: var(--muted);
    font-size: 11px;
  }
  .ylab {
    text-anchor: end;
  }
  .xlab {
    text-anchor: middle;
  }
  .area.us {
    fill: color-mix(in srgb, var(--me) 18%, transparent);
  }
  .area.them {
    fill: color-mix(in srgb, var(--enemy) 18%, transparent);
  }
  .line {
    fill: none;
    stroke-width: 2;
  }
  .line.me {
    stroke: var(--me);
  }
  .line.usual {
    stroke: var(--muted);
    stroke-dasharray: 4 4;
    stroke-width: 1.5;
  }
  .pt {
    fill: var(--me);
  }
  .pt.neg {
    fill: var(--enemy);
  }
  .key {
    display: inline-block;
    width: 14px;
    height: 0;
    margin: 0 4px 3px 10px;
    vertical-align: middle;
    border-top: 2px solid var(--me);
  }
  .key.usual {
    border-top: 1.5px dashed var(--muted);
  }
</style>
