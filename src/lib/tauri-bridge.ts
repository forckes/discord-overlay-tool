import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

// ---------------------------------------------------------------------------
// Event names (single source of truth: src-tauri/src/contract.rs)
// ---------------------------------------------------------------------------

export const EVENT_COMMAND_MODE_CHANGED = "command-mode-changed" as const;
export const EVENT_COMMAND_MODE_ACTIVITY = "command-mode-activity" as const;
export const EVENT_COMMAND_ACTION = "command-action" as const;
export const EVENT_COMMAND_SHEET_CHANGED = "command-sheet-changed" as const;
export const EVENT_GUILD_CHANNELS_CHANGED = "guild-channels-changed" as const;
export const EVENT_SETTINGS_CHANGED = "settings-changed" as const;
export const EVENT_SETTINGS_WINDOW_CHANGED = "settings-window-changed" as const;
export const EVENT_OVERLAY_STATUS_CHANGED = "overlay-status-changed" as const;
export const EVENT_DISCORD_VOICE_CHANGED = "discord-voice-changed" as const;
export const EVENT_HUD_VISIBILITY_CHANGED = "hud-visibility-changed" as const;
/** @deprecated Replaced by EVENT_GUILD_CHANNELS_CHANGED; kept for one release. */
export const EVENT_CHANNEL_SLOTS_CHANGED = "channel-slots-changed" as const;

// Phase 5 — live message notifications & pinned mini-chat
export const EVENT_MESSAGE_TOAST_CHANGED = "message-toast-changed" as const;
export const EVENT_MINI_CHAT_CHANGED = "mini-chat-changed" as const;
export const EVENT_PRESENCE_CHANGED = "presence-changed" as const;
export const EVENT_MESSAGE_SEND_RESULT = "message-send-result" as const;
export const EVENT_TEXT_INPUT_CHANGED = "text-input-changed" as const;

// ---------------------------------------------------------------------------
// Phase 5 constants (mirror src-tauri/src/contract.rs)
// ---------------------------------------------------------------------------

export const TOAST_TIMEOUT_DEFAULT_MS = 7_000;
export const TOAST_TIMEOUT_MIN_MS = 2_000;
export const TOAST_TIMEOUT_MAX_MS = 30_000;
export const MINI_CHAT_VISIBLE_MESSAGES = 4;

// ---------------------------------------------------------------------------
// Phase 6 constants (mirror src-tauri/src/contract.rs)
// ---------------------------------------------------------------------------

export const VOICE_AVATAR_VISIBLE_SLOTS = 6;
export const CHAT_SCROLL_STEP_PX = 72;
export const BOT_TOKEN_ENV_VAR = "DISCORD_BOT_TOKEN";
export const BOT_TOKEN_MISSING_MESSAGE =
  "Set DISCORD_BOT_TOKEN in .env or Settings to send messages";

// ---------------------------------------------------------------------------
// Shared contract types
// ---------------------------------------------------------------------------

export type CommandModeExitReason =
  | "escape"
  | "toggle"
  | "timeout"
  | "shutdown"
  | "hookDisabled"
  | "hide"
  | "join"
  | "action"
  | "suspended";

export type AccessibilityStatus = "notRequired" | "granted" | "denied";

export type HookStatus =
  | { state: "starting" }
  | { state: "running" }
  | { state: "permissionDenied" }
  | { state: "failed"; message: string };

export type ChannelOrderMode = "auto" | "manual";

export type ChannelListSource = "live" | "cached" | "recent";

export type HotkeyMode = "command_sheet" | "direct_only" | "both";

export type KeybindModifier = "Ctrl" | "Shift" | "Alt" | "Meta";

