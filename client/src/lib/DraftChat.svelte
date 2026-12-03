<script lang="ts">
  import type { ChatTurn } from "./types";
  import { draftChat } from "./backend.svelte";
  import Panel from "./Panel.svelte";

  /** Disabled (mock bundle) shows the panel greyed out. */
  let { disabled = false }: { disabled?: boolean } = $props();

  let turns = $state<ChatTurn[]>([]);
  let question = $state("");
  let pending = $state<string | null>(null);
  let error = $state<string | null>(null);

  async function ask(q: string) {
    if (pending !== null) return;
    pending = q;
    error = null;
    try {
      const r = await draftChat(q, $state.snapshot(turns));
      if (r.error) error = r.error;
      else turns.push({ question: q || "Why these picks?", answer: r.answer });
      if (!r.error) question = "";
    } catch (e) {
      error = String(e);
    } finally {
      pending = null;
    }
  }

  function submit(e: SubmitEvent) {
    e.preventDefault();
    const q = question.trim();
    if (q) ask(q);
  }
</script>

<Panel title="Ask SmartLoL" placeholder={disabled}>
  {#snippet aside()}
    <button class="why" disabled={disabled || pending !== null} onclick={() => ask("")}>Why these picks?</button>
  {/snippet}
  {#if turns.length}
    <ul class="turns">
      {#each turns as t, i (i)}
        <li>
          <div class="q">{t.question}</div>
          <div class="a">{t.answer}</div>
        </li>
      {/each}
    </ul>
  {/if}
  {#if pending !== null}
    <div class="muted">{pending ? `Thinking about “${pending}”…` : "Explaining the top picks…"}</div>
  {:else if error}
    <div class="muted">{error}</div>
  {/if}
  <form onsubmit={submit}>
    <input
      type="text"
      placeholder="e.g. Is Ahri safe into their jungle? What do I ban for my duo?"
      bind:value={question}
      disabled={disabled || pending !== null}
      maxlength="300"
    />
    <button type="submit" disabled={disabled || pending !== null || !question.trim()}>Ask</button>
  </form>
  <div class="n foot">Claude Haiku · explains SmartLoL's numbers · champions only, no player data</div>
</Panel>

<style>
  .turns {
    list-style: none;
    margin: 0 0 var(--s2);
    padding: 0;
    display: grid;
    gap: var(--s3);
  }
  .q {
    font-weight: 700;
    color: var(--gold);
    margin-bottom: var(--s1);
  }
  .a {
    white-space: pre-line;
    line-height: 1.45;
  }
  form {
    display: flex;
    gap: var(--s2);
    margin-top: var(--s2);
  }
  input {
    flex: 1;
    min-width: 0;
  }
  .why {
    font-size: var(--fs-sm);
  }
  .foot {
    margin-top: var(--s2);
  }
</style>
