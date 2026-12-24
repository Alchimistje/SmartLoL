<script lang="ts">
  import { onMount } from "svelte";
  import type { MonitorInfo, Settings } from "./types";
  import { changeSettings, getSettings, listMonitors, plantAccountKeys, moveToMonitor, store, updateCheck, updateInstall } from "./backend.svelte";
  import Panel from "./Panel.svelte";
  import PickScoring from "./PickScoring.svelte";
  import LanePool from "./LanePool.svelte";
  import Info from "./Info.svelte";

  const PLATFORM_NAMES: Record<string, string> = {
    euw1: "EUW", eun1: "EUNE", tr1: "TR", ru: "RU", me1: "ME", na1: "NA", br1: "BR", la1: "LAN", la2: "LAS",
    kr: "KR", jp1: "JP", oc1: "OCE", sg2: "SG", tw2: "TW", vn2: "VN",
  };
  const PLATFORMS = Object.keys(PLATFORM_NAMES);
  type Acc = { id: string; platform: string };
  const parseAcc = (spec: string): Acc => {
    const [id, platform = "euw1"] = spec.split("@");
    return { id, platform: platform || "euw1" };
  };
  let accs = $state<{ me: Acc[]; duo: Acc[] }>({ me: [], duo: [] });
  const validId = (id: string) => /^[^#]+#[^#]+$/.test(id.trim());

  let settings = $state<Settings | null>(null);
  // Accounts the plant already has (null: profile not readable, so no marks).
  let onPlant = $state<Set<string> | null>(null);
  const plantKey = (id: string) => id.trim().toLowerCase();
  let monitors = $state<MonitorInfo[]>([]);
  let capturing = $state(false);
  let message = $state("");
  let isError = $state(false);
  let saving = $state(false);

  onMount(async () => {
    settings = await getSettings();
    accs = { me: settings.accounts.me.map(parseAcc), duo: settings.accounts.duo.map(parseAcc) };
    listMonitors().then((m) => (monitors = m)).catch(() => {});
    plantAccountKeys().then((k) => (onPlant = k ? new Set(k) : null)).catch(() => {});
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
    const bad = [...accs.me, ...accs.duo].find((a) => a.id.trim() && !validId(a.id));
    if (bad) {
      flash(`"${bad.id}" isn't a Riot ID: use Name#TAG.`, true);
      return;
    }
    const spec = (l: Acc[]) => l.filter((a) => a.id.trim()).map((a) => `${a.id.trim()}@${a.platform}`);
    const accounts = { me: spec(accs.me), duo: spec(accs.duo) };
    const { hotkey, bundlePath, profilePath } = settings;
    saving = true;
    try {
      // Only what this button is for: everything else on the page saves itself when it changes.
      settings = await changeSettings((cur) => Object.assign(cur, {
        accounts, hotkey, bundlePath: bundlePath.trim(), profilePath: profilePath.trim(),
      }));
      flash("Saved.");
    } catch (e) {
      flash(String(e), true);
    } finally {
      saving = false;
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

  async function setFlag(key: "alwaysOnTop" | "startWithWindows" | "importOnLock", on: boolean) {
    try {
      await changeSettings((cur) => (cur[key] = on));
      if (settings) settings[key] = on;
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
  <Panel title="Accounts">
    {#snippet aside()}<Info text="Riot IDs for you (alts included) and your duo. The data plant reads them from the profile folder and adds their games within a few minutes. Only you and your duo are tracked." />{/snippet}
    {#each [["me", "You"], ["duo", "Duo"]] as [who, title] (who)}
      {@const list = accs[who as "me" | "duo"]}
      <div class="acc-head"><span class="chip" class:me={who === "me"} class:duo={who === "duo"}>{title}</span></div>
      {#each list as a, i (i)}
        <div class="line acc">
          <input placeholder="Name#TAG" bind:value={a.id} spellcheck="false" class:bad={a.id.trim() !== "" && !validId(a.id)} />
          <select bind:value={a.platform} aria-label="Server">
            {#each PLATFORMS as p (p)}<option value={p}>{PLATFORM_NAMES[p]}</option>{/each}
          </select>
          <button aria-label="Remove" onclick={() => list.splice(i, 1)}>×</button>
        </div>
        {#if onPlant && validId(a.id)}
          {@const known = onPlant.has(plantKey(a.id))}
          <p class="acc-state" class:known>{known ? "On the data plant" : "Not on the data plant yet: its games appear after the next plant run"}</p>
        {/if}
      {/each}
      <button class="add" onclick={() => list.push({ id: "", platform: list[0]?.platform ?? "euw1" })}>+ Add {who === "me" ? "an account" : "duo account"}</button>
    {/each}
  </Panel>

  <Panel title="Toggle hotkey">
    <div class="line">
      <input readonly value={capturing ? "Press a key combination… (Esc cancels)" : settings.hotkey} />
      <button onclick={() => (capturing = true)}>{capturing ? "…" : "Change"}</button>
    </div>
    <p class="n">Global: works while the game has focus. Showing the window does not take focus from the game.</p>
  </Panel>

  <Panel title="Window">
    <label class="check">
      <input type="checkbox" checked={settings.alwaysOnTop} onchange={(e) => setFlag("alwaysOnTop", e.currentTarget.checked)} />
      Always on top
    </label>
    <label class="check" title="Starts hidden when you log in to Windows and shows itself when League starts">
      <input type="checkbox" checked={settings.startWithWindows} onchange={(e) => setFlag("startWithWindows", e.currentTarget.checked)} />
      Open when League starts
    </label>
    <label class="check" title="When you lock in a champion: adds its SmartLoL rune page (and selects it) and item set. Spells stay on the Import button.">
      <input type="checkbox" checked={settings.importOnLock} onchange={(e) => setFlag("importOnLock", e.currentTarget.checked)} />
      Import runes and item set when I lock in
    </label>
    {#each monitors as m, i (i)}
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
      <p class="n">Checked at start and every 6 hours, never during a game or champ select. Installs only when you click.</p>
      {#if !u.hasToken && u.error}
        <p class="n">
          If the GitHub repo is private, this PC needs a read-only token: a fine-grained token with access to the
          SmartLoL repo only and Contents: Read, saved as <code>{u.tokenFile}</code> (or a signed-in GitHub CLI).
        </p>
      {/if}
    </Panel>
  {/if}

  <div class="line">
    <button class="primary" onclick={save} disabled={saving}>{saving ? "Saving…" : "Save"}</button>
    {#if message}<span class:err={isError} class="msg">{message}</span>{/if}
  </div>
</div>
<div class="right"><LanePool /><PickScoring /></div>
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
  .check {
    display: flex;
    align-items: center;
    gap: var(--s2);
    margin-bottom: var(--s3);
    cursor: pointer;
  }
  .check input {
    width: auto;
    margin: 0;
  }
  .msg {
    color: var(--good);
  }
  .acc-head {
    margin: var(--s2) 0 var(--s1);
  }
  .acc-head .chip {
    margin-left: 0;
  }
  .acc input {
    flex: 1;
    min-width: 0;
  }
  .acc select {
    width: auto;
  }
  .acc + .acc {
    margin-top: var(--s1);
  }
  .acc-state {
    margin: 2px 0 0;
    font-size: var(--fs-xs);
    color: var(--muted);
  }
  .acc-state.known {
    color: var(--good);
  }
  input.bad {
    border-color: var(--enemy);
  }
  .add {
    margin-top: var(--s1);
    background: transparent;
    border-style: dashed;
    font-size: var(--fs-xs);
  }
  .msg.err {
    color: var(--enemy);
  }
</style>
