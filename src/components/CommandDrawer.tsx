import { useEffect } from "react";
import { Keyboard, Settings } from "lucide-react";
import {
  openSettingsWindow,
  setOverlayInteractive,
  type GuildChannelsView,
} from "../lib/tauri-bridge";
import { ChannelSlots } from "./ChannelSlots";

const HINTS: ReadonlyArray<{ keys: string; label: string }> = [
  { keys: "M", label: "Mute" },
  { keys: "D", label: "Deafen" },
  { keys: "S", label: "Stream" },
  { keys: "L", label: "Leave" },
  { keys: "C", label: "Channels" },
  { keys: "H", label: "Hide" },
  { keys: "Esc", label: "Close" },
];

export interface CommandDrawerProps {
  progress: number;
  channelsExpanded: boolean;
  channels: GuildChannelsView;
  activeChannelId: string | null;
}

/**
 * Expanded monochrome Command Drawer with the keybind cheat sheet, a silent
 * countdown bar mirroring the Rust 10 s fail-safe timeout, and (when expanded)
 * the voice-channel sheet. Rendered only while Command Mode is active.
 */
export function CommandDrawer({
  progress,
  channelsExpanded,
  channels,
  activeChannelId,
}: CommandDrawerProps) {
  const clamped = Math.min(1, Math.max(0, progress));
  const fillClass = clamped <= 0.2 ? "bg-zinc-400" : "bg-zinc-100";

  // If the drawer unmounts while the settings chip is hovered (opening the
  // settings window exits Command Mode), restore click-through.
  useEffect(() => {
    return () => {
      void setOverlayInteractive(false).catch(() => undefined);
    };
  }, []);

  const enableInteraction = () => {
    void setOverlayInteractive(true).catch(() => undefined);
  };

  const restoreClickThrough = () => {
    void setOverlayInteractive(false).catch(() => undefined);
  };

  const handleOpenSettings = () => {
    void openSettingsWindow().catch(() => undefined);
  };

  return (
    <section
      aria-label="Command Mode keybinds"
      className="hud-dot-grid pointer-events-none w-60 origin-top-right animate-panel-in rounded-md border border-[#27272a] p-1.5 font-mono text-[11px] text-zinc-300 shadow-none"
    >
      <div className="flex items-center gap-1.5">
        <Keyboard size={12} className="shrink-0 text-zinc-500" aria-hidden="true" />
        <span className="text-[10px] uppercase leading-none tracking-widest text-zinc-500">
          COMMAND
        </span>
      </div>

      <ul className="mt-1 flex flex-wrap gap-1">
        {HINTS.map(({ keys, label }) => (
          <li
            key={keys}
            className="inline-flex items-center gap-1 rounded-sm border border-[#27272a] bg-[#09090b]/80 px-1 py-0.5 text-[10px] leading-none"
          >
            <kbd className="text-zinc-100">[{keys}]</kbd>
            <span className="text-zinc-500">{label}</span>
          </li>
        ))}
        <li>
          <button
            type="button"
            onClick={handleOpenSettings}
            onPointerEnter={enableInteraction}
            onPointerLeave={restoreClickThrough}
            title="Open Settings (O or ,)"
            className="pointer-events-auto inline-flex items-center gap-1 rounded-sm border border-[#27272a] bg-[#09090b]/80 px-1 py-0.5 text-[10px] leading-none text-zinc-300 transition-colors hover:border-zinc-500 hover:bg-zinc-800 hover:text-zinc-100"
          >
            <kbd className="text-zinc-100">[O]</kbd>
            <span className="inline-flex items-center gap-0.5 text-zinc-500">
              Settings
              <Settings size={9} className="shrink-0" aria-hidden="true" />
            </span>
          </button>
        </li>
      </ul>

      {channelsExpanded && (
        <div className="animate-sheet-in">
          <ChannelSlots channels={channels} activeChannelId={activeChannelId} />
        </div>
      )}

      <div
        role="progressbar"
        aria-label="Command Mode time remaining"
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={Math.round(clamped * 100)}
        className="mt-1.5 h-1 w-full overflow-hidden rounded-sm bg-zinc-800"
      >
        <div
          className={`h-full rounded-sm transition-[width,background-color] duration-100 ease-linear ${fillClass}`}
          style={{ width: `${clamped * 100}%` }}
        />
      </div>
    </section>
  );
}
