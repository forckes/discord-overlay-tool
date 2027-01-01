# AGENTS.md

# Project Context: Cross-Platform Discord Overlay & Command Mode Utility

Tauri 2 desktop app scaffold (React 19 + TypeScript + Vite 8). The README is stock template prose; this file is the source of truth.

## Tech Stack

- **Framework:** Tauri v2 (Rust backend in `src-tauri/` + React 19 / TypeScript / Tailwind CSS frontend in `src/`).
- **Target OS:** Windows 10/11 and macOS (Apple Silicon / Intel).
- **Core Features:**
  1. **Discord Local IPC Integration:** Communicate directly with the local Discord desktop client (`\\.\pipe\discord-ipc-N` on Windows, `$TMPDIR` or `/tmp` `discord-ipc-N` on macOS) via OAuth2 RPC for mute, deafen, voice channel tracking, real-time voice state events, and (Phase 5) `MESSAGE_CREATE` streaming.
  2. **Screen Share Workaround:** Trigger Discord's built-in "Toggle Screen Share" keybind via OS-level key simulation when RPC does not expose native screen-share commands (Command Mode `S` is wired to the action pipeline).
  3. **Always-On-Top Transparent Overlay:** Fixed-width (248 logical px) transparent, click-through (`set_ignore_cursor_events(true)`) Tauri overlay containing the 240×36 monochrome Micro-Pill, the conditional 240px Command Drawer (`#09090b` / `#27272a`, dot-grid background, monospace, lucide-react icons), and (Phase 5) the Message Toast and Pinned Mini-Chat cards.
  4. **Global Command Mode:**
     - **Global `Ctrl+Shift+Space`** — enter/exit Command Mode (10 s inactivity auto-release; the 10 s deadline resets on fresh action keys).
     - **Global `Ctrl+Shift+H`** — toggle HUD visibility (hiding always exits Command Mode with reason `hide`; entering Command Mode always shows the HUD).
     - **In Command Mode (all keys swallowed, auto-repeat ignored):** `M` mute, `D` deafen, `S` screen-share, `L` leave voice, `C` toggle channel list, `1-9`/`0` channel slots 1–10, arrows move overlay / move channel selection (expanded) / Shift+arrows swap slots, `Enter` join highlighted channel (expanded) or expand toast (Phase 5), `E` expand notification toast (Phase 5), `X` dismiss toast / hide highlighted channel, `P` pin highlighted channel (expanded, Phase 5), `T` focus mini-chat reply (Phase 5), `Delete`/`Backspace`/`X` hide highlighted channel, `U`/`R`/`,`, `H` hide HUD + exit, `Esc` exit, `Ctrl+Shift+Space` exit.
  5. **Phase 5 — Live Message Notifications & Pinned Mini-Chat:** status-gated (DND/invisible) live message toast with fixed-size collapsed banner and expandable inline reply, plus a pinned single-channel compact mini-chat with `T`-to-reply. See "Phase 5 Architecture".

## Phase 2–4 Architecture (current baseline)

- `src-tauri/src/contract.rs` — single source of truth for all Rust↔TS payloads and event names; one global monotonic revision across command-mode, status, Discord, HUD-visibility, settings, and Phase 5 message/presence/text-input events and snapshots.
- Events: `command-mode-changed`, `command-mode-activity`, `command-action`, `command-sheet-changed`, `guild-channels-changed` (`channel-slots-changed` deprecated alias, one release), `settings-changed`, `settings-window-changed`, `overlay-status-changed`, `discord-voice-changed`, `hud-visibility-changed`.
- `src-tauri/src/config.rs` — `app_data_dir/config.json`, atomic-ish write, corrupt/missing → default, clamped/normalized at startup, `#[serde(default)]` on `AppConfig` so older files migrate forward.
- `src-tauri/src/overlay_window.rs` — 248 px wide overlay window, `move_overlay` (clamp + persist), `set_overlay_visible` (re-asserts always-on-top/click-through before show; never calls `set_focus`; macOS `ActivationPolicy::Accessory`).
- `src-tauri/src/discord/`:
  - `env.rs` — `dotenvy`, `DISCORD_CLIENT_ID`, optional `DISCORD_CLIENT_SECRET`.
  - `protocol.rs` — opcodes 0/1/2/3/4, framing `u32 LE opcode + u32 LE len + JSON`, command/event constants, scopes.
  - `ipc.rs` — pipe scan `0..=9` on `\\.\pipe\discord-ipc-N` (Windows) or `$TMPDIR` / `/tmp` `discord-ipc-N` (macOS).
  - `auth.rs` — `AUTHORIZE` → token exchange at `https://discord.com/api/v10/oauth2/token` → `AUTHENTICATE`; caches `app_data_dir/discord-token.json`, refreshes expiring tokens.
  - `worker.rs` — reconnect backoff 500 ms → 15 s cap, subscriptions `VOICE_SETTINGS_UPDATE` + `VOICE_CHANNEL_SELECT` (+ Phase 5 `MESSAGE_CREATE`/presence), `GET_VOICE_SETTINGS` + `GET_SELECTED_VOICE_CHANNEL` on connect, `SET_VOICE_SETTINGS` on mute/deafen, `SELECT_VOICE_CHANNEL` on join/leave, `GET_CHANNELS` guild sync, voice channel name resolution.
  - `channels.rs` (in `src-tauri/src/channels.rs`) — guild channel merge/order/hide helpers; `DiscordChannelInfo { id, name, position }`.
- `src-tauri/src/command_mode/`:
  - `keymap.rs` — `KeyId` canonical key identity, `ModifierMask`, `Keymap::compile`, token round-trip (`KeyId::from_token` / `to_token`), Win32 VK + rdev mappings.
  - `machine.rs` — pure `HookMachine` (`handle(key, is_press, HookContext, &Keymap) -> MachineOutcome`), auto-repeat suppression, latches, toast/chat-aware key resolution.
  - `controller.rs` — `handle_action`, `handle_signal`, `commit_highlighted_channel`, `HighlightSink`, timeout polling, `closeSheetOnAction` exit policy.
  - `hook.rs` — Windows `WH_KEYBOARD_LL` + macOS `CGEventTap` (rdev); `VK_RETURN` mapped via `LLKHF_EXTENDED`.
  - `runtime.rs`, `accessibility.rs`, `screenshare.rs`, `mod.rs`.
- `.env` keys (repo root, gitignored): `DISCORD_CLIENT_ID=...` and optional `DISCORD_CLIENT_SECRET=...`. Missing `DISCORD_CLIENT_ID` surfaces a disconnected state without retrying; missing `DISCORD_CLIENT_SECRET` prevents OAuth code exchange.

---

## Phase 5 Architecture

Phase 5 = Part A (bugfixes + keybind enhancements) and Part B (live message toast + pinned mini-chat). All new payloads live in `src-tauri/src/contract.rs`; TypeScript mirrors them in `src/lib/tauri-bridge.ts`.

### 5.0 Global rules

- One global `revision: u64` (existing `Publisher.revision`), incremented exactly once per emitted event/snapshot mutation. Every new event payload carries `revision`.
- `CONFIG_SCHEMA_VERSION` bumps `4 → 5`.
- All new enums serialize `camelCase` (Rust) and are string unions in TypeScript unless noted.
- Never call `set_focus` on the overlay outside the Text Input Mode controller (`src-tauri/src/text_input.rs`) described in 5.7.
- Every new key (`E`, `X`, `T`, `P`, `Enter`, `Numpad*`) is **only** intercepted while Command Mode is active. Outside Command Mode the hook must pass these keys through untouched (no new global chords).

### 5.1 Part A — Bugfixes & keybind enhancements

#### A1. `GET_CHANNELS` parsing fix (`discord/worker.rs`)

Discord RPC `GET_CHANNELS` returns `data: { "channels": [ ... ] }` (object wrapping the array), not a bare array.

```rust
/// Accepts `{ "channels": [...] }` (the real Discord desktop shape) and, for
/// compatibility, a bare `[ ... ]` array. Returns None when neither is present.
fn parse_guild_channels(data: &Value) -> Option<Vec<DiscordChannelInfo>> {
    let array = data
        .get("channels")
        .and_then(Value::as_array)
        .or_else(|| data.as_array())?;
    let mut channels: Vec<DiscordChannelInfo> = array.iter().filter_map(parse_channel).collect();
    channels.sort_by_key(|channel| channel.position);
    Some(channels)
}
```

