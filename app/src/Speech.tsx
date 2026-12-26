import React, { useEffect, useMemo, useState } from "react";
import { open, save } from "@tauri-apps/plugin-dialog";
import { api, CaptionTrack, sec, View } from "./api";

type Exec = (id: string, params?: Record<string, unknown>) => Promise<any>;
const tc = (s: number) => `${Math.floor(s / 60)}:${(s % 60).toFixed(2).padStart(5, "0")}`;

/** The captions panel: rows, their look, and the captions themselves. */
export function Captions(props: { view: View; exec: Exec; playhead: number }) {
  const { view, exec } = props;
  const rows = view.project.seq.captions;
  const [which, setWhich] = useState(0);
  const row: CaptionTrack | undefined = rows[Math.min(which, rows.length - 1)];
  const spec = row ? `C${rows.indexOf(row) + 1}` : "C1";
  const now = props.playhead;
  const bring = async () => {
    const p = await open({ filters: [{ name: "Subtitles", extensions: ["srt", "vtt", "ttml", "dfxp"] }] });
    if (p && !Array.isArray(p)) { await exec("captions.import", { path: p }); setWhich(rows.length); }
  };
  const write = async () => {
    const p = await save({ defaultPath: `${row?.name ?? "captions"}.srt`, filters: [{ name: "SubRip", extensions: ["srt"] }, { name: "WebVTT", extensions: ["vtt"] }, { name: "TTML", extensions: ["ttml", "dfxp"] }] });
    if (p) exec("captions.export", { path: p, track: spec });
  };
  // One click for automatic captions: write down what is said first when nothing is written down yet, with the
  // best model installed that understands any language, then make the captions from it.
  const [making, setMaking] = useState(false);
  const [stage, setStage] = useState("Writing down what is said…");
  const autoCaptions = async (extra: Record<string, unknown> = {}) => {
    setMaking(true);
    try {
      const used = new Set(view.project.seq.tracks.flatMap((t) => t.clips.map((c) => c.media)).filter((m) => m != null));
      const heard = view.project.media.filter((m) => used.has(m.id) && m.hasAudio);
      if (heard.length && !heard.some((m) => m.transcript && m.transcript.words.length)) {
        const models: { id: string; installed: boolean }[] = (await api.run("transcript.models", {}).catch(() => ({ result: { models: [] } }))).result.models ?? [];
        let pick = ["small", "base", "tiny", "small.en", "base.en", "tiny.en"].find((id) => models.some((m) => m.id === id && m.installed));
        // A new install has no speech model yet: fetch the one that understands every language, once (142 MB).
        if (!pick) {
          setStage("Downloading the speech model (142 MB, once)…");
          if (!(await exec("transcript.download-model", { model: "base" }))) return;
          pick = "base";
        }
        setStage("Writing down what is said…");
        if (!(await exec("transcript.generate", { language: "auto", model: pick }))) return;
      }
      await exec("transcript.create-captions", extra);
    } finally {
      setMaking(false);
    }
  };
  if (!row) {
    return (
      <div className="empty">
        No captions yet.
        <div className="chips" style={{ justifyContent: "center", marginTop: 12 }}>
          <button className="chip" onClick={() => exec("captions.new-track")}>Start a caption row</button>
          <button className="chip" onClick={bring}>Bring in a subtitle file…</button>
          <button className="chip" disabled={making} onClick={() => autoCaptions()}>{making ? stage : "Make from what is said"}</button>
        </div>
      </div>
    );
  }
  const st = row.style;
  const set = (p: Record<string, unknown>) => exec("captions.set-style", { track: spec, ...p });
  return (
    <div className="side-body">
      <div className="chips">
        {rows.map((r, i) => <button key={r.id} className={"chip" + (r === row ? " on" : "")} onClick={() => setWhich(i)}>{r.name}</button>)}
        <button className="chip" onClick={() => exec("captions.new-track")}>+ Row</button>
      </div>
      <div className="chips">
        <button className="chip" onClick={() => exec("captions.add", { track: spec, text: "New caption" })}>Add at playhead</button>
        <button className="chip" onClick={bring}>Bring in…</button>
        <button className="chip" onClick={write}>Save to file…</button>
        <button className="chip" disabled={making} onClick={() => autoCaptions({ name: row.name + " (from speech)" })}>{making ? stage : "Make from speech"}</button>
        <button className="chip" onClick={() => exec("captions.set-track", { track: spec, enabled: !row.enabled })}>{row.enabled ? "Hide on picture" : "Show on picture"}</button>
        <button className="chip" onClick={() => exec("captions.delete-track", { track: spec })}>Delete row</button>
      </div>
      <div className="sec">
        <h4>Look</h4>
        <label style={{ color: "var(--dim)" }}>Size {Math.round(st.size * 100)}%</label>
        <input type="range" min={0.02} max={0.15} step={0.005} value={st.size} onChange={(e) => set({ size: Number(e.target.value) })} />
        <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
          <select value={st.align} onChange={(e) => set({ align: e.target.value })}><option value="left">Left</option><option value="center">Centre</option><option value="right">Right</option></select>
          <select value={st.anchor} onChange={(e) => set({ anchor: e.target.value })}><option value="top">Top</option><option value="middle">Middle</option><option value="bottom">Bottom</option></select>
          <input type="color" value={st.color.slice(0, 7)} onChange={(e) => set({ color: e.target.value })} title="Text colour" style={{ padding: 2, width: 40, height: 32 }} />
          <label style={{ display: "flex", gap: 6, alignItems: "center" }}><input type="checkbox" checked={st.background} onChange={(e) => set({ background: e.target.checked })} /> Box</label>
          <label style={{ display: "flex", gap: 6, alignItems: "center" }}>Outline <input type="range" min={0} max={0.12} step={0.01} value={st.outline} onChange={(e) => set({ outline: Number(e.target.value) })} style={{ width: 70 }} /></label>
        </div>
      </div>
      {row.captions.length === 0 && <div className="empty">This row has no captions.</div>}
      {row.captions.map((c) => {
        const active = now >= sec(c.start) && now < sec(c.end);
        const chosen = view.captionSel.includes(c.id);
        if (row.showActiveOnly && !active) return null;
        return (
          <div key={c.id} className={"cap" + (active ? " active" : "") + (chosen ? " chosen" : "")} onMouseDown={() => exec("captions.go-to", { caption: c.id })}>
            <div className="cap-times">
              <input key={"a" + c.start} type="number" step="0.1" defaultValue={sec(c.start).toFixed(2)} onBlur={(e) => Number(e.target.value) !== sec(c.start) && exec("captions.set-times", { caption: c.id, startSeconds: Number(e.target.value) })} />
              <span>to</span>
              <input key={"b" + c.end} type="number" step="0.1" defaultValue={sec(c.end).toFixed(2)} onBlur={(e) => Number(e.target.value) !== sec(c.end) && exec("captions.set-times", { caption: c.id, endSeconds: Number(e.target.value) })} />
              <button className="mini" title="Split at the playhead" onClick={(e) => { e.stopPropagation(); exec("captions.split", { caption: c.id }); }}>✂</button>
              <button className="mini" title="Delete" onClick={(e) => { e.stopPropagation(); exec("captions.delete", { captions: [c.id] }); }}>✕</button>
            </div>
            <textarea key={c.text} rows={2} defaultValue={c.text} onBlur={(e) => e.target.value !== c.text && exec("captions.set-text", { caption: c.id, text: e.target.value })} />
          </div>
        );
      })}
    </div>
  );
}

