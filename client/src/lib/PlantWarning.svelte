<script lang="ts">
  import type { PlantHealth } from "./types";

  let { plant }: { plant: PlantHealth } = $props();

  const since = (ts: number | null) => {
    if (ts == null) return "a while";
    const d = new Date(ts * 1000);
    const h = (Date.now() / 1000 - ts) / 3600;
    return `${d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })} (${h < 1 ? `${Math.round(h * 60)} min` : `${h.toFixed(1)} h`} ago)`;
  };
</script>

{#if plant.state === "key"}
  <section class="warn">
    <h2>Riot API key expired</h2>
    <p>Rejected since {since(plant.keyRejectedSince)}. No new games are fetched, yours included, so review and profile stop updating.</p>
    <p class="n">
      Get a new key at developer.riotgames.com and save it as <code>secrets/riot_api_key</code> on the NAS. The plant
      retries every 5 min and catches up on missed own games. Development keys last 24 h; a personal key does not expire.
    </p>
  </section>
{:else if plant.state === "offline"}
  <section class="warn">
    <h2>Data plant not running</h2>
    <p>Last report {since(plant.updatedTs)}. Check the smartlol-plant container on the NAS.</p>
  </section>
{:else if plant.state === "profile"}
  <section class="warn">
    <h2>Your games aren't updating</h2>
    <p>The data plant runs, but your profile was last written {since(plant.profileTs)}. Recent games, comfort and review stay as they were.</p>
    <p class="n">Check the smartlol-bundler container log on the NAS for the profile export error.</p>
  </section>
{/if}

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
  }
  p:last-child {
    margin: 0;
  }
  code {
    font-size: var(--fs-xs);
  }
</style>
