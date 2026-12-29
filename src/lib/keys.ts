import type { Platform } from "./types";

export interface KeyLabel {
  /** What the key cap shows. */
  cap: string;
  /** What a screen reader says. */
  name: string;
}

const ORDER = ["Fn", "Ctrl", "Alt", "Shift", "Meta"];

const MODIFIERS: Record<Platform, Record<string, KeyLabel>> = {
  macos: {
    Fn: { cap: "fn", name: "Function" },
    Ctrl: { cap: "⌃", name: "Control" },
    Alt: { cap: "⌥", name: "Option" },
    Shift: { cap: "⇧", name: "Shift" },
    Meta: { cap: "⌘", name: "Command" },
  },
  windows: {
    Fn: { cap: "Fn", name: "Function" },
    Ctrl: { cap: "Ctrl", name: "Control" },
    Alt: { cap: "Alt", name: "Alt" },
    Shift: { cap: "Shift", name: "Shift" },
    Meta: { cap: "Win", name: "Windows key" },
  },
  linux: {
    Fn: { cap: "Fn", name: "Function" },
    Ctrl: { cap: "Ctrl", name: "Control" },
    Alt: { cap: "Alt", name: "Alt" },
    Shift: { cap: "Shift", name: "Shift" },
    Meta: { cap: "Super", name: "Super" },
  },
};

const NAMED: Record<string, KeyLabel> = {
  Space: { cap: "Space", name: "Space" },
  Escape: { cap: "Esc", name: "Escape" },
  Enter: { cap: "Enter", name: "Enter" },
  Tab: { cap: "Tab", name: "Tab" },
  Backspace: { cap: "Backspace", name: "Backspace" },
  Delete: { cap: "Delete", name: "Delete" },
  ArrowUp: { cap: "↑", name: "Up arrow" },
  ArrowDown: { cap: "↓", name: "Down arrow" },
  ArrowLeft: { cap: "←", name: "Left arrow" },
  ArrowRight: { cap: "→", name: "Right arrow" },
  Up: { cap: "↑", name: "Up arrow" },
  Down: { cap: "↓", name: "Down arrow" },
  Left: { cap: "←", name: "Left arrow" },
  Right: { cap: "→", name: "Right arrow" },
  PageUp: { cap: "Page up", name: "Page up" },
  PageDown: { cap: "Page down", name: "Page down" },
  Home: { cap: "Home", name: "Home" },
  End: { cap: "End", name: "End" },
};

function label(part: string, platform: Platform): KeyLabel {
  const table = MODIFIERS[platform];
  const plain = table[part];
  if (plain) return plain;
  const sided = /^(Ctrl|Alt|Shift|Meta)(Left|Right)$/.exec(part);
  if (sided) {
    const base = table[sided[1]!]!;
    const side = sided[2] === "Left" ? "Left" : "Right";
    return { cap: `${side} ${base.cap}`, name: `${side} ${base.name}` };
  }
  return NAMED[part] ?? { cap: part, name: part };
}

export function parts(shortcut: string): string[] {
  return shortcut.split("+").map((p) => p.trim()).filter(Boolean);
}

export function keyLabels(shortcut: string, platform: Platform): KeyLabel[] {
  return parts(shortcut).map((p) => label(p, platform));
}

/** "Ctrl, Super" becomes "Control + Super" for a screen reader. */
export function spokenShortcut(shortcut: string, platform: Platform): string {
  return keyLabels(shortcut, platform).map((k) => k.name).join(" + ");
}

export const DEFAULT_SHORTCUTS: Record<Platform, Record<"hold" | "handsFree" | "command" | "pasteLast" | "cancel", string>> = {
  macos: { hold: "Fn", handsFree: "Fn+Space", command: "Fn+Ctrl", pasteLast: "Ctrl+Meta+V", cancel: "Escape" },
  windows: { hold: "Ctrl+Meta", handsFree: "Ctrl+Meta+Space", command: "Ctrl+Alt+Meta", pasteLast: "Alt+Shift+V", cancel: "Escape" },
  linux: { hold: "Ctrl+Meta", handsFree: "Ctrl+Meta+Space", command: "Ctrl+Alt+Meta", pasteLast: "Alt+Shift+V", cancel: "Escape" },
};

/**
 * Other hold keys worth offering when the default does not suit the keyboard. Alt on the right is left
 * out on Windows and Linux: many layouts need it as AltGr to type letters.
 */
export const HOLD_CHOICES: Record<Platform, string[]> = {
  macos: ["Fn", "AltRight", "MetaRight"],
  windows: ["Ctrl+Meta", "CtrlRight", "F9"],
  linux: ["Ctrl+Meta", "CtrlRight", "F9"],
};

const MODIFIER_CODES: Record<string, string> = {
  ControlLeft: "Ctrl",
  ControlRight: "Ctrl",
  AltLeft: "Alt",
  AltRight: "Alt",
  ShiftLeft: "Shift",
  ShiftRight: "Shift",
  MetaLeft: "Meta",
  MetaRight: "Meta",
  OSLeft: "Meta",
  OSRight: "Meta",
  Fn: "Fn",
};

export function codeToPart(code: string): string {
  const modifier = MODIFIER_CODES[code];
  if (modifier) return modifier;
  if (/^Key[A-Z]$/.test(code)) return code.slice(3);
  if (/^Digit[0-9]$/.test(code)) return code.slice(5);
  return code;
}

export function isModifier(part: string): boolean {
  return ORDER.includes(part.replace(/(Left|Right)$/, "")) && !["Left", "Right"].includes(part);
}

/** Puts parts in the contract's fixed order, with at most one plain key at the end. */
export function joinParts(input: Iterable<string>): string {
  const all = [...new Set(input)];
  const modifiers = all
    .filter(isModifier)
    .sort((a, b) => ORDER.indexOf(a.replace(/(Left|Right)$/, "")) - ORDER.indexOf(b.replace(/(Left|Right)$/, "")));
  const keys = all.filter((p) => !isModifier(p));
  return [...modifiers, ...keys.slice(-1)].join("+");
}