type Inspect = { words: { index: number; text: string; start: number; end: number; speaker: number | null }[]; paragraphs: { first: number; last: number; start: number; end: number; text: string }[] };
type Models = { models: { id: string; sizeMB: number; installed: boolean }[] };

/** The transcript panel: what is said, with editing by words. */
export function Transcript(props: { view: View; exec: Exec; say: (t: string, bad?: boolean) => void }) {
  const { view, exec } = props;
  const [data, setData] = useState<Inspect | null>(null);
  const [models, setModels] = useState<Models | null>(null);
  const [busy, setBusy] = useState("");
  const [query, setQuery] = useState("");
  const [hits, setHits] = useState<{ from: number; to: number; text: string }[]>([]);
  const sig = useMemo(() => JSON.stringify(view.project.media.map((m) => m.transcript?.words.length ?? 0)) + view.project.seq.tracks.map((t) => t.clips.map((c) => c.start + ":" + c.dur + ":" + c.srcIn).join()).join("|"), [view.project]);
  useEffect(() => { api.run("transcript.inspect", {}).then((r) => setData(r.result)).catch(() => {}); }, [sig]);
  useEffect(() => { api.run("transcript.models", {}).then((r) => setModels(r.result)).catch(() => {}); }, [busy]);
  const sel = view.wordSel;
  const installed = models?.models.filter((m) => m.installed) ?? [];
  const run = async (label: string, id: string, params: Record<string, unknown> = {}) => {
    setBusy(label);
    try { const r = await exec(id, params); return r; } finally { setBusy(""); }
  };
  const pick = (i: number, shift: boolean) => {
    const from = shift && sel ? Math.min(sel[0], i) : i, to = shift && sel ? Math.max(sel[1], i) : i;
    exec("transcript.select", { from, to });
  };
  const search = async () => {
    if (!query.trim()) { setHits([]); return; }
    try { const r = await api.run("transcript.search", { query }); setHits(r.result.matches); } catch { setHits([]); }
  };
  return (
    <div className="side-body">
      {installed.length === 0 ? (
        <div className="sec">
          <h4>Speech recognition</h4>
          <div style={{ color: "var(--dim)" }}>Transcribing speech needs a speech model (142 MB, downloaded once).</div>
          <button className="btn accent" disabled={!!busy} onClick={() => run("Downloading the model…", "transcript.download-model", { model: "base" })}>{busy || "Download the speech model"}</button>
        </div>
      ) : (
        <div className="chips">
          <button className="chip" disabled={!!busy} onClick={() => run("Listening…", "transcript.generate", { model: installed[0].id })}>{busy === "Listening…" ? "Listening…" : "Write down what is said"}</button>
          <button className="chip" onClick={() => exec("transcript.remove-pauses", {})}>Cut long pauses</button>
          <button className="chip" onClick={() => exec("transcript.remove-fillers", {})}>Cut ums and uhs</button>
          <button className="chip" onClick={() => exec("transcript.create-captions", {})}>Make captions</button>
        </div>
      )}
      <div style={{ display: "flex", gap: 6 }}>
        <input style={{ flex: 1 }} placeholder="Search the words" value={query} onChange={(e) => setQuery(e.target.value)} onKeyDown={(e) => e.key === "Enter" && search()} />
        <button className="btn" onClick={search}>Find</button>
      </div>
      {hits.map((h, i) => <button key={i} className="hit" onClick={() => exec("transcript.select", { from: h.from, to: h.to })}>…{h.text}…</button>)}
      {sel && (
        <div className="chips">
          <button className="chip" onClick={() => exec("transcript.extract", { from: sel[0], to: sel[1] })}>Cut out and close the gap</button>
          <button className="chip" onClick={() => exec("transcript.lift", { from: sel[0], to: sel[1] })}>Cut out, leave a gap</button>
        </div>
      )}
      {!data || data.words.length === 0 ? (
        <div className="empty">No transcript yet.</div>
      ) : data.paragraphs.map((p) => (
        <div key={p.first} className="para">
          <div className="para-time" onClick={() => exec("playhead.set", { to: p.start })}>{tc(p.start)}</div>
          <div>
            {data.words.slice(p.first, p.last + 1).map((w) => (
              <span key={w.index} className={"word" + (sel && w.index >= sel[0] && w.index <= sel[1] ? " sel" : "")} onClick={(e) => pick(w.index, e.shiftKey)}>{w.text} </span>
            ))}
          </div>
        </div>
      ))}
    </div>
  );
}