export type KeybindAction =
  | "openCommandSheet"
  | "openChannelsSheet"
  | "toggleHud"
  | "openSettings"
  | "directMute"
  | "directDeafen"
  | "directScreenShare"
  | "directLeave"
  | "directChannel1"
  | "directChannel2"
  | "directChannel3"
  | "directChannel4"
  | "directChannel5"
  | "directChannel6"
  | "directChannel7"
  | "directChannel8"
  | "directChannel9"
  | "directChannel0"
  | "directSendChat"
  | "directChatScrollUp"
  | "directChatScrollDown"
  | "directUnpinChat";

export interface KeyChord {
  modifiers: KeybindModifier[];
  /** Canonical KeyId token, e.g. "Space", "KeyC", "Comma", "Digit1", "Numpad5". */
  key: string;
}

export type KeybindMap = Record<KeybindAction, KeyChord | null>;

export interface ChannelSlot {
  id: string;
  name: string;
  guildId: string | null;
  guildName: string | null;
  memberCount: number | null;
}

/** Legacy derivative of `GuildChannelsView.visible`; kept for one release. */
export interface ChannelSlotsState {
  orderMode: ChannelOrderMode;
  selectedIndex: number;
  slots: ChannelSlot[];
}

export interface GuildChannelsView {
  guildId: string | null;
  guildName: string | null;
  source: ChannelListSource;
  selectedIndex: number;
  /** At most 10 slots, hidden channels filtered out. */
  visible: ChannelSlot[];
  /** Restore sub-view. */
  hidden: ChannelSlot[];
  hiddenViewOpen: boolean;
}

export interface GuildSettingsSummary {
  guildId: string;
  guildName: string | null;
  channelCount: number;
  hiddenCount: number;
}

// ---------------------------------------------------------------------------
// Phase 5 — presence, messages, toast, mini-chat, text input
// ---------------------------------------------------------------------------

export type PresenceStatus =
  | "online"
  | "idle"
  | "dnd"
  | "invisible"
  | "offline"
  | "unknown";

export type PresenceSource = "rpc" | "manual" | "unknown";

/** config.json `presenceOverride` */
export type PresenceOverride = "auto" | "quiet";

/** Pinned mini-chat presentation policy. */
export type PinnedChatDisplayMode = "always" | "on_activity";

/** Pinned mini-chat height tier (`compact` < `standard` (1.5x) < `tall`). */
export type PinnedChatHeightPreset = "compact" | "standard" | "tall";

export const PINNED_CHAT_HEIGHT_DEFAULT: PinnedChatHeightPreset = "standard";

/** Cached guild channel used by the pinned-chat picker. */
export interface CachedChannelOption {
  id: string;
  name: string;
  guildId: string;
  guildName: string | null;
  type: "text" | "voice";
}

export type MediaKind = "image" | "gif" | "video" | "file";

export type SendCapability =
  | "ready"
  | "missingScope"
  | "notConfigured"
  | "discordDisconnected";

export type SendRoute = "rest" | "webhook";

export type MiniChatUnavailable =
  | { state: "notPinned" }
  | { state: "notConnected" }
  | { state: "streamUnavailable"; reason: string };

export interface MediaAttachment {
  id: string;
  kind: MediaKind;
  url: string;
  thumbnailUrl: string | null;
  width: number | null;
  height: number | null;
  contentType: string | null;
  sizeBytes: number;
  filename: string | null;
}

export interface MessageBadges {
  hasImage: boolean;
  hasGif: boolean;
}

export interface ChatMessage {
  id: string;
  channelId: string;
  guildId: string | null;
  authorId: string;
  authorName: string;
  authorAvatarUrl: string | null;
  /** Unix ms, parsed from Discord ISO-8601 `timestamp`. */
  timestampMs: number;
  content: string;
  /** Whitespace-collapsed content, truncated to 140 chars with a trailing '…'. */
  singleLine: string;
  media: MediaAttachment[];
  badges: MessageBadges;
  mentionsMe: boolean;
  isDm: boolean;
  isOwn: boolean;
  /** Optimistic local echo awaiting REST/Webhook ack. */
  pending: boolean;
  failed: boolean;
}

