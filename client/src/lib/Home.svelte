<script lang="ts">
  import Info from "./Info.svelte";
  import RoleIcon from "./RoleIcon.svelte";
  import { onMount, tick } from "svelte";
  import type { FormMetric, FormReport, OwnerRank, ReviewInfo, ReviewListItem, ReviewPlayer } from "./types";
  import Panel from "./Panel.svelte";
  import ChampIcon from "./ChampIcon.svelte";
  import FocusGoal from "./FocusGoal.svelte";
  import { goal, setGoal } from "./goal.svelte";
  import Review from "./Review.svelte";
  import { formReport, ranks as loadRanks, onReviewChanged, reviewInfo, reviewList } from "./backend.svelte";
  import { lane, laneName } from "./roles";
  import { clock } from "./clock.svelte";
  import { scrollPage, scrollPos } from "./scroll";

  // Home: rank, basic stats over the last N games, what to work on and what's going well,
  // and the recent games (click one to review it). Only my and my duo's own games.
  let { initial = null }: { initial?: string | null } = $props();

  let owner = $state<"me" | "duo">("me");
  // "All" by default (more games, steadier numbers); remembered across tabs and restarts.
  const ALL = 1000;
  const LIMIT_KEY = "home.limit";
  const LIMITS = [10, 20, 50, 100];
  const stored = Number(localStorage.getItem(LIMIT_KEY));
  let limit = $state(LIMITS.includes(stored) ? stored : ALL);
  let rep = $state<FormReport | null>(null);
  /** My form over every game: the carried focus counts from the day I chose it. */
  let all = $state<FormReport | null>(null);
  let list = $state<ReviewListItem[]>([]);
  let info = $state<ReviewInfo | null>(null);
  let ranks = $state<OwnerRank[]>([]);
  // The parent re-keys Home when it opens a game, so the first value is the one we want.
  // svelte-ignore state_referenced_locally
  let openId = $state<string | null>(initial);
  // A game opens at its top; going back returns to where I was in the list.
  let listPos = 0;
  function open(id: string | null) {
    if (id) listPos = scrollPos();
    openId = id;
    void tick().then(() => scrollPage(id ? 0 : listPos));
  }
  let seq = 0;
  const PAGE = 20;
  let shown = $state(PAGE);

  async function load() {
    const my = ++seq;
    const r = await formReport(owner, limit).catch((e) => ({ owner, note: String(e), metrics: [], focus: [], strengths: [], champions: [] }) as unknown as FormReport);
    if (my === seq) rep = r;
  }
  let gamesSeq = 0;
  let ready = $state(false);
  async function loadGames() {
    const my = ++gamesSeq;
    try {
      const [a, i, l] = await Promise.all([formReport("me", ALL), reviewInfo(), reviewList(ALL)]);
      if (my === gamesSeq) [all, info, list] = [a, i, l];
    } finally {
      ready = true;
    }
  }
  $effect(() => {
    void owner;
    localStorage.setItem(LIMIT_KEY, String(limit));
    load();
  });
  onMount(() => {
    loadGames();
    loadRanks().then((r) => (ranks = r)).catch(() => (ranks = []));
    return onReviewChanged(() => {
      load();
      loadGames();
    });
  });

  // ---- basic stats over the same "last N" window ---------------------------
  type G = { g: ReviewListItem; p: ReviewPlayer };
  const games = $derived<G[]>(
    list
      .map((g) => ({ g, p: g.players.find((p) => p.owner === owner) }))
      .filter((x): x is G => !!x.p)
      .slice(0, limit),
  );
  const kdaOf = (k: number, d: number, a: number) => (k + a) / Math.max(1, d);
  const stats = $derived.by(() => {
    const n = games.length;
    if (!n) return null;
    let k = 0, d = 0, a = 0, w = 0;
    const champs = new Map<number, { id: number; name: string; n: number; w: number; k: number; d: number; a: number }>();
    const roles = new Map<string, { n: number; w: number }>();
    for (const { g, p } of games) {
      k += p.kills; d += p.deaths; a += p.assists; w += +g.win;
      const c = champs.get(p.championId) ?? { id: p.championId, name: p.championName, n: 0, w: 0, k: 0, d: 0, a: 0 };
      c.n++; c.w += +g.win; c.k += p.kills; c.d += p.deaths; c.a += p.assists;
      champs.set(p.championId, c);
      const r = roles.get(p.role) ?? { n: 0, w: 0 };
      r.n++; r.w += +g.win;
      roles.set(p.role, r);
    }
    return {
      n, w, k: k / n, d: d / n, a: a / n,
      champs: [...champs.values()].sort((x, y) => y.n - x.n || y.w - x.w).slice(0, 5),
      roles: [...roles.entries()].map(([role, r]) => ({ role, ...r })).sort((x, y) => y.n - x.n),
    };
  });
  const noGames = $derived(
    !ready ? "Loading…"
    : info?.error && !info.available ? info.error
    : owner === "duo" ? "No games of your duo in the review data yet. Their account goes in Settings."
    : "No games of yours in the review data yet.",
  );
  const maxChamp = $derived(stats?.champs[0]?.n ?? 1);

  // Donut of roles played.
  const ROLE_COLOR: Record<string, string> = {
    TOP: "var(--ad)", JUNGLE: "var(--good)", MIDDLE: "var(--gold)", BOTTOM: "var(--enemy)", UTILITY: "var(--ap)",
  };
  const roleColor = (r: string) => ROLE_COLOR[lane(r) ?? ""] ?? "var(--muted)";
  const R = 26;
  const C = 2 * Math.PI * R;
  const arcs = $derived.by(() => {
    if (!stats) return [];
    let off = 0;
    return stats.roles.map((r) => {
      const len = (r.n / stats.n) * C;
      const a = { role: r.role, dash: `${Math.max(0, len - 1.5)} ${C}`, off: -off };
      off += len;
      return a;
    });
  });

  // ---- focus points and strengths ------------------------------------------
  const SIGNED = new Set(["gd15", "xpd15", "csd15"]);
  function fmt(m: Pick<FormMetric, "key" | "unit">, v: number): string {
    if (m.unit === "%") return `${Math.round(v * 100)}%`;
    if (m.unit === "min") return dur(Math.round(v * 60));
    const digits = Math.abs(v) < 10 && !Number.isInteger(v) ? (Math.abs(v) < 2 ? 2 : 1) : 0;
    const s = v.toFixed(digits);
    return SIGNED.has(m.key) && v > 0 ? `+${s}` : s;
  }
  const byKey = $derived(new Map((rep?.metrics ?? []).map((m) => [m.key, m])));
  const pick = (keys: string[] | undefined) =>
    (keys ?? []).map((k) => byKey.get(k)).filter((m): m is FormMetric => !!m);
  const focus = $derived(pick(rep?.focus));
  const strengths = $derived(pick(rep?.strengths));

  // Sparkline of the 5-game rolling score, ±2 SD tall.
  const SW = 120;
  const SH = 28;
  function spark(t: number[]): string {
    if (t.length < 2) return "";
    const k = 5;
    const roll = t.map((_, i) => {
      const w = t.slice(Math.max(0, i - k + 1), i + 1);
      return w.reduce((a, b) => a + b, 0) / w.length;
    });
    return roll
      .map((z, i) => {
        const x = (i / (roll.length - 1)) * SW;
        const y = SH / 2 - (Math.max(-2, Math.min(2, z)) / 2) * (SH / 2 - 2);
        return `${i ? "L" : "M"}${x.toFixed(1)},${y.toFixed(1)}`;
      })
      .join(" ");
  }
  const sgn = (z: number) => `${z >= 0 ? "+" : ""}${z.toFixed(1)}`;
  const label = (k: string) => byKey.get(k)?.label ?? k;
  function bestWorst(z: Record<string, number>): [string, number][] {
    const e = Object.entries(z).sort((a, b) => b[1] - a[1]);
    return e.length < 2 ? e : [e[0], e[e.length - 1]];
  }

  // ---- small formatters ------------------------------------------------------
  const pct = (w: number, n: number) => (n ? Math.round((100 * w) / n) : 0);
  const QUEUE: Record<number, string> = { 420: "Solo", 440: "Flex", 400: "Draft", 700: "Clash" };
  const ago = (ms: number) => {
    const h = (clock.now - ms) / 3_600_000;
    if (h < 1) return `${Math.max(1, Math.round(h * 60))}m`;
    if (h < 48) return `${Math.round(h)}h`;
    return `${Math.round(h / 24)}d`;
  };
  const dur = (s: number) => `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
  const tierName = (t: string) => t.charAt(0) + t.slice(1).toLowerCase();
  const crest = (t: string) =>
    `https://raw.communitydragon.org/latest/plugins/rcp-fe-lol-static-assets/global/default/images/ranked-mini-crests/${t.toLowerCase()}.svg`;
