import { useEffect } from "react";

export const isMac = /Mac/.test(navigator.userAgent);
/** Key names as this computer's keyboard has them: Ctrl+Shift+S is ⇧⌘S on a Mac. For showing only. */
export function keyText(text: string): string {
  if (!isMac) return text;
  return text.replace(/((?:Ctrl\+|Alt\+|Shift\+)+)(\S+)/g, (_, mods: string, key: string) =>
    (mods.includes("Alt") ? "⌥" : "") + (mods.includes("Shift") ? "⇧" : "") + (mods.includes("Ctrl") ? "⌘" : "") + key).replace(/\bDelete\b/g, "⌫");
}

/** Key combinations are written one way: Ctrl+Alt+Shift+Key, the same as the engine writes them. */
const NAMES: Record<string, string> = {
  space: "Space", spacebar: "Space", enter: "Enter", return: "Enter", tab: "Tab", backspace: "Backspace", delete: "Delete", del: "Delete", escape: "Escape", esc: "Escape",
  left: "Left", arrowleft: "Left", right: "Right", arrowright: "Right", up: "Up", arrowup: "Up", down: "Down", arrowdown: "Down", home: "Home", end: "End", pageup: "PageUp", pagedown: "PageDown",
};

export function canon(text: string): string | null {
  const parts = text.trim() === "+" ? ["+"] : text.split("+").map((x) => x.trim());
  const key = parts.pop() ?? "";
  let ctrl = false, alt = false, shift = false;
  for (const m of parts) {
    const l = m.toLowerCase();
    if (["ctrl", "control", "cmd", "command", "meta", "win"].includes(l)) ctrl = true;
    else if (["alt", "option", "opt"].includes(l)) alt = true;
    else if (l === "shift") shift = true;
    else return null;
  }
  const k = key.toLowerCase();
  let name = NAMES[k];
  if (!name) {
    if (k.length === 1 && /[a-z0-9,./;'\[\]\-=`\+]/.test(k)) name = k.toUpperCase();
    else if (/^f([1-9]|1[0-2])$/.test(k)) name = k.toUpperCase();
    else return null;
  }
  return (ctrl ? "Ctrl+" : "") + (alt ? "Alt+" : "") + (shift ? "Shift+" : "") + name;
}

const CODES: Record<string, string> = {
  Comma: ",", Period: ".", Slash: "/", Semicolon: ";", Quote: "'", BracketLeft: "[", BracketRight: "]", Minus: "-", Equal: "=", Backquote: "`", Backslash: "\\",
  Space: "Space", Enter: "Enter", NumpadEnter: "Enter", Tab: "Tab", Backspace: "Backspace", Delete: "Delete", Escape: "Escape",
  ArrowLeft: "Left", ArrowRight: "Right", ArrowUp: "Up", ArrowDown: "Down", Home: "Home", End: "End", PageUp: "PageUp", PageDown: "PageDown",
};

/** The combination a key press makes, in the same written form. */
export function fromEvent(e: KeyboardEvent): string | null {
  let name = CODES[e.code];
  // The key marked "delete" on a Mac keyboard is Backspace.
  if (isMac && name === "Backspace") name = "Delete";
  if (!name) {
    if (/^Key[A-Z]$/.test(e.code)) name = e.code.slice(3);
    else if (/^Digit[0-9]$/.test(e.code)) name = e.code.slice(5);
    else if (/^F([1-9]|1[0-2])$/.test(e.code)) name = e.code;
    else return null;
  }
  return (e.ctrlKey || e.metaKey ? "Ctrl+" : "") + (e.altKey ? "Alt+" : "") + (e.shiftKey ? "Shift+" : "") + name;
}

export type Binding = { keys: string; panel: string };
export function bindingsFor(def: string, overrides: Record<string, Binding[]> | undefined, id: string): Binding[] {
  const own = overrides?.[id];
  if (own) return own;
  return def.split(" / ").map(canon).filter((k): k is string => !!k).map((keys) => ({ keys, panel: "global" }));
}

/** Run `close` when Escape is pressed, for as long as a dialog is on screen. */
export function useEscape(close: () => void) {
  useEffect(() => {
    const k = (e: KeyboardEvent) => { if (e.key === "Escape") close(); };
    window.addEventListener("keydown", k);
    return () => window.removeEventListener("keydown", k);
  }, [close]);
}
