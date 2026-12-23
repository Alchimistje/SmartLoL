<script lang="ts">
  import Info from "./Info.svelte";
  import RoleIcon from "./RoleIcon.svelte";
  import type { LaneRow, PowerCurve } from "./types";
  import Panel from "./Panel.svelte";
  import ChampIcon from "./ChampIcon.svelte";
  import { champName, matchupNav } from "./backend.svelte";
  import { laneName } from "./roles";

  // iTero-style laning phase: our laner left, theirs right, the expected gold difference at 15
  // as a bar growing towards the side that is ahead. Below: our win chance by game length.
  let { lanes, curve, myRole = "" }: { lanes: LaneRow[]; curve: PowerCurve | null; myRole?: string } = $props();

  // A lane gets a full row once both laners are known; until then it waits in one line below.
  const ready = $derived(lanes.filter((l) => l.forecast));
  const waiting = $derived(lanes.filter((l) => !l.forecast));
  const mine = (r: string) => !!myRole && laneName(r) === laneName(myRole);

  const ROLE: Record<string, string> = { TOP: "Top", JUNGLE: "Jungle", MIDDLE: "Mid", BOTTOM: "Bot", UTILITY: "Sup" };
  const CAP = 1200; // gold diff that fills half the bar
  const sgn = (x: number, d = 0) => `${x >= 0 ? "+" : ""}${x.toFixed(d)}`;

  /** Short trait from [econ, snowball] when it stands out (≥ 2 points). */
  function trait(e: [number, number] | null): string {
    if (!e) return "";
    const [econ, snow] = e;
    if (Math.max(Math.abs(econ), Math.abs(snow)) < 2) return "";
    if (Math.abs(snow) >= Math.abs(econ)) return snow > 0 ? "snowballs" : "wastes leads";
    return econ > 0 ? "resilient" : "fragile";
  }
  const tip = (e: [number, number] | null) =>
    e ? `After a lost lane: ${sgn(e[0], 1)} pp vs a typical champion · after a won lane: ${sgn(e[1], 1)} pp` : "";
</script>