</script>

{#if openId}
  {#key openId}<Review matchId={openId} onback={() => open(null)} />{/key}
{:else}
  <div class="bar">
    <div class="seg" role="group" aria-label="Player">
      <button class="me" class:on={owner === "me"} onclick={() => (owner = "me")}>You</button>
      <button class="duo" class:on={owner === "duo"} onclick={() => (owner = "duo")}>Duo</button>
    </div>
    <select bind:value={limit} aria-label="Games">
      {#each LIMITS as n (n)}<option value={n}>last {n}</option>{/each}
      <option value={ALL}>all games</option>
    </select>
  </div>

  <div class="cols">
    <div class="stack">
    {#if ranks.length}
      <Panel title="Rank">
        {#snippet aside()}<Info text="Solo/Duo, from the League client. Duo: the duo account in Settings, else the other player in your two-person lobby." />{/snippet}
        <ul class="ranks">
          {#each ranks as o (o.owner)}
            {@const r = o.solo}
            <li class:big-rank={o.owner === owner}>
              {#if r?.tier}<img src={crest(r.tier)} alt="" width={o.owner === owner ? 52 : 34} height={o.owner === owner ? 52 : 34} />{:else}<span class="nocrest" style="width:{o.owner === owner ? 52 : 34}px"></span>{/if}
              <div>
                <div class="tier">
                  {r?.tier ? `${tierName(r.tier)} ${r.division}` : "Unranked"}
                  {#if r?.tier}<span class="lp num">{r.lp} LP</span>{/if}
                </div>
                <div class="n">
                  <span class="chip" class:me={o.owner === "me"} class:duo={o.owner === "duo"}>{o.owner === "me" ? "you" : "duo"}</span>
                  {#if r && r.wins + r.losses > 0}
                    <span class="num">{r.wins}W {r.losses}L</span> ·
                    <span class="num" class:good={pct(r.wins, r.wins + r.losses) >= 50} class:bad={pct(r.wins, r.wins + r.losses) < 50}>{pct(r.wins, r.wins + r.losses)}%</span>
                  {/if}
                </div>
              </div>
            </li>
          {/each}
        </ul>
      </Panel>
    {/if}

    <Panel title="Focus next games" {owner}>
      {#snippet aside()}<Info text="Your 3 weakest numbers compared with the benchmark for the same champion and role around your elo, over these games. Grey means it's still at or above the benchmark." />{/snippet}
      {#if !rep}
        <p class="muted">Loading…</p>
      {:else if rep.note}
        <p class="muted">{rep.note}</p>
      {:else if focus.length}
        {#if owner === "me"}<FocusGoal rep={all} />{/if}
        <ul class="points" class:pickable={owner === "me"}>
          {#each focus as m (m.key)}
            <li class:bad={m.z < 0}>
              <span class="arrow" aria-hidden="true">▼</span>
              <span class="pl">{m.label}</span>
              <span class="num pv">{fmt(m, m.mine)} <span class="n">vs {fmt(m, m.typical)}</span></span>
              {#if owner === "me"}
                <button class="take" disabled={goal.key === m.key} title="Carry this one focus over your next games" onclick={() => setGoal(m.key)}>{goal.key === m.key ? "Working on it" : "Work on this"}</button>
              {/if}
            </li>
          {/each}
        </ul>
      {:else}
        <p class="muted">Not enough games yet.</p>
      {/if}
    </Panel>

    <Panel title="Going well" {owner}>
      {#snippet aside()}<Info text="Your 3 strongest numbers compared with the benchmark over these games. Grey means it's still below the benchmark." />{/snippet}
      {#if rep && !rep.note}
        {#if strengths.length}
          <ul class="points">
            {#each strengths as m (m.key)}
              <li class:good={m.z > 0}>
                <span class="arrow" aria-hidden="true">▲</span>
                <span class="pl">{m.label}</span>
                <span class="num pv">{fmt(m, m.mine)} <span class="n">vs {fmt(m, m.typical)}</span></span>
              </li>
            {/each}
          </ul>
        {:else}
          <p class="muted">Not enough games yet.</p>
        {/if}
      {/if}
    </Panel>
    </div>

    <div class="stack">
    <Panel {owner} title={games.length < limit ? (games.length ? `All ${games.length} games` : "Your games") : `Last ${limit} games`}>
      {#snippet aside()}{#if games.length && games.length < limit && info?.available}<Info text="Only {games.length} of your games are in the review data (the last {info.reviewDays} days)." />{/if}{/snippet}
      {#if !stats}
        <p class="muted">{noGames}</p>
      {:else}
        <div class="tiles3">
          <div><span class="big num">{stats.w}<span class="dim">W</span> {stats.n - stats.w}<span class="dim">L</span></span><span class="n">played {stats.n}</span></div>
          <div><span class="big num" class:good={stats.w * 2 >= stats.n} class:bad={stats.w * 2 < stats.n}>{pct(stats.w, stats.n)}%</span><span class="n">win rate</span></div>
          <div><span class="big num">{kdaOf(stats.k, stats.d, stats.a).toFixed(2)}</span><span class="n num">{stats.k.toFixed(1)} / {stats.d.toFixed(1)} / {stats.a.toFixed(1)}</span></div>
        </div>
        <div class="roles">
          <svg viewBox="0 0 64 64" width="64" height="64" aria-hidden="true">
            <circle cx="32" cy="32" r={R} class="track" />
            {#each arcs as a (a.role)}
              <circle cx="32" cy="32" r={R} stroke={roleColor(a.role)} stroke-dasharray={a.dash} stroke-dashoffset={a.off} transform="rotate(-90 32 32)" />
            {/each}
          </svg>
          <ul>
            {#each stats.roles as r (r.role)}
              <li>
                <span style="color:{roleColor(r.role)}"><RoleIcon role={r.role} size={15} /></span>
                <span>{laneName(r.role)}</span>
                <span class="num" title="games">{r.n}<span class="u">g</span></span>
                <span class="num n" title="share of games">{pct(r.n, stats.n)}%</span>
                <span class="num" title="win rate" class:good={r.w * 2 >= r.n} class:bad={r.w * 2 < r.n}>{pct(r.w, r.n)}%<span class="u">wr</span></span>
              </li>
            {/each}
          </ul>
        </div>
      {/if}
    </Panel>



    {#if stats}
      <Panel title="Most played" {owner}>
        <ul class="champs">
          {#each stats.champs as c (c.id)}
            <li>
              <ChampIcon id={c.id} size={32} />
              <div class="cn">
                <div class="name">{c.name}</div>
                <div class="n num">{(c.k / c.n).toFixed(1)} / {(c.d / c.n).toFixed(1)} / {(c.a / c.n).toFixed(1)}</div>
              </div>
              <span class="meter" title="{c.n} games"><span style="width:{(100 * c.n) / maxChamp}%"></span></span>
              <span class="num cnt">{c.n}</span>
              <span class="meter wr" title="{pct(c.w, c.n)}% win rate"><span class:good={c.w * 2 >= c.n} class:bad={c.w * 2 < c.n} style="width:{pct(c.w, c.n)}%"></span></span>
              <span class="num wrv" class:good={c.w * 2 >= c.n} class:bad={c.w * 2 < c.n}>{pct(c.w, c.n)}%</span>
            </li>
          {/each}
        </ul>
      </Panel>
    {/if}
    </div>
  </div>

  <div class="grid wide">
    <Panel title="Recent games" {owner}>
      {#snippet aside()}
        {#if info?.available}<Info text="{info.games} games over the last {info.reviewDays} days · data built {ago(info.builtTs * 1000)} ago{info.error ? ` · ${info.error}` : ''}" />{/if}
      {/snippet}
      {#if games.length === 0}
        <p class="muted">{noGames}</p>
      {:else}
        <ul class="games">
          {#each games.slice(0, shown) as { g, p } (g.matchId)}
            {@const other = g.players.find((x) => x !== p)}
            <li><button class="game" class:win={g.win} class:loss={!g.win} onclick={() => open(g.matchId)}>
              <span class="res">{g.win ? "W" : "L"}</span>
              <span class="icons">
                <ChampIcon id={p.championId} size={36} />
                {#if other}<span class="duo-icon" class:mine={owner === "duo"}><ChampIcon id={other.championId} size={22} /></span>{/if}
              </span>
              <span class="meta">
                <span class="q">{QUEUE[g.queue] ?? "Game"}</span>
                <span class="n num">{dur(g.durationS)} · {ago(g.startTs)}{#if g.instant}&nbsp;· <span class="quick" title="From the League client right after the game; items follow from the plant">items pending</span>{/if}</span>
              </span>
              <span class="kda num"><span><b>{p.kills}</b> / <b class="d">{p.deaths}</b> / <b>{p.assists}</b></span><span class="n">{kdaOf(p.kills, p.deaths, p.assists).toFixed(1)} KDA</span></span>
              <span class="cs num">{p.cs}<span class="n">{(p.cs / Math.max(1, g.durationS / 60)).toFixed(1)}/m</span></span>
              <span class="role"><RoleIcon role={p.role} size={15} /></span>
              <span class="pre num" title="draft predicted win chance">{g.pPre == null ? "–" : `${Math.round(g.pPre * 100)}%`}<span class="n">draft</span></span>
            </button></li>
          {/each}
        </ul>
        {#if games.length > shown}
          <button class="more" onclick={() => (shown += PAGE)}>Show {Math.min(PAGE, games.length - shown)} more</button>
        {/if}
      {/if}
    </Panel>
    {#if rep && !rep.note}
    <div class="stack">
      <Panel title="Against the benchmark" {owner}>
        {#snippet aside()}<Info text="You · typical · percentile (50 = typical). Bar = percentile, line = 5-game trend. Lane numbers need a timeline; some games lack one." />{/snippet}
        <ul class="metrics">
          {#each rep.metrics as m (m.key)}
            {@const good = m.percentile >= 50}
            <li class:focused={rep.focus.includes(m.key)}>
              <span class="ml">{m.label}</span>
              <span class="mv num">{fmt(m, m.mine)}</span>
              <span class="mt num n">{fmt(m, m.typical)}</span>
              <span class="pbar" title="better than {Math.round(m.percentile)}% of comparable games">
                <span class="mid"></span>
                <span class="fill" class:good class:bad={!good}
                  style="left:{Math.min(50, m.percentile)}%;width:{Math.abs(m.percentile - 50)}%"></span>
              </span>
              <span class="pc num" class:good class:bad={!good}>{Math.round(m.percentile)}</span>
              <svg class="spark" viewBox="0 0 {SW} {SH}" preserveAspectRatio="none" aria-label="{m.label} trend">
                <line x1="0" x2={SW} y1={SH / 2} y2={SH / 2} class="zero" />
                <path d={spark(m.trend)} />
              </svg>
            </li>
          {/each}
        </ul>
      </Panel>

      <Panel title="By champion" {owner}>
        {#snippet aside()}<Info text="Score: average over the metrics, in standard deviations from the benchmark." />{/snippet}
        <table class="bychamp">
          <thead>
            <tr><th colspan="2">Champion</th><th class="r">W–L</th><th class="r">Score</th><th class="wide">Best</th><th>Weakest</th></tr>
          </thead>
          <tbody>
            {#each rep.champions as c (c.championId + c.role)}
              {@const bw = bestWorst(c.z)}
              <tr>
                <td class="ic"><ChampIcon id={c.championId} size={24} /></td>
                <td><span class="cname">{c.championName}<span class="n"><RoleIcon role={c.role} size={13} /></span></span></td>
                <td class="r num">{c.wins}–{c.games - c.wins}</td>
                <td class="r"><span class="val" class:neg={c.overall < 0}>{sgn(c.overall)}</span></td>
                <td class="wide">{#if bw[0]}<span class="tag good">{label(bw[0][0])}</span>{/if}</td>
                <td>{#if bw[1] && bw[1][1] < 0}<span class="tag bad">{label(bw[1][0])}</span>{/if}</td>
              </tr>
            {/each}
          </tbody>
        </table>
      </Panel>
    </div>
    {/if}
  </div>
{/if}

<style>
  .bar {
    display: flex;
    gap: var(--s2);
    justify-content: flex-end;
    padding-bottom: var(--s2);
  }
  .seg {
    display: inline-flex;
    border: 1px solid var(--line);
    border-radius: 6px;
    overflow: hidden;
  }
  .seg button {
    border: 0;
    border-radius: 0;
    padding: 2px var(--s3);
    background: transparent;
  }
  .seg button.on.me {
    background: color-mix(in srgb, var(--me) 20%, transparent);
    color: var(--me);
  }
  .seg button.on.duo {
    background: color-mix(in srgb, var(--duo) 20%, transparent);
    color: var(--duo);
  }
  select {
    width: auto;
    padding: 2px var(--s2);
  }
  /* Cards flow two-up when there's room; every cell keeps its own divider. */
  .cols,
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(320px, 1fr));
    column-gap: var(--s5);
  }
  .grid.wide {
    grid-template-columns: repeat(auto-fit, minmax(400px, 1fr));
  }
  .stack > :global(section),
  .grid > :global(section),
  .grid > .stack > :global(section) {
    border-top: 1px solid var(--line);
    padding-top: var(--s4);
  }
  .good {
    color: var(--good);
  }
  .bad {
    color: var(--enemy);
  }

  /* rank */
  .ranks {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    gap: var(--s3);
  }
  .ranks li {
    display: flex;
    align-items: center;
    gap: var(--s3);
  }
  .ranks img {
    flex: none;
  }
  .tier {
    font-size: var(--fs-md);
    font-weight: 600;
  }
  .big-rank .tier {
    font-size: var(--fs-xl);
  }
  .nocrest {
    flex: none;
  }
  .ranks .chip {
    margin: 0 var(--s1) 0 0;
  }
  .lp {
    margin-left: var(--s2);
    color: var(--muted);
    font-size: var(--fs-md);
    font-weight: 400;
  }

  /* basic stats */
  .tiles3 {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: var(--s2);
    margin-bottom: var(--s3);
  }
  .tiles3 > div {
    display: flex;
    flex-direction: column;
    align-items: center;
    padding: var(--s2) var(--s1);
    border-radius: 6px;
    background: var(--panel);
  }
  .big {
    font-size: var(--fs-xl);
    font-weight: 700;
    white-space: nowrap;
  }
  .dim {
    color: var(--muted);
    font-size: var(--fs-sm);
    font-weight: 400;
    margin-left: 1px;
  }
  .roles {
    display: flex;
    align-items: center;
    gap: var(--s4);
  }
  .roles svg {
    flex: none;
  }
  .roles circle {
    fill: none;
    stroke-width: 9;
  }
  .roles .track {
    stroke: var(--panel-2);
  }
  .roles ul {
    flex: 1;
    list-style: none;
    margin: 0;
    padding: 0;
    font-size: var(--fs-sm);
  }
  .roles li {
    display: grid;
    grid-template-columns: 18px minmax(0, 1fr) 40px 40px 56px;
    align-items: center;
    column-gap: var(--s3);
    padding: 1px 0;
  }
  .roles li .num {
    text-align: right;
  }
  .roles .u {
    margin-left: 2px;
    font-size: var(--fs-xs);
    color: var(--muted);
  }

  /* focus / strengths */
  .points {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    gap: var(--s2);
  }
  .points li {
    display: grid;
    grid-template-columns: 14px minmax(0, 1fr) auto;
    align-items: baseline;
    gap: var(--s2);
    font-size: var(--fs-md);
  }
  .points.pickable li {
    grid-template-columns: 14px minmax(0, 1fr) auto auto;
  }
  .take {
    padding: 1px var(--s2);
    font-size: var(--fs-xs);
    font-weight: 400;
  }
  .arrow {
    font-size: 10px;
  }
  .points li:not(.bad):not(.good) .arrow {
    color: var(--muted);
  }
  .pl {
    color: var(--text);
    font-weight: 600;
  }
  .pv {
    color: var(--text);
    white-space: nowrap;
  }

  /* most played */
  .champs {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .champs li {
    display: grid;
    grid-template-columns: 32px minmax(70px, 1fr) minmax(30px, 0.8fr) 26px minmax(30px, 0.8fr) 36px;
    align-items: center;
    column-gap: 6px;
    padding: 3px 0;
    font-size: var(--fs-sm);
  }
  .cn {
    min-width: 0;
  }
  .cn .name {
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .meter {
    height: 6px;
    border-radius: 3px;
    background: var(--panel-2);
    overflow: hidden;
  }
  .meter span {
    display: block;
    height: 100%;
    background: var(--ally);
  }
  .meter.wr span {
    background: currentColor;
  }
  /* Each number sits right after its own bar; the pairs are kept apart. */
  .champs li > .num {
    text-align: left;
  }
  .champs li > .cnt {
    margin-right: var(--s3);
  }
  .champs li > .meter:first-of-type {
    margin-left: var(--s2);
  }

  /* recent games */
  .more {
    width: 100%;
    margin-top: var(--s2);
  }
  .games {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .games li + li {
    border-top: 1px solid var(--line);
  }
  .game {
    width: 100%;
    display: grid;
    grid-template-columns: 14px 52px minmax(54px, 1fr) 78px 50px 16px 40px;
    align-items: center;
    gap: var(--s3);
    background: transparent;
    border: 0;
    border-radius: 6px;
    padding: var(--s1) var(--s2);
    font: inherit;
    font-weight: 400;
    text-align: left;
    cursor: pointer;
  }
  .game:hover,
  .game:focus-visible {
    background: color-mix(in srgb, var(--gold) 8%, transparent);
    outline: none;
  }
  .game.win {
    box-shadow: inset 3px 0 0 var(--good);
  }
  .game.loss {
    box-shadow: inset 3px 0 0 var(--enemy);
  }
  .res {
    font-weight: 700;
    text-align: center;
  }
  .win .res {
    color: var(--good);
  }
  .loss .res {
    color: var(--enemy);
  }
  .icons {
    position: relative;
    display: block;
    width: 52px;
    height: 36px;
  }
  .duo-icon.mine {
    box-shadow: 0 0 0 2px var(--me);
  }
  .duo-icon {
    position: absolute;
    right: 0;
    bottom: -2px;
    border-radius: 50%;
    box-shadow: 0 0 0 2px var(--duo);
    display: flex;
  }
  .meta,
  .kda,
  .cs,
  .pre {
    display: flex;
    flex-direction: column;
    line-height: 1.25;
  }
  .q {
    font-weight: 600;
  }
  .kda,
  .cs,
  .pre {
    align-items: flex-end;
  }
  .kda > span:first-child {
    white-space: nowrap;
  }
  .kda b {
    font-weight: 600;
  }
  .kda .d {
    color: var(--enemy);
  }
  .role {
    color: var(--muted);
    display: flex;
  }

  /* benchmark */
  .metrics {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .metrics li {
    display: grid;
    grid-template-columns: minmax(110px, 1.4fr) 52px 48px minmax(60px, 2fr) 26px minmax(50px, 1fr);
    align-items: center;
    gap: var(--s3);
    padding: 6px 0;
    border-top: 1px solid var(--line);
    font-size: var(--fs-sm);
  }
  .metrics li:first-child {
    border-top: 0;
  }
  .metrics li.focused .ml {
    color: var(--gold);
  }
  .mv,
  .mt,
  .pc {
    text-align: right;
  }
  .mv {
    font-weight: 600;
  }
  .pbar {
    position: relative;
    height: 6px;
    border-radius: 3px;
    background: color-mix(in srgb, var(--muted) 18%, transparent);
  }
  .pbar .mid {
    position: absolute;
    left: 50%;
    top: -3px;
    bottom: -3px;
    width: 1px;
    background: var(--muted);
  }
  .pbar .fill {
    position: absolute;
    top: 0;
    bottom: 0;
    border-radius: 3px;
  }
  .fill.good,
  .tag.good {
    background: color-mix(in srgb, var(--good) 70%, transparent);
  }
  .fill.bad,
  .tag.bad {
    background: color-mix(in srgb, var(--enemy) 70%, transparent);
  }
  .spark {
    width: 100%;
    height: 28px;
  }
  .spark path {
    vector-effect: non-scaling-stroke;
    fill: none;
    stroke: var(--gold);
    stroke-width: 1.5;
  }
  .spark .zero {
    stroke: var(--line);
    stroke-dasharray: 2 3;
  }
  .bychamp {
    width: 100%;
    border-collapse: collapse;
    font-size: var(--fs-sm);
  }
  .bychamp th {
    text-align: left;
    font-weight: 500;
    color: var(--muted);
    font-size: var(--fs-xs);
    padding: 0 var(--s2) 4px;
  }
  .bychamp td {
    padding: 3px var(--s2);
    border-top: 1px solid var(--line);
  }
  .bychamp .r {
    text-align: right;
  }
  .bychamp .ic {
    width: 28px;
    padding-left: 0;
    padding-right: 0;
  }
  /* Narrow window: the trend lines and the best column make room for the numbers. */
  @media (max-width: 520px) {
    .bychamp .wide,
    .spark {
      display: none;
    }
    .metrics li {
      grid-template-columns: minmax(100px, 1.4fr) 48px 44px minmax(50px, 2fr) 26px;
      gap: var(--s2);
    }
  }
  .cname {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    white-space: nowrap;
  }
  .tag {
    display: inline-block;
    padding: 0 6px;
    border-radius: 4px;
    font-size: var(--fs-xs);
    color: var(--bg);
    white-space: nowrap;
  }
</style>
