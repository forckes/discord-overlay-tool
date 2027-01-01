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
  | "directChannel0";

export interface KeyChord {
  modifiers: KeybindModifier[];
  /** Canonical KeyId token, e.g. "Space", "KeyC", "Comma", "Digit1", "F10". */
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
  | { type: "moveOverlay"; dx: number; dy: number };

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

export interface DiscordVoiceState {
  revision: number;
  connection: DiscordConnectionState;
  muted: boolean;
  deafened: boolean;
  channel: DiscordChannel | null;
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

export interface SettingsState {
  revision: number;
  hotkeyMode: HotkeyMode;
  keybinds: KeybindMap;
  accessibility: AccessibilityStatus;
  hookStatus: HookStatus;
  discordConnected: boolean;
  lastActiveGuildId: string | null;
  guilds: GuildSettingsSummary[];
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
