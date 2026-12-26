import React, { useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { api, EffectDef, TransitionDef, View } from "./api";
import { Icon } from "./icons";
import { LibraryBody } from "./Library";
import { GraphicsTab } from "./Graphics";
import { Captions, Transcript } from "./Speech";
import { StockBrowser, WebSearch } from "./Browse";
import { StyleRunner } from "./Gpu";
import { ToolsPanel } from "./Tools";
import { startJob, useJobBusy } from "./AddonJobs";

type Exec = (id: string, params?: Record<string, unknown>) => Promise<any>;
type Say = (t: string, bad?: boolean) => void;

export type Cat = "media" | "audio" | "text" | "stickers" | "effects" | "transitions" | "filters" | "captions" | "ai" | "tools";

export const CATS: { id: Cat; label: string; icon: string; tip: string }[] = [
  { id: "media", label: "Media", icon: "media", tip: "Your files, the computer, free stock video and clips" },
  { id: "audio", label: "Audio", icon: "audio", tip: "Music, sound effects, voice-over and text to speech" },
  { id: "text", label: "Text", icon: "textT", tip: "Text, titles and text templates" },
  { id: "stickers", label: "Elements", icon: "shapes", tip: "Shapes, pictures and graphic templates" },
  { id: "effects", label: "Effects", icon: "effects", tip: "Video and audio effects" },
  { id: "transitions", label: "Transitions", icon: "transitions", tip: "Transitions between clips" },
  { id: "filters", label: "Filters", icon: "filters", tip: "Colour looks and colour tables (LUTs)" },
  { id: "captions", label: "Captions", icon: "captions", tip: "Auto captions, subtitles and the transcript" },
  { id: "ai", label: "AI", icon: "ai", tip: "Make pictures and video with AI" },
  { id: "tools", label: "Tools", icon: "sliders", tip: "All tools" },
];

const remember = (k: string, v: string) => { try { localStorage.setItem(k, v); } catch { /* not kept */ } };
const recall = (k: string, d: string) => { try { return localStorage.getItem(k) ?? d; } catch { return d; } };
const mmss = (s?: number | null) => (s == null ? "" : `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, "0")}`);

function Sub<T extends string>(props: { items: [T, string][]; value: T; onChange: (v: T) => void }) {
  return (
    <div className="subnav">
      {props.items.map(([id, label]) => <button key={id} className={props.value === id ? "on" : ""} onClick={() => props.onChange(id)}>{label}</button>)}
    </div>
  );
}

function Search(props: { value: string; onChange: (v: string) => void; onGo?: () => void; placeholder: string; busy?: boolean }) {
  return (
    <div className="psearch">
      <Icon name="search" size={14} />
      <input value={props.value} placeholder={props.placeholder} onChange={(e) => props.onChange(e.target.value)} onKeyDown={(e) => e.key === "Enter" && props.onGo?.()} />
      {props.onGo && <button className="pbtn" disabled={props.busy} onClick={props.onGo}>{props.busy ? "Searching…" : "Search"}</button>}
    </div>
  );
}

/** Run one of the agent's media tools from a panel button. */
const tool = (name: string, args: Record<string, unknown>) => invoke<any>("panel_tool", { name, args });

export default function Assets(props: { view: View; exec: Exec; say: Say; playhead: number; missing: number; openLink: () => void; addFiles: () => void; multicam: () => void }) {
  const [cat, setCatState] = useState<Cat>(() => recall("lara.cat", "media") as Cat);
  const setCat = (c: Cat) => { setCatState(c); remember("lara.cat", c); };
  return (
    <div className="assets">
      <nav className="cats">
        {CATS.map((c) => (
          <button key={c.id} className={"cat" + (cat === c.id ? " on" : "")} onClick={() => setCat(c.id)} title={c.tip}>
            <Icon name={c.icon} size={19} />
            <span>{c.label}</span>
          </button>
        ))}
      </nav>
      <div className="asset-body">
        {cat === "media" && <MediaPanel {...props} />}
        {cat === "audio" && <AudioPanel {...props} />}
        {cat === "text" && <TextPanel {...props} />}
        {cat === "stickers" && <div className="pscroll"><GraphicsTab view={props.view} exec={props.exec} playhead={props.playhead} /></div>}
        {cat === "effects" && <EffectsPanel {...props} />}
        {cat === "transitions" && <TransitionsPanel {...props} />}
        {cat === "filters" && <FiltersPanel {...props} />}
        {cat === "captions" && <CaptionsPanel {...props} />}
        {cat === "ai" && <AIPanel {...props} />}
        {cat === "tools" && <ToolsPanel />}
      </div>
    </div>
  );
}

// ---- Media ---------------------------------------------------------------------------------------

function MediaPanel(props: { view: View; exec: Exec; say: Say; playhead: number; missing: number; openLink: () => void; addFiles: () => void; multicam: () => void }) {
  const [sub, setSubState] = useState(() => { const v = recall("lara.media", "project"); return (v === "clips" ? "stock" : v) as "project" | "computer" | "stock" | "web"; });
  const setSub = (s: typeof sub) => { setSubState(s); remember("lara.media", s); };
  const videos = props.view.project.media.filter((m) => m.kind === "video").length;
  return (
    <>
      <Sub items={[["project", "Project"], ["computer", "Computer"], ["stock", "Stock"], ["web", "Web"]]} value={sub} onChange={setSub} />
      {(sub === "project" || sub === "computer") && (
        <div className="importrow">
          <button className="import" onClick={props.addFiles}><Icon name="plus" size={16} /> Import</button>
          {videos >= 2 && <button className="pbtn" onClick={props.multicam} title="Line up several cameras that filmed the same thing">Multicam</button>}
        </div>
      )}
      {sub === "project" && <LibraryBody mode="files" view={props.view} exec={props.exec} say={props.say} missing={props.missing} openLink={props.openLink} onAdd={(m) => props.exec("clip.add", { media: m.id, mode: "end" })} />}
      {sub === "computer" && <LibraryBody mode="browse" view={props.view} exec={props.exec} say={props.say} missing={props.missing} openLink={props.openLink} onAdd={(m) => props.exec("clip.add", { media: m.id, mode: "end" })} />}
      {sub === "stock" && <StockBrowser kinds={["video", "image", "gif"]} view={props.view} exec={props.exec} say={props.say} playhead={props.playhead} />}
      {sub === "web" && <WebSearch say={props.say} />}
    </>
  );
}

// ---- Audio ---------------------------------------------------------------------------------------

function AudioPanel(props: { view: View; exec: Exec; say: Say; playhead: number }) {
  const [sub, setSubState] = useState(() => recall("lara.audio", "music") as "music" | "sfx" | "voice" | "tts");
  const setSub = (s: typeof sub) => { setSubState(s); remember("lara.audio", s); };
  return (
    <>
      <Sub items={[["music", "Music"], ["sfx", "Sound effects"], ["voice", "Voice-over"], ["tts", "Text to speech"]]} value={sub} onChange={setSub} />
      {sub === "music" && <StockBrowser kinds={["music"]} view={props.view} exec={props.exec} say={props.say} playhead={props.playhead} />}
      {sub === "sfx" && <StockBrowser kinds={["sfx"]} view={props.view} exec={props.exec} say={props.say} playhead={props.playhead} />}
      {sub === "voice" && <VoiceOver {...props} />}
      {sub === "tts" && <Speak {...props} />}
    </>
  );
}

function VoiceOver(props: { view: View; exec: Exec; playhead: number }) {
  const rec = props.view.recordingVoice;
  return (
    <div className="pscroll pad">
      <button className={"bigrec" + (rec ? " on" : "")} onClick={() => props.exec(rec ? "record.stop" : "record.start", rec ? {} : { time: props.playhead })}>
        <Icon name={rec ? "stop" : "mic"} size={22} />
        <span>{rec ? "Stop recording" : "Record at the playhead"}</span>
      </button>
    </div>
  );
}

function Speak(props: { exec: Exec; say: Say; playhead: number }) {
  const [voices, setVoices] = useState<{ name: string; culture?: string; quality?: string }[]>([]);
  const [voice, setVoice] = useState(() => recall("lara.voice", ""));
  const [text, setText] = useState("");
  const [pitch, setPitch] = useState("default");
  const [pace, setPace] = useState(1);
  const [busy, setBusy] = useState(false);
  const load = () => api.run("voice.list", {}).then((r) => setVoices(r.result.voices ?? [])).catch(() => {});
  useEffect(() => { load(); }, []);
  const installing = useJobBusy();
  const natural = voices.some((v) => v.quality?.startsWith("natural"));
  const make = async () => {
    if (!text.trim()) return;
    setBusy(true);
    const r = await props.exec("voice.create", { text, ...(voice ? { voice } : {}), pitch, pace, time: props.playhead });
    setBusy(false);
    if (r) props.say("Added the voice at the playhead.");
  };
  return (
    <div className="pscroll pad">
      <textarea rows={6} value={text} placeholder="Type what the voice should say" onChange={(e) => setText(e.target.value)} />
      <label className="plabel">Voice</label>
      <select value={voice} onChange={(e) => { setVoice(e.target.value); remember("lara.voice", e.target.value); }}>
        <option value="">Default voice</option>
        {voices.map((v) => <option key={v.name} value={v.name}>{v.name}{v.quality ? ` — ${v.quality}` : ""}</option>)}
      </select>
      {voices.length > 0 && !natural && <button className="link" disabled={installing} onClick={() => startJob({ slot: "voice-list", label: "Loading the voices", go: load })}>Add natural voices</button>}
      <div className="row2">
        <div><label className="plabel">Pitch</label><select value={pitch} onChange={(e) => setPitch(e.target.value)}>{["extraLow", "low", "default", "high", "extraHigh"].map((p) => <option key={p} value={p}>{p === "extraLow" ? "Very low" : p === "extraHigh" ? "Very high" : p[0].toUpperCase() + p.slice(1)}</option>)}</select></div>
        <div><label className="plabel">Speed {pace.toFixed(2)}×</label><input type="range" min={0.5} max={2} step={0.05} value={pace} onChange={(e) => setPace(Number(e.target.value))} /></div>
      </div>
      <button className="import" disabled={busy || !text.trim()} onClick={make}>{busy ? "Making the voice…" : "Add to timeline"}</button>
    </div>
  );
}

// ---- Text ----------------------------------------------------------------------------------------

function TextPanel(props: { view: View; exec: Exec; playhead: number }) {
  const { exec, playhead } = props;
  const [sub, setSub] = useState<"basic" | "templates">("basic");
  const presets: { label: string; sample: string; cls: string; run: () => void }[] = [
    { label: "Default text", sample: "Text", cls: "", run: () => exec("text.add", { time: playhead }) },
    { label: "Title", sample: "Title", cls: "big", run: () => exec("graphics.new-text", { text: "Your Title", time: playhead, newClip: true }) },
    { label: "Vertical title", sample: "T i t l e", cls: "tall", run: () => exec("graphics.new-vertical-text", { text: "Title", time: playhead, newClip: true }) },
    { label: "Subtitle", sample: "Subtitle", cls: "sub", run: () => exec("graphics.new-text", { text: "Subtitle", time: playhead, newClip: true }) },
  ];
  return (
    <>
      <Sub items={[["basic", "Basic"], ["templates", "Templates"]]} value={sub} onChange={setSub} />
      {sub === "basic" ? (
        <div className="pscroll">
          <div className="tiles">
            {presets.map((p) => (
              <button key={p.label} className="tile" onClick={p.run} title={`Add ${p.label.toLowerCase()} at the playhead`}>
                <div className={"tpic text " + p.cls}><span>{p.sample}</span><span className="tadd"><Icon name="plus" size={14} /></span></div>
                <div className="tname">{p.label}</div>
              </button>
            ))}
          </div>
        </div>
      ) : (
        <div className="pscroll"><GraphicsTab view={props.view} exec={exec} playhead={playhead} /></div>
      )}
    </>
  );
}

// ---- Effects and transitions -------------------------------------------------------------------------

let effectDefs: EffectDef[] | null = null;
let transitionDefs: TransitionDef[] | null = null;

function selectedClips(view: View, kind?: "video" | "audio") {
  const out: number[] = [];
  for (const t of view.project.seq.tracks) for (const c of t.clips) if (view.selection.includes(c.id) && (!kind || t.kind === kind)) out.push(c.id);
  return out;
}

const HUES = [200, 260, 320, 20, 175, 150, 185, 230, 290, 340, 120, 0];

// ---- Moving previews on the tiles (each effect plays on a sample) -------------------------------------------------
// Lara draws each one with its own renderer the first time it is shown and keeps it; two are asked for at a time.
const previewUrls = new Map<string, string>();
const previewWaiting: (() => void)[] = [];
let previewActive = 0;
function previewOf(what: string, kind: string, which: "poster" | "video" | "sound"): Promise<string> {
  const key = `${what}/${kind}/${which}`;
  const known = previewUrls.get(key);
  if (known) return Promise.resolve(known);
  return new Promise((done, fail) => {
    const go = () => {
      previewActive++;
      invoke<ArrayBuffer>("fx_preview", { what, kind, which })
        .then((b) => { const u = URL.createObjectURL(new Blob([b], { type: which === "video" ? "video/mp4" : which === "sound" ? "audio/mp4" : "image/jpeg" })); previewUrls.set(key, u); done(u); })
        .catch(fail)
        .finally(() => { previewActive--; previewWaiting.shift()?.(); });
    };
    if (previewActive < 2) go(); else previewWaiting.push(go);
  });
}

let playing: HTMLAudioElement | null = null;

function FxPic(props: { what: string; kind: string; hue: number; icon: string }) {
  const ref = useRef<HTMLDivElement>(null);
  const hovering = useRef(false);
  const [poster, setPoster] = useState<string | null>(previewUrls.get(`${props.what}/${props.kind}/poster`) ?? null);
  const [video, setVideo] = useState<string | null>(null);
  const [hover, setHover] = useState(false);
  useEffect(() => {
    if (!props.what || props.what === "sound" || poster || !ref.current) return;
    const io = new IntersectionObserver((es) => { if (es.some((e) => e.isIntersecting)) { io.disconnect(); previewOf(props.what, props.kind, "poster").then(setPoster).catch(() => {}); } }, { rootMargin: "200px" });
    io.observe(ref.current);
    return () => io.disconnect();
  }, [props.what, props.kind, poster]);
  // A sound effect is heard: the spoken sample through it, while the pointer stays on the tile.
  const hear = () => previewOf("sound", props.kind, "sound").then((u) => { if (!hovering.current) return; playing?.pause(); playing = new Audio(u); playing.play().catch(() => {}); }).catch(() => {});
  const enter = () => { setHover(true); hovering.current = true; if (props.what === "sound") hear(); else if (props.what && !video) previewOf(props.what, props.kind, "video").then(setVideo).catch(() => {}); };
  const leave = () => { setHover(false); hovering.current = false; if (props.what === "sound") { playing?.pause(); playing = null; } };
  return (
    <div ref={ref} className={"tpic fx" + (poster ? " has" : "") + (props.what === "sound" && hover ? " hearing" : "")} style={{ ["--h" as any]: props.hue }} onMouseEnter={enter} onMouseLeave={leave} title={props.what === "sound" ? "Hover to hear it on a voice" : undefined}>
      {poster ? <img src={poster} alt="" /> : <Icon name={props.icon} size={18} />}
      {hover && video && <video src={video} autoPlay loop muted playsInline />}
      <span className="tadd"><Icon name="plus" size={14} /></span>
    </div>
  );
}
function hue(group: string) { let h = 0; for (const ch of group) h = (h * 31 + ch.charCodeAt(0)) % HUES.length; return HUES[h]; }

function DefTiles(props: { defs: (EffectDef | TransitionDef)[]; q: string; onPick: (d: EffectDef) => void; icon: string; applied?: string[]; what?: string }) {
  const words = props.q.toLowerCase().split(/\s+/).filter(Boolean);
  const shown = props.defs.filter((d) => words.every((w) => (d.title + " " + d.group + " " + d.help).toLowerCase().includes(w)));
  const groups = Array.from(new Set(shown.map((d) => d.group)));
  return (
    <>
      {groups.map((g) => (
        <div key={g}>
          <div className="pgroup">{g}</div>
          <div className="tiles small">
            {shown.filter((d) => d.group === g).map((d) => (
              <button key={d.kind} className={"tile" + (props.applied?.includes(d.kind) ? " applied" : "")} onClick={() => props.onPick(d)} title={d.help}>
                <FxPic what={d.audio ? (props.what === "effect" ? "sound" : "") : props.what ?? ""} kind={d.kind} hue={hue(g)} icon={props.icon} />
                <div className="tname">{d.title}</div>
              </button>
            ))}
          </div>
        </div>
      ))}
      {shown.length === 0 && <div className="pempty">Nothing matches.</div>}
    </>
  );
}

function EffectsPanel(props: { view: View; exec: Exec; say: Say }) {
  const [defs, setDefs] = useState<EffectDef[]>(effectDefs ?? []);
  const [sub, setSub] = useState<"video" | "audio">("video");
  const [q, setQ] = useState("");
  useEffect(() => { if (!effectDefs) api.effects().then((d) => { effectDefs = d; setDefs(d); }); }, []);
  const pick = (d: EffectDef) => {
    const ids = selectedClips(props.view, sub);
    if (!ids.length) { props.say(`Select a ${sub === "video" ? "video, picture or text" : "sound"} clip on the timeline first.`, true); return; }
    props.exec("effect.add", { clips: ids, kind: d.kind }).then((r) => r && props.say(`${d.title} added.`));
  };
  const sel = props.view.project.seq.tracks.flatMap((t) => t.clips).filter((c) => props.view.selection.includes(c.id));
  return (
    <>
      <Sub items={[["video", "Video effects"], ["audio", "Audio effects"]]} value={sub} onChange={setSub} />
      <div className="pscroll">
        <Search value={q} onChange={setQ} placeholder="Search effects" />
        <div className="phint">{sel.length ? `Click an effect to add it to the ${sel.length} selected clip${sel.length === 1 ? "" : "s"}.` : "Select a clip on the timeline, then click an effect."}</div>
        <DefTiles defs={defs.filter((d) => !!d.audio === (sub === "audio"))} q={q} onPick={pick} icon={sub === "audio" ? "wave" : "effects"} applied={sel.flatMap((c) => c.effects.map((e) => e.kind))} what="effect" />
      </div>
    </>
  );
}

function TransitionsPanel(props: { view: View; exec: Exec; say: Say }) {
  const [defs, setDefs] = useState<TransitionDef[]>(transitionDefs ?? []);
  const [sub, setSub] = useState<"video" | "audio">("video");
  const [q, setQ] = useState("");
  const [len, setLen] = useState(1);
  useEffect(() => { if (!transitionDefs) api.transitions().then((d) => { transitionDefs = d; setDefs(d); }); }, []);
  const pick = (d: EffectDef) => {
    const ids = selectedClips(props.view, sub);
    if (!ids.length) { props.say("Select the clip the transition leads into, on the timeline.", true); return; }
    props.exec("transition.add", { clips: ids, kind: d.kind, duration: len }).then((r) => r && props.say(`${d.title} added.`));
  };
  const sel = props.view.project.seq.tracks.flatMap((t) => t.clips).filter((c) => props.view.selection.includes(c.id));
  return (
    <>
      <Sub items={[["video", "Video"], ["audio", "Audio crossfades"]]} value={sub} onChange={setSub} />
      <div className="pscroll">
        <Search value={q} onChange={setQ} placeholder="Search transitions" />
        <div className="phint row">
          <span>{sel.length ? "Goes into the start of the selected clip." : "Select the clip it leads into."}</span>
          <span className="lenpick">Length <select value={len} onChange={(e) => setLen(Number(e.target.value))}>{[0.3, 0.5, 0.8, 1, 1.5, 2].map((s) => <option key={s} value={s}>{s}s</option>)}</select></span>
        </div>
        <DefTiles defs={defs.filter((d) => d.audio === (sub === "audio"))} q={q} onPick={pick} icon="transitions" applied={sel.map((c) => c.transition?.kind ?? "")} what="transition" />
      </div>
    </>
  );
}

// ---- Filters -------------------------------------------------------------------------------------

function FiltersPanel(props: { view: View; exec: Exec; say: Say }) {
  const [looks, setLooks] = useState<{ name: string; folder: string; description: string }[]>([]);
  const [luts, setLuts] = useState<any[]>([]);
  const [q, setQ] = useState("");
  useEffect(() => {
    api.run("grade.looks", {}).then((r) => setLooks(r.result.presets ?? [])).catch(() => {});
    api.run("lut.list", {}).then((r) => setLuts(r.result.luts ?? r.result.tables ?? [])).catch(() => {});
  }, []);
  const words = q.toLowerCase().split(/\s+/).filter(Boolean);
  const shown = looks.filter((l) => words.every((w) => (l.name + " " + l.folder + " " + l.description).toLowerCase().includes(w)));
  const folders = Array.from(new Set(shown.map((l) => l.folder)));
  const apply = (name: string) => {
    const ids = selectedClips(props.view, "video");
    if (!ids.length) { props.say("Select a video clip on the timeline first.", true); return; }
    props.exec("grade.use-look", { name, clips: ids }).then((r) => r && props.say(`${name} applied.`));
  };
  const importLut = async () => {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const p = await open({ filters: [{ name: "Colour table", extensions: ["cube", "3dl"] }] });
    if (p && !Array.isArray(p)) props.exec("lut.import", { path: p }).then(() => api.run("lut.list", {}).then((r) => setLuts(r.result.luts ?? r.result.tables ?? [])));
  };
  return (
    <>
      <div className="subnav"><button className="on">Looks</button></div>
      <div className="pscroll">
        <Search value={q} onChange={setQ} placeholder="Search looks (warm, film, teal…)" />
        {folders.map((f) => (
          <div key={f}>
            <div className="pgroup">{f}</div>
            <div className="tiles small">
              {shown.filter((l) => l.folder === f).map((l) => (
                <button key={l.name} className="tile" onClick={() => apply(l.name)} title={l.description}>
                  <FxPic what="look" kind={l.name} hue={hue(l.name)} icon="filters" />
                  <div className="tname">{l.name}</div>
                </button>
              ))}
            </div>
          </div>
        ))}
        <div className="pgroup">Colour tables (LUTs)</div>
        <div className="pad">
          {luts.length > 0 && <div className="pempty left">{luts.map((l: any) => l.name ?? String(l)).join(", ")}</div>}
          <button className="pbtn wide" onClick={importLut}>Import a .cube LUT…</button>
        </div>
      </div>
    </>
  );
}

// ---- Captions ------------------------------------------------------------------------------------

function CaptionsPanel(props: { view: View; exec: Exec; say: Say; playhead: number }) {
  const [sub, setSub] = useState<"captions" | "transcript">("captions");
  return (
    <>
      <Sub items={[["captions", "Captions"], ["transcript", "Transcript"]]} value={sub} onChange={setSub} />
      <div className="pscroll">
        {sub === "captions" ? <Captions view={props.view} exec={props.exec} playhead={props.playhead} /> : <Transcript view={props.view} exec={props.exec} say={props.say} />}
      </div>
    </>
  );
}

// ---- AI ------------------------------------------------------------------------------------------

function AIPanel(props: { view: View; say: Say; playhead: number }) {
  const [sub, setSub] = useState<"image" | "video" | "workflow">("image");
  const [prompt, setPromptState] = useState("");
  const [enhanced, setEnhanced] = useState(false);
  const [enhancing, setEnhancing] = useState(false);
  const setPrompt = (t: string) => { setPromptState(t); setEnhanced(false); };
  const enhance = async () => {
    if (!prompt.trim()) return;
    setEnhancing(true);
    try {
      const r = await invoke<{ prompt: string; negative?: string | null }>("ai_enhance", { text: prompt, kind: sub === "image" ? "image" : "video" });
      setPromptState(r.prompt + (r.negative ? `
Negative: ${r.negative}` : ""));
      setEnhanced(true);
    } catch (e) { props.say(String(e), true); }
    setEnhancing(false);
  };
  const [aspect, setAspect] = useState("auto");
  const [seconds, setSeconds] = useState(4);
  const [busy, setBusy] = useState(false);
  const go = async () => {
    if (!prompt.trim()) return;
    if (sub === "video" && !window.confirm("Generate this clip? Estimated cost: $0.10 to $3.")) return;
    setBusy(true);
    try {
      const args: Record<string, unknown> = { prompt, at: props.playhead, ...(aspect !== "auto" ? { aspect_ratio: aspect } : {}) };
      if (sub === "video") { args.seconds = seconds; if (enhanced) args.enhance = false; }
      const r = await tool(sub === "image" ? "generate_image" : "generate_video", args);
      props.say(`Made it and put it at the playhead${r?.cost != null ? ` ($${Number(r.cost).toFixed(3)})` : ""}.`);
    } catch (e) { props.say(String(e), true); }
    finally { setBusy(false); }
  };
  return (
    <>
      <Sub items={[["image", "AI image"], ["video", "AI video"], ["workflow", "AI styles"]]} value={sub} onChange={setSub} />
      {sub === "workflow" ? <StyleRunner say={props.say} playhead={props.playhead} /> : (
      <div className="pscroll pad">
        <textarea rows={6} value={prompt} placeholder={sub === "image" ? "Describe the picture: subject, style, light, framing, any words to show" : "Describe the shot: subject, action, camera move, style, light"} onChange={(e) => setPrompt(e.target.value)} />
        <div className="row2">
          <div><label className="plabel">Shape</label><select value={aspect} onChange={(e) => setAspect(e.target.value)}><option value="auto">Like the video</option><option value="16:9">16:9 wide</option><option value="9:16">9:16 tall</option><option value="1:1">1:1 square</option></select></div>
          {sub === "video" && <div><label className="plabel">Length</label><select value={seconds} onChange={(e) => setSeconds(Number(e.target.value))}>{[4, 6, 8].map((s) => <option key={s} value={s}>{s} seconds</option>)}</select></div>}
        </div>
        <button className="pbtn" disabled={enhancing || !prompt.trim()} onClick={enhance} title="Enhance prompt"><Icon name="wand" size={13} /> {enhancing ? "Writing a detailed prompt…" : enhanced ? "Enhanced (edit it, or enhance again)" : "Enhance the prompt"}</button>
        <button className="import" disabled={busy || !prompt.trim()} onClick={go}><Icon name="ai" size={16} /> {busy ? "Making…" : sub === "image" ? "Generate image" : "Generate video"}</button>
      </div>
      )}
    </>
  );
}
