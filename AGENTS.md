# AGENTS.md

# Project Context: Cross-Platform Discord Overlay & Command Mode Utility

Tauri 2 desktop app scaffold (React 19 + TypeScript + Vite 8). The README is stock template prose; this file is the source of truth.

## Tech Stack

- **Framework:** Tauri v2 (Rust backend in `src-tauri/` + React 19 / TypeScript / Tailwind CSS frontend in `src/`).
- **Target OS:** Windows 10/11 and macOS (Apple Silicon / Intel).
- **Core Features:**
  1. **Discord Local IPC Integration:** Communicate directly with the local Discord desktop client (`\\.\pipe\discord-ipc-N` on Windows, `$TMPDIR` or `/tmp` `discord-ipc-N` on macOS) via OAuth2 RPC for mute, deafen, voice channel tracking, and real-time voice state events.
  2. **Screen Share Workaround:** Trigger Discord's built-in "Toggle Screen Share" keybind via OS-level key simulation when RPC does not expose native screen-share commands (Phase 3 placeholder; Command Mode `S` is wired to the action pipeline).
  3. **Always-On-Top Transparent Overlay:** Fixed 248×196 transparent, click-through (`set_ignore_cursor_events(true)`) Tauri window containing a 240×36 monochrome Micro-Pill plus a conditional 240px Command Drawer (`#09090b` / `#27272a`, dot-grid background, monospace, lucide-react icons).
  4. **Global Command Mode (Phase 2 hotkeys):**
     - **Global `Ctrl+Shift+Space`** — enter/exit Command Mode (10 s inactivity auto-release; the 10 s deadline resets on fresh action keys).
     - **Global `Ctrl+Shift+H`** — toggle HUD visibility (hiding always exits Command Mode with reason `hide`; entering Command Mode always shows the HUD).
     - **In Command Mode (all keys swallowed, auto-repeat ignored):** `M` mute, `D` deafen, `S` screen-share placeholder (Phase 3), `1-9`/`0` channel slots 1–10 (Phase 3 mapping), arrow keys move the overlay 32 logical px clamped to monitor bounds, `H` hide HUD + exit, `Esc` exit, `Ctrl+Shift+Space` exit.

## Phase 2 Architecture

- `src-tauri/src/contract.rs` — single source of truth for all Rust↔TS payloads and event names; one global monotonic revision across command-mode, status, Discord, and HUD-visibility events and snapshots.
- Events: `command-mode-changed`, `command-mode-activity`, `command-action`, `overlay-status-changed`, `discord-voice-changed`, `hud-visibility-changed`.
- `src-tauri/src/config.rs` — `app_data_dir/config.json` storing `overlayPosition` in physical px (atomic-ish write, corrupt/missing → default, clamped at startup).
- `src-tauri/src/overlay_window.rs` — fixed 248×196 overlay window, `move_overlay` (clamp + persist), `set_overlay_visible` (re-asserts always-on-top/click-through before show; never calls `set_focus`; macOS `ActivationPolicy::Accessory`).
- `src-tauri/src/discord/`:
  - `env.rs` — `dotenvy`, `DISCORD_CLIENT_ID`, optional `DISCORD_CLIENT_SECRET`.
  - `protocol.rs` — opcodes 0/1/2/3/4, framing `u32 LE opcode + u32 LE len + JSON`, command/event constants, scopes.
  - `ipc.rs` — pipe scan `0..=9` on `\\.\pipe\discord-ipc-N` (Windows) or `$TMPDIR` / `/tmp` `discord-ipc-N` (macOS).
  - `auth.rs` — `AUTHORIZE` → token exchange at `https://discord.com/api/v10/oauth2/token` → `AUTHENTICATE`; caches `app_data_dir/discord-token.json`, refreshes expiring tokens.
  - `worker.rs` — reconnect backoff 500 ms → 15 s cap, subscriptions `VOICE_SETTINGS_UPDATE` + `VOICE_CHANNEL_SELECT`, `GET_VOICE_SETTINGS` + `GET_SELECTED_VOICE_CHANNEL` on connect, `SET_VOICE_SETTINGS` on mute/deafen, voice channel name resolution.
- `.env` keys (repo root, gitignored): `DISCORD_CLIENT_ID=...` and optional `DISCORD_CLIENT_SECRET=...`. Missing `DISCORD_CLIENT_ID` surfaces a disconnected state without retrying; missing `DISCORD_CLIENT_SECRET` prevents OAuth code exchange.

