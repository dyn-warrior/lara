import React, { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { open, save } from "@tauri-apps/plugin-dialog";
import { Icon } from "./icons";

/** A style as the window sees it: its name and example, never its recipe. */
export type Style = {
  slug: string; name: string; category: string; tags: string[]; kind: "taste" | "comfyui" | "manual" | string;
  created?: number; uses?: number; lastUsed?: number; pinned: boolean; preview: boolean; poster: boolean;
  inputs?: { key: string; kind: string; label: string }[] | null;
};
type Listing = { styles: Style[]; categories: string[]; counts: Record<string, number> };

/** Everything that changes the library tells the chips and galleries to look again. */
export const stylesChanged = () => window.dispatchEvent(new Event("lara-styles-changed"));
export function useStyles(query = "", category = "") {
  const [list, setList] = useState<Listing>({ styles: [], categories: [], counts: {} });
  const [loaded, setLoaded] = useState(false);
  const load = useCallback(() => invoke<Listing>("styles_list", { query, category }).then((l) => { setList(l); setLoaded(true); }).catch(() => setLoaded(true)), [query, category]);
  useEffect(() => { load(); }, [load]);
  useEffect(() => {
    const on = () => load();
    window.addEventListener("lara-styles-changed", on);
    return () => window.removeEventListener("lara-styles-changed", on);
  }, [load]);
  return { ...list, loaded, reload: load };
}

// The examples come from Lara as bytes; each becomes a blob address, kept while the window is open.
const media = new Map<string, Promise<string | null>>();
let mediaVersion = 0;
window.addEventListener("lara-styles-changed", () => { mediaVersion++; });
export function styleMedia(slug: string, which: "poster" | "preview"): Promise<string | null> {
  const k = `${slug}|${which}|${mediaVersion}`;
  if (!media.has(k)) {
    media.set(k, invoke<ArrayBuffer>("style_media", { slug, which })
      .then((b) => URL.createObjectURL(new Blob([b], { type: which === "poster" ? "image/jpeg" : "video/mp4" })))
      .catch(() => null));
  }
  return media.get(k)!;
}

function Poster({ s, className }: { s: Style; className?: string }) {
  const [src, setSrc] = useState<string | null>(null);
  useEffect(() => { let live = true; if (s.poster) styleMedia(s.slug, "poster").then((u) => live && setSrc(u)); return () => { live = false; }; }, [s.slug, s.poster]);
  const initials = s.name.split(/\s+/).map((w) => w[0]).join("").slice(0, 2).toUpperCase();
  let h = 0;
  for (const ch of s.name) h = (h * 31 + ch.charCodeAt(0)) % 360;
  return src ? <img className={className} src={src} alt="" draggable={false} /> : <div className={(className ?? "") + " noposter"} style={{ ["--h" as any]: h }}>{initials}</div>;
}

/** A style's card: its example picture, a play triangle (the example plays only when clicked), its name. */
export function StyleCard({ s, selected, onPick, onMenu }: { s: Style; selected?: boolean; onPick: (s: Style) => void; onMenu?: (s: Style, e: React.MouseEvent) => void }) {
  const [playing, setPlaying] = useState(false);
  const [src, setSrc] = useState<string | null>(null);
  const vid = useRef<HTMLVideoElement>(null);
  const play = async (e: React.MouseEvent) => {
    e.stopPropagation();
    if (playing) { vid.current?.pause(); setPlaying(false); return; }
    const u = src ?? (await styleMedia(s.slug, "preview"));
    if (!u) return;
    setSrc(u);
    setPlaying(true);
  };
  useEffect(() => { if (playing && vid.current) { vid.current.currentTime = 0; vid.current.play().catch(() => setPlaying(false)); } }, [playing, src]);
  return (
    <div className={"style-card" + (selected ? " sel" : "")} onClick={() => onPick(s)} draggable
      onDragStart={(e) => { e.dataTransfer.setData("application/x-lara-style", JSON.stringify({ slug: s.slug, name: s.name })); e.dataTransfer.effectAllowed = "copy"; }}
      title={`${s.name}\n${s.category}${s.tags?.length ? " · " + s.tags.join(", ") : ""}\nClick to use it; drag it onto the chat`}>
      <div className="sc-pic">
        {playing && src ? <video ref={vid} src={src} playsInline onEnded={() => setPlaying(false)} /> : <Poster s={s} />}
        {s.preview && <button className={"sc-play" + (playing ? " on" : "")} onClick={play} title={playing ? "Stop" : "Play the 10-second example"}><Icon name={playing ? "pause" : "play"} size={16} /></button>}
        {s.kind === "comfyui" && <span className="sc-badge">{(s as any).makes === "video" ? "AI video" : (s as any).makes === "audio" ? "AI sound" : "AI picture"}</span>}
        {s.pinned && <span className="sc-pin" title="Pinned">★</span>}
      </div>
      <div className="sc-name">
        <span>{s.name}</span>
        {onMenu && <button className="sc-more" title="More" onClick={(e) => { e.stopPropagation(); onMenu(s, e); }}>⋯</button>}
      </div>
      <div className="sc-cat">{s.category}</div>
    </div>
  );
}

/** The floaters above the chat box: pinned and most used styles, the one chosen, and More. */
export function StyleChips({ chosen, onChoose, onMore }: { chosen: Style | null; onChoose: (s: Style | null) => void; onMore: () => void }) {
  const { styles } = useStyles();
  const ranked = [...styles].sort((a, b) => Number(b.pinned) - Number(a.pinned) || (b.uses ?? 0) - (a.uses ?? 0) || (b.lastUsed ?? b.created ?? 0) - (a.lastUsed ?? a.created ?? 0));
  const shown = ranked.slice(0, 6);
  if (chosen && !shown.some((s) => s.slug === chosen.slug)) shown.unshift(chosen);
  return (
    <div className="style-chips">
      {shown.map((s) => (
        <button key={s.slug} className={"style-chip" + (chosen?.slug === s.slug ? " on" : "")} onClick={() => onChoose(chosen?.slug === s.slug ? null : s)} title={chosen?.slug === s.slug ? "Using this style: click to stop" : `Make it in the style "${s.name}"`}>
          <Poster s={s} className="chip-pic" />
          <span>{s.name}</span>
          {chosen?.slug === s.slug && <span className="x">✕</span>}
        </button>
      ))}
      <button className="style-chip more" onClick={onMore} title="All styles"><Icon name="spark" size={13} /> {styles.length ? "More styles" : "Styles"}</button>
    </div>
  );
}

/** The style library: search, categories, cards with their examples, and ways to add styles. */
export function StyleGallery({ onPick, onClose, chosen }: { onPick: (s: Style) => void; onClose: () => void; chosen?: Style | null }) {
  const [q, setQ] = useState("");
  const [cat, setCat] = useState("");
  const { styles, categories, counts, loaded } = useStyles(q, cat);
  const [menu, setMenu] = useState<{ s: Style; x: number; y: number } | null>(null);
  const [adding, setAdding] = useState<null | "video" | "comfyui">(null);
  const [addMenu, setAddMenu] = useState(false);
  const [note, setNote] = useState<{ text: string; bad?: boolean } | null>(null);
  const total = Object.values(counts).reduce((a, b) => a + b, 0);
  useEffect(() => {
    const esc = (e: KeyboardEvent) => { if (e.key === "Escape") { e.stopPropagation(); if (menu) setMenu(null); else if (adding) setAdding(null); else onClose(); } };
    window.addEventListener("keydown", esc, true);
    return () => window.removeEventListener("keydown", esc, true);
  }, [menu, adding, onClose]);
  const act = async (f: () => Promise<unknown>, done: string) => {
    try { await f(); setNote({ text: done }); stylesChanged(); } catch (e) { setNote({ text: String(e), bad: true }); }
    setMenu(null);
  };
  const installPack = async () => {
    setAddMenu(false);
    const p = await open({ filters: [{ name: "Style pack", extensions: ["zip"] }] });
    if (!p || Array.isArray(p)) return;
    act(async () => { const r = await invoke<Style[]>("style_install", { path: p }); setNote({ text: `Added ${r.map((s) => s.name).join(", ")}.` }); }, "Added the style pack.");
  };
  return (
    <div className="modal-veil" onMouseDown={(e) => { if (e.target === e.currentTarget) onClose(); }}>
      <div className="style-gallery">
        <div className="sg-head">
          <b>Styles</b>
          <span className="dim small">{total} in your library · pick one by its example</span>
          <span className="spacer" />
          <div className="sg-search"><Icon name="search" size={14} /><input autoFocus value={q} placeholder="Search styles: talking head, 3D, neon, podcast…" onChange={(e) => setQ(e.target.value)} /></div>
          <div className="menu">
            <button className="btn accent" onClick={() => setAddMenu(!addMenu)}><Icon name="plus" size={14} /> Add a style</button>
            {addMenu && (
              <div className="menu-pop" onMouseLeave={() => setAddMenu(false)}>
                <button onClick={() => { setAddMenu(false); setAdding("video"); }}>From a video and instructions…</button>
                <button onClick={() => { setAddMenu(false); setAdding("comfyui"); }}>An open-model workflow (ComfyUI)…</button>
                <button onClick={installPack}>A style pack (.zip)…</button>
                <div className="mgroup">Or in Ask Lara</div>
                <div className="menu-note">Paste a video link, let Lara study and make it, then type <b>/taste</b> to keep that style.</div>
              </div>
            )}
          </div>
          <button className="ibtn" onClick={onClose} title="Close (Esc)">✕</button>
        </div>
        <div className="sg-cats">
          <button className={"chip" + (!cat ? " on" : "")} onClick={() => setCat("")}>All</button>
          {categories.filter((c) => counts[c] || c === cat).map((c) => <button key={c} className={"chip" + (cat === c ? " on" : "")} onClick={() => setCat(cat === c ? "" : c)}>{c} <span className="dim">{counts[c] ?? 0}</span></button>)}
        </div>
        {note && <div className={"sg-note" + (note.bad ? " bad" : "")}>{note.text}</div>}
        {adding && <AddStyle kind={adding} categories={categories} onDone={(s) => { setAdding(null); if (s) { setNote({ text: `Added "${s.name}".` }); stylesChanged(); } }} />}
        <div className="sg-grid">
          {styles.map((s) => <StyleCard key={s.slug} s={s} selected={chosen?.slug === s.slug} onPick={(x) => { onPick(x); onClose(); }} onMenu={(x, e) => setMenu({ s: x, x: e.clientX, y: e.clientY })} />)}
        </div>
        {loaded && !styles.length && (
          <div className="sg-empty">
            {total === 0 ? (
              <>
                <b>No styles yet.</b>
                <div>Use <b>Add a style</b>, or type <b>/taste</b> in Ask Lara to save the current chat's style.</div>
              </>
            ) : <div>No style matches {q ? `“${q}”` : "that"}.</div>}
          </div>
        )}
        {menu && <StyleMenu m={menu} close={() => setMenu(null)} act={act} />}
      </div>
    </div>
  );
}

function StyleMenu({ m, close, act }: { m: { s: Style; x: number; y: number }; close: () => void; act: (f: () => Promise<unknown>, done: string) => void }) {
  const s = m.s;
  return (
    <div className="menu-pop style-menu" style={{ left: Math.min(m.x, window.innerWidth - 240), top: Math.min(m.y, window.innerHeight - 260) }} onMouseLeave={close}>
      <button onClick={() => act(() => invoke("style_update", { slug: s.slug, patch: { pinned: !s.pinned } }), s.pinned ? "Unpinned." : "Pinned: it stays in the chips above the chat.")}>{s.pinned ? "Unpin" : "Pin above the chat"}</button>
      <button onClick={() => { const n = window.prompt("New name (every style has its own)", s.name); if (n && n.trim() && n !== s.name) act(() => invoke("style_update", { slug: s.slug, patch: { name: n.trim() } }), "Renamed."); else close(); }}>Rename…</button>
      <button onClick={() => { const t = window.prompt("Search tags, separated by commas", (s.tags ?? []).join(", ")); if (t != null) act(() => invoke("style_update", { slug: s.slug, patch: { tags: t.split(",").map((x) => x.trim()).filter(Boolean) } }), "Tags saved."); else close(); }}>Edit tags…</button>
      <button onClick={() => { const c = window.prompt("Category", s.category); if (c && c.trim()) act(() => invoke("style_update", { slug: s.slug, patch: { category: c.trim() } }), "Moved."); else close(); }}>Change category…</button>
      <button onClick={async () => { const p = await open({ filters: [{ name: "Video or picture", extensions: ["mp4", "mov", "mkv", "webm", "png", "jpg", "jpeg", "webp"] }] }); if (p && !Array.isArray(p)) { const from = /\.(png|jpe?g|webp)$/i.test(p) ? 0 : Number(window.prompt("Start the 10-second example at (seconds into the video)", "0") || 0); act(() => invoke("style_set_example", { slug: s.slug, path: p, from }), "The example was replaced."); } else close(); }}>Replace the example…</button>
      <button onClick={async () => { const p = await save({ defaultPath: `${s.name}.zip`, filters: [{ name: "Style pack", extensions: ["zip"] }] }); if (p) act(() => invoke("style_pack", { slug: s.slug, path: p }), "Saved the style pack. Share it; anyone can add it with Add a style."); else close(); }}>Save as a style pack…</button>
      <button className="danger" onClick={() => { if (window.confirm(`Delete the style "${s.name}"? This cannot be undone.`)) act(() => invoke("style_delete", { slug: s.slug }), "Deleted."); else close(); }}>Delete…</button>
    </div>
  );
}

function AddStyle({ kind, categories, onDone }: { kind: "video" | "comfyui"; categories: string[]; onDone: (s: Style | null) => void }) {
  const [name, setName] = useState("");
  const [category, setCategory] = useState(kind === "comfyui" ? "AI generated" : "");
  const [tags, setTags] = useState("");
  const [about, setAbout] = useState("");
  const [file, setFile] = useState("");
  const [example, setExample] = useState("");
  const [from, setFrom] = useState(0);
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState("");
  const pickExample = async () => { const p = await open({ filters: [{ name: "Video or picture", extensions: ["mp4", "mov", "mkv", "webm", "png", "jpg", "jpeg", "webp"] }] }); if (p && !Array.isArray(p)) setExample(p); };
  const pickWorkflow = async () => { const p = await open({ filters: [{ name: "ComfyUI workflow", extensions: ["json"] }] }); if (p && !Array.isArray(p)) { setFile(p); if (!name) setName(p.split(/[\\/]/).pop()!.replace(/\.json$/i, "").replace(/[_-]+/g, " ")); } };
  const tagList = tags.split(",").map((t) => t.trim()).filter(Boolean);
  const go = async () => {
    setBusy(true); setErr("");
    try {
      const s = kind === "comfyui"
        ? await invoke<Style>("comfy_import", { path: file, name, category, tags: tagList, about, example: example || null })
        : await invoke<Style>("style_create", { name, category, tags: tagList, prompt: about, video: example || null, from });
      onDone(s);
    } catch (e) { setErr(String(e)); }
    setBusy(false);
  };
  const ready = name.trim() && (kind === "comfyui" ? file : about.trim());
  return (
    <div className="add-style">
      <b>{kind === "comfyui" ? "Add a ComfyUI workflow as a style" : "Add a style"}</b>
      {kind === "comfyui" && (
        <div className="row"><button className="btn" onClick={pickWorkflow}>Choose the workflow (.json)…</button><span className="dim small">{file ? file.split(/[\\/]/).pop() : "ComfyUI workflow in API format"}</span></div>
      )}
      <div className="as-grid">
        <label>Name</label><input value={name} placeholder="A short name nobody else uses" onChange={(e) => setName(e.target.value)} />
        <label>Category</label>
        <div><input list="style-cats" value={category} placeholder="Talking head, 3D & VFX…" onChange={(e) => setCategory(e.target.value)} /><datalist id="style-cats">{categories.map((c) => <option key={c} value={c} />)}</datalist></div>
        <label>Search tags</label><input value={tags} placeholder="neon, fast cuts, podcast (commas between)" onChange={(e) => setTags(e.target.value)} />
        <label>{kind === "comfyui" ? "What it makes" : "How to make it"}</label>
        <textarea rows={4} value={about} placeholder={kind === "comfyui" ? "One line: what this workflow makes (for Lara's AI)" : "Instructions for Lara's AI: pacing, look, captions, music and steps."} onChange={(e) => setAbout(e.target.value)} />
        <label>Example</label>
        <div className="row"><button className="btn" onClick={pickExample}>Choose a video or picture…</button><span className="dim small">{example ? example.split(/[\\/]/).pop() : "10 seconds of it become the example"}</span>{example && !/\.(png|jpe?g|webp)$/i.test(example) && <>from <input type="number" min={0} step={0.5} style={{ width: 70 }} value={from} onChange={(e) => setFrom(Number(e.target.value))} /> s</>}</div>
      </div>
      {err && <div className="ai-warn">{err}</div>}
      <div className="row"><button className="btn accent" disabled={!ready || busy} onClick={go}>{busy ? "Adding…" : "Add the style"}</button><button className="btn" onClick={() => onDone(null)}>Cancel</button></div>
    </div>
  );
}
