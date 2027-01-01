import { useCallback, useEffect, useRef, useState } from "react";
import type { UnlistenFn } from "@tauri-apps/api/event";
import {
  getOverlaySnapshot,
  getSettingsState,
  hideGuildChannel,
  onGuildChannelsChanged,
  onSettingsChanged,
  openAccessibilitySettings,
  refreshGuildChannels,
  reorderGuildChannel,
  restoreGuildChannels,
  retryKeyboardHook,
  saveSettings,
  type GuildChannelsChangedPayload,
  type GuildChannelsView,
  type SettingsChangedPayload,
  type SettingsPatch,
  type SettingsState,
} from "../lib/tauri-bridge";

interface SettingsViewState {
  ready: boolean;
  settings: SettingsState | null;
  channels: GuildChannelsView | null;
}

const INITIAL_STATE: SettingsViewState = {
  ready: false,
  settings: null,
  channels: null,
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

function applyPatch(state: SettingsState, patch: SettingsPatch): SettingsState {
  return {
    ...state,
    hotkeyMode: patch.hotkeyMode ?? state.hotkeyMode,
    keybinds: patch.keybinds ?? state.keybinds,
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
    setState((prev) => ({ ...prev, ready: true, settings: next }));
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
      setState((prev) => ({ ...prev, ready: true, settings: payload.state }));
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
      ]);
      if (disposed) return;

      try {
        const settings = await getSettingsState();
        if (disposed) return;
        if (acceptSnapshotRevision(settings.revision)) {
          setState((prev) => ({ ...prev, ready: true, settings }));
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
        const raw: { channels?: GuildChannelsView } = snapshot;
        if (
          raw.channels !== undefined &&
          acceptSnapshotRevision(snapshot.revision)
        ) {
          setState((prev) => ({ ...prev, channels: raw.channels ?? null }));
        }
      } catch {
        // Channel manager stays empty when the overlay snapshot is unavailable.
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
    error,
    clearError,
    save,
    hideChannel,
    restoreChannels,
    reorderChannel,
    refreshChannels,
    retryHook,
    openAccessibility,
  };
}
