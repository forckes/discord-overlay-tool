import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { CornerDownLeft } from "lucide-react";
import {
  endTextInput,
  noteTextInputActivity,
  sendChatMessage,
} from "../lib/tauri-bridge";

const ACTIVITY_THROTTLE_MS = 1000;
const BLUR_GRACE_MS = 1500;

export interface ReplyInputProps {
  /** Target channel id (toast reply or pinned mini-chat). */
  channelId: string;
  /** Message id being replied to (toast replies only). */
  replyTo?: string | null;
  placeholder?: string;
  /** True when the OS focus grant succeeded (`text-input-changed.windowFocused`). */
  windowFocused: boolean;
  /** Marks the input invalid (authoritative error is rendered by the parent). */
  invalid?: boolean;
  /** Validation / send error from `send_chat_message` (kept open for retry). */
  onError?: (message: string | null) => void;
  className?: string;
}

function formatError(error: unknown): string {
  if (typeof error === "string") return error.trim() || "Send failed";
  if (error instanceof Error) return error.message.trim() || "Send failed";
  return "Send failed";
}

/**
 * Inline reply input for Text Input Mode. The Rust `text_input` controller owns
 * click-through and OS focus; this component only implements the keyboard
 * contract: `Enter` (no Shift) sends then ends text input, `Shift+Enter` is
 * ignored (single-line), `Escape` cancels, typing throttles activity pings to
 * ≤ 1/s, and a 1.5 s blur grace cancels only when the window lost OS focus.
 */
export function ReplyInput({
  channelId,
  replyTo = null,
  placeholder = "Send message...",
  windowFocused,
  invalid = false,
  onError,
  className = "",
}: ReplyInputProps) {
  const [value, setValue] = useState("");
  const [sending, setSending] = useState(false);
  const inputRef = useRef<HTMLInputElement>(null);
  const mountedRef = useRef(true);
  const lastActivityRef = useRef(0);
  const blurTimerRef = useRef<number | null>(null);
  const onErrorRef = useRef(onError);
  onErrorRef.current = onError;

  useEffect(() => {
    mountedRef.current = true;
    inputRef.current?.focus();
    return () => {
      mountedRef.current = false;
      if (blurTimerRef.current !== null) {
        window.clearTimeout(blurTimerRef.current);
        blurTimerRef.current = null;
      }
    };
  }, []);

  // Re-attempt focus whenever the OS grant reports success (or is retried).
  useEffect(() => {
    if (windowFocused) inputRef.current?.focus();
  }, [windowFocused]);

  const clearBlurTimer = () => {
    if (blurTimerRef.current !== null) {
      window.clearTimeout(blurTimerRef.current);
      blurTimerRef.current = null;
    }
  };

  const noteActivity = () => {
    const t = Date.now();
    if (t - lastActivityRef.current < ACTIVITY_THROTTLE_MS) return;
    lastActivityRef.current = t;
    void noteTextInputActivity().catch(() => undefined);
  };

  const submit = async () => {
    if (sending) return;
    const content = value.trim();
    if (!content) return;
    setSending(true);
    onErrorRef.current?.(null);
    try {
      await sendChatMessage(content, channelId, replyTo ?? undefined);
      if (!mountedRef.current) return;
      setValue("");
      await endTextInput(false).catch(() => undefined);
    } catch (err) {
      if (!mountedRef.current) return;
      onErrorRef.current?.(formatError(err));
    } finally {
      if (mountedRef.current) setSending(false);
    }
  };

  const handleKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    event.stopPropagation();
    if (event.key === "Escape") {
      event.preventDefault();
      void endTextInput(true).catch(() => undefined);
      return;
    }
    if (event.key === "Enter") {
      // Single-line reply: never insert a newline (Shift+Enter is ignored).
      event.preventDefault();
      if (event.shiftKey) return;
      void submit();
    }
  };

  const handleBlur = () => {
    clearBlurTimer();
    blurTimerRef.current = window.setTimeout(() => {
      blurTimerRef.current = null;
      if (!mountedRef.current) return;
      // Only cancel when the window itself lost OS focus; clicking elsewhere
      // inside the overlay keeps the input alive.
      if (typeof document !== "undefined" && !document.hasFocus()) {
        void endTextInput(true).catch(() => undefined);
      }
    }, BLUR_GRACE_MS);
  };

  return (
    <div className={`pointer-events-auto flex min-w-0 items-center gap-1 ${className}`}>
      <input
        ref={inputRef}
        type="text"
        value={value}
        disabled={sending}
        onChange={(event) => {
          setValue(event.target.value);
          if (invalid) onErrorRef.current?.(null);
          noteActivity();
        }}
        onKeyDown={handleKeyDown}
        onFocus={clearBlurTimer}
        onBlur={handleBlur}
        placeholder={windowFocused ? placeholder : "Click to focus…"}
        aria-label={placeholder}
        aria-invalid={invalid || undefined}
        maxLength={2000}
        spellCheck={false}
        autoComplete="off"
        autoCorrect="off"
        draggable={false}
        className={`h-6 min-w-0 flex-1 rounded-sm border bg-zinc-950 px-1.5 font-mono text-[10px] leading-none text-zinc-100 outline-none transition-colors placeholder:text-zinc-600 focus:border-zinc-500 disabled:cursor-not-allowed disabled:opacity-50 ${
          invalid ? "border-zinc-500" : "border-[#27272a]"
        }`}
      />
      <span
        className="pointer-events-none inline-flex h-5 shrink-0 items-center gap-0.5 rounded-sm border border-[#27272a] bg-zinc-900/70 px-1 text-[8px] uppercase tracking-wider text-zinc-500"
        title="Enter sends · Esc cancels · Shift+Enter ignored"
      >
        <CornerDownLeft size={8} aria-hidden="true" />
        {sending ? "…" : "Send"}
      </span>
    </div>
  );
}