- Existing voice-channel filter (`type == 2`) and `position` sort stay inside `parse_channel` / after collection.
- Update the error log text from "returned a non-array" to "returned no channels array" (both call sites: connected handler and `PendingFetch::GuildChannels` consumer).
- Unit tests (in `worker.rs`): wrapped object shape (primary), bare array (legacy), `{ "channels": "nope" }` → `None`, `{}` → `None`, mixed type filtering + sort by `position`.

#### A2. `Enter` channel join — end-to-end pipeline contract

Verified chain (all links must stay consistent):

1. `hook.rs` (Windows): `WM_KEYDOWN` with `VK_RETURN (0x0D)`; `LLKHF_EXTENDED` set → `KeyId::NumpadEnter`, clear → `KeyId::Return`. Neither VK may be filtered/skipped. macOS (rdev): `Key::Return → Return`, `Key::KpReturn → NumpadEnter`.
2. `machine.rs`: with `ctx.active && ctx.expanded` and `hidden_view_open == false`, `Return` **and** `NumpadEnter` emit `CommandAction::SelectHighlightedChannel { channel_id: None }`. Collapsed with no toast: swallowed, no action. Collapsed with toast visible: `ExpandToast { message_id: None }` (see 5.6).
3. `controller.rs::handle_action` for `SelectHighlightedChannel`:
   - `state.hidden_view_open() == true` → restore highlighted hidden channel (existing `RestoreHighlightedChannel` path), never exits Command Mode.
   - else → `commit_highlighted_channel(sink, state.highlighted_channel(), state.close_sheet_on_action())`.
4. `commit_highlighted_channel(sink, target, exit_after: bool)`:
   - always `sink.publish_action(CommandAction::SelectHighlightedChannel { channel_id })` (never a silent swallow, even when `target` is `None`);
   - when `target = Some((channel_id, _, _))` → `sink.join_channel(channel_id)` → `DiscordRequest::JoinChannel { channel_id }` → worker `dispatch_join_channel(Some(id))` → IPC `SELECT_VOICE_CHANNEL { "channel_id": "<id>" }`;
   - `if exit_after { sink.exit_join() }` with `CommandModeExitReason::Join`.
   - `exit_after == false` (i.e. `closeSheetOnAction == false`): no exit, controller calls `state.touch_command_mode_activity()` to reset the 10 s deadline (emits `command-mode-activity`).
5. `worker.rs::dispatch_join_channel`: keep connected check; keep payload `{ "channel_id": channel_id }` (no `guild_id`; RPC accepts channel-only). Add a unit test asserting the serialized args.
6. Frontend (`src/`): `CommandAction` union already includes `{ type: "selectHighlightedChannel"; channelId: string | null }`; `CommandDrawer` must render a `join` hint on the highlighted row and must tolerate `channelId: null` without throwing. `command-mode-changed` with `reason: "join"` closes the drawer **only if** `active === false` (when `closeSheetOnAction == false` the sheet simply stays open).
7. `CommandModeExitReason` gains `Action` (`"action"`) for non-join action-key exits (see A4). TypeScript union adds `"action"`.

#### A3. Full Numpad key support

Canonical `KeyId` tokens (also the `KeyChord.key` token strings and DOM `KeyboardEvent.code` values):

`Numpad0`, `Numpad1`, `Numpad2`, `Numpad3`, `Numpad4`, `Numpad5`, `Numpad6`, `Numpad7`, `Numpad8`, `Numpad9`, `NumpadAdd`, `NumpadSubtract`, `NumpadMultiply`, `NumpadDivide`, `NumpadDecimal`, `NumpadEnter`.

| `KeyId` variant | Windows VK (`from_vk`) | macOS rdev (`from_rdev`) | DOM `event.code` |
|---|---|---|---|
| `NumpadEnter` | `VK_RETURN (0x0D)` + `LLKHF_EXTENDED` | `Key::KpReturn` | `NumpadEnter` |
| `Numpad0`..`Numpad9` | `0x60`..`0x69` | `Key::Kp0`..`Key::Kp9` | `Numpad0`..`Numpad9` |
| `NumpadMultiply` | `0x6A` (`VK_MULTIPLY`) | `Key::KpMultiply` | `NumpadMultiply` |
| `NumpadAdd` | `0x6B` (`VK_ADD`) | `Key::KpPlus` | `NumpadAdd` |
| `NumpadSubtract` | `0x6C` (`VK_SUBTRACT`) | `Key::KpMinus` | `NumpadSubtract` |
| `NumpadDecimal` | `0x6E` (`VK_DECIMAL`) | `Key::KpDelete` | `NumpadDecimal` |
| `NumpadDivide` | `0x6F` (`VK_DIVIDE`) | `Key::KpDivide` | `NumpadDivide` |

- **Regression-awareness:** `0x60`..`0x69` and rdev `Kp0`..`Kp9` MUST now map to `Numpad*`, **not** `Digit*`. `Digit0`..`Digit9` remain the main-row keys (`0x30`..`0x39`, rdev `Num0`..`Num9`). Existing `key_tokens_round_trip` test must be extended with every numpad token; add `numpad_vk_and_rdev_mapping` tests.
- `KeyId::from_token` / `to_token` must round-trip all 16 tokens (otherwise `Keymap::compile` rejects them with `"unknown key token"`).
- **`KeyId::command_alias(self) -> KeyId`** (used only by `machine.rs` while Command Mode is active, never by `Keymap::compile`/chord resolution): `Numpad0..Numpad9 → Digit0..Digit9`, `NumpadEnter → Return`, `NumpadDecimal → Delete`. This keeps `1–0` channel slots, `Enter` join, and `Delete` hide working from the numpad while direct hotkey bindings remain exact-match.
- Command-mode listeners that must accept the aliases: `Digit1..Digit0` (SelectChannel), `Return` (Enter), `Delete` (HideHighlightedChannel), plus the new Phase 5 keys are unaffected.
- Frontend `KeybindRecorder.tsx`: extend `NAMED_KEY_TOKENS` with all 16 tokens (or add `NUMPAD_TOKEN_PATTERN = /^Numpad(?:[0-9]|Add|Subtract|Multiply|Divide|Decimal|Enter)$/` to the acceptance test in `tokenFromCode`). `formatKeyToken` labels: `NumpadEnter → "Num Enter"` (existing), `Numpad0..9 → "Num 0".."Num 9"`, `NumpadAdd → "Num +"`, `NumpadSubtract → "Num -"`, `NumpadMultiply → "Num *"`, `NumpadDivide → "Num /"`, `NumpadDecimal → "Num ."`. Recording uses `event.code` only (physical keys), so numpad digits record identically with NumLock on or off.

#### A4. `closeSheetOnAction`

- Config: `close_sheet_on_action: bool` (default `true`), persisted as `closeSheetOnAction`, exposed in `SettingsState.closeSheetOnAction`, patchable via `SettingsPatch.closeSheetOnAction: Option<bool>` (`deny_unknown_fields` — field must be added to the struct).
- Accessor: `AppState::close_sheet_on_action(&self) -> bool` (reads config).
- **Action keys** governed by the flag: `Mute`, `Deafen`, `ToggleScreenShare`, `LeaveChannel`, `SelectChannel`, `SelectHighlightedChannel` (join). New Phase 5 keys (`ExpandToast`, `DismissToast`, `FocusMiniChatReply`, `TogglePinChannel`) and navigation keys (`MoveChannelSelection`, `SwapChannelSlot`, `ToggleChannelsExpanded`, `ToggleHiddenChannelsView`, `HideHighlightedChannel`, `RestoreHighlightedChannel`, `RestoreHiddenChannels`, `MoveOverlay`, `OpenSettings`) never auto-close.
- `true`: `SelectChannel` / `SelectHighlightedChannel` exit with `CommandModeExitReason::Join` (existing); `Mute` / `Deafen` / `ToggleScreenShare` / `LeaveChannel` exit with `CommandModeExitReason::Action`.
- `false`: no exit after the action; controller calls `state.touch_command_mode_activity()` → extends the internal deadline to `now + COMMAND_MODE_TIMEOUT_MS` and publishes `command-mode-activity { revision, expiresAtMs, timeoutMs }` so the drawer countdown bar restarts from full. The hook machine's deadline (`HookShared`) must also be refreshed (expose `runtime.reset_deadline(now_ms)`), otherwise the hook-side timer would still expire at the old instant.
- `SettingsWindow.tsx`: new "Command Mode" section with a toggle labeled "Close sheet after action" bound to `settings.closeSheetOnAction` → `saveSettings({ closeSheetOnAction })`.

---

### 5.2 Part B — Rust contract additions (`src-tauri/src/contract.rs`)

