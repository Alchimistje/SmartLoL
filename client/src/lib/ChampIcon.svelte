<script lang="ts">
  import { champIconUrl } from "./backend.svelte";

  // Champion portrait from Riot's Data Dragon CDN. Pass the id when known, else the name
  // (the Live Client only reports names). Keeps its square (empty) when no icon is known,
  // so rows stay aligned. Sizes follow docs/UI_LAYOUT.md: 28 compact, 40 rows, 56 focus.
  let { id = 0, name = "", size = 40, dim = false, title = "" }: {
    id?: number; name?: string; size?: number; dim?: boolean; title?: string;
  } = $props();
  let failed = $state(false);
  const url = $derived(champIconUrl(id, name));
  $effect(() => {
    url; // retry when the icon source changes (e.g. bundle loaded)
    failed = false;
  });
</script>

<span class="champ-icon" class:dim style="width:{size}px;height:{size}px" title={title || undefined}>
  {#if url && !failed}
    <img src={url} alt="" width={size} height={size} loading="lazy" onerror={() => (failed = true)} />
  {/if}
</span>

<style>
  .champ-icon {
    display: inline-block;
    flex: none;
    border-radius: 6px;
    overflow: hidden;
    background: var(--panel-2);
    box-shadow: 0 0 0 1px var(--line);
    vertical-align: middle;
  }
  img {
    display: block;
    /* Data Dragon portraits have a dark frame; zoom slightly to crop it. */
    transform: scale(1.1);
  }
  .dim {
    filter: grayscale(1);
    opacity: 0.55;
  }
</style>
