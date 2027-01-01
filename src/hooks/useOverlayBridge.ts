import { useEffect, useRef, useState } from "react";
import type { UnlistenFn } from "@tauri-apps/api/event";
import {
  emptyMiniChatView,
  emptyPresenceState,
  emptyTextInputMode,
  normalizeDiscordVoiceState,
  normalizeMiniChatView,
  onChannelSlotsChanged,
  onCommandAction,
  onCommandModeActivity,
  onCommandModeChanged,
  onCommandSheetChanged,
  onDiscordVoiceChanged,
  onGuildChannelsChanged,
  onHudVisibilityChanged,
  onMessageSendResult,
  onMessageToastChanged,
  onMiniChatChanged,
  onOverlayStatusChanged,
  onPresenceChanged,
  onSettingsChanged,
  onTextInputChanged,
  overlayReady,
  type AccessibilityStatus,
  type ChannelOrderMode,
  type ChannelSlotsChangedPayload,
  type ChannelSlotsState,
  type CommandAction,
  type CommandActionPayload,
  type CommandModeActivityPayload,
  type CommandModeChangedPayload,
  type CommandModeState,
  type CommandSheetChangedPayload,
  type DiscordVoiceState,
  type GuildChannelsChangedPayload,
  type GuildChannelsView,
  type HookStatus,
  type HotkeyMode,
  type HudVisibilityChangedPayload,
  type MessageSendResultPayload,
  type MessageToast,
  type MessageToastChangedPayload,
  type MiniChatChangedPayload,
  type MiniChatView,
  type OverlaySnapshot,
  type OverlayStatusPayload,
  type PresenceChangedPayload,
  type PresenceState,
  type PinnedChatDisplayMode,
  type PinnedChatHeightPreset,
  type SettingsChangedPayload,
  type TextInputChangedPayload,
  type TextInputMode,
  type VoiceParticipant,
} from "../lib/tauri-bridge";

const ACTION_TOAST_MS = 1500;
const SEND_RESULT_TTL_MS = 5000;
const COUNTDOWN_TICK_MS = 100;
const DEFAULT_TIMEOUT_MS = 10_000;
const MAX_VISIBLE_SLOTS = 10;

const EMPTY_CHANNEL_SLOTS: ChannelSlotsState = {
  orderMode: "auto",
  selectedIndex: 0,
  slots: [],
};

const EMPTY_CHANNELS: GuildChannelsView = {
  guildId: null,
  guildName: null,
  source: "recent",
  selectedIndex: 0,
  visible: [],
  hidden: [],
  hiddenViewOpen: false,
};

/**
 * Earlier snapshots always carry `channels`, `hotkeyMode` and
 * `settingsWindowOpen`; Phase 5 adds the toast / mini-chat / presence / text
 * input fields. Everything newer is optional here so the overlay keeps
 * rendering against an older backend during the transition release.
 */
type RawSnapshot = Omit<
  OverlaySnapshot,
  | "channels"
  | "channelSlots"
  | "hotkeyMode"
  | "settingsWindowOpen"
  | "toast"
  | "miniChat"
  | "presence"
  | "textInput"
  | "hasBotToken"
  | "pinnedChatVisible"
  | "pinnedChatDisplayMode"
  | "pinnedChatAutoHideMs"
  | "pinnedChatHeightPreset"
> & {
  channels?: GuildChannelsView;
  channelSlots?: ChannelSlotsState;
  hotkeyMode?: HotkeyMode;
  settingsWindowOpen?: boolean;
  toast?: MessageToast | null;
  miniChat?: MiniChatView;
  presence?: PresenceState;
  textInput?: TextInputMode;
  hasBotToken?: boolean;
  /** Phase 5 snapshot carried the voice roster at the snapshot root. */
  voiceMemberCount?: number;
  voiceParticipants?: VoiceParticipant[];
  pinnedChatVisible?: boolean;
  pinnedChatDisplayMode?: PinnedChatDisplayMode;
  pinnedChatAutoHideMs?: number;
  pinnedChatHeightPreset?: PinnedChatHeightPreset;
};

