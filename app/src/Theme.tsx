import React, { useEffect, useRef, useState } from "react";

/** Lara's look: a theme (the panel colours), the accent (buttons, highlights, selected things) and the slider
 * colour, chosen from the button in the top bar and kept on this computer. */

type Palette = { ground: string; panel: string; raised: string; hover: string; lane: string; line: string; line2: string; text: string; dim: string; gap: string; menu: string };
export const THEMES: { id: string; name: string; p: Palette }[] = [
  { id: "dark", name: "Dark", p: { ground: "#0e0e10", panel: "#18181b", raised: "#232327", hover: "#2b2b30", lane: "#111113", line: "#27272c", line2: "#38383f", text: "#e8e8eb", dim: "#8d8d96", gap: "#050506", menu: "#1f1f23" } },
  { id: "black", name: "Black", p: { ground: "#000000", panel: "#0b0b0c", raised: "#161618", hover: "#1e1e21", lane: "#070708", line: "#1c1c1f", line2: "#2b2b30", text: "#ededf0", dim: "#85858e", gap: "#000000", menu: "#121214" } },
  { id: "midnight", name: "Midnight", p: { ground: "#0b1020", panel: "#121a2e", raised: "#1b2540", hover: "#223052", lane: "#0e1528", line: "#223050", line2: "#2f3f66", text: "#e6ecff", dim: "#8a96b8", gap: "#060a16", menu: "#18213a" } },
  { id: "graphite", name: "Graphite", p: { ground: "#1c1d20", panel: "#25272b", raised: "#2f3237", hover: "#383b41", lane: "#202226", line: "#34373d", line2: "#454951", text: "#eceef2", dim: "#9a9ea8", gap: "#141518", menu: "#2b2e33" } },
  { id: "forest", name: "Forest", p: { ground: "#0c120f", panel: "#131c17", raised: "#1b2720", hover: "#223128", lane: "#0f1712", line: "#213027", line2: "#2e4236", text: "#e5f1ea", dim: "#88a091", gap: "#070b09", menu: "#18231d" } },
  { id: "light", name: "Light", p: { ground: "#e9eaee", panel: "#f7f7f9", raised: "#ffffff", hover: "#eef0f4", lane: "#f0f1f4", line: "#d9dbe1", line2: "#c5c8d0", text: "#1c1d22", dim: "#666a75", gap: "#cfd2d9", menu: "#ffffff" } },
];
export const ACCENTS = ["#22c3d6", "#3b82f6", "#8b5cf6", "#ec4899", "#ef4444", "#f97316", "#f5b70a", "#22c55e", "#14b8a6", "#e8e8eb"];

export type Look = { theme: string; accent: string; slider: string | null };
const KEY = "lara.look";
const DEFAULT: Look = { theme: "dark", accent: "#22c3d6", slider: null };

export function loadLook(): Look {
  try { return { ...DEFAULT, ...JSON.parse(localStorage.getItem(KEY) || "{}") }; } catch { return DEFAULT; }
}

const rgb = (hex: string) => { const h = hex.replace("#", ""); const n = parseInt(h.length === 3 ? h.split("").map((c) => c + c).join("") : h, 16); return [(n >> 16) & 255, (n >> 8) & 255, n & 255]; };
const light = (hex: string) => { const [r, g, b] = rgb(hex); return 0.2126 * r + 0.7152 * g + 0.0722 * b > 150; };
const mix = (hex: string, to: number, k: number) => "#" + rgb(hex).map((c) => Math.round(c + (to - c) * k).toString(16).padStart(2, "0")).join("");

/** Put a look on the page: the CSS colours every panel, button and slider is drawn with. */
export function applyLook(l: Look) {
  const t = THEMES.find((x) => x.id === l.theme) ?? THEMES[0];
  const s = document.documentElement.style;
  for (const [k, v] of Object.entries(t.p)) s.setProperty("--" + k, v);
  s.setProperty("--accent", l.accent);
  s.setProperty("--accent-rgb", rgb(l.accent).join(", "));
  s.setProperty("--accent-hover", mix(l.accent, light(l.accent) ? 0 : 255, 0.2));
  s.setProperty("--on-accent", light(l.accent) ? "#0b0b0d" : "#ffffff");
  s.setProperty("--slider", l.slider ?? l.accent);
  document.documentElement.dataset.theme = t.id;
  document.documentElement.style.colorScheme = t.id === "light" ? "light" : "dark";
}

export function saveLook(l: Look) {
  try { localStorage.setItem(KEY, JSON.stringify(l)); } catch { /* not kept */ }
  applyLook(l);
}

/** The top-bar button: a swatch of the accent; it opens the theme, accent and slider choices. */
export function ThemeButton() {
  const [look, setLook] = useState<Look>(loadLook);
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => { applyLook(look); }, []);
  useEffect(() => {
    if (!open) return;
    const away = (e: MouseEvent) => { if (!box.current?.contains(e.target as Node)) setOpen(false); };
    window.addEventListener("mousedown", away);
    return () => window.removeEventListener("mousedown", away);
  }, [open]);
  const set = (p: Partial<Look>) => { const n = { ...look, ...p }; setLook(n); saveLook(n); };
  return (
    <div className="theme-pick" ref={box}>
      <button className={"ibtn theme-btn" + (open ? " on" : "")} onClick={() => setOpen(!open)} title="Theme">
        <span className="swatch" style={{ background: look.accent }} />
      </button>
      {open && (
        <div className="theme-pop">
          <div className="tp-title">Theme</div>
          <div className="tp-themes">
            {THEMES.map((t) => (
              <button key={t.id} className={"tp-theme" + (look.theme === t.id ? " on" : "")} onClick={() => set({ theme: t.id })} title={t.name}>
                <span className="tp-preview" style={{ background: t.p.ground, borderColor: t.p.line2 }}>
                  <span style={{ background: t.p.panel }} /><span style={{ background: t.p.raised }} /><i style={{ background: look.accent }} />
                </span>
                {t.name}
              </button>
            ))}
          </div>
          <div className="tp-title">Accent </div>
          <div className="tp-swatches">
            {ACCENTS.map((a) => <button key={a} className={"tp-sw" + (look.accent === a ? " on" : "")} style={{ background: a }} onClick={() => set({ accent: a })} title={a} />)}
            <label className="tp-sw custom" title="Any colour"><input type="color" value={look.accent} onChange={(e) => set({ accent: e.target.value })} />+</label>
          </div>
          <div className="tp-title">Sliders</div>
          <div className="tp-swatches">
            <button className={"tp-same" + (look.slider == null ? " on" : "")} onClick={() => set({ slider: null })}>Same as the accent</button>
            {ACCENTS.map((a) => <button key={a} className={"tp-sw" + (look.slider === a ? " on" : "")} style={{ background: a }} onClick={() => set({ slider: a })} title={a} />)}
            <label className="tp-sw custom" title="Any colour"><input type="color" value={look.slider ?? look.accent} onChange={(e) => set({ slider: e.target.value })} />+</label>
          </div>
          <div className="tp-demo"><input type="range" defaultValue={60} /><span className="dim small">how the sliders look</span></div>
          <button className="link small" onClick={() => { setLook(DEFAULT); saveLook(DEFAULT); }}>Back to Lara's colours</button>
        </div>
      )}
    </div>
  );
}
