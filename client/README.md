# SmartLoL client (M2 skeleton)

Tauri 2 (Rust) + Svelte 5 companion window for the second monitor. Design: [docs/M2_PLAN.md](../docs/M2_PLAN.md).

## Prerequisites (Windows)
- Node 20+ and npm
- Rust stable, MSVC toolchain (`winget install Rustlang.Rustup`)
- Visual Studio 2022 Build Tools with "Desktop development with C++"
- WebView2 runtime (ships with Windows 11)

## Commands
Run these from `client/`:

| What | Command |
|---|---|
| Install JS deps | `npm install` |
| Run the app (hot reload) | `npm run tauri dev` |
| UI only in a browser, mock data | `npm run dev` → http://localhost:1420 |
| Type-check UI | `npm run check` |
| Rust tests | `cd src-tauri && cargo test` |
| Release build + installer | `npm run tauri build` → `src-tauri/target/release/smartlol-client.exe` and `.../bundle/nsis/*.exe` |

`cargo test` needs `dist/` to exist (the Tauri context embeds it), so run `npm run build` once first.

## Using it
- The window starts on your second monitor the first time, always on top, without taking focus.
- **Ctrl+Shift+L** (rebindable in Settings) shows/hides it from anywhere, including in game. Showing never steals focus from the game. Note: a global hotkey is consumed by SmartLoL, so pick one you don't use in League.
- Position and size are remembered across restarts.
- In dev builds a "fixtures" bar at the bottom pushes synthetic champ-select / in-game states through the real Rust sanitizer, so you can check the UI without League running.

## Policy guardrails (enforced in code)
Read-only official APIs (LCU + Live Client Data on 127.0.0.1); no memory reading, no automation, no timers or hidden info, nothing drawn over the game. Other players' names/ids never reach the UI or disk; only you and your party are named. See `src-tauri/src/lcu/model.rs` and the leak tests in `src-tauri/tests/fixtures_test.rs`.
