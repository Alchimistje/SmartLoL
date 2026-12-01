<script lang="ts">
  import type { Snippet } from "svelte";

  let { title, placeholder = false, highlight = false, children }: {
    title: string;
    placeholder?: boolean;
    highlight?: boolean;
    children: Snippet;
  } = $props();
</script>

<section class:placeholder class:highlight>
  <h2>
    {title}
    {#if placeholder}<span class="tag">mock</span>{/if}
  </h2>
  {@render children()}
</section>

<style>
  section {
    background: var(--panel);
    border: 1px solid var(--line);
    border-radius: 6px;
    padding: 8px;
    margin-bottom: 8px;
  }
  section.placeholder {
    border-style: dashed;
  }
  section.highlight {
    border-color: var(--gold);
    box-shadow: 0 0 0 1px var(--gold) inset;
  }
  .tag {
    float: right;
    font-size: 9px;
    letter-spacing: 0.06em;
    color: var(--gold);
    border: 1px solid var(--gold);
    border-radius: 3px;
    padding: 0 4px;
  }
</style>
