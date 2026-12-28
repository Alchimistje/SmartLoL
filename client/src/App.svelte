<script lang="ts">
  import { isOlder } from "./lib/patch";
  import { onMount, tick } from "svelte";
  import { init, isTauri, loadFixture, hideWindow, logUiError, matchupNav, store } from "./lib/backend.svelte";
  import Idle from "./lib/Idle.svelte";
  import ChampSelect from "./lib/ChampSelect.svelte";
  import InGame from "./lib/InGame.svelte";
  import SettingsView from "./lib/Settings.svelte";
  import Home from "./lib/Home.svelte";
  import Duo from "./lib/Duo.svelte";
  import Matchup from "./lib/Matchup.svelte";
  import PatchBanner from "./lib/PatchBanner.svelte";
  import PlantWarning from "./lib/PlantWarning.svelte";
  import ShareWarning from "./lib/ShareWarning.svelte";
  import UpdateBanner from "./lib/UpdateBanner.svelte";
  import Icon from "./lib/Icon.svelte";
  import { scrollPage } from "./lib/scroll";

  let showSettings = $state(false);
  let showHome = $state(false);
  let showDuo = $state(false);
  let reviewMatch = $state<string | null>(null);
  let error = $state("");
  const devTools = !isTauri || import.meta.env.DEV;

  // After a caught screen error: try again once new state arrives or another screen is opened.
  let failedOn: unknown[] | null = null;
  function retryOn(now: unknown[], reset: () => void) {
    if (failedOn && now.some((x, i) => x !== failedOn![i])) queueMicrotask(reset);
    failedOn = now;
    return null;
  }

  onMount(() => {
    init().catch((e) => (error = String(e)));
  });

  // Each part on its own, so a change in one doesn't redraw the screens of the others.
  const champSelect = $derived(store.snap.champSelect);
  const game = $derived(store.snap.live);
  const lastGame = $derived(store.snap.lastGame);
  const draft = $derived(store.snap.draft);
  const advice = $derived(store.snap.liveAdvice);
  const plant = $derived(store.snap.plant);
  const patchAlerts = $derived(store.snap.patchAlerts);

  const view = $derived(game ? "ingame" : champSelect ? "champselect" : lastGame ? "postgame" : "idle");

  const showMatchup = $derived(matchupNav.target !== null);
  const anyOpen = $derived(showHome || showDuo || showSettings || showMatchup);
  // The live screen behind the tabs, with a header button back to it.
  const live = $derived.by((): { label: string; icon: "draft" | "game" } | null => {
    if (view === "champselect") return { label: "Draft", icon: "draft" };
    if (view === "ingame") return { label: "Game", icon: "game" };
    if (view === "postgame") return { label: "Last game", icon: "game" };
    return null;
  });
  /** Close the other views (all header buttons share one slot). */
  function only(v: "home" | "duo" | "settings" | "matchup" | null) {
    showHome = v === "home";
    showDuo = v === "duo";
    showSettings = v === "settings";
    if (v !== "matchup") matchupNav.target = null;
  }

  // Entering champ select or a game takes over the window: close Home, Duo, Settings or a matchup.
  // Only on the change, so those can still be opened during the draft.
  let lastView = "";
  $effect(() => {
    const v = view;
    if (v !== lastView && (v === "champselect" || v === "ingame")) only(null);
    lastView = v;
  });

  // A newly opened screen starts at its top, not where the last one was scrolled to.
  const screen = $derived(showSettings ? "settings" : showHome ? "home" : showDuo ? "duo" : showMatchup ? "matchup" : view);
  $effect(() => {
    void screen;
    void tick().then(() => scrollPage(0));
  });

  const oldStats = $derived.by(() => {
    const { bundle, gamePatch } = store.snap;
    if (!bundle || bundle.isMock || !isOlder(bundle.patch, gamePatch)) return "";
    return `The game is on patch ${gamePatch}, these statistics are from ${bundle.patch}. New or changed items and runes are missing until the NAS has enough games of the new patch, usually a day or two.`;
  });

  const status = $derived(
    !store.snap.lcuConnected ? "Waiting for League client" : store.snap.phase || "Connected",
  );
</script>