#### Events

```rust
pub const EVENT_MESSAGE_TOAST_CHANGED: &str = "message-toast-changed";
pub const EVENT_MINI_CHAT_CHANGED: &str = "mini-chat-changed";
pub const EVENT_PRESENCE_CHANGED: &str = "presence-changed";
pub const EVENT_MESSAGE_SEND_RESULT: &str = "message-send-result";
pub const EVENT_TEXT_INPUT_CHANGED: &str = "text-input-changed";
```

#### Constants

```rust
pub const TOAST_TIMEOUT_DEFAULT_MS: u64 = 7_000;
pub const TOAST_TIMEOUT_MIN_MS: u64 = 2_000;
pub const TOAST_TIMEOUT_MAX_MS: u64 = 30_000;
pub const TOAST_PENDING_CAP: usize = 3;
pub const TOAST_MAX_CONTENT_CHARS: usize = 2_000;
pub const MESSAGE_STORE_CAP_PER_CHANNEL: usize = 50;
pub const MINI_CHAT_VISIBLE_MESSAGES: usize = 4;
pub const TEXT_INPUT_INACTIVITY_TIMEOUT_MS: u64 = 30_000;
pub const TEXT_INPUT_HARD_MAX_MS: u64 = 120_000;
```

#### Key/enum additions

```rust
// CommandModeExitReason: add `Action` -> "action".

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PresenceStatus { Online, Idle, Dnd, Invisible, Offline, Unknown }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PresenceSource { Rpc, Manual, Unknown }

/// config.json `presenceOverride`
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PresenceOverride { #[default] Auto, Quiet }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum MediaKind { Image, Gif, Video, File }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SendCapability { Ready, MissingScope, NotConfigured, DiscordDisconnected }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SendRoute { Rest, Webhook }

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum MiniChatUnavailable {
    NotPinned,
    NotConnected,
    StreamUnavailable { reason: String }, // e.g. "missingScope", "rpcError"
}
```

#### Payload structs

```rust
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaAttachment {
    pub id: String,
    pub kind: MediaKind,
    pub url: String,
    pub thumbnail_url: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub content_type: Option<String>,
    pub size_bytes: u64,
    pub filename: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageBadges { pub has_image: bool, pub has_gif: bool }

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessage {
    pub id: String,
    pub channel_id: String,
    pub guild_id: Option<String>,
    pub author_id: String,
    pub author_name: String,
    pub author_avatar_url: Option<String>,
    /// Unix ms, parsed from Discord ISO-8601 `timestamp`.
    pub timestamp_ms: u64,
    pub content: String,
    /// Whitespace-collapsed content, truncated to 140 chars with a trailing '…'.
    pub single_line: String,
    pub media: Vec<MediaAttachment>,
    pub badges: MessageBadges,
    pub mentions_me: bool,
    pub is_dm: bool,
    pub is_own: bool,
    /// Optimistic local echo awaiting REST/Webhook ack.
    pub pending: bool,
    pub failed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageToast {
    pub message: ChatMessage,
    pub channel_name: Option<String>,
    pub guild_name: Option<String>,
    /// None while expanded (auto-dismiss paused); Some(received + toastTimeoutMs) collapsed.
    pub expires_at_ms: Option<u64>,
    pub expanded: bool,
    pub reply_allowed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresenceState {
    pub status: PresenceStatus,
    pub source: PresenceSource,
    pub notifications_suppressed: bool,
    pub updated_at_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MiniChatView {
    pub channel_id: Option<String>,
    pub channel_name: Option<String>,
    pub guild_name: Option<String>,
    pub is_dm: bool,
    /// Oldest → newest, at most 4.
    pub messages: Vec<ChatMessage>,
    pub unavailable: Option<MiniChatUnavailable>,
    pub send_capability: SendCapability,
    pub send_route: Option<SendRoute>,
    pub last_send_error: Option<MessageSendError>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum MessageSendErrorCode {
    EmptyContent, ContentTooLong, NotConfigured, Offline,
    MissingScope, Unauthorized, RateLimited, ChannelNotFound,
    DiscordError, Network,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageSendError {
    pub code: MessageSendErrorCode,
    pub message: String,
    pub http_status: Option<u16>,
    pub retry_after_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "target", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum TextInputMode {
    None,
    ToastReply { channel_id: String, message_id: String },
    MiniChatReply { channel_id: String },
}
```

#### Event payloads

```rust
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageToastChanged { pub revision: u64, pub toast: Option<MessageToast> }

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MiniChatChanged { pub revision: u64, pub chat: MiniChatView }

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresenceChanged { pub revision: u64, pub presence: PresenceState }

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageSendResultPayload {
    pub revision: u64,
    pub channel_id: String,
    pub nonce: String,
    pub ok: bool,
    pub message: Option<ChatMessage>,
    pub error: Option<MessageSendError>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TextInputChanged {
    pub revision: u64,
    pub mode: TextInputMode,
    pub expires_at_ms: Option<u64>,
    /// True when the OS focus grant succeeded; false means the webview may not
    /// receive keystrokes (UI shows a "click to focus" hint, click-through is off).
    pub window_focused: bool,
}
```

#### `CommandAction` additions (tag `type`, camelCase fields)

```rust
    /// `E`, or `Enter` with a toast visible and channel list collapsed.
    ExpandToast { message_id: Option<String> },
    /// `X` while a toast is visible (takes precedence over HideHighlightedChannel).
    DismissToast { message_id: Option<String> },
    /// `T` in Command Mode while a channel is pinned.
    FocusMiniChatReply,
    /// `P` in Command Mode while the channel list is expanded.
    TogglePinChannel { channel_id: Option<String> },
```

#### `OverlaySnapshot` additions

```rust
    pub toast: Option<MessageToast>,
    pub mini_chat: MiniChatView,
    pub presence: PresenceState,
    pub text_input: TextInputMode,
```

#### `SettingsState` / `SettingsPatch` additions

```rust
// SettingsState (add):
    pub close_sheet_on_action: bool,
    pub notifications_enabled: bool,
    pub notify_dms: bool,
    pub toast_timeout_ms: u64,
    pub presence_override: PresenceOverride,
    pub pinned_chat_channel_id: Option<String>,
    pub pinned_chat_channel_name: Option<String>,
    pub message_stream_available: bool,   // false when missingScope / subscribe failed
    pub send_capability: SendCapability,

// SettingsPatch (add, all optional; pinned channel is NOT here):
    pub close_sheet_on_action: Option<bool>,
    pub notifications_enabled: Option<bool>,
    pub notify_dms: Option<bool>,
    pub toast_timeout_ms: Option<u64>,          // clamped to TOAST_TIMEOUT_MIN_MS..=TOAST_TIMEOUT_MAX_MS
    pub presence_override: Option<PresenceOverride>,
    pub pinned_chat_webhook_url: Option<String>, // "" clears; validated https://discord.com/api/webhooks/...
```

`SettingsPatch` keeps `#[serde(deny_unknown_fields)]`.

### 5.3 `config.json` schema v5

```json
{
  "schemaVersion": 5,
  "overlayPosition": { "x": 1200, "y": 80 },
  "hotkeyMode": "command_sheet",
  "keybinds": { "...": "unchanged Phase 4 KeybindMap" },
  "lastActiveGuildId": "900",
  "guilds": { "900": { "guildName": "My Server", "orderedChannelIds": [], "hiddenChannelIds": [], "channelNames": {}, "updatedAtMs": 0 } },
  "voiceChannels": [],
  "channelOrderMode": "auto",
  "closeSheetOnAction": true,
  "notificationsEnabled": true,
  "notifyDms": true,
  "toastTimeoutMs": 7000,
  "presenceOverride": "auto",
  "pinnedChatChannelId": null,
  "pinnedChatWebhookUrl": null
}
```

- `AppConfig` fields (all with `#[serde(default)]` via the container attribute; defaults listed):
  - `close_sheet_on_action: bool = true`
  - `notifications_enabled: bool = true`
  - `notify_dms: bool = true`
  - `toast_timeout_ms: u64 = TOAST_TIMEOUT_DEFAULT_MS` (clamped in `normalize()`)
  - `presence_override: PresenceOverride = Auto`
  - `pinned_chat_channel_id: Option<String>` (trimmed, empty → `None` in `normalize()`)
  - `pinned_chat_webhook_url: Option<String>` (must start with `https://discord.com/api/webhooks/` or `https://discordapp.com/api/webhooks/`, else dropped in `normalize()`)
