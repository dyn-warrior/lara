import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { open, save } from "@tauri-apps/plugin-dialog";
import { api, Bin, Media, View, sec } from "./api";
import { Icon } from "./icons";
import { thumbUrl } from "./Timeline";
import { fromEvent, keyText, useEscape } from "./keys";

type Exec = (id: string, params?: Record<string, unknown>) => Promise<any>;
const mmss = (s: number) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, "0")}`;
const NOTES = ["Description", "Scene", "Shot", "Log Note", "Comment", "Camera Angle"];

// ---- the files of the project ---------------------------------------------------------------

export function LibraryBody(props: { view: View; exec: Exec; say: (t: string, bad?: boolean) => void; onAdd: (m: Media) => void; openLink: () => void; missing: number; mode?: "files" | "browse" }) {
  const { view, exec } = props;
  const [ownMode, setMode] = useState<"files" | "browse">("files");
  const mode = props.mode ?? ownMode;
  const [bin, setBin] = useState<number | null>(null);
  const bins = view.project.bins ?? [];
  const lib = view.project.lib;
  const here = bins.find((b) => b.id === bin) ?? null;
  const [found, setFound] = useState<Media[] | null>(null);
  useEffect(() => { if (bin != null && !bins.some((b) => b.id === bin)) setBin(null); }, [bins.length]);
  // A search folder shows what matches, worked out by the engine.
  useEffect(() => {
    let live = true;
    setFound(null);
    if (here?.search) api.run("project.search-folder-items", { bin: here.id }).then((r) => live && setFound(r.result.items.map((x: any) => view.project.media.find((m) => m.id === x.id)).filter(Boolean))).catch(() => {});
    return () => { live = false; };
  }, [here?.id, JSON.stringify(here?.search), view.project.media.length, JSON.stringify(view.project.media.map((m) => m.fields))]);

  const cell = (m: Media, col: string): string | number => {
    const c = col.toLowerCase();
    if (c === "name") return m.name.toLowerCase();
    if (c === "type") return m.kind;
    if (c === "duration") return m.duration;
    if (c === "size") return m.width * m.height;
    if (c === "frame rate") return m.fps.num / m.fps.den;
    if (c === "path") return m.path.toLowerCase();
    if (c === "status") return m.offline ? "offline" : "";
    return (m.fields?.[Object.keys(m.fields ?? {}).find((k) => k.toLowerCase() === c) ?? ""] ?? "").toLowerCase();
  };
  const files = useMemo(() => {
    const list = here?.search ? found ?? [] : view.project.media.filter((m) => (m.bin ?? null) === bin);
    return [...list].sort((a, b) => {
      const [x, y] = [cell(a, lib.sortColumn), cell(b, lib.sortColumn)];
      const o = typeof x === "number" && typeof y === "number" ? x - y : String(x).localeCompare(String(y));
      return (o || a.id - b.id) * (lib.descending ? -1 : 1);
    });
  }, [view.project.media, bin, found, lib.sortColumn, lib.descending]);
  const folders = bins.filter((b) => (b.parent ?? null) === bin).sort((a, b) => a.name.localeCompare(b.name));
  const path: Bin[] = [];
  for (let b = here; b; b = bins.find((x) => x.id === b!.parent) ?? null) path.unshift(b);
  const chosen = view.libSel ?? [];
  const one = chosen.length === 1 ? view.project.media.find((m) => m.id === chosen[0]) : undefined;
  const pick = (id: number, e: React.MouseEvent) => exec("project.select", { items: e.ctrlKey || e.metaKey ? (chosen.includes(id) ? chosen.filter((x) => x !== id) : [...chosen, id]) : [id] });
  const drop = (e: React.DragEvent, target: number | null) => {
    e.preventDefault();
    const id = Number(e.dataTransfer.getData("application/x-lara-media"));
    if (id) exec("project.move-to-folder", { items: chosen.includes(id) ? chosen : [id], ...(target != null ? { bin: target } : {}) });
  };
  const icons = lib.view === "icon";
  const free = lib.view === "freeform";
  const nextView = lib.view === "list" ? "icon" : lib.view === "icon" ? "freeform" : "list";
  const hasProxies = view.project.media.some((m) => m.proxy);

  return (
    <>
      {!props.mode && (
        <div className="seg">
          <button className={mode === "files" ? "on" : ""} onClick={() => setMode("files")}>Project files</button>
          <button className={mode === "browse" ? "on" : ""} onClick={() => setMode("browse")}>Browse the computer</button>
        </div>
      )}
      {mode === "browse" ? <BrowserPanel view={view} exec={exec} bin={bin} /> : (
        <div className="scroll" onClick={(e) => { if (e.target === e.currentTarget) exec("project.deselect-all"); }}>
          {props.missing > 0 && <div className="banner">{props.missing} file{props.missing === 1 ? " is" : "s are"} missing. <button className="chip" onClick={props.openLink}>Fix…</button></div>}
          <div className="libbar">
            <div className="crumbs">
              <button onClick={() => setBin(null)} onDragOver={(e) => e.preventDefault()} onDrop={(e) => drop(e, null)}>Library</button>
              {path.map((b) => <React.Fragment key={b.id}><span>›</span><button onClick={() => setBin(b.id)} onDragOver={(e) => e.preventDefault()} onDrop={(e) => !b.search && drop(e, b.id)}>{b.name}</button></React.Fragment>)}
            </div>
            <select value={lib.sortColumn} title="Order by" onChange={(e) => exec("project.sort", { column: e.target.value, descending: lib.descending })}>
              {["Name", "Type", "Duration", "Size", "Frame rate", "Status", ...NOTES].map((c) => <option key={c}>{c}</option>)}
            </select>
            <button className="mini" title={lib.descending ? "Largest first" : "Smallest first"} onClick={() => exec("project.sort", { column: lib.sortColumn, descending: !lib.descending })}>{lib.descending ? "↓" : "↑"}</button>
            <button className={"mini" + (icons || free ? " on" : "")} title={`Showing ${free ? "free cards" : icons ? "pictures" : "a list"}. Click for ${nextView === "freeform" ? "free cards" : nextView === "icon" ? "pictures" : "a list"}.`} onClick={() => exec("view.set", { view: nextView })}>{free ? "▤" : icons ? "▦" : "☰"}</button>
            <ViewKeeper view={view} exec={exec} />
          </div>
          <div className="chips" style={{ padding: "0 12px 8px" }}>
            <button className="chip" onClick={() => { const n = window.prompt("Name of the new folder?", "Folder"); if (n) exec("file.new-folder", { name: n, ...(bin != null && !here?.search ? { parent: bin } : {}), ...(chosen.length && !here ? { items: chosen.filter((c) => view.project.media.some((m) => m.id === c)) } : {}) }); }}>+ Folder</button>
            <button className="chip" onClick={() => { const t = window.prompt("Show files whose name contains…"); if (t) exec("file.new-smart-folder", { name: `Search: ${t}`, text: t }); }}>+ Search folder</button>
            {hasProxies && <button className={"chip" + (view.project.proxiesOn ? " on" : "")} title="Play small stand-in files in the preview" onClick={() => exec("media.toggle-proxies")}>Proxies {view.project.proxiesOn ? "on" : "off"}</button>}
            <button className="chip" title="Make small stand-in files for smooth editing" onClick={() => exec("media.create-proxies", chosen.length ? { items: chosen.filter((c) => view.project.media.some((m) => m.id === c)) } : {}).then((r) => r && props.say(`Making ${r.plan.length} proxy file${r.plan.length === 1 ? "" : "s"} in the background.`))}>Make proxies</button>
          </div>
          {view.project.media.length === 0 && bins.length === 0 ? (
            <div className="drop-hint"><Icon name="download" size={26} /><div><b>Drop videos, audio and pictures here</b></div><div>or press Import</div></div>
          ) : (
            free ? (
              <FreeCanvas view={view} exec={exec} bin={bin} folders={here?.search ? [] : folders} files={files} chosen={chosen} pick={pick} open={setBin} onAdd={props.onAdd} />
            ) : (
            <div className={icons ? "grid" : "rows"}>
              {!here?.search && folders.map((b) => (
                <div key={b.id} className={"card folder" + (chosen.includes(b.id) ? " sel" : "")} onClick={(e) => pick(b.id, e)} onDoubleClick={() => setBin(b.id)} onDragOver={(e) => !b.search && e.preventDefault()} onDrop={(e) => !b.search && drop(e, b.id)} title="">
                  <div className="pic"><span style={{ fontSize: 26 }}>{b.search ? "🔍" : "📁"}</span></div>
                  <div className="cap"><span>{b.name}</span>
                    <span>
                      <button className="mini" title="Rename" onClick={(e) => { e.stopPropagation(); const n = window.prompt("New name?", b.name); if (n) exec("project.rename-folder", { bin: b.id, name: n }); }}>✎</button>
                      <button className="mini" title="Delete" onClick={(e) => { e.stopPropagation(); if (b.search || window.confirm(`Delete the folder "${b.name}" and the files inside it?`)) exec(b.search ? "project.delete-smart-folder" : "project.delete", b.search ? { bin: b.id } : { items: [b.id], force: true }); }}>×</button>
                    </span>
                  </div>
                </div>
              ))}
              {files.map((m) => <Card key={m.id} m={m} sel={chosen.includes(m.id)} onPick={(e) => pick(m.id, e)} onAdd={() => props.onAdd(m)} onOpen={() => exec(m.seq ? "sequence.open" : "viewer.open", { item: m.id })} />)}
            </div>
            )
          )}
          {one && <Details m={one} exec={exec} />}
        </div>
      )}
    </>
  );
}

/** Saved ways of showing the library, in ten numbered places. */
function ViewKeeper(props: { view: View; exec: Exec }) {
  const { view, exec } = props;
  const [open, setOpen] = useState(false);
  const presets = view.project.viewPresets ?? {};
  return (
    <span style={{ position: "relative" }}>
      <button className="mini" title="Saved views" onClick={() => setOpen(!open)}>★</button>
      {open && (
        <div className="keeper" onMouseLeave={() => setOpen(false)}>
          {Object.entries(presets).length === 0 && <div style={{ color: "var(--dim)", padding: "4px 8px" }}>No saved views yet.</div>}
          {Object.entries(presets).map(([slot, v]) => (
            <div key={slot} className="krow">
              <button className="name" onClick={() => { exec("view-preset.restore", { slot: Number(slot) }); setOpen(false); }}>{slot}. {v.name}</button>
              <button className="mini" title="Rename" onClick={() => { const n = window.prompt("New name?", v.name); if (n) exec("view-preset.rename", { slot: Number(slot), name: n }); }}>✎</button>
              <button className="mini" title="Replace with the view as it is now" onClick={() => exec("view-preset.save", { slot: Number(slot) })}>⟳</button>
              <button className="mini" title="Delete" onClick={() => exec("view-preset.delete", { slot: Number(slot) })}>×</button>
            </div>
          ))}
          <button className="name" style={{ width: "100%", textAlign: "left", padding: "6px 8px", borderRadius: 5 }} onClick={() => { const n = window.prompt("Name for this view?", ""); if (n !== null) exec("view-preset.save-as", n ? { name: n } : {}); }}>Save this view…</button>
        </div>
      )}
    </span>
  );
}

type FreeCard = { id: number; x: number; y: number; width: number; height: number; size: number };

/** The freeform view: cards that sit where they were put, dragged with the mouse. */
function FreeCanvas(props: { view: View; exec: Exec; bin: number | null; folders: Bin[]; files: Media[]; chosen: number[]; pick: (id: number, e: React.MouseEvent) => void; open: (b: number) => void; onAdd: (m: Media) => void }) {
  const { view, exec, bin } = props;
  const ref = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(600);
  const [cards, setCards] = useState<FreeCard[]>([]);
  const [drag, setDrag] = useState<{ id: number; dx: number; dy: number } | null>(null);
  const opts = view.project.freeform?.options;
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setWidth(Math.max(300, el.clientWidth)));
    ro.observe(el);
    setWidth(Math.max(300, el.clientWidth));
    return () => ro.disconnect();
  }, []);
  const watch = JSON.stringify([view.project.media.map((m) => m.id), view.project.bins.map((b) => b.id), props.files.map((f) => f.id), JSON.stringify(view.project.freeform)]);
  useEffect(() => {
    let live = true;
    api.run("board.layout", { ...(bin != null ? { bin } : {}), width }).then((r) => live && setCards(r.result.cards)).catch(() => {});
    return () => { live = false; };
  }, [bin, width, watch]);
  const media = new Map(view.project.media.map((m) => [m.id, m]));
  const folder = new Map(view.project.bins.map((b) => [b.id, b]));
  const bottom = cards.reduce((m, c) => Math.max(m, c.y + c.height), 0) + 40;

  function press(e: React.MouseEvent, c: FreeCard) {
    if (e.button !== 0) return;
    props.pick(c.id, e);
    const sx = e.clientX, sy = e.clientY;
    const move = (ev: MouseEvent) => setDrag({ id: c.id, dx: ev.clientX - sx, dy: ev.clientY - sy });
    const up = (ev: MouseEvent) => {
      window.removeEventListener("mousemove", move);
      window.removeEventListener("mouseup", up);
      setDrag(null);
      const dx = ev.clientX - sx, dy = ev.clientY - sy;
      if (Math.abs(dx) + Math.abs(dy) < 4) return;
      const items = props.chosen.includes(c.id) ? props.chosen.filter((i) => cards.some((k) => k.id === i)) : [c.id];
      exec("board.move", { items: [c.id, ...items.filter((i) => i !== c.id)], x: c.x + dx, y: c.y + dy, width });
    };
    window.addEventListener("mousemove", move);
    window.addEventListener("mouseup", up);
  }

  return (
    <div ref={ref} className="free" style={{ height: bottom }} onClick={(e) => { if (e.target === e.currentTarget) exec("project.deselect-all"); }}>
      {cards.map((c) => {
        const m = media.get(c.id);
        const f = folder.get(c.id);
        if (!m && !f) return null;
        const moving = drag?.id === c.id || (drag && props.chosen.includes(drag.id) && props.chosen.includes(c.id));
        return (
          <div key={c.id} className={"freecard" + (props.chosen.includes(c.id) ? " sel" : "") + (moving ? " drag" : "")}
            style={{ left: c.x + (moving ? drag!.dx : 0), top: c.y + (moving ? drag!.dy : 0), width: c.width, height: c.height }}
            onMouseDown={(e) => press(e, c)}
            onDoubleClick={() => (f ? props.open(f.id) : m && exec(m.seq ? "sequence.open" : "viewer.open", { item: m.id }))}>
            <FreePic m={m} folder={!!f} />
            {opts?.showNames !== false && <div className="cap"><span>{(m ?? f)!.name}</span>{opts?.showDurations && m && <span>{mmss(sec(m.duration))}</span>}</div>}
            {m && <button className="add" title="Add to the timeline" onMouseDown={(e) => e.stopPropagation()} onClick={() => props.onAdd(m)}><Icon name="plus" size={14} /></button>}
          </div>
        );
      })}
    </div>
  );
}

function FreePic({ m, folder }: { m?: Media; folder: boolean }) {
  const [pic, setPic] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    if (m && m.kind !== "audio") thumbUrl(m.id, m.poster != null ? sec(m.poster) : Math.min(1, sec(m.duration) / 2), 160, m.path).then((u) => live && setPic(u)).catch(() => {});
    return () => { live = false; };
  }, [m?.id, m?.path, m?.poster]);
  return <div className="pic" style={pic ? { backgroundImage: `url(${pic})` } : undefined}>{folder ? <span style={{ fontSize: 30 }}>📁</span> : !pic && m?.kind === "audio" ? <Icon name="sound" size={22} /> : null}</div>;
}

function Card({ m, sel, onPick, onAdd, onOpen }: { m: Media; sel: boolean; onPick: (e: React.MouseEvent) => void; onAdd: () => void; onOpen: () => void }) {
  const [pic, setPic] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    if (m.kind !== "audio") thumbUrl(m.id, m.poster != null ? sec(m.poster) : Math.min(1, sec(m.duration) / 2), 120, m.path).then((u) => live && setPic(u)).catch(() => {});
    return () => { live = false; };
  }, [m.id, m.path, m.poster]);
  return (
    <div className={"card" + (sel ? " sel" : "")} draggable onClick={onPick} onDragStart={(e) => { e.dataTransfer.setData("application/x-lara-media", String(m.id)); e.dataTransfer.effectAllowed = "copyMove"; }} onDoubleClick={m.seq ? onOpen : onAdd} title={`${m.name}\n${m.path}\nDrag to the timeline, or double-click to add at the end`}>
      <div className="pic" style={pic ? { backgroundImage: `url(${pic})` } : undefined}>{!pic && <Icon name={m.kind === "audio" ? "note" : m.kind === "image" ? "image" : "film"} size={26} />}</div>
      {m.offline && <span className="badge bad">Offline</span>}
      {!m.offline && m.proxy && <span className="badge">Proxy</span>}
      <button className="add" onClick={(e) => { e.stopPropagation(); onAdd(); }} title="Add to the end of the timeline"><Icon name="plus" size={15} /></button>
      <button className="add" style={{ right: 36 }} onClick={(e) => { e.stopPropagation(); onOpen(); }} title="Open in source monitor"><Icon name="film" size={14} /></button>
      <div className="cap"><span>{m.name}</span><span>{m.kind === "image" ? "" : mmss(sec(m.duration))}</span></div>
    </div>
  );
}

/** Notes about one file, its marked part and how it is stored. */
function Details({ m, exec }: { m: Media; exec: Exec }) {
  const set = (field: string, value: string) => exec("metadata.set", { item: m.id, field, value });
  return (
    <div className="sec" style={{ margin: 12 }} key={m.id}>
      <h4>About this file</h4>
      <div className="dim" style={{ fontSize: 12, wordBreak: "break-all" }}>{m.path}</div>
      <div className="field"><label>Name</label><input defaultValue={m.name} onBlur={(e) => e.target.value && e.target.value !== m.name && set("Name", e.target.value)} /></div>
      {NOTES.map((n) => (
        <div className="field" key={n}><label>{n}</label>
          <input defaultValue={m.fields?.[n] ?? ""} onBlur={(e) => e.target.value !== (m.fields?.[n] ?? "") && set(n, e.target.value)} onKeyDown={(e) => e.key === "Enter" && (e.target as HTMLInputElement).blur()} />
        </div>
      ))}
      {m.kind !== "image" && (
        <div className="chips">
          <span className="dim">Part to use: {m.markIn != null ? sec(m.markIn).toFixed(1) : "start"} – {m.markOut != null ? sec(m.markOut).toFixed(1) : "end"}</span>
          <button className="chip" onClick={() => exec("project.set-marks", { item: m.id, in: null, out: null }).catch?.(() => {})}>Clear</button>
        </div>
      )}
      <div className="chips">
        <button className="chip" onClick={() => exec("media.make-offline", { items: [m.id] })}>Set aside (offline)</button>
        {m.proxy && <button className="chip" onClick={() => exec("media.detach-proxies", { items: [m.id] })}>Forget proxy</button>}
        <button className="chip" onClick={async () => { const p = (await open({})) as string | null; if (p) exec("media.relink", { item: m.id, path: p, force: false }); }}>Link to another file…</button>
      </div>
    </div>
  );
}

// ---- browsing the computer --------------------------------------------------------------------

type Entry = { name: string; path: string; kind: string; size: number | null; modified: number | null };

function BrowserPanel(props: { view: View; exec: Exec; bin: number | null }) {
  const { exec } = props;
  const [path, setPath] = useState("");
  const [entries, setEntries] = useState<Entry[]>([]);
  const [places, setPlaces] = useState<{ name: string; path: string }[]>([]);
  const [chosen, setChosen] = useState<string[]>([]);
  const [seqs, setSeqs] = useState<{ pattern: string; pictures: number }[]>([]);
  const [filter, setFilter] = useState("all");
  const [asSeq, setAsSeq] = useState(false);
  const [canBack, setCanBack] = useState(false);
  const [canFwd, setCanFwd] = useState(false);
  const [text, setText] = useState("");
  const load = useCallback(async (p?: string, types?: string) => {
    const r = await api.run("browse.list", { ...(p ? { path: p } : {}), ...(types ? { fileTypes: types } : {}) }).catch(() => null);
    if (r) { setEntries(r.result.entries); setSeqs(r.result.sequences); setPath(r.result.path); setText(r.result.path); }
  }, []);
  useEffect(() => {
    api.run("browse.roots", {}).then((r) => {
      const fav = (r.result.favorites as string[]).map((f) => ({ name: f.split("/").pop() || f, path: f }));
      setPlaces([...(r.result.places ?? []), ...fav]);
      if (!r.result.current) { const p = (r.result.places ?? []).find((x: any) => x.name === "Videos") ?? (r.result.places ?? [])[0]; if (p) go({ path: p.path }); }
      else load(r.result.current);
    }).catch(() => {});
    api.run("browse.settings", {}).then((r) => { setFilter(r.result.fileTypes); setAsSeq(r.result.importAsImageSequence); });
  }, []);
  async function go(arg: Record<string, unknown>) {
    const r = await exec("browse.navigate", arg);
    if (r) { setCanBack(r.canGoBack); setCanFwd(r.canGoForward); setChosen([]); load(r.path); }
  }
  const importable = (e: Entry) => ["video", "audio", "image"].includes(e.kind);
  return (
    <div className="scroll">
      <div className="libbar">
        <button className="mini" disabled={!canBack} title="Back" onClick={() => go({ back: true })}>←</button>
        <button className="mini" disabled={!canFwd} title="Forward" onClick={() => go({ forward: true })}>→</button>
        <button className="mini" title="Up one folder" onClick={() => go({ up: true })}>↑</button>
        <input value={text} onChange={(e) => setText(e.target.value)} onKeyDown={(e) => e.key === "Enter" && go({ path: text })} style={{ flex: 1 }} />
        <button className="mini" title="Keep this folder as a favourite" onClick={() => exec("browse.favorite", {}).then(() => api.run("browse.roots", {}).then((r) => setPlaces([...(r.result.places ?? []), ...(r.result.favorites as string[]).map((f) => ({ name: f.split("/").pop() || f, path: f }))])))}>★</button>
      </div>
      <div className="libbar">
        <select value="" onChange={(e) => e.target.value && go({ path: e.target.value })}><option value="">Places…</option>{places.map((p) => <option key={p.path} value={p.path}>{p.name}</option>)}</select>
        <select value={filter} onChange={(e) => { setFilter(e.target.value); exec("browse.settings", { fileTypes: e.target.value }); load(path, e.target.value); }}>
          {["all", "video", "audio", "image", "project", "caption"].map((f) => <option key={f}>{f}</option>)}
        </select>
      </div>
      <div className="rows">
        {entries.map((e) => (
          <div key={e.path} className={"row" + (chosen.includes(e.path) ? " sel" : "")} onClick={() => e.kind === "folder" ? undefined : setChosen(chosen.includes(e.path) ? chosen.filter((x) => x !== e.path) : [...chosen, e.path])} onDoubleClick={() => e.kind === "folder" && go({ path: e.path })}>
            <span className="kind">{e.kind === "folder" ? "📁" : e.kind === "video" ? "🎞" : e.kind === "audio" ? "♪" : e.kind === "image" ? "▣" : "·"}</span>
            <span className="lname" style={{ opacity: importable(e) || e.kind === "folder" ? 1 : 0.5 }}>{e.name}</span>
            <span className="dim">{e.size != null && e.kind !== "folder" ? `${(e.size / 1e6).toFixed(1)} MB` : ""}</span>
          </div>
        ))}
        {entries.length === 0 && <div className="dim" style={{ padding: 12 }}>Nothing here{filter !== "all" ? ` of this kind (${filter})` : ""}.</div>}
      </div>
      <div className="chips" style={{ padding: 12 }}>
        <button className="chip" onClick={() => setChosen(entries.filter(importable).map((e) => e.path))}>Choose all media</button>
        <button className="chip" onClick={() => setChosen([])}>Choose none</button>
        {seqs.length > 0 && <label style={{ display: "flex", gap: 6, alignItems: "center" }}><input type="checkbox" checked={asSeq} onChange={(e) => { setAsSeq(e.target.checked); exec("browse.settings", { importAsImageSequence: e.target.checked }); }} /> Numbered pictures as one video ({seqs.length})</label>}
        <button className="btn accent" disabled={chosen.length === 0} onClick={async () => { const r = await exec("browse.import", { paths: chosen, imageSequence: asSeq, ...(props.bin != null ? { bin: props.bin } : {}) }); if (r) setChosen([]); }}>Bring in {chosen.length || ""}</button>
        <button className="chip" disabled={chosen.length !== 1} onClick={() => exec("browse.open-in-source", { path: chosen[0] })}>Look at it</button>
      </div>
    </div>
  );
}

// ---- dialogs --------------------------------------------------------------------------------

function Modal(props: { title: string; onClose: () => void; children: React.ReactNode; wide?: boolean }) {
  useEscape(props.onClose);
  return (
    <div className="modal" onClick={props.onClose}>
      <div className="dialog" style={props.wide ? { width: 640 } : undefined} onClick={(e) => e.stopPropagation()}>
        <div style={{ display: "flex", alignItems: "center" }}><h3 style={{ margin: 0, flex: 1 }}>{props.title}</h3><button className="mini" onClick={props.onClose}>×</button></div>
        {props.children}
      </div>
    </div>
  );
}

/** Find the files that went missing and link them again. */
export function LinkDialog(props: { exec: Exec; onClose: () => void; refresh: () => void }) {
  const [list, setList] = useState<{ id: number; name: string; path: string; usedByClips: number }[]>([]);
  const reload = useCallback(() => api.run("media.find-missing", {}).then((r) => { setList(r.result.missing); props.refresh(); }).catch(() => {}), []);
  useEffect(() => { reload(); }, []);
  return (
    <Modal title="Missing files" onClose={props.onClose} wide>
      {list.length === 0 ? <div className="dim">No missing files.</div> : (
        <>
          <div className="dim">These files have moved or been deleted.</div>
          <div className="layers" style={{ maxHeight: 260 }}>
            {list.map((m) => (
              <div key={m.id} className="layer" style={{ cursor: "default" }}>
                <span className="lname" title={m.path}>{m.name} <span className="dim">({m.usedByClips} clip{m.usedByClips === 1 ? "" : "s"})</span></span>
                <button className="chip" onClick={async () => { const p = (await open({})) as string | null; if (p) { await props.exec("media.relink", { item: m.id, path: p }); reload(); } }}>Locate…</button>
                <button className="chip" onClick={async () => { await props.exec("media.make-offline", { items: [m.id] }); reload(); }}>Set aside</button>
              </div>
            ))}
          </div>
          <div className="chips">
            <button className="chip" onClick={async () => { const f = (await open({ directory: true })) as string | null; if (f) { const r = await props.exec("media.auto-relink", { folder: f }); if (r) alert(`Linked ${r.linked} file${r.linked === 1 ? "" : "s"}.${r.notLinked ? ` ${r.notLinked} could not be found or did not match.` : ""}`); reload(); } }}>Look in a folder…</button>
            <button className="chip" onClick={async () => { await props.exec("media.offline-all"); reload(); }}>Set them all aside</button>
          </div>
        </>
      )}
    </Modal>
  );
}

type Row = { command: string; title: string; group: string; custom: boolean; keys: string[]; bindings: { keys: string; panel: string }[] };

/** Every command and its keys, with a way to change them. */
export function ShortcutsDialog(props: { exec: Exec; onClose: () => void; say: (t: string, bad?: boolean) => void }) {
  const [rows, setRows] = useState<Row[]>([]);
  const [q, setQ] = useState("");
  const [only, setOnly] = useState(false);
  const [capture, setCapture] = useState<string | null>(null);
  const [panel, setPanel] = useState("global");
  const [presets, setPresets] = useState<string[]>([]);
  const reload = useCallback(async () => {
    const r = await api.run("shortcut.list", { ...(q ? { query: q } : {}), ...(only ? { assigned: true } : {}) });
    setRows(r.result.shortcuts.slice(0, 300));
    const p = await api.run("shortcut.presets", {});
    setPresets(p.result.presets.map((x: any) => x.name));
  }, [q, only]);
  useEffect(() => { const t = setTimeout(reload, 150); return () => clearTimeout(t); }, [reload]);
  // The next key press is the new shortcut.
  useEffect(() => {
    if (!capture) return;
    const on = async (e: KeyboardEvent) => {
      e.preventDefault(); e.stopPropagation();
      if (e.key === "Escape") { setCapture(null); return; }
      if (["Control", "Shift", "Alt", "Meta"].includes(e.key)) return;
      const keys = fromEvent(e);
      setCapture(null);
      if (!keys) { props.say("That key cannot be used.", true); return; }
      const r = await props.exec("shortcut.set", { command: capture, keys, panel });
      if (r) props.say(r.tookFrom.length ? `${keys} now runs this. It was taken from ${r.tookFrom.length} other command${r.tookFrom.length === 1 ? "" : "s"}.` : `${keys} is set.`);
      reload();
    };
    window.addEventListener("keydown", on, true);
    return () => window.removeEventListener("keydown", on, true);
  }, [capture, panel]);
  return (
    <Modal title="Keyboard shortcuts" onClose={props.onClose} wide>
      <div className="row2">
        <input placeholder="Search commands or keys" value={q} onChange={(e) => setQ(e.target.value)} />
        <select value={panel} onChange={(e) => setPanel(e.target.value)} title="Where a new shortcut works">
          {["global", "timeline", "library", "viewer"].map((p) => <option key={p} value={p}>{p === "global" ? "Works everywhere" : `Only in the ${p}`}</option>)}
        </select>
      </div>
      <div className="chips">
        <label style={{ display: "flex", gap: 6, alignItems: "center" }}><input type="checkbox" checked={only} onChange={(e) => setOnly(e.target.checked)} /> Only commands with keys</label>
        <button className="chip" onClick={async () => { await props.exec("shortcut.undo"); reload(); }}>Undo</button>
        <button className="chip" onClick={async () => { await props.exec("shortcut.redo"); reload(); }}>Redo</button>
        <select value="" onChange={async (e) => { if (e.target.value) { await props.exec("shortcut.load-preset", { name: e.target.value }); reload(); } }}><option value="">Use a set…</option>{presets.map((p) => <option key={p}>{p}</option>)}</select>
        <button className="chip" onClick={async () => { const n = window.prompt("Name for this set of shortcuts?"); if (n) { await props.exec("shortcut.save-preset", { name: n }); reload(); } }}>Save as a set…</button>
        <button className="chip" onClick={async () => { const p = await save({ defaultPath: "lara-shortcuts.json", filters: [{ name: "Shortcuts", extensions: ["json"] }] }); if (p) props.exec("shortcut.export", { path: p }); }}>Export…</button>
        <button className="chip" onClick={async () => { const p = (await open({ filters: [{ name: "Shortcuts", extensions: ["json"] }] })) as string | null; if (p) { await props.exec("shortcut.import", { path: p }); reload(); } }}>Import…</button>
        <button className="chip" onClick={async () => { const r = await props.exec("shortcut.audit"); if (r) alert(`${r.withKeys} of ${r.commands} commands have keys. You changed ${r.changed}.\n${r.conflicts.length} key${r.conflicts.length === 1 ? " is" : "s are"} used twice${r.conflicts.length ? ": " + r.conflicts.map((c: any) => c.keys).join(", ") : ""}.`); }}>Check</button>
      </div>
      <div className="layers" style={{ maxHeight: 340 }}>
        {rows.map((r) => (
          <div key={r.command} className="layer" style={{ cursor: "default" }}>
            <span className="lname" title={r.command}>{r.title} <span className="dim">· {r.group}</span></span>
            {r.bindings.map((b, i) => <kbd key={i} className="kbd" title={b.panel === "global" ? "Works everywhere" : `Only in the ${b.panel}`}>{keyText(b.keys)}{b.panel !== "global" ? ` (${b.panel})` : ""}</kbd>)}
            <button className={"chip" + (capture === r.command ? " on" : "")} onClick={() => setCapture(capture === r.command ? null : r.command)}>{capture === r.command ? "Press keys… (Esc stops)" : r.keys.length ? "Change" : "Set"}</button>
            {r.keys.length > 0 && <button className="mini" title="Remove its keys" onClick={async () => { await props.exec("shortcut.clear", { command: r.command }); reload(); }}>×</button>}
          </div>
        ))}
      </div>
    </Modal>
  );
}

type Pref = { key: string; category: string; kind: string; value: unknown; changed: boolean; help: string; min: number; max: number };

/** A number or a word, kept until it is left, so half-typed values are not sent. */
function PrefInput(props: { p: Pref; onSet: (v: number | string) => void }) {
  const { p } = props;
  const [text, setText] = useState(String(p.value));
  useEffect(() => setText(String(p.value)), [p.value]);
  const number = p.kind === "number";
  const commit = () => {
    if (text === String(p.value)) return;
    if (number) { const n = Number(text); if (Number.isFinite(n)) props.onSet(Math.min(p.max, Math.max(p.min, n))); else setText(String(p.value)); }
    else props.onSet(text);
  };
  return <input type={number ? "number" : "text"} min={number ? p.min : undefined} max={number ? p.max : undefined} value={text} onChange={(e) => setText(e.target.value)} onBlur={commit} onKeyDown={(e) => { if (e.key === "Enter") commit(); }} />;
}

/** The person's own settings. */
export function PrefsDialog(props: { exec: Exec; onClose: () => void }) {
  const [list, setList] = useState<Pref[]>([]);
  const reload = useCallback(() => api.run("settings.get", {}).then((r) => setList(r.result.preferences)), []);
  useEffect(() => { reload(); }, []);
  return (
    <Modal title="Preferences" onClose={props.onClose}>
      <div className="layers" style={{ maxHeight: 360 }}>
        {list.map((p) => (
          <div key={p.key} className="field" style={{ padding: "6px 4px" }}>
            {p.kind === "bool" ? (
              <label style={{ display: "flex", gap: 8, alignItems: "center" }}><input type="checkbox" checked={!!p.value} onChange={async (e) => { await props.exec("settings.set", { key: p.key, value: e.target.checked }); reload(); }} /> {p.help}</label>
            ) : (
              <>
                <label>{p.help}</label>
                <PrefInput p={p} onSet={async (v) => { await props.exec("settings.set", { key: p.key, value: v }).catch(() => {}); reload(); }} />
              </>
            )}
          </div>
        ))}
      </div>
      <div className="chips" style={{ justifyContent: "flex-end" }}>
        <button className="chip" onClick={async () => { await props.exec("settings.reset"); reload(); }}>Put everything back</button>
        <button className="btn accent" onClick={props.onClose}>Done</button>
      </div>
    </Modal>
  );
}

/** Notes about the project and a summary of what is in it. */
export function ProjectDialog(props: { exec: Exec; onClose: () => void; view: View }) {
  const [info, setInfo] = useState<any>(null);
  useEffect(() => { api.run("project.inspect", {}).then((r) => setInfo(r.result)); }, [props.view.revision]);
  return (
    <Modal title="About this project" onClose={props.onClose}>
      {info && (
        <div className="dim" style={{ lineHeight: 1.7 }}>
          {info.width} × {info.height}, {info.fps.toFixed(2)} frames a second · {info.duration.toFixed(1)} s on the timeline<br />
          {info.files} files ({info.video} video, {info.sound} sound, {info.pictures} pictures), {info.unused} not used · {info.clips} clips<br />
          {info.offline > 0 && <>{info.offline} set aside · </>}{info.withProxies} with proxies · {info.folders.length} folders
        </div>
      )}
      <div className="field"><label>Notes</label>
        <textarea rows={6} defaultValue={props.view.project.notes} onBlur={(e) => e.target.value !== props.view.project.notes && props.exec("project.set-notes", { text: e.target.value })} />
      </div>
      <div className="field"><label>When files are brought in</label>
        <label style={{ display: "flex", gap: 8, alignItems: "center" }}><input type="checkbox" checked={props.view.project.ingest.enabled} onChange={(e) => props.exec("project.ingest-settings", { enabled: e.target.checked, ...(e.target.checked && !props.view.project.ingest.destination && ["copy", "transcode", "copyAndCreateProxies"].includes(props.view.project.ingest.action) ? { action: "createProxies" } : {}) })} /> Do something with each new file</label>
        <select value={props.view.project.ingest.action} onChange={async (e) => {
          const needsFolder = ["copy", "transcode", "copyAndCreateProxies"].includes(e.target.value);
          let dest = props.view.project.ingest.destination;
          if (needsFolder && !dest) dest = ((await open({ directory: true })) as string | null) ?? "";
          if (needsFolder && !dest) return;
          props.exec("project.ingest-settings", { action: e.target.value, ...(dest ? { destination: dest } : {}) });
        }}>
          <option value="copy">Copy it into a folder</option><option value="transcode">Convert it into a folder (ProRes)</option><option value="createProxies">Make a proxy</option><option value="copyAndCreateProxies">Copy it and make a proxy</option>
        </select>
        {props.view.project.ingest.destination && <div className="dim" style={{ fontSize: 12 }}>Folder: {props.view.project.ingest.destination}</div>}
      </div>
      <div className="chips" style={{ justifyContent: "flex-end" }}><button className="btn accent" onClick={props.onClose}>Done</button></div>
    </Modal>
  );
}

/** Work going on in the background, with a way to stop it. */
export function JobsChip(props: { exec: Exec }) {
  const [jobs, setJobs] = useState<{ id: number; title: string; state: string; progress: number; message: string }[]>([]);
  const [show, setShow] = useState(false);
  const timer = useRef<number>();
  useEffect(() => {
    const tick = () => api.run("jobs.list", {}).then((r) => setJobs(r.result.jobs)).catch(() => {});
    tick();
    timer.current = window.setInterval(tick, 1500);
    return () => window.clearInterval(timer.current);
  }, []);
  const running = jobs.filter((j) => j.state === "running");
  if (jobs.length === 0) return null;
  return (
    <div style={{ position: "relative" }}>
      <button className={"btn" + (running.length ? " on" : "")} onClick={() => setShow(!show)} title="Work going on in the background">{running.length ? `Working… (${running.length})` : "Jobs"}</button>
      {show && (
        <div className="menu-pop" style={{ right: 0, left: "auto", minWidth: 320, padding: 8 }} onMouseLeave={() => setShow(false)}>
          {jobs.slice(-8).reverse().map((j) => (
            <div key={j.id} style={{ display: "flex", flexDirection: "column", gap: 4, padding: "6px 8px" }}>
              <div style={{ display: "flex", gap: 8 }}><b style={{ flex: 1 }}>{j.title}</b><span className="dim">{j.state}</span>{j.state === "running" && <button className="chip" onClick={() => props.exec("jobs.cancel", { job: j.id })}>Stop</button>}</div>
              {j.state === "running" && <progress value={j.progress} max={1} style={{ width: "100%" }} />}
              {j.message && <div className="dim" style={{ fontSize: 12 }}>{j.message}</div>}
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
