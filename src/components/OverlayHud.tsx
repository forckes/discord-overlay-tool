import type {
  AccessibilityStatus,
  CommandModeState,
  DiscordVoiceState,
  GuildChannelsView,
  HookStatus,
} from "../lib/tauri-bridge";
import { CommandDrawer } from "./CommandDrawer";
import { MicroPill } from "./MicroPill";
import { StatusBanner } from "./StatusBanner";

export interface OverlayHudProps {
  commandMode: CommandModeState;
  channels: GuildChannelsView;
  discord: DiscordVoiceState;
  hudVisible: boolean;
  hookStatus: HookStatus;
  accessibility: AccessibilityStatus;
  progress: number;
}

/**
 * Transparent, click-through overlay root. The Rust side owns window geometry
 * (248x196 compact <-> 248x420 expanded), so the root simply fills the current
 * window (`h-screen w-screen`) top-aligned without clipping: the Micro-Pill is
 * always shown, and the Command Drawer expands beneath it only while Command
 * Mode is active.
 */
export function OverlayHud({
  commandMode,
  channels,
  discord,
  hudVisible,
  hookStatus,
  accessibility,
  progress,
}: OverlayHudProps) {
  if (!hudVisible) return null;

  return (
    <div className="flex h-screen w-screen flex-col items-end gap-1.5 bg-transparent p-1 select-none">
      <StatusBanner hookStatus={hookStatus} accessibility={accessibility} />
      <MicroPill discord={discord} />
      {commandMode.active && (
        <CommandDrawer
          progress={progress}
          channelsExpanded={commandMode.channelsExpanded}
          channels={channels}
          activeChannelId={discord.channel?.id ?? null}
        />
      )}
    </div>
  );
}