- `migrate()`: existing `< CONFIG_SCHEMA_VERSION` branch already stamps the new version; add a test `v4_config_migrates_to_v5_with_phase5_defaults` asserting every new default and that existing keybinds/guilds/position survive untouched.

### 5.4 Discord RPC / REST contract (`src-tauri/src/discord/`)

- `protocol.rs`:
  - `RPC_SCOPES: [&str; 4] = ["rpc", "rpc.voice.read", "rpc.voice.write", "messages.read"]`.
  - New constants: `EVT_MESSAGE_CREATE = "MESSAGE_CREATE"`, `EVT_MESSAGE_UPDATE = "MESSAGE_UPDATE"`, `EVT_MESSAGE_DELETE = "MESSAGE_DELETE"`, `EVT_USER_PRESENCE_UPDATE = "USER_PRESENCE_UPDATE"` (single constant, isolated so the event name can be corrected in one place), plus `ERR_INVALID_SCOPE`/`ERR_INVALID_PERMISSIONS` code constants if the RPC error codes are matched numerically (match structurally on `frame.evt == "ERROR"` + `data.code`/`data.message` containing scope/permission; do not hardcode one numeric code).
- `auth.rs`: persist `scopes: Vec<String>` in `discord-token.json`. On load, if the cached token lacks `messages.read`, treat it as stale: keep it for voice, but flag `message_stream_available = false` until the user triggers re-authorization (`request_reauth` / the Settings "Re-authorize for notifications" button re-runs `AUTHORIZE` → exchange → `AUTHENTICATE`).
- `messages.rs` (new module, pure + testable):
  - `parse_message(raw: &Value, current_user_id: Option<&str>) -> Option<ChatMessage>` — handles `frame.data.message` (with `frame.data.channel_id` fallback) and a bare message object; parses `timestamp` (ISO-8601 UTC) to ms; builds `single_line`; classifies attachments:
    - `content_type` starts with `image/gif` OR filename/url ends with `.gif` → `Gif` (`has_gif = true`);
    - other `image/*` → `Image` (`has_image = true`);
    - `video/*` → `Video`; else `File`.
    - `thumbnail_url`: `proxy_url` for images/gifs, else `None`.
  - `MessageStore`: `HashMap<String, VecDeque<ChatMessage>>` with `MESSAGE_STORE_CAP_PER_CHANNEL` cap per channel, `push_message`, `upsert_by_nonce`, `apply_update`, `apply_delete`, `last_n(channel_id, MINI_CHAT_VISIBLE_MESSAGES)`.
- `send.rs` (new module):
  ```rust
  pub struct SendMessageRequest {
      pub channel_id: String,
      pub content: String,
      pub nonce: String,
      pub reply_to: Option<String>,
      pub mention_reply_author: Option<String>, // "{author_id}" when reply_to is Some
  }
  pub struct SentMessage { pub id: String, pub channel_id: String, pub timestamp_ms: u64 }

  pub trait MessageSendAdapter: Send + Sync {
      fn route(&self) -> SendRoute;
      fn capability(&self) -> SendCapability;
      fn send(&self, request: &SendMessageRequest) -> Result<SentMessage, MessageSendError>;
  }
  ```
  - `RestMessageAdapter` — `POST https://discord.com/api/v10/channels/{channel_id}/messages`, headers `Authorization: Bearer <access_token>`, `Content-Type: application/json`, body `{ "content": ..., "nonce": ..., "enforce_nonce": true, "message_reference": { "message_id": ..., "fail_if_not_exists": false } }` (reference only when `reply_to` is set). Status mapping: 200/201 → ok; 401 → `Unauthorized`; 403 → `MissingScope` (message: "Discord token lacks permission to send messages in this channel (RPC OAuth scopes do not include message write; configure a webhook URL for guild channels)"); 404 → `ChannelNotFound`; 429 → `RateLimited` + `retry_after_ms` from body/header; other 4xx/5xx → `DiscordError`.
  - `WebhookMessageAdapter` — `POST <pinnedChatWebhookUrl>?wait=true` with `{ "content": ..., "username": <current user name>, "avatar_url": <current avatar url> }`; only selectable when the pinned channel is a guild channel. DMs never use webhooks.
  - Selection (in worker/state): webhook adapter when `pinned_chat_webhook_url` is set AND the target channel has a `guild_id`, otherwise REST. `capability()` is `Ready` only when `is_connected` and route configured; `MissingScope` is only known after a 403 (before that it is `Ready`), so `last_send_error` drives the UI warning.
  - Validation before queueing: trim content; empty → `EmptyContent`; char count > 2000 → `ContentTooLong`; no pinned/target channel → `NotConfigured`; not connected → `Offline`. These return synchronously from `send_chat_message` as `Err(message)` **and** emit `message-send-result` with `ok: false` so the UI has one code path.
  - HTTP client: use `ureq` (blocking, rustls) on the Discord worker/dispatcher thread only — never on the Tauri command thread or the hook thread.
- `worker.rs`:
  - On `READY`/connect, subscribe: `VOICE_SETTINGS_UPDATE`, `VOICE_CHANNEL_SELECT`, then best-effort `MESSAGE_CREATE`, `MESSAGE_UPDATE`, `MESSAGE_DELETE` (only when the granted scopes include `messages.read`), then best-effort `USER_PRESENCE_UPDATE` (ignore an `ERROR` reply silently → presence source falls back to `Manual`/`Unknown`).
  - `SUBSCRIBE { evt: "MESSAGE_CREATE", args: { channel_id } }` for the pinned channel on connect and whenever `pinnedChatChannelId` changes (forwarded through `DiscordRequest::SubscribeChannel { channel_id }` / `UnsubscribeChannel`). Incoming `MESSAGE_CREATE` frames are additionally filtered by the worker-side allowlist before publishing (pinned channel ∪ currently selected voice channel ∪ any DM when `notifyDms`), because the client may deliver more than requested.
  - Re-subscribe after every reconnect (backoff 500 ms → 15 s unchanged).
  - New `DiscordRequest` variants: `SendMessage(SendMessageRequest)`, `SubscribeChannel { channel_id: String }`, `UnsubscribeChannel { channel_id: String }`, `RequestReauth`.
  - `PendingFetch` / request matching unchanged; `GET_CHANNELS` parse fix (A1) applies to both the connected-path handler and the pending-fetch consumer.
- `state.rs`:
  - New internal fields in `Publisher`/`AppState`: `toast: Option<MessageToast>`, `toast_pending: VecDeque<ChatMessage>` (cap `TOAST_PENDING_CAP`), `messages: MessageStore`, `presence: PresenceState`, `text_input: TextInputMode`, `message_stream: StreamState`, `dedupe: HashSet<String>` (cap 256, drop-oldest half).
  - `ingest_message(&self, message: ChatMessage)`:
    1. skip if `dedupe` already contains `message.id` (insert otherwise);
    2. skip toast delivery if `message.is_own`;
    3. always push into `MessageStore`; if `message.channel_id == pinned_chat_channel_id` → emit `mini-chat-changed`;
    4. compute `should_notify = notifications_enabled && !is_own && (channel == pinned || channel == selected voice || (is_dm && notify_dms)) && !presence.notifications_suppressed && text_input == None && !settings_window_open`;
    5. if `should_notify`: collapsed expiry = `now + toast_timeout_ms`; if a collapsed toast exists → replace it and drop it, else if a toast is expanded → push to `toast_pending` (drop oldest when full), else set + emit `message-toast-changed`.
  - Toast expiry timer: 250 ms tick on the existing command-mode/controller timer thread (or a dedicated lightweight thread) emits `message-toast-changed { toast: None }` when `expires_at_ms <= now`; on expiry, pop `toast_pending` and present the next one (fresh expiry, collapsed).
  - `dismiss_toast(message_id)`: clears active toast (emit `None`), then presents the next pending toast if any.
  - `expand_toast_for_reply()`: sets `expanded = true`, `expires_at_ms = None`, emits `message-toast-changed`, then enters Text Input Mode (`ToastReply`). If the toast's `reply_allowed == false` (not replyable) still expands but does not enter text input mode.
  - `set_pinned_channel(Option<String>)`: persists config, sends `SubscribeChannel`/`UnsubscribeChannel` to worker, refreshes `MiniChatView` (name from `GuildChannelsView` / cached `GET_CHANNEL`), emits `mini-chat-changed` + `settings-changed`.
  - `publish_presence(status, source)`: `notifications_suppressed = matches!(status, Dnd | Invisible) || presence_override == Quiet`; emits `presence-changed` only on change; when it flips to suppressed while a collapsed toast is visible → dismiss it immediately (expanded toast stays, user is typing).
  - `set_pinned_chat_channel`, `send_chat_message` (validates → optimistic `pending: true` `ChatMessage` with `nonce`-derived temp id `pending:{nonce}` pushed to store + `mini-chat-changed`, then sends `DiscordRequest::SendMessage`), `apply_send_result` (replace temp id with acked message, clear `pending`, or mark `failed: true` + keep `last_send_error`, emit `message-send-result` + `mini-chat-changed`).
  - Presence gating — source precedence, documented honestly: `PresenceSource::Rpc` when the client emits `EVT_USER_PRESENCE_UPDATE` frames (payload `data.status: "online"|"idle"|"dnd"|"offline"`; `"invisible"` is client-only and reported as `offline` — map `"offline"` to `Invisible` only if a separate `client_status` field is present, otherwise `Offline`); `PresenceSource::Manual` when `presence_override == Quiet` (reported status is whatever RPC last said, suppression is derived from the override); `PresenceSource::Unknown` when no presence frames were received (suppression = only the override). The RPC event name is a single constant (`EVT_USER_PRESENCE_UPDATE`) precisely because it must be verified against the live desktop client; if the client rejects the `SUBSCRIBE`, log once and never retry in the loop.

