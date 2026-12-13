<script lang="ts">
  // Small stroke icons for buttons and labels (currentColor).
  type Name = "home" | "form" | "duo" | "matchup" | "review" | "settings" | "hide" | "progress";
  let { name, size = 18 }: { name: Name; size?: number } = $props();
</script>

<svg class="ico" width={size} height={size} viewBox="0 0 24 24" aria-hidden="true">
  {#if name === "home"}
    <path d="M3 11l9-7 9 7" /><path d="M5 9.5V20h5v-6h4v6h5V9.5" />
  {:else if name === "form"}
    <path d="M3 17l5-5 4 3 8-9" /><path d="M15 6h5v5" />
  {:else if name === "progress"}
    <path d="M4 20V10M10 20V4M16 20v-7M22 20H2" />
  {:else if name === "duo"}
    <circle cx="8" cy="8" r="3" /><circle cx="16" cy="8" r="3" /><path d="M2 20c0-3.3 2.7-6 6-6s6 2.7 6 6M14 14.3c.6-.2 1.3-.3 2-.3 3.3 0 6 2.7 6 6" />
  {:else if name === "matchup"}
    <path d="M4 4l11 11M20 4L9 15M13 17l4-4M11 17l-4-4M16 16l4 4M8 16l-4 4" />
  {:else if name === "review"}
    <path d="M3 12a9 9 0 1 0 3-6.7L3 8" /><path d="M3 3v5h5M12 7v5l3 2" />
  {:else if name === "settings"}
    <circle cx="12" cy="12" r="3" /><path d="M12 2v3M12 19v3M2 12h3M19 12h3M4.9 4.9 7 7M17 17l2.1 2.1M4.9 19.1 7 17M17 7l2.1-2.1" />
  {:else if name === "hide"}
    <path d="M5 12h14" />
  {/if}
</svg>

<style>
  .ico {
    fill: none;
    stroke: currentColor;
    stroke-width: 1.8;
    stroke-linecap: round;
    stroke-linejoin: round;
    flex: none;
    display: block;
  }
</style>
