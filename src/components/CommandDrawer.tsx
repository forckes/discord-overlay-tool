import { useEffect, useRef } from "react";
import { Keyboard, Settings } from "lucide-react";
import {
  openSettingsWindow,
  setOverlayInteractive,
  type CommandAction,
  type GuildChannelsView,
  type MessageToast,
  type MiniChatView,
} from "../lib/tauri-bridge";
import { ChannelSlots } from "./ChannelSlots";

interface Hint {
  keys: string;
  label: string;
}

const BASE_HINTS: ReadonlyArray<Hint> = [
  { keys: "M", label: "Mute" },
  { keys: "D", label: "Deafen" },
  { keys: "S", label: "Stream" },
  { keys: "L", label: "Leave" },
  { keys: "C", label: "Channels" },
  { keys: "H", label: "Hide" },
  { keys: "Esc", label: "Close" },
];

function buildHints({
  channelsExpanded,
  hiddenViewOpen,
  toast,
  miniChat,
}: {
  channelsExpanded: boolean;
  hiddenViewOpen: boolean;
  toast: MessageToast | null;
  miniChat: MiniChatView;
}): Hint[] {
  const hints: Hint[] = [...BASE_HINTS];
  if (channelsExpanded) {
    hints.push({ keys: "Enter", label: hiddenViewOpen ? "Restore" : "Join" });
    hints.push({ keys: "P", label: "Pin" });
  }
  if (miniChat.channelId !== null) {
    hints.push({ keys: "T", label: "Send" });
    hints.push({ keys: "PgUp", label: "Scroll ↑" });
    hints.push({ keys: "PgDn", label: "Scroll ↓" });
  }
  if (toast !== null) {
    hints.push({ keys: "E", label: toast.expanded ? "Reply" : "Expand" });
    hints.push({ keys: "X", label: "Dismiss" });
  }
  return hints;
}

/**
 * Human-readable transcript for the transient `command-action` chip. Tolerates
 * `channelId: null` (e.g. Enter pressed with no highlighted channel) instead of
 * throwing.
 */
function describeAction(action: CommandAction): string | null {
  switch (action.type) {
    case "mute":
      return "Toggled mute";
    case "deafen":
      return "Toggled deafen";
    case "toggleScreenShare":
      return "Toggled screen share";
    case "leaveChannel":
      return "Left voice channel";
    case "toggleChannelsExpanded":
      return null;
    case "selectChannel":
      return `Selected channel slot ${action.index === 9 ? 0 : action.index + 1}`;
    case "moveChannelSelection":
      return null;
    case "selectHighlightedChannel":
      return action.channelId !== null
        ? "Joining highlighted channel"
        : "Join: no channel highlighted";
    case "swapChannelSlot":
      return null;
    case "hideHighlightedChannel":
      return action.channelId !== null
        ? "Hid highlighted channel"
        : "Hide: no channel highlighted";
    case "toggleHiddenChannelsView":
      return null;
    case "restoreHighlightedChannel":
      return action.channelId !== null
        ? "Restored highlighted channel"
        : "Restore: no channel highlighted";
    case "restoreHiddenChannels":
      return action.guildId !== null ? "Restoring hidden channels" : null;
    case "openSettings":
      return "Opening settings";
    case "refreshGuildChannels":
      return "Refreshing channels";
    case "moveOverlay":
      return null;
    case "expandToast":
      return "Expanding notification";
    case "dismissToast":
      return "Dismissed notification";
    case "focusMiniChatReply":
      return "Replying in pinned chat";
    case "togglePinChannel":
      return action.channelId !== null ? "Toggled pinned channel" : null;
    case "scrollChatUp":
      return "Scrolling chat up";
    case "scrollChatDown":
      return "Scrolling chat down";
  }
}

export interface CommandDrawerProps {
  progress: number;
  channelsExpanded: boolean;
  channels: GuildChannelsView;
  activeChannelId: string | null;
  toast: MessageToast | null;
  miniChat: MiniChatView;
  lastAction: CommandAction | null;
}

/**
 * Expanded monochrome Command Drawer with the keybind cheat sheet, a silent
 * countdown bar mirroring the Rust 10 s fail-safe timeout, and (when expanded)
 * the voice-channel sheet. Rendered only while Command Mode is active.
 *
 * Phase 5 hint rows are contextual: `Enter join` / `P pin` only while the
 * channel sheet is open, `T chat` only when a channel is pinned, and
 * `E expand` / `X dismiss` only while a notification toast is visible.
 */
export function CommandDrawer({
  progress,
  channelsExpanded,
  channels,
  activeChannelId,
  toast,
  miniChat,
  lastAction,
}: CommandDrawerProps) {
  const clamped = Math.min(1, Math.max(0, progress));
  const fillClass = clamped <= 0.2 ? "bg-zinc-400" : "bg-zinc-100";
  const interactiveRef = useRef(false);

  // If the drawer unmounts while the settings chip is hovered (entering text
  // input mode or opening the settings window exits Command Mode), restore
  // click-through — but only if this component enabled interaction itself, so
  // we never clobber the Text Input Mode's cursor handling.
  useEffect(() => {
    return () => {
      if (interactiveRef.current) {
        interactiveRef.current = false;
        void setOverlayInteractive(false).catch(() => undefined);
      }
    };
  }, []);

  const enableInteraction = () => {
    interactiveRef.current = true;
    void setOverlayInteractive(true).catch(() => undefined);
  };

  const restoreClickThrough = () => {
    if (!interactiveRef.current) return;
    interactiveRef.current = false;
    void setOverlayInteractive(false).catch(() => undefined);
  };

  const handleOpenSettings = () => {
    void openSettingsWindow().catch(() => undefined);
  };

  const hints = buildHints({
    channelsExpanded,
    hiddenViewOpen: channels.hiddenViewOpen,
    toast,
    miniChat,
  });
  const actionText = lastAction ? describeAction(lastAction) : null;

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
        {hints.map(({ keys, label }) => (
          <li
            key={`${keys}-${label}`}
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

      {actionText !== null && (
        <p
          aria-live="polite"
          className="mt-1 truncate text-[9px] leading-none text-zinc-400"
        >
          {actionText}
        </p>
      )}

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
