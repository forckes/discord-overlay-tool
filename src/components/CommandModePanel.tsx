const KEYBINDS: ReadonlyArray<{ keys: string; label: string }> = [
  { keys: "M", label: "Mute" },
  { keys: "D", label: "Deafen" },
  { keys: "S", label: "Share" },
  { keys: "1-5", label: "Channels" },
  { keys: "Esc", label: "Exit" },
];

export interface CommandModePanelProps {
  remainingMs: number;
  progress: number;
}

/**
 * Compact Command Mode cheat sheet with a countdown bar mirroring the Rust
 * 10 s fail-safe timeout. Rendered only while Command Mode is active.
 */
export function CommandModePanel({ remainingMs, progress }: CommandModePanelProps) {
  const clamped = Math.min(1, Math.max(0, progress));
  const urgent = clamped <= 0.2;
  const warning = clamped <= 0.45;
  const barColor = urgent ? "bg-red-400" : warning ? "bg-amber-400" : "bg-indigo-400";
  const textColor = urgent
    ? "text-red-300"
    : warning
      ? "text-amber-300"
      : "text-zinc-300";
  const seconds = (Math.max(0, remainingMs) / 1000).toFixed(1);

  return (
    <section
      aria-label="Command Mode keybinds"
      className="pointer-events-none w-[272px] origin-top-right animate-panel-in rounded-xl border border-indigo-400/35 bg-zinc-950/90 p-2.5 text-zinc-100 shadow-lg shadow-black/50 backdrop-blur-md"
    >
      <div className="flex items-center gap-1.5">
        <span aria-hidden="true" className="relative flex h-1.5 w-1.5">
          <span className="absolute inline-flex h-full w-full animate-ping rounded-full bg-indigo-400 opacity-70" />
          <span className="relative inline-flex h-1.5 w-1.5 rounded-full bg-indigo-300" />
        </span>
        <span className="text-[10px] font-semibold uppercase tracking-[0.18em] text-indigo-200">
          Command Mode
        </span>
        <span
          className={`ml-auto font-mono text-[11px] font-semibold tabular-nums ${textColor}`}
        >
          {seconds}s
        </span>
      </div>

      <ul className="mt-1.5 flex flex-wrap gap-1">
        {KEYBINDS.map(({ keys, label }) => (
          <li
            key={keys}
            className="inline-flex items-center gap-1 rounded-md border border-white/10 bg-white/[0.04] px-1.5 py-0.5"
          >
            <kbd className="font-mono text-[10px] font-bold leading-none text-indigo-200">
              [{keys}]
            </kbd>
            <span className="text-[10px] leading-none text-zinc-300">{label}</span>
          </li>
        ))}
      </ul>

      <div
        role="progressbar"
        aria-label="Command Mode time remaining"
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={Math.round(clamped * 100)}
        className="mt-2 h-1 w-full overflow-hidden rounded-full bg-white/10"
      >
        <div
          className={`h-full rounded-full transition-[width,background-color] duration-100 ease-linear ${barColor}`}
          style={{ width: `${clamped * 100}%` }}
        />
      </div>
    </section>
  );
}