### 5.5 Tauri commands (`src-tauri/src/commands.rs`, registered in `lib.rs::generate_handler!`)

```rust
#[tauri::command] pub fn get_mini_chat(state: State<'_, Arc<AppState>>) -> MiniChatView;
#[tauri::command] pub fn dismiss_toast(state: State<'_, Arc<AppState>>, message_id: Option<String>) -> Result<(), String>;
#[tauri::command] pub fn send_chat_message(
    state: State<'_, Arc<AppState>>,
    channel_id: Option<String>,   // None => pinned channel
    content: String,
    reply_to: Option<String>,
) -> Result<(), String>;
#[tauri::command] pub fn end_text_input(state: State<'_, Arc<AppState>>, cancel: bool) -> Result<(), String>;
#[tauri::command] pub fn note_text_input_activity(state: State<'_, Arc<AppState>>) -> Result<(), String>;
#[tauri::command] pub fn set_pinned_chat_channel(
    state: State<'_, Arc<AppState>>,
    channel_id: Option<String>,
) -> Result<SettingsState, String>;
```

- `end_text_input(cancel)`: always restores click-through + non-activating window state, clears `TextInputMode`, emits `text-input-changed`. If the mode was `ToastReply` and `cancel == true`: collapse the toast and restart its expiry (`now + 5_000`). If `cancel == false` (sent): dismiss the toast. `MiniChatReply`: just end.
- `note_text_input_activity`: resets the inactivity deadline; frontend must throttle to ≤ 1 call/s. Rust ignores calls when `text_input == None`.

### 5.6 Command Mode key precedence (additions)

`HookContext` gains: `toast_visible: bool`, `toast_expanded: bool`, `mini_chat_pinned: bool`, `text_input_active: bool`. While `text_input_active == true` the machine is bypassed (hook suspended) — belt-and-braces: `machine.handle` still returns a full swallow with no actions.

Resolution order while `ctx.active && !ctx.text_input_active` (all other keys keep Phase 4 behavior):

| Key (after `command_alias()`) | First matching condition | Action |
|---|---|---|
| `KeyX` | `toast_visible` | `DismissToast { message_id: None }` |
| `KeyX` | `expanded` | `HideHighlightedChannel { channel_id: None }` (existing) |
| `KeyE` | `toast_visible` | `ExpandToast { message_id: None }` |
| `KeyT` | `mini_chat_pinned` | `FocusMiniChatReply` |
| `KeyP` | `expanded` | `TogglePinChannel { channel_id: None }` |
| `Return`/`NumpadEnter` | `expanded && !hidden_view_open` | `SelectHighlightedChannel` (existing join, A2) |
| `Return`/`NumpadEnter` | `expanded && hidden_view_open` | `RestoreHighlightedChannel` (existing) |
| `Return`/`NumpadEnter` | `toast_visible` (collapsed, or expanded with text input not active) | `ExpandToast { message_id: None }` — idempotent: expands the active toast if needed and re-enters Text Input Mode (`ToastReply`) |

Unmatched new keys are swallowed with no action (same as Phase 4). When `ctx.active == false`, none of the Phase 5 single keys (`E`, `X`, `T`, `P`) are resolved or swallowed.

Controller dispatch for new actions:

- `ExpandToast`: `state.publish_action(...)`; `state.expand_toast_for_reply()` (expands + enters Text Input Mode; auto-dismiss paused). `closeSheetOnAction` does not apply.
- `DismissToast`: publish + `state.dismiss_toast(None)`.
- `FocusMiniChatReply`: publish + `state.begin_text_input(TextInputMode::MiniChatReply { channel_id })`; if `mini_chat_channel_id` is None, no-op (should already be gated by `mini_chat_pinned`).
- `TogglePinChannel`: publish + resolve highlighted visible channel id (only when `expanded` and not in hidden view); if `Some(id) == current pinned` → clear, else pin it; persist + emit.

Entering Text Input Mode always: exits Command Mode with `CommandModeExitReason::Suspended` (if active), suspends the keyboard hook, and shows the HUD if hidden (it must be visible to type).

### 5.7 Text Input Mode (`src-tauri/src/text_input.rs`, new)

Single owner of temporary focus. One mode at a time; `begin(mode)` / `end()` / `note_activity()` / `tick(now)`.

**On begin** (Rust, main thread via `app.run_on_main_thread`):
1. If Command Mode is active → `exit_command_mode(Suspended)` and suspend the hook (`state.set_suspended(true)` — hook passes every key through).
2. Set `TextInputMode` in state, emit `text-input-changed { mode, expiresAtMs: now + 30_000, windowFocused }`.
3. Overlay window: `set_ignore_cursor_events(false)` (user can click the input), then grant focus:
   - **Windows:** capture `previous = GetForegroundWindow()`; `let hwnd = window.hwnd()?`; `SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex & !WS_EX_NOACTIVATE as isize)`; `window.set_focusable(true)`; `ShowWindow(hwnd, SW_SHOWNOACTIVATE)` is NOT used here; `SetForegroundWindow(hwnd)` (if it returns 0, retry once via `AttachThreadInput` or `AllowSetForegroundWindow`; if still failing report `windowFocused: false` — the user can click the card because click-through is off); `window.set_focus()`.
   - **macOS:** `window.set_focusable(true)`; `window.set_focus()`; activation policy stays `Accessory` (key window without Dock icon). Record `previousApp = NSWorkspace.sharedWorkspace.frontmostApplication` (store pid only).
4. Start/refresh the inactivity timer (`expires_at_ms = now + TEXT_INPUT_INACTIVITY_TIMEOUT_MS`, capped at entry + `TEXT_INPUT_HARD_MAX_MS`).

**On end** (any of: `end_text_input` from the webview, inactivity timeout, hard cap, HUD hide, settings window open, command mode toggle, Discord disconnect is NOT a reason, `shutdown()`):
1. Restore focusability: `set_ignore_cursor_events(true)`; `window.set_focusable(false)`; Windows: re-add `WS_EX_NOACTIVATE` and best-effort `SetForegroundWindow(previous)` when the captured window is still valid; macOS: best-effort re-activate `previousApp` (skip if it was the overlay itself).
2. Clear `TextInputMode`, emit `text-input-changed { mode: { target: "none" }, expiresAtMs: null, windowFocused: false }`.
3. Unsuspend hook (`state.set_suspended(false)`). Do **not** re-enter Command Mode.
4. Toast post-processing per 5.5.

Hard rules:
- No other code path may call `set_focus`, `set_focusable`, or remove `WS_EX_NOACTIVATE`.
- The controller tick (every 250 ms) drives `tick(now)` alongside command-mode expiry.
- A `Drop` impl (and `AppState::shutdown`) calls `end()` so a panic/exit never leaves the overlay focusable or click-through off.
- Window drag/move shortcuts are disabled while text input is active (the hook is suspended, so `MoveOverlay` cannot fire).

### 5.8 Overlay layout & window sizing (`overlay_window.rs` + `OverlayHud.tsx`)

Width is fixed at 248 logical px; height is computed in Rust so React can simply fill the window:

