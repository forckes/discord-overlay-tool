import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export const EVENT_COMMAND_MODE_CHANGED = "command-mode-changed" as const;
export const EVENT_COMMAND_MODE_ACTIVITY = "command-mode-activity" as const;
export const EVENT_COMMAND_ACTION = "command-action" as const;
export const EVENT_OVERLAY_STATUS_CHANGED = "overlay-status-changed" as const;

export type CommandModeExitReason =
  | "escape"
  | "toggle"
  | "timeout"
  | "shutdown"
  | "hookDisabled";

export type AccessibilityStatus = "notRequired" | "granted" | "denied";

export type HookStatus =
  | { state: "starting" }
  | { state: "running" }
  | { state: "permissionDenied" }
  | { state: "failed"; message: string };

export type CommandAction =
  | { type: "mute" }
  | { type: "deafen" }
  | { type: "toggleScreenShare" }
  | { type: "selectChannel"; index: number };

export interface CommandModeState {
  active: boolean;
  timeoutMs: number;
  expiresAtMs: number | null;
  lastExitReason: CommandModeExitReason | null;
}

export interface OverlaySnapshot {
  revision: number;
  commandMode: CommandModeState;
  hookStatus: HookStatus;
  accessibility: AccessibilityStatus;
}

export interface CommandModeChangedPayload {
  revision: number;
  active: boolean;
  reason: CommandModeExitReason | null;
  timeoutMs: number;
  expiresAtMs: number | null;
}

export interface CommandModeActivityPayload {
  revision: number;
  expiresAtMs: number;
  timeoutMs: number;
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

// Commands
export const overlayReady = () => invoke<OverlaySnapshot>("overlay_ready");
export const getOverlaySnapshot = () => invoke<OverlaySnapshot>("get_overlay_snapshot");
export const setOverlayInteractive = (interactive: boolean) =>
  invoke<void>("set_overlay_interactive", { interactive });
export const retryKeyboardHook = () => invoke<HookStatus>("retry_keyboard_hook");
export const openAccessibilitySettings = () =>
  invoke<void>("open_accessibility_settings");

// Events
export const onCommandModeChanged = (cb: (p: CommandModeChangedPayload) => void): Promise<UnlistenFn> =>
  listen<CommandModeChangedPayload>(EVENT_COMMAND_MODE_CHANGED, (e) => cb(e.payload));
export const onCommandModeActivity = (cb: (p: CommandModeActivityPayload) => void): Promise<UnlistenFn> =>
  listen<CommandModeActivityPayload>(EVENT_COMMAND_MODE_ACTIVITY, (e) => cb(e.payload));
export const onCommandAction = (cb: (p: CommandActionPayload) => void): Promise<UnlistenFn> =>
  listen<CommandActionPayload>(EVENT_COMMAND_ACTION, (e) => cb(e.payload));
export const onOverlayStatusChanged = (cb: (p: OverlayStatusPayload) => void): Promise<UnlistenFn> =>
  listen<OverlayStatusPayload>(EVENT_OVERLAY_STATUS_CHANGED, (e) => cb(e.payload));
