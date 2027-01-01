import type { KeybindModifier, KeyChord } from "./tauri-bridge";

/** Normalized modifier order shared with `KeyChord` (Meta, Ctrl, Alt, Shift). */
export const MODIFIER_ORDER: ReadonlyArray<KeybindModifier> = [
  "Meta",
  "Ctrl",
  "Alt",
  "Shift",
];

/** Human-readable label for a canonical token (display only). */
export function formatKeyToken(token: string): string {
  switch (token) {
    case "Return":
      return "Enter";
    case "NumpadEnter":
      return "Num Enter";
    case "NumpadAdd":
      return "Num +";
    case "NumpadSubtract":
      return "Num -";
    case "NumpadMultiply":
      return "Num *";
    case "NumpadDivide":
      return "Num /";
    case "NumpadDecimal":
      return "Num .";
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
    case "PageUp":
      return "PgUp";
    case "PageDown":
      return "PgDn";
    default:
      if (token.startsWith("Key") && token.length === 4) return token.slice(3);
      if (token.startsWith("Digit") && token.length === 6) return token.slice(5);
      if (token.startsWith("Numpad") && token.length === 7) {
        return `Num ${token.slice(6)}`;
      }
      return token;
  }
}

/** Renders a chord as `Ctrl+Shift+M` etc. (modifiers in stored order). */
export function formatChord(chord: KeyChord): string {
  return [...chord.modifiers, formatKeyToken(chord.key)].join("+");
}
