<script lang="ts">
  // Item / summoner-spell square from Data Dragon. Renders nothing without a source or on load error.
  let { src, size = 30, title = "" }: { src: string; size?: number; title?: string } = $props();
  let failed = $state(false);
  $effect(() => {
    src;
    failed = false;
  });
</script>

{#if src && !failed}
  <img class="game-icon" {src} alt={title} {title} width={size} height={size} loading="lazy" onerror={() => (failed = true)} />
{/if}

<style>
  .game-icon {
    border-radius: 4px;
    border: 1px solid var(--line);
    flex: none;
    display: block;
  }
</style>
