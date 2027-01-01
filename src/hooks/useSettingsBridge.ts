import { useCallback, useEffect, useRef, useState } from "react";
import type { UnlistenFn } from "@tauri-apps/api/event";
import {
  getMiniChat,
  getOverlaySnapshot,
  getSettingsState,
  hideGuildChannel,
  normalizeMiniChatView,
  onGuildChannelsChanged,
  onMiniChatChanged,
  onPresenceChanged,
  onSettingsChanged,
  openAccessibilitySettings,
  refreshGuildChannels,
  reorderGuildChannel,
  requestReauth as requestReauthCommand,
  restoreGuildChannels,
  retryKeyboardHook,
  saveSettings,
  setPinnedChatChannel,
  TOAST_TIMEOUT_MAX_MS,
  TOAST_TIMEOUT_MIN_MS,
  type GuildChannelsChangedPayload,
  type GuildChannelsView,
  type MiniChatChangedPayload,
  type MiniChatView,
  type PresenceChangedPayload,
  type PresenceState,
  type SettingsChangedPayload,
  type SettingsPatch,
  type SettingsState,
} from "../lib/tauri-bridge";

interface SettingsViewState {
  ready: boolean;
  settings: SettingsState | null;
  channels: GuildChannelsView | null;
  presence: PresenceState | null;
  miniChat: MiniChatView | null;
}

const INITIAL_STATE: SettingsViewState = {
  ready: false,
  settings: null,
  channels: null,
  presence: null,
  miniChat: null,
};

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

/** Tolerates an older backend that omits the Phase 6 settings fields. */
function normalizeSettingsState(state: SettingsState): SettingsState {
  return {
    ...state,
    hasBotToken: state.hasBotToken ?? false,
    botTokenSource: state.botTokenSource ?? "none",
    pinnedChatHeightPreset: state.pinnedChatHeightPreset ?? "standard",
  };
}

function applyPatch(state: SettingsState, patch: SettingsPatch): SettingsState {
  return {
    ...state,
    hotkeyMode: patch.hotkeyMode ?? state.hotkeyMode,
    keybinds: patch.keybinds ?? state.keybinds,
    closeSheetOnAction: patch.closeSheetOnAction ?? state.closeSheetOnAction,
    notificationsEnabled:
      patch.notificationsEnabled ?? state.notificationsEnabled,
    notifyDms: patch.notifyDms ?? state.notifyDms,
    toastTimeoutMs:
      patch.toastTimeoutMs !== undefined
        ? Math.min(
            TOAST_TIMEOUT_MAX_MS,
            Math.max(TOAST_TIMEOUT_MIN_MS, patch.toastTimeoutMs),
          )
        : state.toastTimeoutMs,
    presenceOverride: patch.presenceOverride ?? state.presenceOverride,
    pinnedChatDisplayMode:
      patch.pinnedChatDisplayMode ?? state.pinnedChatDisplayMode,
    pinnedChatAutoHideMs:
      patch.pinnedChatAutoHideMs !== undefined
        ? Math.min(60_000, Math.max(2_000, patch.pinnedChatAutoHideMs))
        : state.pinnedChatAutoHideMs,
    pinnedChatHeightPreset:
      patch.pinnedChatHeightPreset ?? state.pinnedChatHeightPreset ?? "standard",
  };
}

function formatError(error: unknown): string {
  if (typeof error === "string") return error.trim() || "Request failed";
  if (error instanceof Error) return error.message.trim() || "Request failed";
  return "Request failed";
}

export interface SettingsBridgeResult {
  ready: boolean;
  settings: SettingsState | null;
  channels: GuildChannelsView | null;
  /** Live presence for the Notifications section. */
  presence: PresenceState | null;
  /** Pinned mini-chat view (for `lastSendError` / capability display). */
  miniChat: MiniChatView | null;
  error: string | null;
  clearError: () => void;
  save: (patch: SettingsPatch) => Promise<boolean>;
  hideChannel: (guildId: string, channelId: string) => Promise<boolean>;
  restoreChannels: (guildId: string, channelId?: string) => Promise<boolean>;
  reorderChannel: (
    guildId: string,
    channelId: string,
    toIndex: number,
  ) => Promise<boolean>;
  refreshChannels: () => Promise<boolean>;
  setPinnedChannel: (channelId: string | null) => Promise<boolean>;
  reauth: () => Promise<boolean>;
  retryHook: () => Promise<void>;
  openAccessibility: () => Promise<void>;
}

