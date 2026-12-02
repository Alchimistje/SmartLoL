<script lang="ts">
  import { champIconUrl } from "./backend.svelte";

  // Champion portrait from Riot's Data Dragon CDN. Pass the id when known, else the name
  // (the Live Client only reports names). Renders nothing when no icon is known.
  let { id = 0, name = "", size = 20 }: { id?: number; name?: string; size?: number } = $props();
  let failed = $state(false);
  const url = $derived(champIconUrl(id, name));
  $effect(() => {
    url; // retry when the icon source changes (e.g. bundle loaded)
    failed = false;
  });
</script>

{#if url && !failed}
  <img class="champ-icon" src={url} alt="" width={size} height={size} loading="lazy" onerror={() => (failed = true)} />
{/if}

<style>
  .champ-icon {
    border-radius: 3px;
    vertical-align: middle;
    margin-right: 4px;
    flex: none;
  }
</style>