<div class="shell">
  <header>
    <span class="brand">SmartLoL</span>
    <span class="status" class:on={store.snap.lcuConnected} title={status}>{status}</span>
    {#if oldStats}
      <span class="old" title={oldStats}>Stats: {store.snap.bundle?.patch}</span>
    {/if}
    <span class="spacer"></span>
    {#if live}
      <button class="live" title="Back to the {live.label.toLowerCase()}" aria-label={live.label} class:active={!anyOpen} onclick={() => only(null)}>
        <Icon name={live.icon} /><span>{live.label}</span></button>
    {/if}
    <button title="Home: your rank, form and recent games" aria-label="Home" class:active={showHome} onclick={() => { only(showHome ? null : "home"); reviewMatch = null; }}>
      <Icon name="home" />{#if showHome}<span>Home</span>{/if}</button>
    <button title="Duo: you and your duo together" aria-label="Duo" class:active={showDuo} onclick={() => only(showDuo ? null : "duo")}>
      <Icon name="duo" />{#if showDuo}<span>Duo</span>{/if}</button>
    <button title="Matchups: the patch numbers and your record" aria-label="Matchups" class:active={showMatchup}
      onclick={() => { if (showMatchup) only(null); else { only("matchup"); matchupNav.target = { role: "", me: 0, enemy: 0 }; } }}>
      <Icon name="matchup" />{#if showMatchup}<span>Matchups</span>{/if}</button>
    <button title="Settings" aria-label="Settings" class:active={showSettings} onclick={() => only(showSettings ? null : "settings")}>
      <Icon name="settings" />{#if showSettings}<span>Settings</span>{/if}</button>
    {#if isTauri}
      <button title="Hide (the hotkey shows it again)" aria-label="Hide" onclick={hideWindow}><Icon name="hide" /></button>
    {/if}
  </header>

  <main class:fill={screen === "champselect"}>
    <!-- A screen error must not freeze the app: log it, show a line, retry on the next update. -->
    <svelte:boundary onerror={(e) => logUiError(e)}>
      {#if error}
        <p class="error">{error}</p>
      {/if}
      {#if store.update?.available && !game && !champSelect}
        <UpdateBanner status={store.update} />
      {/if}
      {#if store.snap.shareError && !game && (!champSelect || store.snap.bundle?.isMock !== false)}
        <ShareWarning
          message={store.snap.shareError}
          cached={store.snap.bundle?.isMock === false}
          onsettings={() => only("settings")}
        />
      {/if}
      {#if plant && (screen === "idle" || screen === "home") && !game}
        <PlantWarning {plant} />
      {/if}
      {#if patchAlerts && screen === "idle"}
        <PatchBanner alerts={patchAlerts} />
      {/if}
      {#if showSettings}
        <SettingsView />
      {:else if showHome}
        {#key reviewMatch}<Home initial={reviewMatch} />{/key}
      {:else if showDuo}
        <Duo />
      {:else if showMatchup}
        {#if game || champSelect}<button class="back" onclick={() => only(null)}>Back to the {game ? "game" : "draft"}</button>{/if}
        {#key matchupNav.target}<Matchup />{/key}
      {:else if game}
        <div class="flow"><InGame {game} {advice} /></div>
      {:else if champSelect}
        <ChampSelect cs={champSelect} {draft} />
      {:else if lastGame}
        {@const pg = lastGame}
        <div class="flow">
          <InGame game={pg.view} advice={pg.advice} ended={pg}
            onReview={(id) => { only("home"); reviewMatch = id; }} />
        </div>
      {:else}
        <div class="flow"><Idle snap={store.snap} /></div>
      {/if}
      {#snippet failed(e, reset)}
        {@const _r = retryOn([store.snap, screen], reset)}
        <p class="muted">Something on this screen failed; it reloads with the next update. Details are in SmartLoL.log.</p>
        <!-- The error itself, so it can be read off the screen when the log isn't at hand. -->
        <pre class="crash">{e instanceof Error ? (e.stack ?? e.message) : String(e)}</pre>
      {/snippet}
    </svelte:boundary>
  </main>

  {#if devTools}
    <footer>
      <span class="muted">fixtures:</span>
      <button onclick={() => loadFixture("disconnected")}>off</button>
      <button onclick={() => loadFixture("idle")}>idle</button>
      <button onclick={() => loadFixture("ban")}>ban</button>
      <button onclick={() => loadFixture("champselect")}>draft</button>
      <button onclick={() => loadFixture("locked")}>locked</button>
      <button onclick={() => loadFixture("full")}>full</button>
      <button onclick={() => loadFixture("early")}>early</button>
      <button onclick={() => loadFixture("ingame")}>game</button>
      <button onclick={() => loadFixture("kaisa")}>kai'sa</button>
      <button onclick={() => loadFixture("tear")}>tear</button>
      <button onclick={() => loadFixture("aramselect")}>aram draft</button>
      <button onclick={() => loadFixture("aram")}>aram</button>
      <button onclick={() => loadFixture("postgame")}>post</button>
      <button onclick={() => loadFixture("keyexpired")}>key</button>
      <button onclick={() => loadFixture("oldpatch")}>old patch</button>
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
  /* Statistics of an earlier patch than the game. */
  .old {
    flex: none;
    font-size: var(--fs-xs);
    color: var(--gold);
    border: 1px solid var(--gold);
    border-radius: 4px;
    padding: 1px 6px;
    white-space: nowrap;
  }
  .spacer {
    flex: 1;
  }
  header button.live {
    color: var(--text);
    margin-right: var(--s2);
  }
  /* Narrow window: icons only (their names are in the tooltip), then the status as just its dot. */
  @media (max-width: 620px) {
    header button span {
      display: none;
    }
  }
  @media (max-width: 460px) {
    /* No room for both: the warning matters more than the name. */
    .brand:has(~ .old) {
      display: none;
    }
    header {
      gap: 2px;
      padding: 6px var(--s2);
    }
    .status {
      width: 20px;
      flex: none;
      text-overflow: clip;
    }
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
  .crash {
    font-size: var(--fs-xs);
    color: var(--muted);
    white-space: pre-wrap;
    word-break: break-word;
    max-height: 40vh;
    overflow: auto;
    user-select: text;
  }
</style>