export interface MessageToast {
  message: ChatMessage;
  channelName: string | null;
  guildName: string | null;
  /** None while expanded (auto-dismiss paused); Some(received + toastTimeoutMs) collapsed. */
  expiresAtMs: number | null;
  expanded: boolean;
  replyAllowed: boolean;
}

export interface PresenceState {
  status: PresenceStatus;
  source: PresenceSource;
  notificationsSuppressed: boolean;
  updatedAtMs: number;
}

export interface MiniChatView {
  channelId: string | null;
  channelName: string | null;
  guildName: string | null;
  isDm: boolean;
  /** Oldest → newest, at most 4. */
  messages: ChatMessage[];
  unavailable: MiniChatUnavailable | null;
  sendCapability: SendCapability;
  sendRoute: SendRoute | null;
  lastSendError: MessageSendError | null;
  /** Direct global send hotkey (`KeybindAction::DirectSendChat`), if bound. */
  directSendChord: KeyChord | null;
}

/** Where the bot token used for REST sending comes from (never the value). */
export type BotTokenSource = "none" | "config" | "env";

export type MessageSendErrorCode =
  | "emptyContent"
  | "contentTooLong"
  | "notConfigured"
  | "offline"
  | "missingScope"
  | "unauthorized"
  | "rateLimited"
  | "channelNotFound"
  | "discordError"
  | "network";

export interface MessageSendError {
  code: MessageSendErrorCode;
  message: string;
  httpStatus: number | null;
  retryAfterMs: number | null;
}

export type TextInputMode =
  | { target: "none" }
  | { target: "toastReply"; channelId: string; messageId: string }
  | { target: "miniChatReply"; channelId: string };

export function emptyMiniChatView(): MiniChatView {
  return {
    channelId: null,
    channelName: null,
    guildName: null,
    isDm: false,
    messages: [],
    unavailable: { state: "notPinned" },
    sendCapability: "notConfigured",
    sendRoute: null,
    lastSendError: null,
    directSendChord: null,
  };
}

/** Tolerates a pre-Phase-6 backend that omits `directSendChord`. */
export function normalizeMiniChatView(raw: MiniChatView): MiniChatView {
  return {
    ...raw,
    directSendChord: raw.directSendChord ?? null,
  };
}

export function emptyPresenceState(): PresenceState {
  return {
    status: "unknown",
    source: "unknown",
    notificationsSuppressed: false,
    updatedAtMs: 0,
  };
}

export function emptyTextInputMode(): TextInputMode {
  return { target: "none" };
}

// ---------------------------------------------------------------------------
// Command action union (tag `type`, camelCase fields)
// ---------------------------------------------------------------------------

export type CommandAction =
  | { type: "mute" }
  | { type: "deafen" }
  | { type: "toggleScreenShare" }
  | { type: "leaveChannel" }
  | { type: "toggleChannelsExpanded" }
  | { type: "selectChannel"; index: number }
  | { type: "moveChannelSelection"; delta: number }
  | { type: "selectHighlightedChannel"; channelId: string | null }
  | { type: "swapChannelSlot"; delta: number }
  | { type: "hideHighlightedChannel"; channelId: string | null }
  | { type: "toggleHiddenChannelsView" }
  | { type: "restoreHighlightedChannel"; channelId: string | null }
  | { type: "restoreHiddenChannels"; guildId: string | null }
  | { type: "openSettings" }
  | { type: "refreshGuildChannels" }
  | { type: "moveOverlay"; dx: number; dy: number }
  | { type: "expandToast"; messageId: string | null }
  | { type: "dismissToast"; messageId: string | null }
  | { type: "focusMiniChatReply" }
  | { type: "togglePinChannel"; channelId: string | null }
  | { type: "scrollChatUp" }
  | { type: "scrollChatDown" };

// ---------------------------------------------------------------------------
// Snapshots & event payloads
// ---------------------------------------------------------------------------

