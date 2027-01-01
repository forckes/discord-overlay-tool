import { useEffect } from "react";
import {
  openAccessibilitySettings,
  retryKeyboardHook,
  setOverlayInteractive,
  type AccessibilityStatus,
  type HookStatus,
} from "../lib/tauri-bridge";

export interface StatusBannerProps {
  hookStatus: HookStatus;
  accessibility: AccessibilityStatus;
}

const BUTTON_CLASS =
  "rounded-sm border border-[#27272a] bg-zinc-900 px-1.5 py-0.5 font-mono text-[10px] leading-none text-zinc-200 transition-colors hover:border-zinc-600 hover:bg-zinc-800 hover:text-zinc-100";

/**
 * Informational only: surfaces keyboard hook problems without making the
 * overlay permanently interactive. Cursor events are enabled while the pointer
 * is over the banner and restored to click-through as soon as it leaves.
 */
export function StatusBanner({ hookStatus, accessibility }: StatusBannerProps) {
  // If the banner unmounts while hovered (hook recovers), restore click-through.
  useEffect(() => {
    return () => {
      void setOverlayInteractive(false).catch(() => undefined);
    };
  }, []);

  if (hookStatus.state !== "permissionDenied" && hookStatus.state !== "failed") {
    return null;
  }

  const enableInteraction = () => {
    void setOverlayInteractive(true).catch(() => undefined);
  };

  const restoreClickThrough = () => {
    void setOverlayInteractive(false).catch(() => undefined);
  };

  const handleRetry = () => {
    void retryKeyboardHook().catch(() => undefined);
  };

  const handleOpenSettings = () => {
    void openAccessibilitySettings().catch(() => undefined);
  };

  const canOpenSettings =
    hookStatus.state === "permissionDenied" && accessibility === "denied";

  return (
    <div
      role="status"
      onPointerEnter={enableInteraction}
      onPointerLeave={restoreClickThrough}
      className="pointer-events-auto w-60 rounded-md border border-[#27272a] bg-[#09090b] px-2 py-1.5 font-mono text-[10px] leading-tight text-zinc-300 shadow-none"
    >
      {hookStatus.state === "permissionDenied" ? (
        <p>
          <span className="font-semibold text-zinc-100">Keyboard hook blocked.</span> Grant
          Accessibility in System Settings → Privacy &amp; Security → Accessibility. Retrying
          automatically…
        </p>
      ) : (
        <p>
          <span className="font-semibold text-zinc-100">Keyboard hook failed.</span>{" "}
          <span className="break-words text-zinc-400">{hookStatus.message}</span>
        </p>
      )}

      <div className="mt-1.5 flex flex-wrap gap-1">
        <button type="button" onClick={handleRetry} className={BUTTON_CLASS}>
          Retry
        </button>
        {canOpenSettings && (
          <button type="button" onClick={handleOpenSettings} className={BUTTON_CLASS}>
            Open Settings
          </button>
        )}
      </div>
    </div>
  );
}