export interface ChatScrollRequest {
  direction: "up" | "down";
  seq: number;
}

function chatScrollDirection(action: CommandAction): "up" | "down" | null {
  switch (action.type) {
    case "scrollChatUp":
      return "up";
    case "scrollChatDown":
      return "down";
    default:
      return null;
  }
}



function channelsFromSlots(slots: ChannelSlotsState): GuildChannelsView {
  const guildName = slots.slots.find((slot) => slot.guildName)?.guildName ?? null;
  return {
    guildId: null,
    guildName,
    source: "recent",
    selectedIndex: slots.selectedIndex,
    visible: slots.slots.slice(0, MAX_VISIBLE_SLOTS),
    hidden: [],
    hiddenViewOpen: false,
  };
}

function slotsFromChannels(
  channels: GuildChannelsView,
  orderMode: ChannelOrderMode,
): ChannelSlotsState {
  return {
    orderMode,
    selectedIndex: channels.selectedIndex,
    slots: channels.visible,
  };
}

function channelsFromPayload(
  payload: GuildChannelsChangedPayload,
): GuildChannelsView {
  return {
    guildId: payload.guildId,
    guildName: payload.guildName,
    source: payload.source,
    selectedIndex: payload.selectedIndex,
    visible: payload.visible,
    hidden: payload.hidden,
    hiddenViewOpen: payload.hiddenViewOpen,
  };
}

interface OverlayView {
  ready: boolean;
  commandMode: CommandModeState;
  hookStatus: HookStatus;
  accessibility: AccessibilityStatus;
  discord: DiscordVoiceState;
  channels: GuildChannelsView;
  channelSlots: ChannelSlotsState;
  hudVisible: boolean;
  hotkeyMode: HotkeyMode;
  settingsWindowOpen: boolean;
  lastAction: { action: CommandAction; id: number } | null;
  // Phase 5
  toast: MessageToast | null;
  miniChat: MiniChatView;
  presence: PresenceState;
  textInput: TextInputMode;
  textInputExpiresAtMs: number | null;
  textInputWindowFocused: boolean;
  pinnedChatVisible: boolean;
  pinnedChatDisplayMode: PinnedChatDisplayMode;
  pinnedChatAutoHideMs: number;
  /** Phase 7 — mini-chat height tier (compact / standard / tall). */
  pinnedChatHeightPreset: PinnedChatHeightPreset;
  lastSendResult: { payload: MessageSendResultPayload; id: number } | null;
  // Phase 6
  hasBotToken: boolean;
  chatScroll: ChatScrollRequest | null;
}

const INITIAL_VIEW: OverlayView = {
  ready: false,
  commandMode: {
    active: false,
    channelsExpanded: false,
    timeoutMs: DEFAULT_TIMEOUT_MS,
    expiresAtMs: null,
    lastExitReason: null,
  },
  hookStatus: { state: "starting" },
  accessibility: "notRequired",
  discord: {
    revision: 0,
    connection: { state: "disconnected", message: "" },
    muted: false,
    deafened: false,
    channel: null,
    voiceMemberCount: 0,
    voiceParticipants: [],
  },
  channels: EMPTY_CHANNELS,
  channelSlots: EMPTY_CHANNEL_SLOTS,
  hudVisible: false,
  hotkeyMode: "command_sheet",
  settingsWindowOpen: false,
  lastAction: null,
  toast: null,
  miniChat: emptyMiniChatView(),
  presence: emptyPresenceState(),
  textInput: emptyTextInputMode(),
  textInputExpiresAtMs: null,
  textInputWindowFocused: false,
  pinnedChatVisible: true,
  pinnedChatDisplayMode: "always",
  pinnedChatAutoHideMs: 10_000,
  pinnedChatHeightPreset: "standard",
  lastSendResult: null,
  hasBotToken: false,
  chatScroll: null,
};