export type DiscordConnectionState =
  | { state: "disconnected"; message: string }
  | { state: "connecting"; attempt: number }
  | { state: "authorizing" }
  | { state: "connected" };

export interface DiscordChannel {
  id: string;
  name: string;
  guildId: string | null;
}

export interface VoiceParticipant {
  id: string;
  username: string;
  avatarUrl: string | null;
  speaking: boolean;
  streaming: boolean;
}

export interface DiscordVoiceState {
  revision: number;
  connection: DiscordConnectionState;
  muted: boolean;
  deafened: boolean;
  channel: DiscordChannel | null;
  /** Voice channel roster count (includes the local user). */
  voiceMemberCount: number;
  /** Current voice participants; the HUD only displays active speakers. */
  voiceParticipants: VoiceParticipant[];
}

function toRecord(value: unknown): Record<string, unknown> | null {
  return value !== null && typeof value === "object"
    ? (value as Record<string, unknown>)
    : null;
}

function firstString(
  source: Record<string, unknown>,
  keys: ReadonlyArray<string>,
): string | null {
  for (const key of keys) {
    const value = source[key];
    if (typeof value === "string") return value;
  }
  return null;
}

/** Accepts both camelCase (`id`/`username`) and Rust `userId`/`displayName`. */
export function normalizeVoiceParticipant(
  raw: unknown,
): VoiceParticipant | null {
  const source = toRecord(raw);
  if (!source) return null;
  const id = firstString(source, ["id", "userId", "user_id"]);
  if (id === null) return null;
  const username =
    firstString(source, ["username", "displayName", "display_name"]) ?? "";
  const avatarUrl = firstString(source, ["avatarUrl", "avatar_url"]);
  return {
    id,
    username,
    avatarUrl,
    speaking: source.speaking === true,
    streaming: source.streaming === true,
  };
}

/**
 * Normalizes `discord-voice-changed` / snapshot payloads. Phase 6 adds
 * `voiceParticipants` and `voiceMemberCount`; older snapshots carried them at
 * the `OverlaySnapshot` root or used `participants` on the voice state.
 */
export function normalizeDiscordVoiceState(
  raw: DiscordVoiceState,
  fallback?: {
    voiceMemberCount?: unknown;
    voiceParticipants?: unknown;
  },
): DiscordVoiceState {
  const loose = (raw ?? {}) as unknown as Record<string, unknown>;
  const participantsRaw =
    loose.voiceParticipants ??
    loose.participants ??
    fallback?.voiceParticipants;
  const voiceParticipants = Array.isArray(participantsRaw)
    ? participantsRaw
        .map(normalizeVoiceParticipant)
        .filter((item): item is VoiceParticipant => item !== null)
    : [];
  const countRaw = loose.voiceMemberCount ?? fallback?.voiceMemberCount;
  const voiceMemberCount =
    typeof countRaw === "number" && Number.isFinite(countRaw)
      ? Math.max(0, countRaw)
      : voiceParticipants.length;
  return {
    ...raw,
    voiceMemberCount,
    voiceParticipants,
  };
}

export interface CommandModeState {
  active: boolean;
  channelsExpanded: boolean;
  timeoutMs: number;
  expiresAtMs: number | null;
  lastExitReason: CommandModeExitReason | null;
}

export interface OverlaySnapshot {
  revision: number;
  /** Whether the pinned mini-chat card is currently within its visibility window. */
  pinnedChatVisible?: boolean;
  pinnedChatDisplayMode?: PinnedChatDisplayMode;
  pinnedChatAutoHideMs?: number;
  pinnedChatHeightPreset: PinnedChatHeightPreset;
  commandMode: CommandModeState;
  hookStatus: HookStatus;
  accessibility: AccessibilityStatus;
  discord: DiscordVoiceState;
  channels: GuildChannelsView;
  /** Derived alias of `channels.visible`; kept for one release. */
  channelSlots: ChannelSlotsState;
  hudVisible: boolean;
  hotkeyMode: HotkeyMode;
  settingsWindowOpen: boolean;
  toast: MessageToast | null;
  miniChat: MiniChatView;
  presence: PresenceState;
  textInput: TextInputMode;
  /** True when a bot token is configured in config.json or `.env`. */
  hasBotToken: boolean;
}

