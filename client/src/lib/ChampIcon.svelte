<script lang="ts">
  import { champIconUrl, store } from "./backend.svelte";

  // Champion portrait from Riot's Data Dragon CDN. Pass the id when known, else the name
  // (the Live Client only reports names). Without a picture (offline, brand-new champion) it shows
  // the first letters of the name, so rows stay aligned and readable.
  // Sizes follow docs/UI_LAYOUT.md: 28 compact, 40 rows, 56 focus.
  let { id = 0, name = "", size = 40, dim = false, title = "" }: {
    id?: number; name?: string; size?: number; dim?: boolean; title?: string;
  } = $props();
  /** The address that didn't load; another one (bundle loaded, new patch) is tried again. */
  let failed = $state("");
  const url = $derived(champIconUrl(id, name));
  const short = $derived((name || store.champions[id] || "").replace(/[^\p{L}]/gu, "").slice(0, size < 28 ? 2 : 3));
</script>

<span class="champ-icon" class:dim style="width:{size}px;height:{size}px" title={title || undefined}>
  {#if url && url !== failed}
    <img src={url} alt="" width={size} height={size} loading="lazy" decoding="async" onerror={() => (failed = url)} />
  {:else if short && store.icons.version}
    <span class="short" style="font-size:{Math.max(9, Math.round(size / 3))}px;line-height:{size}px">{short}</span>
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
  .short {
    display: block;
    text-align: center;
    font-family: var(--font-num);
    color: var(--muted);
  }
  .dim {
    filter: grayscale(1);
    opacity: 0.55;
  }
</style>
