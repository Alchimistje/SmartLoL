<script lang="ts">
  // Stop rule: after three games, or two losses in a row, suggest a break. Once per game, easy to close.
  import { onMount } from "svelte";
  import type { ReviewListItem } from "./types";
  import { onReviewChanged, reviewList } from "./backend.svelte";
  import { sessionAdvice } from "./session";

  const KEY = "session.dismissed";
  let list = $state<ReviewListItem[]>([]);
  let now = $state(Date.now());
  let dismissed = $state(localStorage.getItem(KEY) ?? "");

  const load = () => reviewList(12).then((l) => (list = l)).catch(() => {});
  onMount(() => {
    load();
    const stop = onReviewChanged(load);
    const t = setInterval(() => (now = Date.now()), 60_000);
    return () => {
      clearInterval(t);
      void stop.then((f) => f());
    };
  });

  const note = $derived(sessionAdvice(list, now));
  function close() {
    if (!note) return;
    dismissed = note.id;
    localStorage.setItem(KEY, note.id);
  }
</script>

{#if note && note.id !== dismissed}
  <aside>
    <span class="games" aria-label="{note.wins} wins, {note.games.length - note.wins} losses this session">
      {#each note.games as w, i (i)}<i class:win={w}></i>{/each}
    </span>
    <div>
      <b>{note.title}</b>
      <div class="n">{note.text}</div>
    </div>
    <button class="x" aria-label="Close" onclick={close}>×</button>
  </aside>
{/if}

<style>
  aside {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: center;
    gap: var(--s3);
    padding: var(--s3);
    margin-bottom: var(--s3);
    background: var(--panel-2);
    border-radius: 8px;
  }
  .games {
    display: flex;
    gap: 3px;
  }
  .games i {
    width: 6px;
    height: 22px;
    border-radius: 2px;
    background: var(--enemy);
  }
  .games i.win {
    background: var(--good);
  }
  .x {
    border: 0;
    background: transparent;
    color: var(--muted);
    font-size: 18px;
    line-height: 1;
    padding: 4px 6px;
  }
</style>
