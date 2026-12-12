<script lang="ts">
  import { onMount } from "svelte";
  import type { MonitorInfo, Settings } from "./types";
  import { getSettings, listMonitors, moveToMonitor, saveSettings, store, updateCheck, updateInstall } from "./backend.svelte";
  import Panel from "./Panel.svelte";
  import PickScoring from "./PickScoring.svelte";

  let settings = $state<Settings | null>(null);
  let monitors = $state<MonitorInfo[]>([]);
  let capturing = $state(false);
  let message = $state("");
  let isError = $state(false);

  onMount(async () => {
    settings = await getSettings();
    monitors = await listMonitors();
  });

  const MODIFIER_CODES = ["ControlLeft", "ControlRight", "ShiftLeft", "ShiftRight", "AltLeft", "AltRight", "MetaLeft", "MetaRight"];

  function onKey(e: KeyboardEvent) {
    if (!capturing || !settings) return;
    e.preventDefault();
    if (e.code === "Escape") {
      capturing = false;
      return;
    }
    if (MODIFIER_CODES.includes(e.code)) return;
    const parts: string[] = [];
    if (e.ctrlKey) parts.push("Ctrl");
    if (e.altKey) parts.push("Alt");
    if (e.shiftKey) parts.push("Shift");
    if (e.metaKey) parts.push("Super");
    if (parts.length === 0 && !/^F\d{1,2}$/.test(e.code)) {
      flash("Use at least one modifier (Ctrl/Alt/Shift), or an F-key.", true);
      return;
    }
    // KeyboardEvent.code (KeyL, Digit1, F9, Space) is what the shortcut parser expects.
    parts.push(e.code);
    settings.hotkey = parts.join("+");
    capturing = false;
  }

  function flash(text: string, err = false) {
    message = text;
    isError = err;
  }

  async function save() {
    if (!settings) return;
    try {
      // Pick weights save themselves live; keep whatever is stored now.
      const cur = await getSettings();
      settings.draftWeights = cur.draftWeights;
      settings = await saveSettings($state.snapshot(settings));
      flash("Saved.");
    } catch (e) {
      flash(String(e), true);
    }
  }

  const checkedAt = (ts: number | null) =>
    ts == null ? "not yet" : new Date(ts * 1000).toLocaleString([], { dateStyle: "short", timeStyle: "short" });

  async function check() {
    try {
      await updateCheck();
    } catch (e) {
      flash(String(e), true);
    }
  }

  async function install() {
    try {
      await updateInstall();
    } catch (e) {
      flash(String(e), true);
    }
  }

  async function move(name: string) {
    try {
      await moveToMonitor(name);
      monitors = await listMonitors();
      if (settings) settings.monitor = name;
      flash(`Moved to ${name}.`);
    } catch (e) {
      flash(String(e), true);
    }
  }
</script>

<svelte:window onkeydown={onKey} />

{#if settings}
<div class="cols">
<div class="left">
  <Panel title="Toggle hotkey">
    <div class="line">
      <input readonly value={capturing ? "Press a key combination… (Esc cancels)" : settings.hotkey} />
      <button onclick={() => (capturing = true)}>{capturing ? "…" : "Change"}</button>
    </div>
    <p class="n">Global: works while the game has focus. Showing the window does not take focus from the game.</p>
  </Panel>

  <Panel title="Monitor">
    {#each monitors as m (m.name)}
      <div class="line mon">
        <span>
          {m.name.replace("\\\\.\\", "")}
          <span class="n">{m.width}×{m.height}{m.primary ? " · primary" : ""}{m.current ? " · here" : ""}</span>
        </span>
        <button onclick={() => move(m.name)} disabled={m.current}>Move here</button>
      </div>
    {/each}
    <p class="n">Position and size are remembered across restarts.</p>
  </Panel>

  <Panel title="Stats bundle">
    <input bind:value={settings.bundlePath} spellcheck="false" />
    <p class="n">Folder with <code>latest.json</code> and the per-patch bundles. Copied locally; re-checked every 30 min.</p>
  </Panel>

  <Panel title="Profile">
    <input bind:value={settings.profilePath} spellcheck="false" />
    <p class="n">Folder with <code>profile.sqlite</code> (your and your duo's comfort). Optional.</p>
  </Panel>

  {#if store.update}
    {@const u = store.update}
    <Panel title="Updates">
      <div class="line mon">
        <span>
          Version {u.current}
          <span class="n">checked {checkedAt(u.checkedAt)}{u.available ? "" : u.checkedAt && !u.error ? " · up to date" : ""}</span>
        </span>
        {#if u.available}
          <button class="primary" disabled={u.busy} onclick={install}>{u.busy ? "Updating…" : `Install ${u.available}`}</button>
        {:else}
          <button disabled={u.busy} onclick={check}>{u.busy ? "Checking…" : "Check now"}</button>
        {/if}
      </div>
      {#if u.error}<p class="msg err">{u.error}</p>{/if}
      {#if !u.hasToken}
        <p class="n">
          Updates come from the private GitHub repo, so this PC needs a read-only token. On GitHub, create a fine-grained
          token with access to the SmartLoL repo only and Contents: Read. Save it as <code>{u.tokenFile}</code>.
          If the GitHub CLI is signed in on this PC, that works too.
        </p>
      {:else}
        <p class="n">Checked at start and every 6 hours, never during a game or champ select. Installs only when you click.</p>
      {/if}
    </Panel>
  {/if}

  <div class="line">
    <button class="primary" onclick={save}>Save</button>
    {#if message}<span class:err={isError} class="msg">{message}</span>{/if}
  </div>
</div>
<div class="right"><PickScoring /></div>
</div>
{:else}
  <div class="muted">Loading…</div>
{/if}

<style>
  .cols {
    display: grid;
    grid-template-columns: minmax(300px, 420px) minmax(0, 1fr);
    gap: var(--s5);
    align-items: start;
  }
  @media (max-width: 900px) {
    .cols {
      grid-template-columns: 1fr;
    }
  }
  .line {
    display: flex;
    gap: var(--s2);
    align-items: center;
  }
  .mon {
    justify-content: space-between;
    padding: var(--s2) 0;
  }
  .mon + .mon {
    border-top: 1px solid var(--line);
  }
  p {
    margin: var(--s2) 0 0;
  }
  .msg {
    color: var(--good);
  }
  .msg.err {
    color: var(--enemy);
  }
</style>