/**
 * State bridge for the `settings` window. Mirrors `useOverlayBridge`'s
 * revision-watermark semantics: every event carries the global monotonic
 * revision and anything with `revision <= watermark` is dropped. `save` is
 * optimistic and rolled back when Rust rejects the patch (e.g. a keybind
 * conflict), surfacing the returned `Err` string inline.
 */
export function useSettingsBridge(): SettingsBridgeResult {
  const [state, setState] = useState<SettingsViewState>(INITIAL_STATE);
  const [error, setError] = useState<string | null>(null);
  const lastRevisionRef = useRef<number | null>(null);
  const viewRef = useRef(state);
  viewRef.current = state;

  const clearError = useCallback(() => setError(null), []);

  /** Applies an authoritative `SettingsState` returned by a command. */
  const applyCommandState = useCallback((next: SettingsState) => {
    const last = lastRevisionRef.current;
    if (last !== null && next.revision < last) return;
    if (last === null || next.revision > last) {
      lastRevisionRef.current = next.revision;
    }
    setState((prev) => ({
      ...prev,
      ready: true,
      settings: normalizeSettingsState(next),
    }));
  }, []);

  useEffect(() => {
    let disposed = false;
    let unlisteners: UnlistenFn[] = [];

    const acceptEventRevision = (revision: number): boolean => {
      const last = lastRevisionRef.current;
      if (last !== null && revision <= last) return false;
      lastRevisionRef.current = revision;
      return true;
    };
    const acceptSnapshotRevision = (revision: number): boolean => {
      const last = lastRevisionRef.current;
      if (last !== null && revision < last) return false;
      if (last === null || revision > last) {
        lastRevisionRef.current = revision;
      }
      return true;
    };

    const handleSettingsChanged = (payload: SettingsChangedPayload) => {
      if (disposed || !acceptEventRevision(payload.revision)) return;
      setState((prev) => ({
        ...prev,
        ready: true,
        settings: normalizeSettingsState(payload.state),
      }));
    };

    const handleGuildChannelsChanged = (
      payload: GuildChannelsChangedPayload,
    ) => {
      if (disposed || !acceptEventRevision(payload.revision)) return;
      setState((prev) => ({
        ...prev,
        channels: channelsFromPayload(payload),
      }));
    };

    const handlePresenceChanged = (payload: PresenceChangedPayload) => {
      if (disposed || !acceptEventRevision(payload.revision)) return;
      setState((prev) => ({ ...prev, presence: payload.presence }));
    };

    const handleMiniChatChanged = (payload: MiniChatChangedPayload) => {
      if (disposed || !acceptEventRevision(payload.revision)) return;
      setState((prev) => ({ ...prev, miniChat: normalizeMiniChatView(payload.chat) }));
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
      await Promise.all([
        track(onSettingsChanged(handleSettingsChanged)),
        track(onGuildChannelsChanged(handleGuildChannelsChanged)),
        track(onPresenceChanged(handlePresenceChanged)),
        track(onMiniChatChanged(handleMiniChatChanged)),
      ]);
      if (disposed) return;

      try {
        const settings = await getSettingsState();
        if (disposed) return;
        if (acceptSnapshotRevision(settings.revision)) {
          setState((prev) => ({
            ...prev,
            ready: true,
            settings: normalizeSettingsState(settings),
          }));
        } else {
          setState((prev) => ({ ...prev, ready: true }));
        }
      } catch {
        if (!disposed) setState((prev) => ({ ...prev, ready: true }));
      }

      try {
        const snapshot = await getOverlaySnapshot();
        if (disposed) return;
        // `get_overlay_snapshot` never touches window state, so it is safe to
        // call from the settings window to read the active guild's channels.
        const raw: {
          channels?: GuildChannelsView;
          presence?: PresenceState;
          miniChat?: MiniChatView;
        } = snapshot;
        if (
          (raw.channels !== undefined ||
            raw.presence !== undefined ||
            raw.miniChat !== undefined) &&
          acceptSnapshotRevision(snapshot.revision)
        ) {
          setState((prev) => ({
            ...prev,
            channels: raw.channels ?? prev.channels,
            presence: raw.presence ?? prev.presence,
            miniChat: raw.miniChat
              ? normalizeMiniChatView(raw.miniChat)
              : prev.miniChat,
          }));
        }
      } catch {
        // Channel manager stays empty when the overlay snapshot is unavailable.
      }

      try {
        const chat = await getMiniChat();
        if (disposed) return;
        setState((prev) => ({
          ...prev,
          miniChat: prev.miniChat ?? normalizeMiniChatView(chat),
        }));
      } catch {
        // Older backend (Phase 4) — the pinned-chat section degrades gracefully.
      }
    };

    void setup();

    return () => {
      disposed = true;
      for (const unlisten of unlisteners) unlisten();
      unlisteners = [];
    };
  }, []);

  const save = useCallback(
    async (patch: SettingsPatch): Promise<boolean> => {
      setError(null);
      const previous = viewRef.current.settings;
      if (previous) {
        setState((prev) =>
          prev.settings
            ? { ...prev, settings: applyPatch(prev.settings, patch) }
            : prev,
        );
      }
      try {
        const next = await saveSettings(patch);
        applyCommandState(next);
        return true;
      } catch (err) {
        if (previous) {
          setState((prev) => ({ ...prev, settings: previous }));
        }
        setError(formatError(err));
        return false;
      }
    },
    [applyCommandState],
  );

  const runChannelCommand = useCallback(
    async (command: () => Promise<SettingsState>): Promise<boolean> => {
      setError(null);
      try {
        const next = await command();
        applyCommandState(next);
        return true;
      } catch (err) {
        setError(formatError(err));
        return false;
      }
    },
    [applyCommandState],
  );

  const hideChannel = useCallback(
    (guildId: string, channelId: string) =>
      runChannelCommand(() => hideGuildChannel(guildId, channelId)),
    [runChannelCommand],
  );

  const restoreChannels = useCallback(
    (guildId: string, channelId?: string) =>
      runChannelCommand(() => restoreGuildChannels(guildId, channelId)),
    [runChannelCommand],
  );

  const reorderChannel = useCallback(
    (guildId: string, channelId: string, toIndex: number) =>
      runChannelCommand(() =>
        reorderGuildChannel(guildId, channelId, toIndex),
      ),
    [runChannelCommand],
  );

  const setPinnedChannel = useCallback(
    (channelId: string | null) =>
      runChannelCommand(() => setPinnedChatChannel(channelId)),
    [runChannelCommand],
  );

  const refreshChannels = useCallback(async (): Promise<boolean> => {
    setError(null);
    try {
      await refreshGuildChannels();
      return true;
    } catch (err) {
      setError(formatError(err));
      return false;
    }
  }, []);

  const reauth = useCallback(async (): Promise<boolean> => {
    setError(null);
    try {
      await requestReauthCommand();
      return true;
    } catch (err) {
      setError(formatError(err));
      return false;
    }
  }, []);

  const retryHook = useCallback(async (): Promise<void> => {
    setError(null);
    try {
      const hookStatus = await retryKeyboardHook();
      setState((prev) =>
        prev.settings
          ? { ...prev, settings: { ...prev.settings, hookStatus } }
          : prev,
      );
    } catch (err) {
      setError(formatError(err));
    }
  }, []);

  const openAccessibility = useCallback(async (): Promise<void> => {
    setError(null);
    try {
      await openAccessibilitySettings();
    } catch (err) {
      setError(formatError(err));
    }
  }, []);

  return {
    ready: state.ready,
    settings: state.settings,
    channels: state.channels,
    presence: state.presence,
    miniChat: state.miniChat,
    error,
    clearError,
    save,
    hideChannel,
    restoreChannels,
    reorderChannel,
    refreshChannels,
    setPinnedChannel,
    reauth,
    retryHook,
    openAccessibility,
  };
}