export interface CommandModeChangedPayload {
  revision: number;
  active: boolean;
  channelsExpanded: boolean;
  reason: CommandModeExitReason | null;
  timeoutMs: number;
  expiresAtMs: number | null;
}

export interface CommandModeActivityPayload {
  revision: number;
  expiresAtMs: number;
  timeoutMs: number;
}

export interface CommandSheetChangedPayload {
  revision: number;
  expanded: boolean;
}

export interface ChannelSlotsChangedPayload {
  revision: number;
  orderMode: ChannelOrderMode;
  selectedIndex: number;
  slots: ChannelSlot[];
}

export interface GuildChannelsChangedPayload {
  revision: number;
  guildId: string | null;
  guildName: string | null;
  source: ChannelListSource;
  selectedIndex: number;
  visible: ChannelSlot[];
  hidden: ChannelSlot[];
  hiddenViewOpen: boolean;
}

export interface CommandActionPayload {
  revision: number;
  action: CommandAction;
}

export interface OverlayStatusPayload {
  revision: number;
  hookStatus: HookStatus;
  accessibility: AccessibilityStatus;
}

export interface HudVisibilityChangedPayload {
  revision: number;
  visible: boolean;
}

export interface MessageToastChangedPayload {
  revision: number;
  toast: MessageToast | null;
}

export interface MiniChatChangedPayload {
  revision: number;
  chat: MiniChatView;
  /** Optional during rollout; backend should include current visibility. */
  pinnedChatVisible?: boolean;
}

export interface PresenceChangedPayload {
  revision: number;
  presence: PresenceState;
}

export interface MessageSendResultPayload {
  revision: number;
  channelId: string;
  nonce: string;
  ok: boolean;
  message: ChatMessage | null;
  error: MessageSendError | null;
}

export interface TextInputChangedPayload {
  revision: number;
  mode: TextInputMode;
  expiresAtMs: number | null;
  /** True when the OS focus grant succeeded; false means the webview may not
   * receive keystrokes (UI shows a "click to focus" hint, click-through off). */
  windowFocused: boolean;
}

export interface SettingsState {
  revision: number;
  hotkeyMode: HotkeyMode;
  keybinds: KeybindMap;
  accessibility: AccessibilityStatus;
  hookStatus: HookStatus;
  discordConnected: boolean;
  lastActiveGuildId: string | null;
  guilds: GuildSettingsSummary[];
  closeSheetOnAction: boolean;
  notificationsEnabled: boolean;
  notifyDms: boolean;
  toastTimeoutMs: number;
  presenceOverride: PresenceOverride;
  pinnedChatChannelId: string | null;
  pinnedChatChannelName: string | null;
  /** False when missingScope / subscribe failed. */
  messageStreamAvailable: boolean;
  sendCapability: SendCapability;
  pinnedChatDisplayMode: PinnedChatDisplayMode;
  /** 2–60 seconds in milliseconds. */
  pinnedChatAutoHideMs: number;
  /** Mini-chat height tier: compact / standard (1.5x) / tall. */
  pinnedChatHeightPreset: PinnedChatHeightPreset;
  /** All cached text and voice guild channels for the mini-chat picker. */
  cachedChannels: CachedChannelOption[];
  /** True when a bot token is configured in config.json or `.env`. */
  hasBotToken: boolean;
  botTokenSource: BotTokenSource;
}

export interface SettingsChangedPayload {
  revision: number;
  state: SettingsState;
}

export interface SettingsWindowChangedPayload {
  revision: number;
  open: boolean;
  focused: boolean;
}

