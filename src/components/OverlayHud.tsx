import type { CommandAction, CommandModeState, HookStatus } from "../lib/tauri-bridge";
import { CommandModePanel } from "./CommandModePanel";
import { StatusBanner } from "./StatusBanner";
import { HeadphonesIcon, MicIcon } from "./icons";

export interface OverlayHudProps {
  commandMode: CommandModeState;
  hookStatus: HookStatus;
  remainingMs: number;
  progress: number;
  lastAction: CommandAction | null;
}

function hookDotClass(status: HookStatus): string {
  switch (status.state) {
    case "running":
      return "bg-emerald-400";
    case "starting":
      return "bg-amber-400 animate-pulse";
    case "permissionDenied":
      return "bg-amber-400";
    case "failed":
      return "bg-red-400";
  }
}

function describeAction(action: CommandAction): string {
  switch (action.type) {
    case "mute":
      return "Mute";
    case "deafen":
      return "Deafen";
    case "toggleScreenShare":
      return "Screen share";
    case "selectChannel":
      return `Channel ${action.index}`;
  }
}

/**
 * Transparent, click-through overlay root anchored to the top-right corner.
 * Phase 1 shows no Discord voice data: only hook state, the Alt+Z hint, and
 * the Command Mode cheat sheet while active.
 */
export function OverlayHud({
  commandMode,
  hookStatus,
  remainingMs,
  progress,
  lastAction,
}: OverlayHudProps) {
  const active = commandMode.active;

  return (
    <div className="flex h-screen w-screen flex-col items-end gap-1.5 overflow-hidden bg-transparent p-3 select-none">
      <StatusBanner hookStatus={hookStatus} />

      <section
        aria-label="Overlay status"
        className={`pointer-events-none w-[272px] rounded-xl border bg-zinc-950/85 px-2.5 py-1.5 text-zinc-100 shadow-lg shadow-black/50 backdrop-blur-md transition-colors duration-200 ${
          active ? "border-indigo-400/40" : "border-white/10"
        }`}
      >
        <div className="flex items-center gap-1.5">
          <span
            aria-hidden="true"
            className={`h-1.5 w-1.5 rounded-full ${hookDotClass(hookStatus)}`}
          />
          <span className="text-[10px] font-semibold uppercase tracking-[0.18em] text-zinc-200">
            Discord
          </span>
          <span className="ml-auto inline-flex items-center gap-1 text-[10px] text-zinc-500">
            <kbd className="rounded border border-white/15 bg-white/10 px-1 py-px font-mono text-[9px] font-semibold leading-none text-zinc-200">
              Alt
            </kbd>
            <span aria-hidden="true">+</span>
            <kbd className="rounded border border-white/15 bg-white/10 px-1 py-px font-mono text-[9px] font-semibold leading-none text-zinc-200">
              Z
            </kbd>
            <span className="ml-0.5">Command Mode</span>
          </span>
        </div>

        <div className="mt-1 flex min-h-[18px] items-center gap-1.5 text-[11px]">
          {lastAction ? (
            <span className="inline-flex animate-panel-in items-center gap-1.5">
              <span className="rounded bg-indigo-500/25 px-1.5 py-px text-[10px] font-semibold uppercase tracking-wide text-indigo-100">
                {describeAction(lastAction)}
              </span>
              <span className="text-zinc-500">sent</span>
            </span>
          ) : (
            <>
              <MicIcon className="h-3.5 w-3.5 text-zinc-500" />
              <HeadphonesIcon className="h-3.5 w-3.5 text-zinc-500" />
              <span className="text-zinc-500">Voice status not available yet</span>
            </>
          )}
        </div>
      </section>

      {active && <CommandModePanel remainingMs={remainingMs} progress={progress} />}
    </div>
  );
}
