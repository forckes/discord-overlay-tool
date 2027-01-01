import type { ReactNode } from "react";
import { HeadphoneOff, Headphones, Loader2, Mic, MicOff, WifiOff } from "lucide-react";
import type { DiscordVoiceState } from "../lib/tauri-bridge";

export interface MicroPillProps {
  discord: DiscordVoiceState;
}

/**
 * Ultra-compact 240x36 monochrome status pill: live mic/deafen icons plus the
 * current Discord voice channel (or connection state).
 */
export function MicroPill({ discord }: MicroPillProps) {
  const { connection, muted, deafened, channel } = discord;

  let label: ReactNode;
  if (connection.state === "connected") {
    label = channel ? (
      <span className="min-w-0 flex-1 truncate" title={channel.name}>
        #{channel.name}
      </span>
    ) : (
      <span className="min-w-0 flex-1 truncate text-zinc-500">No channel</span>
    );
  } else if (connection.state === "authorizing") {
    label = (
      <span className="min-w-0 flex-1 truncate text-zinc-300">Authorize in Discord</span>
    );
  } else if (connection.state === "connecting") {
    label = (
      <span className="flex min-w-0 flex-1 items-center gap-1.5 text-zinc-300">
        <Loader2 size={12} className="shrink-0 animate-spin" aria-hidden="true" />
        <span className="truncate">Connecting…</span>
      </span>
    );
  } else {
    label = (
      <span
        className="flex min-w-0 flex-1 items-center gap-1.5 text-zinc-500"
        title={connection.message}
      >
        <WifiOff size={12} className="shrink-0" aria-hidden="true" />
        <span className="truncate">Discord offline</span>
      </span>
    );
  }

  return (
    <div
      aria-label="Discord voice status"
      className="pointer-events-none flex h-9 w-60 shrink-0 items-center gap-2 rounded-md border border-[#27272a] bg-[#09090b] px-2.5 font-mono text-[11px] text-zinc-100"
    >
      {muted ? (
        <MicOff size={14} className="shrink-0 text-zinc-100" aria-hidden="true" />
      ) : (
        <Mic size={14} className="shrink-0 text-zinc-400" aria-hidden="true" />
      )}
      {deafened ? (
        <HeadphoneOff size={14} className="shrink-0 text-zinc-100" aria-hidden="true" />
      ) : (
        <Headphones size={14} className="shrink-0 text-zinc-400" aria-hidden="true" />
      )}
      {label}
    </div>
  );
}
