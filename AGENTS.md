# AGENTS.md

# Project Context: Cross-Platform Discord Overlay & Command Mode Utility

Tauri 2 desktop app scaffold (React 19 + TypeScript + Vite 8). The README is stock template prose; this file is the source of truth.

## Tech Stack

- **Framework:** Tauri v2 (Rust backend in `src-tauri/` + React 19 / TypeScript / Tailwind CSS frontend in `src/`).
- **Target OS:** Windows 10/11 and macOS (Apple Silicon / Intel).
- **Core Features:**
  1. **Discord Local IPC Integration:** Communicate directly with the local Discord desktop client (`\\?\pipe\discord-ipc-0` on Windows, `$TMPDIR/discord-ipc-0` on macOS) via OAuth2 RPC for mute, deafen, voice channel switching, and real-time voice/speaking state events.
  2. **Screen Share Workaround:** Trigger Discord's built-in "Toggle Screen Share" keybind via OS-level key simulation when RPC does not expose native screen-share commands.
  3. **Always-On-Top Transparent Overlay:** Frameless, click-through (`set_ignore_cursor_events(true)`) widget showing active voice status, speaking indicators, and Command Mode keybind hints.
  4. **Global Command Mode (`Alt+Z`):** Low-level keyboard hook (`rdev` / WinAPI `WH_KEYBOARD_LL` / macOS `CGEventTap`) that intercepts and swallows all system/game keystrokes while Command Mode is active, mapping single keys (`M`, `D`, `S`, `1-9`, `Esc`) to Discord actions.

## Critical Safety & Engineering Rules

- **Keyboard Hook Fail-Safe (MANDATORY):** Any keyboard interception/grabbing loop MUST include:
  1. Immediate exit on `Escape` or `Alt+Z`.
  2. An automatic inactivity timeout (default: 10 seconds) that releases the keyboard hook and resets `command_mode = false` so the user is never locked out of their OS.
  3. Graceful cleanup on app exit/panic.
- **Cross-Platform Compilation:** Use `#[cfg(target_os = "windows")]` and `#[cfg(target_os = "macos")]` cleanly where OS-specific behavior (like screen-share key simulation or Accessibility permission checks on macOS) is required.
- **State Synchronization:** Keep Discord voice state and Command Mode state in thread-safe Rust state (`Arc<Mutex<AppState>>` or `tokio::sync::RwLock`) and push updates to the React frontend via Tauri events (`app_handle.emit(...)`).
- **Verification:** Always verify Rust changes with `cargo check` inside `src-tauri/` and frontend changes with `npm run build` or `npx tsc --noEmit`.

## Layout

- `src/` — React frontend (entry `src/main.tsx` -> `src/App.tsx`). Still the Tauri demo screen (`greet`).
- `src-tauri/` — Rust backend. `main.rs` only calls `discord_overlay_lib::run()`; all app setup, plugins, and Tauri commands live in `src-tauri/src/lib.rs`.
- `src-tauri/capabilities/default.json` — window permissions. `src-tauri/gen/` and `src-tauri/target/` are generated and gitignored.

## Commands

- `npm run dev` — Vite only on `http://localhost:1420` (strict port; fails if occupied). Runs in browser, but Tauri APIs like `invoke` will not work.
- `npm run tauri dev` — full desktop app (starts Vite via `beforeDevCommand`).
- `npm run build` — typecheck (`tsc`, strict, `noUnusedLocals`/`noUnusedParameters`) then `vite build` to `dist/`.
- `npm run tauri build` — production desktop bundle (runs `npm run build` first).
- `npx tsc --noEmit` — typecheck only. There is no lint, formatter, or test suite configured; do not invent or claim test commands.

## Environment

- Node 22 / npm 11 are installed. No Rust toolchain (`cargo`/`rustc`) is on PATH in this environment, so `npm run tauri dev|build` fails until Rust is installed. Frontend-only commands still work.

## Tauri specifics (easy to get wrong)

- New Rust commands: add `#[tauri::command]` fn in `lib.rs`, register it in `tauri::generate_handler![...]`, and call `invoke("cmd_name", { camelCaseArgs })` from `@tauri-apps/api/core`. Rust arg names are snake_case; JS call args are camelCase.
- New plugins need four things: Cargo dep in `src-tauri/Cargo.toml`, `.plugin(...)` in `lib.rs`, npm package, and the plugin's permission in `src-tauri/capabilities/default.json` (pattern: `opener:default`).
- `tauri.conf.json` sets product name `discord-overlay`, identifier `com.taras.discord-overlay`, and dev URL port 1420.
- Vite ignores `src-tauri/**` for file watching; only frontend changes hot-reload, Rust changes require a `tauri dev` restart.
- `vite.config.ts` has `// @ts-expect-error` on the `node:process` import because `@types/node` is not installed; remove it if you add Node types.
- `src-tauri/Cargo.toml` uses edition 2024 and a release profile with LTO/strip/panic=abort; lib crate is deliberately named `discord_overlay_lib` (Windows bin/lib name clash).
