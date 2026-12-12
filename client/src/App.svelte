<script lang="ts">
  import { onMount } from "svelte";
  import { init, isTauri, loadFixture, hideWindow, matchupNav, store } from "./lib/backend.svelte";
  import Idle from "./lib/Idle.svelte";
  import ChampSelect from "./lib/ChampSelect.svelte";
  import InGame from "./lib/InGame.svelte";
  import SettingsView from "./lib/Settings.svelte";
  import Review from "./lib/Review.svelte";
  import Form from "./lib/Form.svelte";
  import Duo from "./lib/Duo.svelte";
  import Matchup from "./lib/Matchup.svelte";
  import PatchBanner from "./lib/PatchBanner.svelte";
  import PlantWarning from "./lib/PlantWarning.svelte";
  import ShareWarning from "./lib/ShareWarning.svelte";
  import UpdateBanner from "./lib/UpdateBanner.svelte";
  import Icon from "./lib/Icon.svelte";

  let showSettings = $state(false);
  let showReview = $state(false);
  let showForm = $state(false);
  let showDuo = $state(false);
  let reviewMatch = $state<string | null>(null);
  let error = $state("");
  const devTools = !isTauri || import.meta.env.DEV;

  onMount(() => {
    init().catch((e) => (error = String(e)));
  });

  const view = $derived.by(() => {
    const s = store.snap;
    if (s.live) return "ingame";
    if (s.champSelect) return "champselect";
    if (s.lastGame) return "postgame";
    return "idle";
  });

  const showMatchup = $derived(matchupNav.target !== null);
  /** Close the other views (all header buttons share one slot). */
  function only(v: "form" | "duo" | "review" | "settings" | "matchup" | null) {
    showForm = v === "form";
    showDuo = v === "duo";
    showReview = v === "review";
    showSettings = v === "settings";
    if (v !== "matchup") matchupNav.target = null;
  }

  const status = $derived(
    !store.snap.lcuConnected ? "Waiting for League client" : store.snap.phase || "Connected",
  );
</script>

