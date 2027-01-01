import { useEffect, useRef, useState } from "react";
import type { UnlistenFn } from "@tauri-apps/api/event";
import {
  onChannelSlotsChanged,
  onCommandAction,
  onCommandModeActivity,
  onCommandModeChanged,
  onCommandSheetChanged,
  onDiscordVoiceChanged,
  onGuildChannelsChanged,
  onHudVisibilityChanged,
  onOverlayStatusChanged,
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
  type OverlaySnapshot,
  type OverlayStatusPayload,
} from "../lib/tauri-bridge";

const ACTION_TOAST_MS = 1500;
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
 * Phase 4 snapshots always carry `channels`, `hotkeyMode` and
 * `settingsWindowOpen`. The fields are optional here so the overlay keeps
 * rendering against a Phase 3 backend during the transition release.
 */
type RawSnapshot = Omit<
  OverlaySnapshot,
  "channels" | "channelSlots" | "hotkeyMode" | "settingsWindowOpen"
> & {
  channels?: GuildChannelsView;
  channelSlots?: ChannelSlotsState;
  hotkeyMode?: HotkeyMode;
  settingsWindowOpen?: boolean;
};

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
  },
  channels: EMPTY_CHANNELS,
  channelSlots: EMPTY_CHANNEL_SLOTS,
  hudVisible: false,
  hotkeyMode: "command_sheet",
  settingsWindowOpen: false,
  lastAction: null,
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

  useEffect(() => {
    let disposed = false;
    let unlisteners: UnlistenFn[] = [];
    let actionSeq = 0;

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
      setView((prev) => ({ ...prev, lastAction: entry }));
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
      setView((prev) => ({ ...prev, discord: payload }));
    };

    const handleHudVisibilityChanged = (payload: HudVisibilityChangedPayload) => {
      if (disposed || !acceptRevision(payload.revision)) return;
      setView((prev) => ({ ...prev, hudVisible: payload.visible }));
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

        setView((prev) => ({
          ...prev,
          ready: true,
          commandMode: snapshot.commandMode,
          hookStatus: snapshot.hookStatus,
          accessibility: snapshot.accessibility,
          discord: snapshot.discord,
          channels,
          channelSlots,
          hudVisible: snapshot.hudVisible,
          hotkeyMode: raw.hotkeyMode ?? "command_sheet",
          settingsWindowOpen: raw.settingsWindowOpen ?? false,
        }));
      } catch {
        // Backend not available (e.g. `npm run dev` in a browser): stay idle.
      }
    };

    void setup();

    return () => {
      disposed = true;
      for (const unlisten of unlisteners) unlisten();
      unlisteners = [];
    };
  }, []);

  // Clear the transient "last action" toast after ~1.5 s.
  useEffect(() => {
    const current = view.lastAction;
    if (!current) return;
    const timer = window.setTimeout(() => {
      setView((prev) => (prev.lastAction === current ? { ...prev, lastAction: null } : prev));
    }, ACTION_TOAST_MS);
    return () => window.clearTimeout(timer);
  }, [view.lastAction]);

  // Drive the countdown while Command Mode is active. Rust remains authoritative
  // for the exit itself; this only renders remaining time.
  const { active, expiresAtMs, timeoutMs } = view.commandMode;

  useEffect(() => {
    if (!active) return;
    setNow(Date.now());
    const interval = window.setInterval(() => setNow(Date.now()), COUNTDOWN_TICK_MS);
    return () => window.clearInterval(interval);
  }, [active, expiresAtMs]);

  const currentMs = active ? Math.max(now, Date.now()) : now;
  const remainingMs = active && expiresAtMs !== null ? Math.max(0, expiresAtMs - currentMs) : 0;
  const progress =
    active && timeoutMs > 0 ? Math.min(1, Math.max(0, remainingMs / timeoutMs)) : 0;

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
  };
}