```rust
pub const OVERLAY_WIDTH_LOGICAL: f64 = 248.0;
pub const OVERLAY_BASE_H: f64 = 196.0;          // pill + collapsed drawer
pub const OVERLAY_BASE_EXPANDED_H: f64 = 420.0; // pill + expanded drawer
pub const TOAST_COLLAPSED_H: f64 = 44.0;
pub const TOAST_EXPANDED_H: f64 = 208.0;
pub const MINI_CHAT_H: f64 = 136.0;
/// height = base + toast? + mini_chat?, clamped to the monitor work area.
pub fn desired_overlay_height(base_expanded: bool, toast: Option<bool /*expanded*/>, mini_chat: bool) -> f64;
```

- Vertical order inside the column: Micro-Pill → Message Toast → Mini-Chat → Command Drawer. Cards use the same `#09090b` / `#27272a` / monospace / lucide-react visual language; the toast is fixed-height per state (collapsed 44 px) and never grows with message length (text truncates with ellipsis in collapsed mode).
- Every state change that alters height (toast appear/expand/dismiss, mini-chat pin/unpin, drawer expand, text input open/close) recomputes and applies `LogicalSize` on the overlay window, re-asserting always-on-top and keeping `x` and `y` pinned to the saved `overlayPosition` (clamped to the monitor work area after the height change so it never grows off-screen). Never changes focus.
- Collapsed toast content: avatar (16 px), `author`, `HH:MM` (local 24 h), single-line truncated `singleLine`, `[IMG]` / `[GIF]` monochrome badges, 5 px expiry progress bar.
- Expanded toast content: full `content` (wrapped, scrollable), up to 3 minimized media thumbnails (max 72 px, `loading="lazy"`, `referrerPolicy="no-referrer"`; non-image attachments render a `FILE` chip), inline `ReplyInput`, error line from `last_send_error`.
- Mini-chat content: header (pin icon + channel name or `DM` + `via Discord`/`via Webhook`), up to 4 rows (12 px avatar, author, `HH:MM`, single-line text, minimized `[IMG]`/`[GIF]` thumbnail ≤ 32 px), footer with `sendCapability` state (`T to reply` when `Ready`; `read-only · missing scope` when `MissingScope`/`NotConfigured`).
- Media images: avatar URLs and Discord CDN attachment URLs are remote; if `tauri.conf.json` sets a CSP, `img-src` must include `https://cdn.discordapp.com https://media.discordapp.net data:`; if CSP is `null`, note it in the PR instead of silently loosening it. No `fetch` from the webview — all network I/O is Rust-side.
- Keyboard: `ReplyInput` autofocuses when `textInput.mode.target !== "none"`; `Enter` (no Shift) → `send_chat_message(...)` then `end_text_input(cancel: false)`; `Shift+Enter` inserts newline (disabled for single-line reply — keep textarea single-line ignore); `Escape` → `end_text_input(cancel: true)`; `onInput` → throttled `note_text_input_activity`; `onBlur` plus a 1.5 s grace period → `end_text_input(cancel: true)` only when the window lost OS focus (guards against a stuck focus grant).

### 5.9 TypeScript mirror (`src/lib/tauri-bridge.ts`)

Add, verbatim in naming:

```ts
export const EVENT_MESSAGE_TOAST_CHANGED = "message-toast-changed" as const;
export const EVENT_MINI_CHAT_CHANGED = "mini-chat-changed" as const;
export const EVENT_PRESENCE_CHANGED = "presence-changed" as const;
export const EVENT_MESSAGE_SEND_RESULT = "message-send-result" as const;
export const EVENT_TEXT_INPUT_CHANGED = "text-input-changed" as const;

export type CommandModeExitReason = /* existing */ | "action";

export type PresenceStatus = "online" | "idle" | "dnd" | "invisible" | "offline" | "unknown";
export type PresenceSource = "rpc" | "manual" | "unknown";
export type PresenceOverride = "auto" | "quiet";
export type MediaKind = "image" | "gif" | "video" | "file";
export type SendCapability = "ready" | "missingScope" | "notConfigured" | "discordDisconnected";
export type SendRoute = "rest" | "webhook";
export type MiniChatUnavailable =
  | { state: "notPinned" }
  | { state: "notConnected" }
  | { state: "streamUnavailable"; reason: string };

export interface MediaAttachment {
  id: string; kind: MediaKind; url: string; thumbnailUrl: string | null;
  width: number | null; height: number | null; contentType: string | null;
  sizeBytes: number; filename: string | null;
}
export interface MessageBadges { hasImage: boolean; hasGif: boolean }
export interface ChatMessage {
  id: string; channelId: string; guildId: string | null;
  authorId: string; authorName: string; authorAvatarUrl: string | null;
  timestampMs: number; content: string; singleLine: string;
  media: MediaAttachment[]; badges: MessageBadges;
  mentionsMe: boolean; isDm: boolean; isOwn: boolean; pending: boolean; failed: boolean;
}
export interface MessageToast {
  message: ChatMessage; channelName: string | null; guildName: string | null;
  expiresAtMs: number | null; expanded: boolean; replyAllowed: boolean;
}
export interface PresenceState {
  status: PresenceStatus; source: PresenceSource;
  notificationsSuppressed: boolean; updatedAtMs: number;
}
export interface MiniChatView {
  channelId: string | null; channelName: string | null; guildName: string | null;
  isDm: boolean; messages: ChatMessage[]; unavailable: MiniChatUnavailable | null;
  sendCapability: SendCapability; sendRoute: SendRoute | null;
  lastSendError: MessageSendError | null;
}
export type MessageSendErrorCode =
  | "emptyContent" | "contentTooLong" | "notConfigured" | "offline"
  | "missingScope" | "unauthorized" | "rateLimited" | "channelNotFound"
  | "discordError" | "network";
export interface MessageSendError {
  code: MessageSendErrorCode; message: string;
  httpStatus: number | null; retryAfterMs: number | null;
}
export type TextInputMode =
  | { target: "none" }
  | { target: "toastReply"; channelId: string; messageId: string }
  | { target: "miniChatReply"; channelId: string };

export interface MessageToastChangedPayload { revision: number; toast: MessageToast | null }
export interface MiniChatChangedPayload { revision: number; chat: MiniChatView }
export interface PresenceChangedPayload { revision: number; presence: PresenceState }
export interface MessageSendResultPayload {
  revision: number; channelId: string; nonce: string; ok: boolean;
  message: ChatMessage | null; error: MessageSendError | null;
}
export interface TextInputChangedPayload {
  revision: number; mode: TextInputMode; expiresAtMs: number | null; windowFocused: boolean;
}
// CommandAction union additions:
//   | { type: "expandToast"; messageId: string | null }
//   | { type: "dismissToast"; messageId: string | null }
//   | { type: "focusMiniChatReply" }
//   | { type: "togglePinChannel"; channelId: string | null }
// OverlaySnapshot additions:
//   toast: MessageToast | null; miniChat: MiniChatView; presence: PresenceState; textInput: TextInputMode;
// SettingsState additions (camelCase of the Rust fields in 5.2).
// SettingsPatch additions: closeSheetOnAction?, notificationsEnabled?, notifyDms?,
//   toastTimeoutMs?, presenceOverride?, pinnedChatWebhookUrl?.

export const getMiniChat = () => invoke<MiniChatView>("get_mini_chat");
export const dismissToast = (messageId?: string) =>
  invoke<void>("dismiss_toast", { messageId: messageId ?? null });
export const sendChatMessage = (content: string, channelId?: string, replyTo?: string) =>
  invoke<void>("send_chat_message", {
    channelId: channelId ?? null, content, replyTo: replyTo ?? null,
  });
export const endTextInput = (cancel: boolean) =>
  invoke<void>("end_text_input", { cancel });
export const noteTextInputActivity = () => invoke<void>("note_text_input_activity");
export const setPinnedChatChannel = (channelId: string | null) =>
  invoke<SettingsState>("set_pinned_chat_channel", { channelId });
```

### 5.10 SettingsWindow additions (`src/components/SettingsWindow.tsx`)

- "Command Mode": `Close sheet after action` switch (`closeSheetOnAction`).
- "Notifications": `Enable live notifications` (`notificationsEnabled`), `Notify for DMs` (`notifyDms`), `Toast timeout (seconds)` number input 2–30 (`toastTimeoutMs`), `Quiet mode (suppress popups)` switch bound to `presenceOverride === "quiet"`, live presence line (`presence.status` / suppressed), and a capability banner when `messageStreamAvailable === false` with a "Re-authorize for notifications" button (`requestReauth` command → re-runs OAuth with the new scopes; until then popups are disabled with an explanatory line).
- "Pinned mini-chat": channel picker listing `guilds` + visible channels from `GuildChannelsView`/`onGuildChannelsChanged`, plus a free-text channel-ID input (DMs are not in `GET_CHANNELS`), `Clear` button → `setPinnedChatChannel(null)`. Show `lastSendError` / `sendCapability` underneath. Optional `Webhook URL (guild channels only)` field.
- All saves are single-field `saveSettings({...})` calls (existing pattern); toggles reflect `SettingsState` from `settings-changed`, never local-only state.
- Keybind recorder (`KeybindRecorder.tsx`): accept and label the 16 numpad tokens (A3).