export interface SettingsPatch {
  hotkeyMode?: HotkeyMode;
  keybinds?: KeybindMap;
  closeSheetOnAction?: boolean;
  notificationsEnabled?: boolean;
  notifyDms?: boolean;
  /** Clamped to TOAST_TIMEOUT_MIN_MS..=TOAST_TIMEOUT_MAX_MS by Rust. */
  toastTimeoutMs?: number;
  presenceOverride?: PresenceOverride;
  /** "" clears; validated https://discord.com/api/webhooks/... by Rust. */
  pinnedChatWebhookUrl?: string;
  pinnedChatDisplayMode?: PinnedChatDisplayMode;
  /** 2–60 seconds in milliseconds. */
  pinnedChatAutoHideMs?: number;
  pinnedChatHeightPreset?: PinnedChatHeightPreset;
  /** Absent = keep · "" = clear · non-empty = set. */
  botToken?: string;
}

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------

export const overlayReady = () => invoke<OverlaySnapshot>("overlay_ready");
export const getOverlaySnapshot = () =>
  invoke<OverlaySnapshot>("get_overlay_snapshot");
export const setOverlayInteractive = (interactive: boolean) =>
  invoke<void>("set_overlay_interactive", { interactive });
export const retryKeyboardHook = () =>
  invoke<HookStatus>("retry_keyboard_hook");
export const openAccessibilitySettings = () =>
  invoke<void>("open_accessibility_settings");

export const openSettingsWindow = () => invoke<void>("open_settings_window");
export const closeSettingsWindow = () =>
  invoke<void>("close_settings_window");
export const getSettingsState = () =>
  invoke<SettingsState>("get_settings_state");
export const saveSettings = (patch: SettingsPatch) =>
  invoke<SettingsState>("save_settings", { patch });
export const hideGuildChannel = (guildId: string, channelId: string) =>
  invoke<SettingsState>("hide_guild_channel", { guildId, channelId });
export const restoreGuildChannels = (guildId: string, channelId?: string) =>
  invoke<SettingsState>("restore_guild_channels", {
    guildId,
    channelId: channelId ?? null,
  });
export const reorderGuildChannel = (
  guildId: string,
  channelId: string,
  toIndex: number,
) =>
  invoke<SettingsState>("reorder_guild_channel", {
    guildId,
    channelId,
    toIndex,
  });
export const refreshGuildChannels = () =>
  invoke<void>("refresh_guild_channels");

// Phase 5 commands
export const getMiniChat = () => invoke<MiniChatView>("get_mini_chat");
export const dismissToast = (messageId?: string) =>
  invoke<void>("dismiss_toast", { messageId: messageId ?? null });
export const sendChatMessage = (
  content: string,
  channelId?: string,
  replyTo?: string,
) =>
  invoke<void>("send_chat_message", {
    channelId: channelId ?? null,
    content,
    replyTo: replyTo ?? null,
  });
export const endTextInput = (cancel: boolean) =>
  invoke<void>("end_text_input", { cancel });
export const noteTextInputActivity = () =>
  invoke<void>("note_text_input_activity");
export const setPinnedChatChannel = (channelId: string | null) =>
  invoke<SettingsState>("set_pinned_chat_channel", { channelId });
export const requestReauth = () => invoke<void>("request_reauth");

// ---------------------------------------------------------------------------
// Event subscriptions
// ---------------------------------------------------------------------------

export const onCommandModeChanged = (
  cb: (p: CommandModeChangedPayload) => void,
): Promise<UnlistenFn> =>
  listen<CommandModeChangedPayload>(EVENT_COMMAND_MODE_CHANGED, (e) =>
    cb(e.payload),
  );
export const onCommandModeActivity = (
  cb: (p: CommandModeActivityPayload) => void,
): Promise<UnlistenFn> =>
  listen<CommandModeActivityPayload>(EVENT_COMMAND_MODE_ACTIVITY, (e) =>
    cb(e.payload),
  );