export interface OverlayBridgeResult {
  ready: boolean;
  commandMode: CommandModeState;
  hookStatus: HookStatus;
  accessibility: AccessibilityStatus;
  discord: DiscordVoiceState;
  channels: GuildChannelsView;
  /** @deprecated Derived alias of `channels.visible`; kept for one release. */
  channelSlots: ChannelSlotsState;
  hudVisible: boolean;
  hotkeyMode: HotkeyMode;
  settingsWindowOpen: boolean;
  lastAction: CommandAction | null;
  remainingMs: number;
  progress: number;
  // Phase 5
  toast: MessageToast | null;
  /** 1 → 0 over the collapsed toast's auto-dismiss window; 0 when expanded. */
  toastProgress: number;
  toastRemainingMs: number;
  miniChat: MiniChatView;
  presence: PresenceState;
  textInput: TextInputMode;
  textInputWindowFocused: boolean;
  textInputExpiresAtMs: number | null;
  pinnedChatVisible: boolean;
  pinnedChatDisplayMode: PinnedChatDisplayMode;
  pinnedChatAutoHideMs: number;
  /** Mini-chat height tier rendered by `PinnedChatCard`. */
  pinnedChatHeightPreset: PinnedChatHeightPreset;
  lastSendResult: MessageSendResultPayload | null;
  /** Phase 6 — bot token presence flag (never the token value). */
  hasBotToken: boolean;
  /** Latest chat scroll request from Command Mode keys or direct hotkeys. */
  chatScroll: ChatScrollRequest | null;
}

/**
 * Single source of truth for the overlay UI: subscribes to every Rust event,
 * asks the backend for the initial snapshot, and derives the Command Mode
 * countdown without ever second-guessing the backend's authoritative exit.
 * One global monotonic revision spans every event and snapshot; anything with
 * `revision <= watermark` is dropped.
 */
