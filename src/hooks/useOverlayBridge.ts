import { useEffect, useRef, useState } from "react";
import type { UnlistenFn } from "@tauri-apps/api/event";
import {
  onCommandAction,
  onCommandModeActivity,
  onCommandModeChanged,
  onDiscordVoiceChanged,
  onHudVisibilityChanged,
  onOverlayStatusChanged,
  overlayReady,
  type AccessibilityStatus,
  type CommandAction,
  type CommandActionPayload,
  type CommandModeActivityPayload,
  type CommandModeChangedPayload,
  type CommandModeState,
  type DiscordVoiceState,
  type HookStatus,
  type HudVisibilityChangedPayload,
  type OverlayStatusPayload,
} from "../lib/tauri-bridge";

const ACTION_TOAST_MS = 1500;
const COUNTDOWN_TICK_MS = 100;
const DEFAULT_TIMEOUT_MS = 10_000;

interface OverlayView {
  ready: boolean;
  commandMode: CommandModeState;
  hookStatus: HookStatus;
  accessibility: AccessibilityStatus;
  discord: DiscordVoiceState;
  hudVisible: boolean;
  lastAction: { action: CommandAction; id: number } | null;
}

const INITIAL_VIEW: OverlayView = {
  ready: false,
  commandMode: {
    active: false,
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
  hudVisible: false,
  lastAction: null,
};

export interface OverlayBridgeResult {
  ready: boolean;
  commandMode: CommandModeState;
  hookStatus: HookStatus;
  accessibility: AccessibilityStatus;
  discord: DiscordVoiceState;
  hudVisible: boolean;
  lastAction: CommandAction | null;
  remainingMs: number;
  progress: number;
}

/**
 * Single source of truth for the overlay UI: subscribes to every Rust event,
 * asks the backend for the initial snapshot, and derives the Command Mode
 * countdown without ever second-guessing the backend's authoritative exit.
 */
export function useOverlayBridge(): OverlayBridgeResult {
  const [view, setView] = useState<OverlayView>(INITIAL_VIEW);
  const [now, setNow] = useState<number>(() => Date.now());
  const lastRevisionRef = useRef<number | null>(null);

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
        },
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
        setView((prev) => ({
          ...prev,
          ready: true,
          commandMode: snapshot.commandMode,
          hookStatus: snapshot.hookStatus,
          accessibility: snapshot.accessibility,
          discord: snapshot.discord,
          hudVisible: snapshot.hudVisible,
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
    hudVisible: view.hudVisible,
    lastAction: view.lastAction?.action ?? null,
    remainingMs,
    progress,
  };
}