export const onCommandAction = (
  cb: (p: CommandActionPayload) => void,
): Promise<UnlistenFn> =>
  listen<CommandActionPayload>(EVENT_COMMAND_ACTION, (e) => cb(e.payload));
export const onCommandSheetChanged = (
  cb: (p: CommandSheetChangedPayload) => void,
): Promise<UnlistenFn> =>
  listen<CommandSheetChangedPayload>(EVENT_COMMAND_SHEET_CHANGED, (e) =>
    cb(e.payload),
  );
export const onChannelSlotsChanged = (
  cb: (p: ChannelSlotsChangedPayload) => void,
): Promise<UnlistenFn> =>
  listen<ChannelSlotsChangedPayload>(EVENT_CHANNEL_SLOTS_CHANGED, (e) =>
    cb(e.payload),
  );
export const onGuildChannelsChanged = (
  cb: (p: GuildChannelsChangedPayload) => void,
): Promise<UnlistenFn> =>
  listen<GuildChannelsChangedPayload>(EVENT_GUILD_CHANNELS_CHANGED, (e) =>
    cb(e.payload),
  );
export const onSettingsChanged = (
  cb: (p: SettingsChangedPayload) => void,
): Promise<UnlistenFn> =>
  listen<SettingsChangedPayload>(EVENT_SETTINGS_CHANGED, (e) => cb(e.payload));
export const onSettingsWindowChanged = (
  cb: (p: SettingsWindowChangedPayload) => void,
): Promise<UnlistenFn> =>
  listen<SettingsWindowChangedPayload>(
    EVENT_SETTINGS_WINDOW_CHANGED,
    (e) => cb(e.payload),
  );
export const onOverlayStatusChanged = (
  cb: (p: OverlayStatusPayload) => void,
): Promise<UnlistenFn> =>
  listen<OverlayStatusPayload>(EVENT_OVERLAY_STATUS_CHANGED, (e) =>
    cb(e.payload),
  );
export const onDiscordVoiceChanged = (
  cb: (p: DiscordVoiceState) => void,
): Promise<UnlistenFn> =>
  listen<DiscordVoiceState>(EVENT_DISCORD_VOICE_CHANGED, (e) => cb(e.payload));
export const onHudVisibilityChanged = (
  cb: (p: HudVisibilityChangedPayload) => void,
): Promise<UnlistenFn> =>
  listen<HudVisibilityChangedPayload>(EVENT_HUD_VISIBILITY_CHANGED, (e) =>
    cb(e.payload),
  );

// Phase 5 subscriptions
export const onMessageToastChanged = (
  cb: (p: MessageToastChangedPayload) => void,
): Promise<UnlistenFn> =>
  listen<MessageToastChangedPayload>(EVENT_MESSAGE_TOAST_CHANGED, (e) =>
    cb(e.payload),
  );
export const onMiniChatChanged = (
  cb: (p: MiniChatChangedPayload) => void,
): Promise<UnlistenFn> =>
  listen<MiniChatChangedPayload>(EVENT_MINI_CHAT_CHANGED, (e) =>
    cb(e.payload),
  );
export const onPresenceChanged = (
  cb: (p: PresenceChangedPayload) => void,
): Promise<UnlistenFn> =>
  listen<PresenceChangedPayload>(EVENT_PRESENCE_CHANGED, (e) => cb(e.payload));
export const onMessageSendResult = (
  cb: (p: MessageSendResultPayload) => void,
): Promise<UnlistenFn> =>
  listen<MessageSendResultPayload>(EVENT_MESSAGE_SEND_RESULT, (e) =>
    cb(e.payload),
  );
export const onTextInputChanged = (
  cb: (p: TextInputChangedPayload) => void,
): Promise<UnlistenFn> =>
  listen<TextInputChangedPayload>(EVENT_TEXT_INPUT_CHANGED, (e) =>
    cb(e.payload),
  );
