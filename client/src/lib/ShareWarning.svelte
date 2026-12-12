<script lang="ts">
  let { message, onsettings, cached }: { message: string; onsettings: () => void; cached: boolean } = $props();
</script>

<section class="warn">
  <h2>Can't read the SmartLoL data on the NAS</h2>
  <p>{message}</p>
  <p class="n">
    {cached
      ? "Using the last copy on this PC until the share is reachable again."
      : "Until then the app shows sample data and no champion icons."}
  </p>
  <button onclick={onsettings}>Open Settings</button>
</section>

<style>
  .warn {
    background: color-mix(in srgb, var(--enemy) 12%, var(--panel));
    border: 1px solid color-mix(in srgb, var(--enemy) 55%, transparent);
    border-radius: 10px;
    padding: var(--s4);
    margin-bottom: var(--s3);
  }
  h2 {
    color: var(--enemy);
    margin: 0 0 var(--s2);
  }
  p {
    margin: 0 0 var(--s2);
    word-break: break-word;
  }
</style>
