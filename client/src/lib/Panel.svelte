<script lang="ts">
  import type { Snippet } from "svelte";

  let { title, placeholder = false, highlight = false, aside, children }: {
    title: string;
    placeholder?: boolean;
    highlight?: boolean;
    aside?: Snippet;
    children: Snippet;
  } = $props();
</script>

<section class:placeholder class:highlight>
  <header>
    <h2>{title}</h2>
    {#if placeholder}<span class="tag">mock</span>{/if}
    {#if aside}<span class="aside">{@render aside()}</span>{/if}
  </header>
  {@render children()}
</section>

<style>
  section {
    background: var(--panel);
    border: 1px solid var(--line);
    border-radius: 10px;
    padding: var(--s4);
    margin-bottom: var(--s3);
  }
  section.placeholder {
    border-style: dashed;
  }
  section.highlight {
    border-color: var(--gold);
    box-shadow: 0 0 0 1px var(--gold) inset;
  }
  header {
    display: flex;
    align-items: center;
    gap: var(--s2);
    margin-bottom: var(--s3);
  }
  h2 {
    border-left: 3px solid var(--gold);
    padding-left: var(--s2);
    line-height: 1.1;
  }
  .aside {
    margin-left: auto;
    display: flex;
    gap: var(--s1);
    align-items: center;
  }
  .tag {
    font-size: 10px;
    font-weight: 700;
    letter-spacing: 0.06em;
    color: var(--gold);
    border: 1px solid var(--gold);
    border-radius: 4px;
    padding: 0 5px;
  }
</style>
