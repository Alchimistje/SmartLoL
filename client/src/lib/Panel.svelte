<script lang="ts">
  import type { Snippet } from "svelte";

  // A flat section: sentence-case title, hairline divider above, no card chrome.
  // `placeholder` is kept for callers; mock data is flagged once per view, not per section.
  // `owner` marks a section as about you or your duo (teal / purple marker before the title).
  let { title, placeholder: _placeholder = false, highlight = false, owner, aside, children }: {
    title: string;
    owner?: "me" | "duo";
    placeholder?: boolean;
    highlight?: boolean;
    aside?: Snippet;
    children: Snippet;
  } = $props();
</script>

<section class:highlight class:me={owner === "me"} class:duo={owner === "duo"}>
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
  /* The owner's colour is for the marker; the text inside stays readable white. */
  section.me,
  section.duo {
    color: var(--text);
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
  section.me h2::before,
  section.duo h2::before {
    content: "";
    display: inline-block;
    width: 3px;
    height: 0.9em;
    border-radius: 2px;
    margin-right: var(--s2);
    vertical-align: -1px;
    background: var(--me);
  }
  section.duo h2::before {
    background: var(--duo);
  }
  header {
    display: flex;
    align-items: center;
    gap: var(--s2);
    margin-bottom: var(--s3);
  }
  .aside :global(.info) {
    margin: 0 0 0 var(--s1);
  }
  .aside {
    margin-left: auto;
    display: flex;
    gap: var(--s1);
    align-items: center;
  }
</style>
