<script lang="ts">
  // What the marks on the build tiles mean; only the ones in use.
  import type { BuildPath } from "./types";

  let { path }: { path: BuildPath | null } = $props();
  const winMore = $derived(!!path && [...path.steps.flatMap((s) => s.options), ...path.late].some((o) => o.winMore));
</script>

{#if path?.vsComp}<span class="n" title="Options marked ◆ are scored against this enemy comp">◆ vs {path.vsComp}</span>{/if}
{#if winMore}<span class="n" title="Options marked ▲ are mostly bought by players who were already ahead">▲ when ahead</span>{/if}