## Critical Safety & Engineering Rules

- **Keyboard Hook Fail-Safe (MANDATORY):** Any keyboard interception/grabbing loop MUST include:
  1. Immediate exit on `Esc` or `Ctrl+Shift+Space`.
  2. An automatic inactivity timeout (default: 10 seconds) that releases the keyboard hook and resets `command_mode = false` so the user is never locked out of their OS.
  3. Graceful cleanup on app exit/panic (panic fallback returns the original event; held keys are latched and released safely).
- **HUD hide always deactivates Command Mode.**
- **Overlay window must never call `set_focus`; `focusable:false` and macOS Accessory policy are mandatory.**
- **Cross-Platform Compilation:** Use `#[cfg(target_os = "windows")]` and `#[cfg(target_os = "macos")]` cleanly where OS-specific behavior (screen-share key simulation, Accessibility permission checks on macOS, IPC paths) is required.
- **State Synchronization:** Keep Discord voice state, HUD visibility, and Command Mode state in thread-safe Rust state (`Arc<Mutex<AppState>>`) and push updates to the React frontend via Tauri events (`app_handle.emit(...)`).
- **Verification:** Always verify Rust changes with `cargo check` inside `src-tauri/` and frontend changes with `npm run build` or `npx tsc --noEmit`.

## Layout

- `src/` — React frontend (entry `src/main.tsx` -> `src/App.tsx`). Phase 2 UI: `MicroPill.tsx`, `CommandDrawer.tsx`, `OverlayHud.tsx`, `StatusBanner.tsx` (`CommandModePanel.tsx` and `icons.tsx` removed).
- `src-tauri/` — Rust backend. `main.rs` only calls `discord_overlay_lib::run()`; all app setup, plugins, and Tauri commands live in `src-tauri/src/lib.rs`.
- `src-tauri/src/` — `contract.rs`, `config.rs`, `overlay_window.rs`, `state.rs`, `commands.rs`, `command_mode/`, `discord/`.
- `src-tauri/capabilities/default.json` — window permissions. `src-tauri/gen/` and `src-tauri/target/` are generated and gitignored.

## Commands

- `npm run dev` — Vite only on `http://localhost:1420` (strict port; fails if occupied). Runs in browser, but Tauri APIs like `invoke` will not work.
- `npm run tauri dev` — full desktop app (starts Vite via `beforeDevCommand`).
- `npm run build` — typecheck (`tsc`, strict, `noUnusedLocals`/`noUnusedParameters`) then `vite build` to `dist/`.
- `npm run tauri build` — production desktop bundle (runs `npm run build` first).
- `npx tsc --noEmit` — typecheck only. There is no lint, formatter, or test suite configured beyond Rust unit tests; do not invent or claim other test commands.

## Environment

- Node 22 / npm 11 are installed. No Rust toolchain (`cargo`/`rustc`) is on PATH in this environment, so `npm run tauri dev|build` fails until Rust is installed. Frontend-only commands still work.
- Verification gates: `cargo check` in `src-tauri/` and `npm run build` (or `npx tsc --noEmit`).

## Tauri specifics (easy to get wrong)

- New Rust commands: add `#[tauri::command]` fn in `lib.rs`, register it in `tauri::generate_handler![...]`, and call `invoke("cmd_name", { camelCaseArgs })` from `@tauri-apps/api/core`. Rust arg names are snake_case; JS call args are camelCase.
- New plugins need four things: Cargo dep in `src-tauri/Cargo.toml`, `.plugin(...)` in `lib.rs`, npm package, and the plugin's permission in `src-tauri/capabilities/default.json` (pattern: `opener:default`).
- `tauri.conf.json` sets product name `discord-overlay`, identifier `com.taras.discord-overlay`, dev URL port 1420, and the fixed 248×196 transparent click-through overlay window.
- Vite ignores `src-tauri/**` for file watching; only frontend changes hot-reload, Rust changes require a `tauri dev` restart.
- `vite.config.ts` has `// @ts-expect-error` on the `node:process` import because `@types/node` is not installed; remove it if you add Node types.
- `src-tauri/Cargo.toml` uses edition 2024 and a release profile with LTO/strip/panic=abort; lib crate is deliberately named `discord_overlay_lib` (Windows bin/lib name clash) and keeps `crate-type = ["lib"]`.
