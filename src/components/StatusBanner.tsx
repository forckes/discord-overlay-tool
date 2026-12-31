import type { HookStatus } from "../lib/tauri-bridge";

export interface StatusBannerProps {
  hookStatus: HookStatus;
}

/**
 * Informational only: surfaces keyboard hook problems without ever making the
 * overlay interactive (the window stays click-through).
 */
export function StatusBanner({ hookStatus }: StatusBannerProps) {
  if (hookStatus.state === "permissionDenied") {
    return (
      <div
        role="status"
        className="pointer-events-none w-[272px] rounded-xl border border-amber-400/30 bg-amber-950/85 px-2.5 py-1.5 text-[10px] leading-tight text-amber-100 shadow-lg shadow-black/50 backdrop-blur-md"
      >
        <span className="font-semibold">Keyboard hook blocked.</span> Grant Accessibility
        in System Settings → Privacy &amp; Security → Accessibility. Retrying
        automatically…
      </div>
    );
  }

  if (hookStatus.state === "failed") {
    return (
      <div
        role="status"
        className="pointer-events-none w-[272px] rounded-xl border border-red-400/30 bg-red-950/85 px-2.5 py-1.5 text-[10px] leading-tight text-red-100 shadow-lg shadow-black/50 backdrop-blur-md"
      >
        <span className="font-semibold">Keyboard hook failed.</span>{" "}
        <span className="break-words text-red-200/90">{hookStatus.message}</span>
      </div>
    );
  }

  return null;
}
