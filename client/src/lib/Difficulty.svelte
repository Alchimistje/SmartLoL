<script lang="ts">
  // One line: how hard this draft is for my champion, and which matchups make it so.
  import type { Difficulty } from "./types";
  import ChampIcon from "./ChampIcon.svelte";

  let { d }: { d: Difficulty } = $props();

  const WORD: Record<Difficulty["level"], string> = {
    hard: "Hard game", tough: "Slightly hard", even: "Even matchups", good: "Good matchups", easy: "Great matchups",
  };
  const HINT: Partial<Record<Difficulty["level"], string>> = {
    hard: "Going even is a good result here.",
    easy: "You're favoured: no need to force it.",
  };
  const pts = (x: number) => `${x >= 0 ? "+" : "−"}${Math.abs(x).toFixed(1)}`;
</script>

<div class="diff {d.level}" title="Your matchups against the revealed enemies: {pts(d.pp)} win-chance points together">
  <span class="word">{WORD[d.level]}</span>
  {#each d.because as m (m.championId)}
    <span class="m" title="{m.championName}{m.lane ? ' (your lane)' : ''}: {pts(m.pp)} points">
      <ChampIcon id={m.championId} size={24} /><span class="num" class:neg={m.pp < 0}>{pts(m.pp)}</span>{#if m.lane}<span class="n">lane</span>{/if}
    </span>
  {/each}
  {#if d.unknown}<span class="n">{d.unknown} to come</span>{/if}
  {#if HINT[d.level] && d.unknown < 3}<span class="hint n">{HINT[d.level]}</span>{/if}
</div>

<style>
  .diff {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--s1) var(--s3);
    padding: var(--s2) 0;
  }
  .diff .word {
    font-weight: 700;
    font-size: var(--fs-md);
    color: var(--text);
  }
  .diff.hard .word,
  .diff.tough .word {
    color: var(--enemy);
  }
  .diff.good .word,
  .diff.easy .word {
    color: var(--good);
  }
  .m {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: var(--fs-sm);
  }
  .m .num {
    color: var(--good);
  }
  .m .num.neg {
    color: var(--enemy);
  }
  .hint {
    flex-basis: 100%;
  }
</style>
