<script lang="ts">
  // Lane glyph (top / jungle / mid / bot / support) in currentColor. Falls back to
  // the plain name for anything that isn't a lane.
  import { lane, laneName } from "./roles";

  let { role, size = 16, title = "" }: { role: string | null | undefined; size?: number; title?: string } = $props();
  const l = $derived(lane(role));
  const label = $derived(title || laneName(role));
</script>

{#if l}
  <svg class="role-icon" width={size} height={size} viewBox="0 0 24 24" role="img" aria-label={label}>
    <title>{label}</title>
    {#if l === "TOP"}
      <path d="M2 2h17l-5 5H7v7l-5 5z" />
      <path class="dim" d="M22 6v16H6l3-3h10V9z" />
    {:else if l === "BOTTOM"}
      <path d="M22 22H5l5-5h7v-7l5-5z" />
      <path class="dim" d="M2 18V2h16l-3 3H5v10z" />
    {:else if l === "MIDDLE"}
      <path d="M16 2h6v6L8 22H2v-6z" />
      <path class="dim" d="M3 3h9l-3 3H6v3l-3 3z M21 21h-9l3-3h3v-3l3-3z" />
    {:else if l === "JUNGLE"}
      <path d="M12 2c1.7 4.4 2.3 10 .7 20h-1.4C9.7 12 10.3 6.4 12 2z" />
      <path d="M3 5.5c3.9 2.1 6.5 5.6 7.6 10.6l-.5 3.6C8.7 14.6 6.5 10 3 5.5z" />
      <path d="M21 5.5c-3.9 2.1-6.5 5.6-7.6 10.6l.5 3.6c1.4-5.1 3.6-9.7 7.1-14.2z" />
    {:else}
      <path d="M9 3h6l-1.2 3h-3.6z" />
      <path d="M2 7h7l3 3 3-3h7l-3.5 4.5H15L12 22l-3-10.5H5.5z" />
    {/if}
  </svg>
{:else if role}
  <span>{role}</span>
{/if}

<style>
  .role-icon {
    fill: currentColor;
    flex: none;
    vertical-align: -0.15em;
  }
  .dim {
    opacity: 0.22;
  }
</style>