---

## Phase 5 File Ownership & Task Breakdown

### `@rust-sys` (everything under `src-tauri/`)

| Step | Files | Deliverable |
|---|---|---|
| P5-R0 | `contract.rs` | All 5.2 types, events, constants, `CommandModeExitReason::Action`, `CommandAction` variants, snapshot/settings additions. `cargo check` must pass before any other Rust step. |
| P5-R1 (A1) | `discord/worker.rs` | `parse_guild_channels` fix + unit tests (`wrapped_object`, `bare_array`, `invalid_payload`, `filters_and_sorts`). |
| P5-R2 (A2) | `command_mode/controller.rs`, `discord/worker.rs` | `commit_highlighted_channel(sink, target, exit_after)`, `HighlightSink::exit_action` (or reason param), `dispatch_join_channel` args test, update existing controller tests for the new signature. |
| P5-R3 (A3) | `command_mode/keymap.rs`, `command_mode/machine.rs` | `KeyId::Numpad*` + `from_token`/`to_token` + VK/rdev maps + `command_alias()` usage in `action_for_key`; round-trip and VK/rdev tests. |
| P5-R4 (A4) | `contract.rs`, `config.rs`, `state.rs`, `command_mode/controller.rs`, `command_mode/runtime.rs` | `close_sheet_on_action` config field (schema v5) + migration test, `SettingsState`/`SettingsPatch` wiring, `ACTIONS` exit policy (`Join`/`Action`), `touch_command_mode_activity()` + hook deadline reset. |
| P5-R5 (B1) | `discord/protocol.rs`, `discord/auth.rs`, `discord/messages.rs` (new), `discord/worker.rs` | scopes + event constants, cached scopes in token file + reauth flag, `parse_message` / `MessageStore` with tests, MESSAGE_* subscriptions + resubscribe on reconnect + `SubscribeChannel`/`UnsubscribeChannel` requests, `reason: "missingScope"` surfacing. |
| P5-R6 (B2) | `discord/send.rs` (new), `discord/worker.rs`, `Cargo.toml` | `MessageSendAdapter` + `RestMessageAdapter` + `WebhookMessageAdapter`, HTTP status → `MessageSendErrorCode` mapping, `ureq` dependency, `DiscordRequest::SendMessage` dispatch + result callback into state. |
| P5-R7 (B3) | `state.rs` | toast state machine (active/pending/dedupe/expiry tick), `ingest_message`, `dismiss_toast`, `expand_toast_for_reply`, `apply_send_result`, pinned channel set/clear, presence gating, new publishers. Unit tests: dnd suppression, expanded toast pauses expiry, pending FIFO cap, own-message filter, optimistic echo ack/fail, mini-chat last-4. |
| P5-R8 (B4) | `text_input.rs` (new), `overlay_window.rs`, `lib.rs` | Text Input Mode lifecycle, Windows `WS_EX_NOACTIVATE`/foreground save-restore, macOS focusable/key handling, inactivity + hard timers, `Drop` cleanup, `shutdown()` hook; height computation + resize-on-change helper. |
| P5-R9 (B5) | `command_mode/machine.rs`, `command_mode/controller.rs`, `commands.rs`, `lib.rs` | `HookContext` fields + key precedence table, new action dispatch, 6 new Tauri commands registered in `generate_handler!`. |

### `@overlay-ui` (everything under `src/`)

| Step | Files | Deliverable |
|---|---|---|
| P5-U0 | `lib/tauri-bridge.ts` | 5.9 additions: constants, types, event payloads, commands, `onMessageToastChanged`, `onMiniChatChanged`, `onPresenceChanged`, `onMessageSendResult`, `onTextInputChanged`. `npx tsc --noEmit` clean. |
| P5-U1 (A3) | `components/KeybindRecorder.tsx` | Accept + label all 16 numpad tokens; existing tests/manual recording of Numpad keys works. |
| P5-U2 (A4) | `components/SettingsWindow.tsx`, `hooks/useSettingsBridge.ts` | "Close sheet after action" toggle wired to `closeSheetOnAction`; `useSettingsBridge` exposes the new `SettingsState` fields. |
| P5-U3 (B1) | `components/MessageToast.tsx` (new), `components/ReplyInput.tsx` (new) | Collapsed 44 px banner (avatar/author/HH:MM/singleLine/[IMG]/[GIF]/progress), expanded view (full text, ≤3 minimized thumbnails, reply input, error line); `ReplyInput` keyboard contract from 5.8. |
| P5-U4 (B2) | `components/MiniChat.tsx` (new), `components/OverlayHud.tsx`, `hooks/useOverlayBridge.ts` | 4-row mini-chat card, footer capability states, overlay composition (Pill → Toast → MiniChat → Drawer), new event subscriptions, `overlayReady()` snapshot hydration of `toast/miniChat/presence/textInput`. |
| P5-U5 (B3) | `components/SettingsWindow.tsx` | Notifications section (enable, DMs, timeout, quiet mode, presence line, re-auth banner) + Pinned mini-chat section (picker, clear, webhook URL, capability/error line). |
| P5-U6 | `components/CommandDrawer.tsx` | Hint row updates: `Enter join`, `P pin`, `T chat`, `E/X toast` shown only when relevant (`toastVisible`, `miniChat.channelId !== null`); joining hint must tolerate `channelId: null`. |

### Contract invariants (both sides)

- Rust field names are snake_case; JSON/TS are camelCase. Tauri command args: Rust snake_case, JS camelCase objects.
- Every event payload carries `revision`; the frontend ignores any payload whose `revision` is lower than the last seen for that channel (same rule as Phase 4).
- Enums are externally tagged exactly as written (`#[serde(tag = "...")]` variants given in 5.2); TS unions mirror the tag names.
- `Option<T>` → `T | null` (never omitted).

---

## Critical Safety & Engineering Rules

- **Keyboard Hook Fail-Safe (MANDATORY):** Any keyboard interception/grabbing loop MUST include:
  1. Immediate exit on `Esc` or `Ctrl+Shift+Space`.
  2. An automatic inactivity timeout (default: 10 seconds) that releases the keyboard hook and resets `command_mode = false` so the user is never locked out of their OS.
  3. Graceful cleanup on app exit/panic (panic fallback returns the original event; held keys are latched and released safely).
