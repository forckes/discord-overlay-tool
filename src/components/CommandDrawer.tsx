import { Keyboard } from "lucide-react";

const HINTS: ReadonlyArray<{ keys: string; label: string }> = [
  { keys: "M", label: "Mute" },
  { keys: "D", label: "Deaf" },
  { keys: "S", label: "Share" },
  { keys: "1-0", label: "Channels" },
  { keys: "Arrows", label: "Move" },
  { keys: "H", label: "Hide" },
  { keys: "Esc", label: "Close" },
];

export interface CommandDrawerProps {
  remainingMs: number;
  progress: number;
}

/**
 * Expanded monochrome Command Drawer with the keybind cheat sheet and a
 * countdown bar mirroring the Rust 10 s fail-safe timeout. Rendered only while
 * Command Mode is active.
 */
export function CommandDrawer({ remainingMs, progress }: CommandDrawerProps) {
  const clamped = Math.min(1, Math.max(0, progress));
  const seconds = (Math.max(0, remainingMs) / 1000).toFixed(1);
  const fillClass = clamped <= 0.2 ? "bg-zinc-400" : "bg-zinc-100";

  return (
    <section
      aria-label="Command Mode keybinds"
      className="hud-dot-grid pointer-events-none w-60 origin-top-right animate-panel-in rounded-md border border-[#27272a] p-2 font-mono text-[11px] text-zinc-300 shadow-none"
    >
      <div className="flex items-center gap-1.5">
        <Keyboard size={12} className="shrink-0 text-zinc-500" aria-hidden="true" />
        <span className="uppercase tracking-widest text-zinc-500">COMMAND</span>
        <span className="ml-auto tabular-nums text-zinc-300">{seconds}s</span>
      </div>

      <ul className="mt-1.5 flex flex-wrap gap-1">
        {HINTS.map(({ keys, label }) => (
          <li
            key={keys}
            className="inline-flex items-center gap-1 rounded-sm border border-[#27272a] bg-[#09090b]/80 px-1.5 py-0.5 text-[10px] leading-none"
          >
            <kbd className="text-zinc-100">[{keys}]</kbd>
            <span className="text-zinc-500">{label}</span>
          </li>
        ))}
      </ul>

      <div
        role="progressbar"
        aria-label="Command Mode time remaining"
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={Math.round(clamped * 100)}
        className="mt-2 h-1 w-full overflow-hidden rounded-sm bg-zinc-800"
      >
        <div
          className={`h-full rounded-sm transition-[width,background-color] duration-100 ease-linear ${fillClass}`}
          style={{ width: `${clamped * 100}%` }}
        />
      </div>
    </section>
  );
}
