<script lang="ts">
  import type { Snippet } from "svelte";

  // A flat section: sentence-case title, hairline divider above, no card chrome.
  // `placeholder` is kept for callers; mock data is flagged once per view, not per section.
  let { title, placeholder: _placeholder = false, highlight = false, aside, children }: {
    title: string;
    placeholder?: boolean;
    highlight?: boolean;
    aside?: Snippet;
    children: Snippet;
  } = $props();
</script>

<section class:highlight>
  <header>
    <h2>{title}</h2>
    {#if aside}<span class="aside">{@render aside()}</span>{/if}
  </header>
  {@render children()}
</section>

<style>
  section {
    padding: var(--s4) 0;
    border-top: 1px solid var(--line);
    break-inside: avoid;
  }
  section:first-child {
    border-top: 0;
    padding-top: var(--s2);
  }
  section.highlight h2 {
    color: var(--gold);
  }
  section.highlight h2::after {
    content: "";
    display: inline-block;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--gold);
    margin-left: var(--s2);
    vertical-align: 2px;
  }
  header {
    display: flex;
    align-items: baseline;
    gap: var(--s2);
    margin-bottom: var(--s3);
  }
  .aside {
    margin-left: auto;
    display: flex;
    gap: var(--s1);
    align-items: center;
  }
</style>
