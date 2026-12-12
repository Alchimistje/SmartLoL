<script lang="ts">
  import type { UpdateStatus } from "./types";
  import { updateInstall } from "./backend.svelte";

  let { status }: { status: UpdateStatus } = $props();
  let failed = $state("");

  async function go() {
    failed = "";
    try {
      await updateInstall();
    } catch (e) {
      failed = String(e);
    }
  }
</script>

<section class="upd">
  <span><b>SmartLoL {status.available}</b> is ready <span class="n">(you have {status.current})</span></span>
  <button class="primary" disabled={status.busy} onclick={go}>{status.busy ? "Updating…" : "Restart to update"}</button>
  {#if failed || status.error}<span class="err">{failed || status.error}</span>{/if}
</section>

<style>
  .upd {
    display: flex;
    align-items: center;
    gap: var(--s3);
    background: color-mix(in srgb, var(--good) 12%, var(--panel));
    border: 1px solid color-mix(in srgb, var(--good) 50%, transparent);
    border-radius: 10px;
    padding: var(--s2) var(--s4);
    margin-bottom: var(--s3);
  }
  .err {
    color: var(--enemy);
  }
</style>