<div class="shell">
  <header>
    <span class="brand">SmartLoL</span>
    <span class="status" class:on={store.snap.lcuConnected}>{status}</span>
    <span class="spacer"></span>
    <button title="Form: you vs the benchmark" aria-label="Form" class:active={showForm} onclick={() => only(showForm ? null : "form")}>
      <Icon name="form" />{#if showForm}<span>Form</span>{/if}</button>
    <button title="Duo: you and your duo together" aria-label="Duo" class:active={showDuo} onclick={() => only(showDuo ? null : "duo")}>
      <Icon name="duo" />{#if showDuo}<span>Duo</span>{/if}</button>
    <button title="Matchups: the patch numbers and your record" aria-label="Matchups" class:active={showMatchup}
      onclick={() => { if (showMatchup) only(null); else { only("matchup"); matchupNav.target = { role: "", me: 0, enemy: 0 }; } }}>
      <Icon name="matchup" />{#if showMatchup}<span>Matchups</span>{/if}</button>
    <button title="Review: your last games" aria-label="Review" class:active={showReview} onclick={() => { only(showReview ? null : "review"); reviewMatch = null; }}>
      <Icon name="review" />{#if showReview}<span>Review</span>{/if}</button>
    <button title="Settings" aria-label="Settings" class:active={showSettings} onclick={() => only(showSettings ? null : "settings")}>
      <Icon name="settings" />{#if showSettings}<span>Settings</span>{/if}</button>
    {#if isTauri}
      <button title="Hide (the hotkey shows it again)" aria-label="Hide" onclick={hideWindow}><Icon name="hide" /></button>
    {/if}
  </header>

  <main class:fill={view === "champselect" && !showSettings && !showReview && !showForm && !showDuo && !showMatchup && !!store.snap.champSelect}>
    {#if error}
      <p class="error">{error}</p>
    {/if}
    {#if store.update?.available && !store.snap.live && !store.snap.champSelect}
      <UpdateBanner status={store.update} />
    {/if}
    {#if store.snap.shareError && !store.snap.live && (!store.snap.champSelect || store.snap.bundle?.isMock !== false)}
      <ShareWarning
        message={store.snap.shareError}
        cached={store.snap.bundle?.isMock === false}
        onsettings={() => only("settings")}
      />
    {/if}
    {#if store.snap.plant && (view === "idle" || showReview) && !showSettings && !store.snap.live}
      <PlantWarning plant={store.snap.plant} />
    {/if}
    {#if store.snap.patchAlerts && view === "idle" && !showSettings && !showReview}
      <PatchBanner alerts={store.snap.patchAlerts} />
    {/if}
    {#if showSettings}
      <SettingsView />
    {:else if showForm && !store.snap.live}
      <div class="flow"><Form /></div>
    {:else if showDuo && !store.snap.live}
      <Duo />
    {:else if showMatchup && !store.snap.live}
      {#if store.snap.champSelect}<button class="back" onclick={() => only(null)}>Back to the draft</button>{/if}
      {#key matchupNav.target}<Matchup />{/key}
    {:else if showReview && !store.snap.live}
      <div class="flow">{#key reviewMatch}<Review initial={reviewMatch} />{/key}</div>
    {:else if view === "champselect" && store.snap.champSelect}
      <ChampSelect cs={store.snap.champSelect} draft={store.snap.draft} />
    {:else if view === "ingame" && store.snap.live}
      <div class="flow"><InGame game={store.snap.live} advice={store.snap.liveAdvice} /></div>
    {:else if view === "postgame" && store.snap.lastGame}
      {@const pg = store.snap.lastGame}
      <div class="flow">
        <InGame game={pg.view} advice={pg.advice} ended={pg}
          onReview={(id) => { only("review"); reviewMatch = id; }} />
      </div>
    {:else}
      <div class="flow"><Idle snap={store.snap} /></div>
    {/if}
  </main>

  {#if devTools}
    <footer>
      <span class="muted">fixtures:</span>
      <button onclick={() => loadFixture("disconnected")}>off</button>
      <button onclick={() => loadFixture("idle")}>idle</button>
      <button onclick={() => loadFixture("champselect")}>draft</button>
      <button onclick={() => loadFixture("ingame")}>game</button>
      <button onclick={() => loadFixture("postgame")}>post</button>
      <button onclick={() => loadFixture("keyexpired")}>key</button>
    </footer>
  {/if}
</div>

<style>
  .back {
    margin-bottom: var(--s2);
  }
  .shell {
    display: flex;
    flex-direction: column;
    height: 100%;
  }
  header {
    display: flex;
    align-items: center;
    gap: var(--s2);
    padding: 6px var(--s4);
    min-height: 44px;
    border-bottom: 1px solid var(--line);
  }
  .brand {
    font-family: var(--font-num);
    font-size: var(--fs-lg);
    color: var(--gold);
  }
  .status {
    font-size: var(--fs-xs);
    color: var(--muted);
    padding: 2px 6px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    min-width: 0;
  }
  .status::before {
    content: "●";
    margin-right: 6px;
    color: var(--enemy);
  }
  .status.on::before {
    color: var(--good);
  }
  header button {
    flex: none;
    display: flex;
    align-items: center;
    gap: 6px;
    background: transparent;
    border-color: transparent;
    color: var(--muted);
  }
  header button:hover:not(:disabled) {
    color: var(--text);
    border-color: var(--line);
  }
  header button.active {
    border-color: var(--gold);
    color: var(--gold);
  }
  .spacer {
    flex: 1;
  }
  main {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: var(--s3) var(--s4);
    scrollbar-width: thin;
    scrollbar-color: var(--line) transparent;
  }
  main.fill {
    padding: 0;
    overflow: hidden;
  }
  @media (max-width: 1000px) {
    main.fill {
      overflow-y: auto;
    }
  }
  footer {
    display: flex;
    gap: var(--s1);
    align-items: center;
    padding: var(--s1) var(--s4);
    border-top: 1px dashed var(--line);
    font-size: var(--fs-xs);
  }
  footer button {
    padding: 2px var(--s2);
    font-size: var(--fs-xs);
  }
  .error {
    color: var(--enemy);
  }
</style>
