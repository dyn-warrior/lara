import React, { useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { sec, View } from "./api";
import { Icon } from "./icons";

type Exec = (id: string, params?: Record<string, unknown>) => Promise<any>;
type Say = (t: string, bad?: boolean) => void;

export type Item = {
  source: string; id: string; kind: "video" | "image" | "audio"; title?: string; by?: string; thumb?: string; preview?: string; url?: string;
  seconds?: number | null; width?: number; height?: number; licence?: string; credit?: string; page?: string; ext?: string;
};
export type Kind = "video" | "image" | "gif" | "music" | "sfx";

const KIND_LABEL: Record<Kind, string> = { video: "Video", image: "Pictures", gif: "GIFs", music: "Music", sfx: "Sound effects" };
const STARTERS: Record<Kind, string[]> = {
  video: ["city night", "ocean waves", "people walking", "coffee", "nature drone", "office", "sunset", "crowd cheering"],
  image: ["mountains", "texture paper", "abstract background", "food", "space", "portrait"],
  gif: ["cat", "dance", "explosion", "thumbs up", "laughing", "fireworks"],
  music: ["cinematic", "upbeat", "lofi", "calm piano", "epic", "corporate", "acoustic", "hip hop"],
  sfx: ["whoosh", "hit", "riser", "click", "applause", "rain", "door", "glitch"],
};
const LONG = 60;
const mmss = (s?: number | null) => (s == null ? "" : `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, "0")}`);
const sourceName: Record<string, string> = { pexels: "Pexels", pixabay: "Pixabay", openverse: "Openverse", freesound: "Freesound", youtube: "YouTube (CC BY)", archive: "Internet Archive", commons: "Wikimedia Commons", nasa: "NASA" };

/** Download a result into the project, bring it into the library (licence and credit noted). Gives the media id. */
export async function fetchItem(item: Item, range?: [number, number]): Promise<number> {
  const r = await invoke<{ media: number; credit: string }>("browse_add", { item, start: range?.[0] ?? null, end: range?.[1] ?? null });
  return r.media;
}

/** The track to put a result on at `at`: pictures and video into the main video track; sound on an audio track
 * with room there (a new one when none has). */
async function placeAt(view: View, exec: Exec, media: number, kind: Item["kind"], at: number) {
  if (kind !== "audio") return exec("clip.add", { media, at, mode: "insert" });
  const free = view.project.seq.tracks.find((t) => t.kind === "audio" && !t.locked && t.clips.every((c) => sec(c.start + c.dur) <= at || sec(c.start) >= at + 2));
  if (free) return exec("clip.add", { media, at, track: free.id, mode: "overwrite" });
  const before = new Set(view.project.seq.tracks.map((t) => t.id));
  await exec("track.add", { kind: "audio" });
  const after = await invoke<View>("view");
  const added = after.project.seq.tracks.find((t) => t.kind === "audio" && !before.has(t.id));
  return exec("clip.add", { media, at, ...(added ? { track: added.id, mode: "overwrite" } : { mode: "insert" }) });
}

/** A result dropped on a timeline track: downloaded, then placed where it was dropped. */
export async function dropStock(e: React.DragEvent, track: number, at: number, insert: boolean, exec: Exec) {
  const raw = e.dataTransfer.getData("application/x-lara-stock");
  if (!raw) return false;
  const { item, range } = JSON.parse(raw) as { item: Item; range?: [number, number] };
  window.dispatchEvent(new CustomEvent("lara-toast", { detail: { text: `Downloading ${item.title || "it"}…` } }));
  try {
    const media = await fetchItem(item, range);
    await exec("clip.add", { media, at, track, mode: insert ? "insert" : "overwrite" });
  } catch (err) {
    window.dispatchEvent(new CustomEvent("lara-toast", { detail: { text: String(err), bad: true } }));
  }
  return true;
}

/** Free stock to search and drop on the timeline: video, pictures and GIFs, or music and sound effects. */
export function StockBrowser(props: { kinds: Kind[]; view: View; exec: Exec; say: Say; playhead: number }) {
  const [kind, setKind] = useState<Kind>(props.kinds[0]);
  const [q, setQ] = useState("");
  const [searched, setSearched] = useState("");
  const [busy, setBusy] = useState(false);
  const [list, setList] = useState<Item[]>([]);
  const [notes, setNotes] = useState<string[]>([]);
  const [page, setPage] = useState(1);
  const [adding, setAdding] = useState("");
  const [ranging, setRanging] = useState<{ item: Item; from: number; to: number } | null>(null);
  const [playing, setPlaying] = useState<string | null>(null);
  const audio = useMemo(() => new Audio(), []);
  useEffect(() => () => { audio.pause(); }, [audio]);
  const tall = props.view.project.seq.height > props.view.project.seq.width;
  const key = (i: Item) => i.source + ":" + i.id;

  const go = async (query = q, k = kind, p = 1) => {
    if (!query.trim()) return;
    setQ(query); setSearched(query); setBusy(true);
    if (p === 1) { setList([]); setNotes([]); }
    try {
      const r = await invoke<{ results: Item[]; notes: string[] }>("browse_search", { kind: k, query, page: p, portrait: tall });
      setList((old) => (p === 1 ? r.results : [...old, ...r.results.filter((x) => !old.some((o) => key(o) === key(x)))]));
      setNotes(r.notes);
      setPage(p);
    } catch (e) { setNotes([String(e)]); }
    setBusy(false);
  };
  const switchKind = (k: Kind) => { setKind(k); audio.pause(); setPlaying(null); if (searched) go(searched, k, 1); else { setList([]); setNotes([]); } };

  const add = async (item: Item, range?: [number, number]) => {
    setAdding(key(item));
    try {
      const media = await fetchItem(item, range);
      await placeAt(await invoke<View>("view"), props.exec, media, item.kind, props.playhead);
      props.say(item.licence?.includes("credit") ? `Added. Credit: ${item.credit}` : "Added at the playhead.");
    } catch (e) { props.say(String(e), true); }
    setAdding(""); setRanging(null);
  };
  const toLibrary = async (item: Item) => {
    setAdding(key(item));
    try { await fetchItem(item); props.say("Added to the library."); } catch (e) { props.say(String(e), true); }
    setAdding("");
  };
  const clicked = (item: Item) => {
    if (item.kind === "video" && (item.seconds ?? 0) > LONG && ["youtube", "archive", "commons", "nasa"].includes(item.source)) setRanging({ item, from: 0, to: 15 });
    else add(item);
  };
  const listen = (i: Item) => {
    if (playing === key(i)) { audio.pause(); setPlaying(null); return; }
    if (!i.preview) return;
    audio.src = i.preview; audio.play().catch(() => {}); setPlaying(key(i));
    audio.onended = () => setPlaying(null);
  };
  const drag = (e: React.DragEvent, item: Item) => {
    e.dataTransfer.setData("application/x-lara-stock", JSON.stringify({ item, range: (item.seconds ?? 0) > LONG && item.kind === "video" ? [0, 15] : undefined }));
    e.dataTransfer.effectAllowed = "copy";
  };
  const audioKind = kind === "music" || kind === "sfx";

  return (
    <div className="pscroll">
      {props.kinds.length > 1 && <div className="kindtabs">{props.kinds.map((k) => <button key={k} className={kind === k ? "on" : ""} onClick={() => switchKind(k)}>{KIND_LABEL[k]}</button>)}</div>}
      <div className="psearch">
        <Icon name="search" size={14} />
        <input value={q} placeholder={`Search free ${KIND_LABEL[kind].toLowerCase()}…`} onChange={(e) => setQ(e.target.value)} onKeyDown={(e) => e.key === "Enter" && go()} />
        <button className="pbtn" disabled={busy} onClick={() => go()}>{busy ? "Searching…" : "Search"}</button>
      </div>
      <div className="chips pchips">{STARTERS[kind].map((s) => <button key={s} className="chip" onClick={() => go(s)}>{s}</button>)}</div>
      {ranging && (
        <div className="rangebox">
          <b>{ranging.item.title}</b> is {mmss(ranging.item.seconds)} long. Take only part of it:
          <div className="row">from <input type="number" min={0} step={1} value={ranging.from} onChange={(e) => setRanging({ ...ranging, from: Number(e.target.value) })} /> s to <input type="number" min={1} step={1} value={ranging.to} onChange={(e) => setRanging({ ...ranging, to: Number(e.target.value) })} /> s
            <button className="pbtn" disabled={!!adding || ranging.to <= ranging.from} onClick={() => add(ranging.item, [ranging.from, ranging.to])}>{adding ? "Downloading…" : "Add"}</button>
            <button className="pbtn" onClick={() => setRanging(null)}>Cancel</button>
            {ranging.item.page && <button className="link" onClick={() => invoke("open_web", { url: ranging.item.page })}>Watch it first</button>}
          </div>
        </div>
      )}
      {audioKind ? (
        <div className="rowsx">
          {list.map((t) => (
            <div key={key(t)} className="rowx" draggable onDragStart={(e) => drag(e, t)} title={`${t.title ?? ""}\n${t.licence ?? ""}\n${t.credit ?? ""}\nDrag to the timeline, or Add`}>
              <button className={"playb" + (playing === key(t) ? " on" : "")} disabled={!t.preview} onClick={() => listen(t)} title="Listen"><Icon name={playing === key(t) ? "pause" : "play"} size={13} /></button>
              <div className="rtext"><b>{t.title}</b><span>{[t.by, mmss(t.seconds), sourceName[t.source] ?? t.source, t.licence].filter(Boolean).join(" · ")}</span></div>
              <button className="pbtn" disabled={!!adding} onClick={() => add(t)}>{adding === key(t) ? "…" : "Add"}</button>
            </div>
          ))}
        </div>
      ) : (
        <div className="tiles media">
          {list.map((f) => <Tile key={key(f)} f={f} busy={adding === key(f)} disabled={!!adding} onAdd={() => clicked(f)} onLibrary={() => toLibrary(f)} onDrag={(e) => drag(e, f)} />)}
        </div>
      )}
      {list.length > 0 && <button className="pbtn wide" disabled={busy} onClick={() => go(searched, kind, page + 1)}>{busy ? "Loading…" : "More results"}</button>}
      {notes.length > 0 && <div className="pnote">{notes.join(" ")}</div>}
      {list.length === 0 && !busy && (
        <div className="pempty">
          {kind === "video" && "Pexels, Pixabay, YouTube (CC BY), Internet Archive, Wikimedia Commons, NASA."}
          {kind === "image" && "Openverse, Wikimedia Commons, Pexels, Pixabay."}
          {kind === "gif" && "Wikimedia Commons, Openverse."}
          {kind === "music" && "Openverse."}
          {kind === "sfx" && "Freesound, Openverse."}
        </div>
      )}
    </div>
  );
}

function Tile({ f, busy, disabled, onAdd, onLibrary, onDrag }: { f: Item; busy: boolean; disabled: boolean; onAdd: () => void; onLibrary: () => void; onDrag: (e: React.DragEvent) => void }) {
  const [hover, setHover] = useState(false);
  const vid = useRef<HTMLVideoElement>(null);
  const videoPreview = f.kind === "video" && f.preview && /\.(mp4|webm)(\?|$)/i.test(f.preview);
  return (
    <div className="tile stock" draggable onDragStart={onDrag} onMouseEnter={() => setHover(true)} onMouseLeave={() => setHover(false)}
      title={`${f.title ?? ""}${f.by ? " · " + f.by : ""}\n${sourceName[f.source] ?? f.source} · ${f.licence ?? ""}\nClick to add at the playhead, or drag onto the timeline`}>
      <div className="tpic" style={f.thumb ? { backgroundImage: `url(${f.thumb})` } : undefined} onClick={() => !disabled && onAdd()}>
        {hover && videoPreview && <video ref={vid} src={f.preview} muted autoPlay loop playsInline />}
        {busy ? <span className="tbusy">Adding…</span> : f.seconds ? <span className="tdur">{mmss(f.seconds)}</span> : null}
        <span className="tadd"><Icon name="plus" size={14} /></span>
        <span className="tsrc">{sourceName[f.source] ?? f.source}</span>
      </div>
      <div className="tname">
        <span>{f.by || f.title || f.source}</span>
        <button className="mini" title="Only into the library" disabled={disabled} onClick={onLibrary}><Icon name="download" size={12} /></button>
      </div>
    </div>
  );
}

const SITES: [string, string][] = [["google", "Google"], ["youtube", "YouTube"], ["images", "Google Images"], ["vimeo", "Vimeo"], ["tiktok", "TikTok"], ["instagram", "Instagram"], ["x", "X"], ["reddit", "Reddit"], ["pinterest", "Pinterest"], ["giphy", "GIPHY"], ["tenor", "Tenor"], ["kym", "Know Your Meme"], ["imdb", "IMDb"], ["spotify", "Spotify"], ["pexels", "Pexels"], ["pixabay", "Pixabay"], ["freesound", "Freesound"], ["archive", "Internet Archive"], ["commons", "Wikimedia Commons"]];

/** Search the rest of the web (films, TV, memes) in Lara's browser window. Nothing from it enters the project. */
export function WebSearch(props: { say: Say }) {
  const [q, setQ] = useState("");
  const open = (site: string) => invoke("open_web", { site, query: q }).catch((e) => props.say(String(e), true));
  return (
    <div className="pscroll pad">
      <div className="psearch">
        <Icon name="globe" size={14} />
        <input value={q} placeholder="Search or type an address" onChange={(e) => setQ(e.target.value)} onKeyDown={(e) => {
          if (e.key !== "Enter") return;
          const v = q.trim();
          if (/^https?:\/\//i.test(v) || /^[^\s]+\.[a-z]{2,}(\/|$)/i.test(v)) invoke("open_web", { url: /^https?:/i.test(v) ? v : "https://" + v }).catch((x) => props.say(String(x), true));
          else open("google");
        }} />
      </div>
      <div className="chips pchips">{SITES.map(([id, label]) => <button key={id} className="chip" onClick={() => open(id)}>{label}</button>)}</div>
      <div className="pempty left">
        Opens in Lara's browser. Most of what you find there is copyrighted; free-to-use material is under Stock.
      </div>
    </div>
  );
}