- **HUD hide always deactivates Command Mode and always ends Text Input Mode** (restoring click-through and non-activating window state).
- **Overlay window must never call `set_focus` outside `text_input.rs`; `focusable:false` and macOS Accessory policy are mandatory.** Text Input Mode is the single, timed, reversible exception (5.7) and must restore `WS_EX_NOACTIVATE`, `focusable(false)`, and click-through on every exit path (submit, `Esc`, 30 s inactivity, 120 s hard cap, HUD hide, settings open, shutdown, panic/Drop).
- **Phase 5 single-key shortcuts (`E`, `X`, `T`, `P`) are swallowed only while Command Mode is active.** Outside Command Mode the hook must pass them through.
- **Discord not running / restarting:** the IPC reconnect loop (500 ms → 15 s backoff) must keep working; message subscriptions and the pinned-channel `SUBSCRIBE` must be re-established after every reconnect, and `send_chat_message` must fail fast with `Offline` instead of blocking.
- **Status gating:** popups are suppressed when `presence.notificationsSuppressed` is true (`dnd`, `invisible`, or `presenceOverride == quiet`); the mini-chat and message store are never suppressed.
- **macOS Accessibility permission:** `AXIsProcessTrusted` must be checked before starting `CGEventTap` (existing gate); Text Input Mode must not start if the hook failed for permission reasons? It may still start (typing doesn't need the tap) but entering it must not crash when the tap is absent.
- **Cross-Platform Compilation:** Use `#[cfg(target_os = "windows")]` and `#[cfg(target_os = "macos")]` cleanly where OS-specific behavior (screen-share key simulation, Accessibility permission checks, text-input focus handling, IPC paths) is required.
- **State Synchronization:** Keep Discord voice state, message/toast/mini-chat state, HUD visibility, Text Input Mode, and Command Mode state in thread-safe Rust state (`Arc<Mutex<AppState>>`) and push updates to React via Tauri events (`app_handle.emit(...)`).
- **No network I/O from the webview or the hook/command threads.** REST/Webhook sends run on the Discord dispatcher thread.
- **Verification:** Always verify Rust changes with `cargo check` (and `cargo test`) inside `src-tauri/` and frontend changes with `npm run build` or `npx tsc --noEmit`.

---

## Layout

- `src/` — React frontend (entry `src/main.tsx` -> `src/App.tsx`). Components: `MicroPill.tsx`, `CommandDrawer.tsx`, `OverlayHud.tsx`, `StatusBanner.tsx`, `SettingsWindow.tsx`, `KeybindRecorder.tsx`, `ChannelSlots.tsx`, plus Phase 5 `MessageToast.tsx`, `MiniChat.tsx`, `ReplyInput.tsx`. Hooks: `useOverlayBridge.ts`, `useSettingsBridge.ts`. Shared bridge/types: `lib/tauri-bridge.ts`.
- `src-tauri/` — Rust backend. `main.rs` only calls `discord_overlay_lib::run()`; all app setup, plugins, and Tauri commands live in `src-tauri/src/lib.rs`.
- `src-tauri/src/` — `contract.rs`, `config.rs`, `overlay_window.rs`, `state.rs`, `commands.rs`, `text_input.rs` (new), `channels.rs`, `settings_window.rs`, `command_mode/`, `discord/` (`env.rs`, `protocol.rs`, `ipc.rs`, `auth.rs`, `worker.rs`, `messages.rs` new, `send.rs` new, `mod.rs`).
- `src-tauri/capabilities/default.json` — window permissions. `src-tauri/gen/` and `src-tauri/target/` are generated and gitignored.

## Commands

- `npm run dev` — Vite only on `http://localhost:1420` (strict port; fails if occupied). Runs in browser, but Tauri APIs like `invoke` will not work.
- `npm run tauri dev` — full desktop app (starts Vite via `beforeDevCommand`).
- `npm run build` — typecheck (`tsc`, strict, `noUnusedLocals`/`noUnusedParameters`) then `vite build` to `dist/`.
- `npm run tauri build` — production desktop bundle (runs `npm run build` first).
- `npx tsc --noEmit` — typecheck only.
- `cargo check` / `cargo test` in `src-tauri/` — Rust verification gate; unit tests exist for config, channels, keymap, machine, controller, worker parsing.
- There is no lint, formatter, or frontend test suite configured; do not invent or claim other test commands.

## Environment

- Node 22 / npm 11 are installed. No Rust toolchain (`cargo`/`rustc`) is on PATH in this environment, so `npm run tauri dev|build` fails until Rust is installed. Frontend-only commands still work.
- Verification gates: `cargo check` (+ `cargo test`) in `src-tauri/` and `npm run build` (or `npx tsc --noEmit`).

## Tauri specifics (easy to get wrong)

- New Rust commands: add a `#[tauri::command]` fn in `lib.rs` (or `commands.rs` re-exported there), register it in `tauri::generate_handler![...]`, and call `invoke("cmd_name", { camelCaseArgs })` from `@tauri-apps/api/core`. Rust arg names are snake_case; JS call args are camelCase.
- New plugins need four things: Cargo dep in `src-tauri/Cargo.toml`, `.plugin(...)` in `lib.rs`, npm package, and the plugin's permission in `src-tauri/capabilities/default.json` (pattern: `opener:default`).
- `tauri.conf.json` sets product name `discord-overlay`, identifier `com.taras.discord-overlay`, dev URL port 1420, and the transparent click-through overlay window (`focusable: false`). Window height is now dynamic (5.8) — `tauri.conf.json` keeps the 248×196 initial size; Rust resizes.
- Windows focus APIs (`GetForegroundWindow`, `SetWindowLongPtrW(GWL_EXSTYLE)`, `SetForegroundWindow`, `WS_EX_NOACTIVATE`, `WS_EX_TOOLWINDOW`, `WS_EX_TRANSPARENT`) live behind `#[cfg(target_os = "windows")]` in `text_input.rs`; macOS equivalents (`NSWorkspace`, `NSApp`/`NSWindow`) behind `#[cfg(target_os = "macos")]`. The overlay HWND is obtained from Tauri's raw window handle (`window.hwnd()`), never cached across window recreation.
- Vite ignores `src-tauri/**` for file watching; only frontend changes hot-reload, Rust changes require a `tauri dev` restart.
- `vite.config.ts` has `// @ts-expect-error` on the `node:process` import because `@types/node` is not installed; remove it if you add Node types.
- `src-tauri/Cargo.toml` uses edition 2024 and a release profile with LTO/strip/panic=abort; lib crate is deliberately named `discord_overlay_lib` (Windows bin/lib name clash) and keeps `crate-type = ["lib"]`. Phase 5 adds `ureq` (rustls, no OpenSSL) for REST/Webhook sends.

---

## Phase 5 Verification Criteria

Rust (`cargo check` + `cargo test` in `src-tauri/`):
- `worker::tests::parse_guild_channels_*` pass (wrapped object, bare array, invalid, filter+sort).
- `controller::tests::*` cover: Enter join exits with `Join` when `closeSheetOnAction = true`; stays active and publishes `command-mode-activity` when `false`; `Mute` exits with `Action` when `true`; `Action` reason serializes as `"action"`.
- `keymap::tests::key_tokens_round_trip` covers all 16 numpad tokens; `from_vk(0x60..0x69)` → `Numpad*`; `from_vk(0x6A..0x6F)` mapping; `from_vk(0x0D, extended)` → `NumpadEnter` / `Return`; `command_alias()` tests.
- `config::tests::v4_config_migrates_to_v5_with_phase5_defaults` passes; `schema_version == 5`; `toast_timeout_ms` clamped.
- `machine` tests: `E`/`X`/`T`/`P` only resolve while active; `X` prefers toast dismiss over hide; `Enter` prefers join over toast expand; `Numpad` digits resolve to `SelectChannel`.
- `messages::tests`: attachment classification (png/jpg/gif/mp4/pdf), ISO-8601 timestamp parsing, `MessageStore` cap + update/delete + last-4.
- `state` tests: DND/invisible/quiet suppression, toast expiry → pending promotion, expanded toast has `expires_at_ms == None`, optimistic send ack replaces temp id, send failure sets `failed` + `last_send_error`, dedupe.
- `text_input` tests (non-OS logic): timeout math, hard cap, `Drop` clears mode.

Frontend (`npx tsc --noEmit` and `npm run build`):
- Strict TS passes with the new unions; exhaustive switches over `CommandAction` / `TextInputMode` / `MiniChatUnavailable` compile.
- `KeybindRecorder` records `NumpadEnter`/`Numpad5` and displays `Num Enter`/`Num 5`.

Manual test matrix (Windows + macOS):
1. `GET_CHANNELS`: join a guild voice channel → Command Drawer expanded lists channels (previously empty). Kill/restart Discord → reconnect repopulates.
2. Enter join: expand list, arrow to a channel, press `Enter` → joins that channel; `NumpadEnter` does the same. With `closeSheetOnAction = false` the sheet stays open and the countdown bar restarts; with `true` it closes (`reason: "join"`).
3. Numpad: bind `Ctrl+Shift+Numpad5` as a direct hotkey in Settings (records + saves); in Command Mode `Numpad1` joins slot 1, `NumpadEnter` joins highlighted, `NumpadDecimal` hides highlighted.
4. `closeSheetOnAction`: with `false`, `M` then `D` toggles both without closing; with `true`, `M` closes with `reason: "action"`.
5. Toast: DM arrives while status online → 44 px toast, auto-dismiss after 7 s; status DND/invisible or Quiet mode → no toast (mini-chat still updates).
6. `E` expands toast and opens the reply input with OS focus; typing works; `Enter` sends and the message appears in the mini-chat; `Esc` restores click-through and the game keeps focus afterward.
7. Let text input sit idle 30 s → auto-cancel, click-through restored, hook active again, overlay non-focusable.
8. Pin a channel in Settings or with `P` in the expanded list → mini-chat shows last 4 messages with `[IMG]`/`[GIF]` thumbnails; `T` in Command Mode focuses its reply input.
9. Send failure (RPC token without write permission, guild channel, no webhook) → inline `read-only · missing scope` message; after adding a webhook URL the send succeeds via `Webhook`.
10. Window never steals focus on toast appear/expand/dismiss except during Text Input Mode; `Alt+Tab` target returns to the game after `Esc`.