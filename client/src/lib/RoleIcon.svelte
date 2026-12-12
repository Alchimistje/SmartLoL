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
      <path d="M6 2c2.6 3 4 6.4 4.4 10.6L12 22l1.6-9.4C14 8.4 15.4 5 18 2c-2.6 1.6-4.6 4-6 7.2C10.6 6 8.6 3.6 6 2z" />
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
