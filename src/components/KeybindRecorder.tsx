import { useEffect, useRef, useState } from "react";
import { Keyboard } from "lucide-react";
import type {
  KeybindAction,
  KeybindModifier,
  KeyChord,
} from "../lib/tauri-bridge";

/** Normalized modifier order shared with `KeyChord` (Meta, Ctrl, Alt, Shift). */
export const MODIFIER_ORDER: ReadonlyArray<KeybindModifier> = [
  "Meta",
  "Ctrl",
  "Alt",
  "Shift",
];

const MODIFIER_CODES = new Set([
  "ControlLeft",
  "ControlRight",
  "ShiftLeft",
  "ShiftRight",
  "AltLeft",
  "AltRight",
  "MetaLeft",
  "MetaRight",
  "OSLeft",
  "OSRight",
]);

const NAMED_KEY_TOKENS = new Set([
  "Space",
  "Return",
  "NumpadEnter",
  "Tab",
  "Backspace",
  "Delete",
  "Comma",
  "Up",
  "Down",
  "Left",
  "Right",
]);

const CODE_ALIASES: Record<string, string> = {
  ArrowUp: "Up",
  ArrowDown: "Down",
  ArrowLeft: "Left",
  ArrowRight: "Right",
  Enter: "Return",
};

const KEY_TOKEN_PATTERN = /^(?:Key[A-Z]|Digit[0-9]|F(?:[1-9]|1[0-2]))$/;

/**
 * Maps a DOM `KeyboardEvent.code` to the canonical `KeyId` token strings Rust
 * parses (`Space`, `KeyC`, `Comma`, `Digit1`, `F10`, `Return` …). Returns null
 * for keys the backend cannot represent, so the recorder keeps waiting.
 */
function tokenFromCode(code: string): string | null {
  const token = CODE_ALIASES[code] ?? code;
  if (NAMED_KEY_TOKENS.has(token) || KEY_TOKEN_PATTERN.test(token)) {
    return token;
  }
  return null;
}

function modifiersFromEvent(event: {
  metaKey: boolean;
  ctrlKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
}): KeybindModifier[] {
  const modifiers: KeybindModifier[] = [];
  if (event.metaKey) modifiers.push("Meta");
  if (event.ctrlKey) modifiers.push("Ctrl");
  if (event.altKey) modifiers.push("Alt");
  if (event.shiftKey) modifiers.push("Shift");
  return modifiers;
}

/** Human-readable label for a canonical token (display only). */
export function formatKeyToken(token: string): string {
  switch (token) {
    case "Return":
      return "Enter";
    case "NumpadEnter":
      return "Num Enter";
    case "Up":
      return "↑";
    case "Down":
      return "↓";
    case "Left":
      return "←";
    case "Right":
      return "→";
    case "Comma":
      return ",";
    case "Space":
      return "Space";
    case "Backspace":
      return "Bksp";
    case "Delete":
      return "Del";
    default:
      if (token.startsWith("Key") && token.length === 4) return token.slice(3);
      if (token.startsWith("Digit") && token.length === 6) return token.slice(5);
      return token;
  }
}

export function formatChord(chord: KeyChord | null): string {
  if (!chord) return "Unbound";
  const modifiers = MODIFIER_ORDER.filter((m) => chord.modifiers.includes(m));
  return [...modifiers, formatKeyToken(chord.key)].join("+");
}

export interface KeybindRecorderProps {
  action: KeybindAction;
  chord: KeyChord | null;
  /** Direct hotkeys may be cleared with Backspace; sheet/HUD chords may not. */
  optional: boolean;
  disabled?: boolean;
  onCommit: (chord: KeyChord | null) => void;
}

/**
 * Interactive keybind pill. Clicking enters "Press keys…" capture mode: the
 * next fresh keydown produces a canonical `KeyChord` (modifiers + key token),
 * `Esc` cancels, and `Backspace` clears an optional direct binding. Rust owns
 * validation (conflicts, modifier-less sheet chords) and returns the error.
 */
export function KeybindRecorder({
  action,
  chord,
  optional,
  disabled = false,
  onCommit,
}: KeybindRecorderProps) {
  const [capturing, setCapturing] = useState(false);
  const [pendingModifiers, setPendingModifiers] = useState<KeybindModifier[]>(
    [],
  );
  const buttonRef = useRef<HTMLButtonElement>(null);

  const stopCapture = () => {
    setCapturing(false);
    setPendingModifiers([]);
  };

  useEffect(() => {
    if (!capturing) return;

    const handleKeyDown = (event: KeyboardEvent) => {
      event.preventDefault();
      event.stopPropagation();

      if (MODIFIER_CODES.has(event.code)) {
        setPendingModifiers(modifiersFromEvent(event));
        return;
      }

      if (event.code === "Escape") {
        stopCapture();
        return;
      }

      const modifiers = modifiersFromEvent(event);
      if (event.code === "Backspace" && modifiers.length === 0) {
        if (optional) onCommit(null);
        stopCapture();
        return;
      }

      const key = tokenFromCode(event.code);
      if (!key) return;

      stopCapture();
      onCommit({ modifiers, key });
    };

    const handleKeyUp = (event: KeyboardEvent) => {
      if (MODIFIER_CODES.has(event.code)) {
        setPendingModifiers(modifiersFromEvent(event));
      }
    };

    const handlePointerDown = (event: PointerEvent) => {
      if (
        buttonRef.current &&
        !buttonRef.current.contains(event.target as Node)
      ) {
        stopCapture();
      }
    };

    window.addEventListener("keydown", handleKeyDown, true);
    window.addEventListener("keyup", handleKeyUp, true);
    window.addEventListener("pointerdown", handlePointerDown, true);
    return () => {
      window.removeEventListener("keydown", handleKeyDown, true);
      window.removeEventListener("keyup", handleKeyUp, true);
      window.removeEventListener("pointerdown", handlePointerDown, true);
    };
  }, [capturing, optional, onCommit]);

  useEffect(() => {
    if (disabled && capturing) stopCapture();
  }, [disabled, capturing]);

  const label = capturing
    ? pendingModifiers.length > 0
      ? `${pendingModifiers.join("+")}+…`
      : "Press keys…"
    : formatChord(chord);

  const bound = chord !== null;

  return (
    <button
      ref={buttonRef}
      type="button"
      data-action={action}
      disabled={disabled}
      onClick={() => {
        if (capturing) stopCapture();
        else {
          setPendingModifiers([]);
          setCapturing(true);
        }
      }}
      onBlur={() => {
        if (capturing) stopCapture();
      }}
      aria-label={`${action} binding: ${capturing ? "Press keys" : formatChord(chord)}`}
      title={
        optional
          ? "Click, then press keys · Esc cancels · Backspace clears"
          : "Click, then press keys · Esc cancels"
      }
      className={`inline-flex min-w-[148px] max-w-[220px] items-center justify-between gap-1.5 rounded-sm border px-2 py-1 text-[10px] leading-none transition-colors ${
        capturing
          ? "border-zinc-100 bg-zinc-100 text-zinc-950"
          : bound
            ? "border-[#27272a] bg-zinc-900 text-zinc-100 hover:border-zinc-500 hover:bg-zinc-800"
            : "border-dashed border-[#27272a] bg-[#09090b] text-zinc-500 hover:border-zinc-500 hover:text-zinc-300"
      } disabled:cursor-not-allowed disabled:opacity-40`}
    >
      <span className="truncate">{label}</span>
      {capturing && (
        <Keyboard size={11} className="shrink-0" aria-hidden="true" />
      )}
    </button>
  );
}
