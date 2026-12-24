<script lang="ts">
  import Info from "./Info.svelte";
  import { draftChat, draftUi } from "./backend.svelte";
  import Panel from "./Panel.svelte";

  /** Disabled (mock bundle) shows the panel greyed out. */
  let { disabled = false }: { disabled?: boolean } = $props();

  const turns = $derived(draftUi.chat);
  let question = $state("");
  let pending = $state<string | null>(null);
  let error = $state<string | null>(null);

  async function ask(q: string) {
    if (pending !== null) return;
    pending = q;
    error = null;
    try {
      const before = draftUi.chat;
      const r = await draftChat(q, before);
      if (r.error) error = r.error;
      else if (draftUi.chat === before) {
        // (else a new champ select started while it was thinking)
        draftUi.chat = [...before, { question: q || "Why these picks?", answer: r.answer }];
        question = "";
      }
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
    <Info text="Claude Haiku · explains SmartLoL's numbers · champions only, no player data" />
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
      placeholder="Is Ahri safe into their jungle?"
      bind:value={question}
      disabled={disabled || pending !== null}
      maxlength="300"
    />
    <button type="submit" disabled={disabled || pending !== null || !question.trim()}>Ask</button>
  </form>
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
</style>
