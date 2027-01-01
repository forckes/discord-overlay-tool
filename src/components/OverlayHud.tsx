import type {
  AccessibilityStatus,
  CommandModeState,
  DiscordVoiceState,
  HookStatus,
} from "../lib/tauri-bridge";
import { CommandDrawer } from "./CommandDrawer";
import { MicroPill } from "./MicroPill";
import { StatusBanner } from "./StatusBanner";

export interface OverlayHudProps {
  commandMode: CommandModeState;
  discord: DiscordVoiceState;
  hudVisible: boolean;
  hookStatus: HookStatus;
  accessibility: AccessibilityStatus;
  remainingMs: number;
  progress: number;
}

/**
 * Transparent, click-through overlay root for the fixed 248x196 window.
 * Content is top-aligned and 240px wide: the Micro-Pill is always shown, and
 * the Command Drawer expands beneath it only while Command Mode is active.
 */
export function OverlayHud({
  commandMode,
  discord,
  hudVisible,
  hookStatus,
  accessibility,
  remainingMs,
  progress,
}: OverlayHudProps) {
  if (!hudVisible) return null;

  return (
    <div className="flex h-screen w-screen flex-col items-end gap-1.5 overflow-hidden bg-transparent p-1 select-none">
      <StatusBanner hookStatus={hookStatus} accessibility={accessibility} />
      <MicroPill discord={discord} />
      {commandMode.active && <CommandDrawer remainingMs={remainingMs} progress={progress} />}
    </div>
  );
}