export function useOverlayBridge(): OverlayBridgeResult {
  const [view, setView] = useState<OverlayView>(INITIAL_VIEW);
  const [now, setNow] = useState<number>(() => Date.now());
  const lastRevisionRef = useRef<number | null>(null);
  // True until a Phase 4 channel payload arrives; legacy `channel-slots-changed`
  // events keep populating the view only while this holds.
  const legacyChannelsRef = useRef(true);
  // Window start for the collapsed toast's auto-dismiss progress bar. The Rust
  // payload only carries the absolute deadline; we anchor the total duration at
  // the moment the toast (or its refreshed deadline) reaches the webview.
  const toastAnchorRef = useRef<{ key: string; startMs: number } | null>(null);
  const visibilityOptionsRef = useRef({
    mode: INITIAL_VIEW.pinnedChatDisplayMode,
    timeoutMs: INITIAL_VIEW.pinnedChatAutoHideMs,
  });
  visibilityOptionsRef.current = {
    mode: view.pinnedChatDisplayMode,
    timeoutMs: view.pinnedChatAutoHideMs,
  };
  const currentTextInputRef = useRef<TextInputMode>(view.textInput);
  currentTextInputRef.current = view.textInput;

  useEffect(() => {
    let disposed = false;
    let unlisteners: UnlistenFn[] = [];
    let actionSeq = 0;
    let sendResultSeq = 0;
    let pinnedHideTimer: number | null = null;

    const clearPinnedHideTimer = () => {
      if (pinnedHideTimer !== null) {
        window.clearTimeout(pinnedHideTimer);
        pinnedHideTimer = null;
      }
    };

    const schedulePinnedHide = () => {
      clearPinnedHideTimer();
      const { mode, timeoutMs } = visibilityOptionsRef.current;
      if (mode !== "on_activity") return;
      pinnedHideTimer = window.setTimeout(() => {
        pinnedHideTimer = null;
        if (currentTextInputRef.current.target === "miniChatReply") return;
        setView((prev) => ({ ...prev, pinnedChatVisible: false }));
      }, Math.min(60_000, Math.max(2_000, timeoutMs)));
    };

    // Every event payload carries a monotonic revision; drop anything stale.
    const acceptRevision = (revision: number): boolean => {
      const last = lastRevisionRef.current;
      if (last !== null && revision <= last) return false;
      lastRevisionRef.current = revision;
      return true;
    };

    const handleCommandModeChanged = (payload: CommandModeChangedPayload) => {
      if (disposed || !acceptRevision(payload.revision)) return;
      setView((prev) => ({
        ...prev,
        commandMode: {
          active: payload.active,
          // `channelsExpanded` is authoritative: false on every exit path.
          // `reason: "join"` only closes the drawer because `active === false`;
          // with closeSheetOnAction off the sheet stays open.
          channelsExpanded: payload.channelsExpanded,
          timeoutMs: payload.timeoutMs,
          expiresAtMs: payload.expiresAtMs,
          lastExitReason: payload.reason,
        },
      }));
    };

    const handleCommandModeActivity = (payload: CommandModeActivityPayload) => {
      if (disposed || !acceptRevision(payload.revision)) return;
      setView((prev) => ({
        ...prev,
        commandMode: {
          ...prev.commandMode,
          expiresAtMs: payload.expiresAtMs,
          timeoutMs: payload.timeoutMs,
        },
      }));
    };

    const handleCommandSheetChanged = (payload: CommandSheetChangedPayload) => {
      if (disposed || !acceptRevision(payload.revision)) return;
      setView((prev) => ({
        ...prev,
        commandMode: {
          ...prev.commandMode,
          channelsExpanded: payload.expanded,
        },
      }));
    };

    const handleChannelSlotsChanged = (payload: ChannelSlotsChangedPayload) => {
      if (disposed || !acceptRevision(payload.revision)) return;
      const channelSlots: ChannelSlotsState = {
        orderMode: payload.orderMode,
        selectedIndex: payload.selectedIndex,
        slots: payload.slots,
      };
      setView((prev) => {
        const next: OverlayView = { ...prev, channelSlots };
        if (legacyChannelsRef.current) {
          next.channels = channelsFromSlots(channelSlots);
        }
        return next;
      });
    };

    const handleGuildChannelsChanged = (
      payload: GuildChannelsChangedPayload,
    ) => {
      if (disposed || !acceptRevision(payload.revision)) return;
      legacyChannelsRef.current = false;
      const channels = channelsFromPayload(payload);
      setView((prev) => ({
        ...prev,
        channels,
        channelSlots: slotsFromChannels(channels, prev.channelSlots.orderMode),
      }));
    };

    const handleCommandAction = (payload: CommandActionPayload) => {
      if (disposed || !acceptRevision(payload.revision)) return;
      actionSeq += 1;
      const entry = { action: payload.action, id: actionSeq };
      const scrollDirection = chatScrollDirection(payload.action);
      const chatScroll: ChatScrollRequest | null = scrollDirection
        ? { direction: scrollDirection, seq: actionSeq }
        : null;
      if (payload.action.type === "focusMiniChatReply") {
        setView((prev) => ({
          ...prev,
          lastAction: entry,
          pinnedChatVisible: true,
          ...(chatScroll ? { chatScroll } : {}),
        }));
        schedulePinnedHide();
      } else {
        setView((prev) => ({
          ...prev,
          lastAction: entry,
          ...(chatScroll ? { chatScroll } : {}),
        }));
      }
    };

    const handleOverlayStatus = (payload: OverlayStatusPayload) => {
      if (disposed || !acceptRevision(payload.revision)) return;
      setView((prev) => ({
        ...prev,
        hookStatus: payload.hookStatus,
        accessibility: payload.accessibility,
      }));
    };

    const handleDiscordVoiceChanged = (payload: DiscordVoiceState) => {
      if (disposed || !acceptRevision(payload.revision)) return;
      const discord = normalizeDiscordVoiceState(payload);
      setView((prev) => ({ ...prev, discord }));
    };

    const handleHudVisibilityChanged = (payload: HudVisibilityChangedPayload) => {
      if (disposed || !acceptRevision(payload.revision)) return;
      setView((prev) => ({ ...prev, hudVisible: payload.visible }));
    };

    // --- Phase 5 handlers ---------------------------------------------------

    const handleMessageToastChanged = (payload: MessageToastChangedPayload) => {
      if (disposed || !acceptRevision(payload.revision)) return;
      setView((prev) => ({ ...prev, toast: payload.toast }));
    };

    const handleMiniChatChanged = (payload: MiniChatChangedPayload) => {
      if (disposed || !acceptRevision(payload.revision)) return;
      const explicitVisibility = payload.pinnedChatVisible;
      const chat = normalizeMiniChatView(payload.chat);
      setView((prev) => ({
        ...prev,
        miniChat: chat,
        pinnedChatVisible:
          explicitVisibility ??
          (visibilityOptionsRef.current.mode === "on_activity"
            ? true
            : prev.pinnedChatVisible),
      }));
      if (explicitVisibility === false) clearPinnedHideTimer();
      else if (
        explicitVisibility === true ||
        visibilityOptionsRef.current.mode === "on_activity"
      ) {
        schedulePinnedHide();
      }
    };

    const handlePresenceChanged = (payload: PresenceChangedPayload) => {
      if (disposed || !acceptRevision(payload.revision)) return;
      setView((prev) => ({ ...prev, presence: payload.presence }));
    };

    const handleSettingsChanged = (payload: SettingsChangedPayload) => {
      if (disposed || !acceptRevision(payload.revision)) return;
      const mode = payload.state.pinnedChatDisplayMode ?? "always";
      const timeoutMs = payload.state.pinnedChatAutoHideMs ?? 10_000;
      visibilityOptionsRef.current = { mode, timeoutMs };
      const heightPreset = payload.state.pinnedChatHeightPreset ?? "standard";
      setView((prev) => ({
        ...prev,
        pinnedChatDisplayMode: mode,
        pinnedChatAutoHideMs: timeoutMs,
        pinnedChatHeightPreset: heightPreset,
        pinnedChatVisible:
          mode === "always" ? true : prev.pinnedChatVisible,
        hasBotToken: payload.state.hasBotToken ?? prev.hasBotToken,
      }));
      if (mode === "always") clearPinnedHideTimer();
      else schedulePinnedHide();
    };

    const handleMessageSendResult = (payload: MessageSendResultPayload) => {
      if (disposed || !acceptRevision(payload.revision)) return;
      sendResultSeq += 1;
      const entry = { payload, id: sendResultSeq };
      setView((prev) => ({ ...prev, lastSendResult: entry }));
    };

    const handleTextInputChanged = (payload: TextInputChangedPayload) => {
      if (disposed || !acceptRevision(payload.revision)) return;
      const miniChatInput = payload.mode.target === "miniChatReply";
      setView((prev) => ({
        ...prev,
        textInput: payload.mode,
        textInputExpiresAtMs: payload.expiresAtMs,
        textInputWindowFocused: payload.windowFocused,
        pinnedChatVisible: miniChatInput ? true : prev.pinnedChatVisible,
      }));
      if (miniChatInput) {
        clearPinnedHideTimer();
      } else if (visibilityOptionsRef.current.mode === "on_activity") {
        schedulePinnedHide();
      }
    };

    const track = (registration: Promise<UnlistenFn>): Promise<void> =>
      registration
        .then((unlisten) => {
          if (disposed) unlisten();
          else unlisteners.push(unlisten);
        })
        .catch(() => {
          // Event bridge unavailable (e.g. plain browser preview).
        });

    const setup = async () => {
      // Register all listeners before requesting the snapshot so no event is missed.
      await Promise.all([
        track(onCommandModeChanged(handleCommandModeChanged)),
        track(onCommandModeActivity(handleCommandModeActivity)),
        track(onCommandSheetChanged(handleCommandSheetChanged)),
        track(onChannelSlotsChanged(handleChannelSlotsChanged)),
        track(onGuildChannelsChanged(handleGuildChannelsChanged)),
        track(onCommandAction(handleCommandAction)),
        track(onOverlayStatusChanged(handleOverlayStatus)),
        track(onDiscordVoiceChanged(handleDiscordVoiceChanged)),
        track(onHudVisibilityChanged(handleHudVisibilityChanged)),
        track(onMessageToastChanged(handleMessageToastChanged)),
        track(onMiniChatChanged(handleMiniChatChanged)),
        track(onPresenceChanged(handlePresenceChanged)),
        track(onSettingsChanged(handleSettingsChanged)),
        track(onMessageSendResult(handleMessageSendResult)),
        track(onTextInputChanged(handleTextInputChanged)),
      ]);
      if (disposed) return;

      try {
        const snapshot = await overlayReady();
        if (disposed) return;
        // Events drop when revision <= last; the snapshot accepts equal revision
        // (an event may be emitted while the snapshot is being built) and only
        // advances the watermark when strictly newer.
        const last = lastRevisionRef.current;
        if (last !== null && snapshot.revision < last) return;
        if (last === null || snapshot.revision > last) {
          lastRevisionRef.current = snapshot.revision;
        }

        const raw: RawSnapshot = snapshot;
        const channels =
          raw.channels ??
          channelsFromSlots(raw.channelSlots ?? EMPTY_CHANNEL_SLOTS);
        if (raw.channels !== undefined) legacyChannelsRef.current = false;
        const channelSlots =
          raw.channelSlots ?? slotsFromChannels(channels, "auto");
        const discord = normalizeDiscordVoiceState(snapshot.discord, {
          voiceMemberCount: raw.voiceMemberCount,
          voiceParticipants: raw.voiceParticipants,
        });
        const miniChat = raw.miniChat
          ? normalizeMiniChatView(raw.miniChat)
          : emptyMiniChatView();

        setView((prev) => ({
          ...prev,
          ready: true,
          commandMode: snapshot.commandMode,
          hookStatus: snapshot.hookStatus,
          accessibility: snapshot.accessibility,
          discord,
          channels,
          channelSlots,
          hudVisible: snapshot.hudVisible,
          hotkeyMode: raw.hotkeyMode ?? "command_sheet",
          settingsWindowOpen: raw.settingsWindowOpen ?? false,
          toast: raw.toast ?? null,
          miniChat,
          presence: raw.presence ?? emptyPresenceState(),
          textInput: raw.textInput ?? emptyTextInputMode(),
          textInputExpiresAtMs: null,
          textInputWindowFocused: false,
          hasBotToken: raw.hasBotToken ?? false,
          pinnedChatVisible: raw.pinnedChatVisible ?? true,
          pinnedChatDisplayMode:
            raw.pinnedChatDisplayMode ?? prev.pinnedChatDisplayMode,
          pinnedChatAutoHideMs:
            raw.pinnedChatAutoHideMs ?? prev.pinnedChatAutoHideMs,
          pinnedChatHeightPreset:
            raw.pinnedChatHeightPreset ?? prev.pinnedChatHeightPreset,
        }));
        visibilityOptionsRef.current = {
          mode: raw.pinnedChatDisplayMode ?? visibilityOptionsRef.current.mode,
          timeoutMs:
            raw.pinnedChatAutoHideMs ?? visibilityOptionsRef.current.timeoutMs,
        };
        if (
          (raw.pinnedChatDisplayMode ?? visibilityOptionsRef.current.mode) ===
          "on_activity"
        ) {
          schedulePinnedHide();
        }
      } catch {
        // Backend not available (e.g. `npm run dev` in a browser): stay idle.
      }
    };

    void setup();

    return () => {
      disposed = true;
      clearPinnedHideTimer();
      for (const unlisten of unlisteners) unlisten();
      unlisteners = [];
    };
  }, []);

  // Clear the transient "last action" chip after ~1.5 s.
  useEffect(() => {
    const current = view.lastAction;
    if (!current) return;
    const timer = window.setTimeout(() => {
      setView((prev) => (prev.lastAction === current ? { ...prev, lastAction: null } : prev));
    }, ACTION_TOAST_MS);
    return () => window.clearTimeout(timer);
  }, [view.lastAction]);

  // Clear the transient send-result error after a few seconds.
  useEffect(() => {
    const current = view.lastSendResult;
    if (!current) return;
    const timer = window.setTimeout(() => {
      setView((prev) =>
        prev.lastSendResult === current ? { ...prev, lastSendResult: null } : prev,
      );
    }, SEND_RESULT_TTL_MS);
    return () => window.clearTimeout(timer);
  }, [view.lastSendResult]);

  // Drive the countdown while Command Mode is active, or while a collapsed
  // toast's auto-dismiss deadline is ticking. Rust remains authoritative for
  // both expiries; this only renders remaining time.
  const { active, expiresAtMs, timeoutMs } = view.commandMode;
  const toastExpiresAtMs = view.toast?.expiresAtMs ?? null;

  useEffect(() => {
    if (!active && toastExpiresAtMs === null) return;
    setNow(Date.now());
    const interval = window.setInterval(() => setNow(Date.now()), COUNTDOWN_TICK_MS);
    return () => window.clearInterval(interval);
  }, [active, expiresAtMs, toastExpiresAtMs]);

  const toastKey =
    view.toast && view.toast.expiresAtMs !== null
      ? `${view.toast.message.id}:${view.toast.expiresAtMs}`
      : null;

  useEffect(() => {
    if (toastKey === null) {
      toastAnchorRef.current = null;
      return;
    }
    if (toastAnchorRef.current?.key !== toastKey) {
      toastAnchorRef.current = { key: toastKey, startMs: Date.now() };
    }
  }, [toastKey]);

  const currentMs = active || toastExpiresAtMs !== null
    ? Math.max(now, Date.now())
    : now;
  const remainingMs =
    active && expiresAtMs !== null ? Math.max(0, expiresAtMs - currentMs) : 0;
  const progress =
    active && timeoutMs > 0 ? Math.min(1, Math.max(0, remainingMs / timeoutMs)) : 0;

  const toast = view.toast;
  let toastRemainingMs = 0;
  let toastProgress = 0;
  if (toast && toast.expiresAtMs !== null) {
    const deadline = toast.expiresAtMs;
    toastRemainingMs = Math.max(0, deadline - currentMs);
    const anchor =
      toastAnchorRef.current?.key === toastKey
        ? toastAnchorRef.current.startMs
        : Math.min(Date.now(), deadline);
    const total = Math.max(1, deadline - anchor);
    toastProgress = Math.min(1, Math.max(0, (deadline - currentMs) / total));
  }

  return {
    ready: view.ready,
    commandMode: view.commandMode,
    hookStatus: view.hookStatus,
    accessibility: view.accessibility,
    discord: view.discord,
    channels: view.channels,
    channelSlots: view.channelSlots,
    hudVisible: view.hudVisible,
    hotkeyMode: view.hotkeyMode,
    settingsWindowOpen: view.settingsWindowOpen,
    lastAction: view.lastAction?.action ?? null,
    remainingMs,
    progress,
    toast,
    toastProgress,
    toastRemainingMs,
    miniChat: view.miniChat,
    presence: view.presence,
    textInput: view.textInput,
    textInputWindowFocused: view.textInputWindowFocused,
    textInputExpiresAtMs: view.textInputExpiresAtMs,
    pinnedChatVisible:
      view.pinnedChatDisplayMode === "always" ||
      view.pinnedChatVisible ||
      view.textInput.target === "miniChatReply",
    pinnedChatDisplayMode: view.pinnedChatDisplayMode,
    pinnedChatAutoHideMs: view.pinnedChatAutoHideMs,
    pinnedChatHeightPreset: view.pinnedChatHeightPreset,
    lastSendResult: view.lastSendResult?.payload ?? null,
    hasBotToken: view.hasBotToken,
    chatScroll: view.chatScroll,
  };
}