{#snippet laner(id: number, econ: [number, number] | null, mirror: boolean)}
  <div class="laner" class:mirror>
    {#if id}<ChampIcon {id} size={30} />{:else}<span class="empty"></span>{/if}
    {#if trait(econ)}<span class="trait" title={tip(econ)}>{trait(econ)}</span>{/if}
  </div>
{/snippet}

<Panel title="Laning phase">
  {#snippet aside()}<span class="n">gold difference at 15 min</span><Info text="This patch's timelines; click a lane for the full matchup. Resilient: wins more than usual after a lost lane. Snowballs: converts a won lane better than usual." />{/snippet}
  {#if ready.length}<ul class="lanes">
    {#each ready as l (l.role)}
      {@const f = l.forecast}
      <li class:open={!!l.ours}>
        {#if l.ours}
          <button class="hit" title="Open the {ROLE[l.role] ?? l.role} matchup in detail" aria-label="Open the {ROLE[l.role] ?? l.role} matchup"
            onclick={() => (matchupNav.target = { role: l.role, me: l.ours, enemy: l.theirs })}></button>
        {/if}
        {@render laner(l.ours, l.oursEcon, false)}
        <div class="mid">
          <span class="role" class:mine={mine(l.role)}><RoleIcon role={l.role} size={18} /></span>
          {#if f}
            {@const w = Math.min(Math.abs(f.gd15), CAP) / CAP * 50}
            <div class="bar" title="CS {sgn(f.csd15, 1)} · XP {sgn(f.xpd15)} at 15 · {f.games ? `${f.games} games of this matchup` : 'estimated from both champions'}">
              <span class="fill" class:us={f.gd15 >= 0} style="width:{w}%; {f.gd15 >= 0 ? `right:50%` : `left:50%`}"></span>
            </div>
            <span class="txt">
              <b class="num" class:neg={f.gd15 < 0}>{sgn(f.gd15)} g</b>
              <span class="n">{Math.round(f.ahead15 * 100)}% ahead{f.games ? "" : " · est."}</span>
            </span>
          {/if}
        </div>
        {@render laner(l.theirs, l.theirsEcon, true)}
      </li>
    {/each}
  </ul>{/if}
  {#if waiting.length}
    <div class="waiting">
      <span class="n">Waiting for picks</span>
      {#each waiting as l (l.role)}
        {#if l.ours || l.theirs}
          <button class="wait" disabled={!l.ours} title="{laneName(l.role)}: {l.ours ? `${champName(l.ours)}, their laner is unknown` : `their ${champName(l.theirs)}, your laner is unknown`}"
            onclick={() => (matchupNav.target = { role: l.role, me: l.ours, enemy: l.theirs })}>
            <span class="role" class:mine={mine(l.role)}><RoleIcon role={l.role} size={16} /></span>
            <span class="who" class:them={!l.ours}><ChampIcon id={l.ours || l.theirs} size={24} /></span>
          </button>
        {:else}
          <span class="wait"><span class="role" class:mine={mine(l.role)}><RoleIcon role={l.role} size={16} /></span></span>
        {/if}
      {/each}
    </div>
  {/if}

  {#if curve}
    <h3>Win chance by game length</h3>
    <div class="curve">
      {#each curve.ours as p, i (i)}
        {@const d = (p - 0.5) * 100}
        <div class="col" title="{Math.round(p * 100)}% if the game ends at {curve.labels[i]} min">
          <div class="track">
            <span class="cbar" class:neg={d < 0} style="height:{Math.min(Math.abs(d), 15) / 15 * 50}%"></span>
          </div>
          <span class="num pct" class:neg={d < 0}>{Math.round(p * 100)}%</span>
          <span class="n">{curve.labels[i]}</span>
        </div>
      {/each}
    </div>
    <p class="note">{curve.note}</p>
  {/if}
</Panel>

<style>
  .lanes {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    gap: 6px;
  }
  li {
    position: relative;
    display: grid;
    grid-template-columns: 86px minmax(0, 1fr) 86px;
    align-items: center;
    gap: var(--s2);
  }
  .hit {
    position: absolute;
    inset: -2px -4px;
    z-index: 1;
    padding: 0;
    border: 0;
    border-radius: 6px;
    background: transparent;
    cursor: pointer;
  }
  .hit:hover,
  .hit:focus-visible {
    background: color-mix(in srgb, var(--text) 5%, transparent);
  }
  .laner {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .laner.mirror {
    flex-direction: row-reverse;
  }
  .empty {
    width: 30px;
    height: 30px;
    border: 1px dashed var(--line);
    border-radius: 6px;
  }
  .trait {
    font-size: 11px;
    color: var(--gold);
    line-height: 1.2;
  }
  .mid {
    display: grid;
    grid-template-columns: 20px minmax(0, 1fr);
    grid-template-rows: auto auto;
    column-gap: var(--s2);
    align-items: center;
  }
  .role {
    grid-row: 1 / 3;
    font-size: var(--fs-xs);
    color: var(--muted);
  }
  .role.mine {
    color: var(--me);
  }
  .waiting {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--s1) var(--s3);
  }
  .lanes + .waiting {
    margin-top: var(--s3);
  }
  .wait {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    min-height: 26px;
    padding: 0;
    background: none;
    border: 0;
  }
  .wait:disabled {
    opacity: 1;
  }
  .who :global(.champ-icon) {
    box-shadow: 0 0 0 1px color-mix(in srgb, var(--ally) 60%, transparent);
  }
  .who.them :global(.champ-icon) {
    box-shadow: 0 0 0 1px color-mix(in srgb, var(--enemy) 60%, transparent);
  }
  .bar {
    position: relative;
    height: 8px;
    border-radius: 2px;
    background: var(--panel-2);
  }
  .bar::after {
    content: "";
    position: absolute;
    left: 50%;
    top: -2px;
    bottom: -2px;
    width: 1px;
    background: var(--muted);
  }
  .fill {
    position: absolute;
    top: 0;
    bottom: 0;
    background: var(--enemy);
    border-radius: 2px;
  }
  .fill.us {
    background: var(--ally);
  }
  .txt {
    display: flex;
    gap: var(--s2);
    align-items: baseline;
    justify-content: center;
    white-space: nowrap;
    font-size: var(--fs-sm);
    margin-top: 2px;
  }
  .txt b {
    font-weight: 600;
    color: var(--ally);
  }
  .txt b.neg {
    color: var(--enemy);
  }
  .curve {
    display: grid;
    grid-template-columns: repeat(4, 1fr);
    gap: var(--s2);
  }
  .col {
    display: flex;
    flex-direction: column;
    align-items: center;
  }
  .track {
    position: relative;
    width: 100%;
    max-width: 56px;
    height: 44px;
    border-bottom: 0;
  }
  .track::after {
    content: "";
    position: absolute;
    left: 0;
    right: 0;
    top: 50%;
    height: 1px;
    background: var(--line);
  }
  .cbar {
    position: absolute;
    left: 20%;
    right: 20%;
    bottom: 50%;
    background: var(--ally);
    border-radius: 2px 2px 0 0;
  }
  .cbar.neg {
    bottom: auto;
    top: 50%;
    background: var(--enemy);
    border-radius: 0 0 2px 2px;
  }
  .pct {
    font-size: var(--fs-md);
    color: var(--ally);
  }
  .pct.neg {
    color: var(--enemy);
  }
  .note {
    margin: var(--s2) 0 0;
    color: var(--gold);
    font-weight: 600;
    font-size: var(--fs-sm);
  }
</style>
