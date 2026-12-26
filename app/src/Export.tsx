import React, { useEffect, useMemo, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { save } from "@tauri-apps/plugin-dialog";
import { api, View, QueueItem } from "./api";
import { useEscape } from "./keys";

type Choice = { name: string; title?: string; builtIn: boolean; category: string; description: string; favorite: boolean; settings: { format: string } };
type Settings = Record<string, any>;
type Formats = { id: string; title: string; ext: string; sort: string }[];
type Plan = { seconds: number; width: number | null; height: number | null; fps: number | null; estimatedMegabytes: number | null; warnings: string[]; path: string };

const PROFILES: Record<string, string[]> = {
  prores: ["proxy", "lt", "standard", "hq"], "prores-4444": ["4444", "4444xq"],
  dnxhr: ["lb", "sq", "hq", "hqx", "444"], mxf: ["lb", "sq", "hq", "hqx", "444"], mp4: ["baseline", "main", "high"],
};

export default function Export(props: { view: View; exec: (id: string, params?: Record<string, unknown>) => Promise<any>; onClose: () => void; toast: (t: string, bad?: boolean) => void }) {
  const { view } = props;
  const [formats, setFormats] = useState<Formats>([]);
  const [choices, setChoices] = useState<Choice[]>([]);
  const [query, setQuery] = useState("");
  const [name, setName] = useState("youtube");
  const [set, setSet] = useState<Settings | null>(null);
  const [more, setMore] = useState(false);
  const [plan, setPlan] = useState<Plan | null>(null);
  const [progress, setProgress] = useState<number | null>(null);
  useEscape(() => { if (progress == null) props.onClose(); });
  const [done, setDone] = useState<{ path: string; error: string | null } | null>(null);
  const [problem, setProblem] = useState("");

  const refresh = () => api.run("export.preset.list", {}).then((r) => setChoices(r.result.presets));
  useEffect(() => { api.exportFormats().then((i) => setFormats(i.formats)); refresh(); }, []);
  useEffect(() => { api.run("export.preset.get", { name }).then((r) => setSet(r.result.settings)).catch((e) => props.toast(String(e), true)); }, [name]);
  useEffect(() => {
    const subs = [
      listen<number>("export-progress", (e) => setProgress(e.payload)),
      listen<{ path: string; error: string | null }>("export-done", (e) => { setProgress(null); setDone(e.payload); }),
    ];
    return () => { subs.forEach((s) => s.then((f) => f())); };
  }, []);
  // What the settings come to, checked as they change.
  useEffect(() => {
    if (!set) return;
    let stale = false;
    api.run("export.resolve", { ...set, path: view.project.name || "My video" })
      .then((r) => { if (!stale) { setPlan(r.result); setProblem(""); } })
      .catch((e) => { if (!stale) { setPlan(null); setProblem(String(e)); } });
    return () => { stale = true; };
  }, [set, view.project.seq.markIn, view.project.seq.markOut]);

  const groups = useMemo(() => {
    const q = query.trim().toLowerCase();
    const shown = choices.filter((c) => !q || [c.name, c.title ?? "", c.category, c.description].some((t) => t.toLowerCase().includes(q)));
    const out = new Map<string, Choice[]>();
    for (const c of shown) {
      const g = c.favorite ? "Favourites" : c.category;
      out.set(g, [...(out.get(g) ?? []), c]);
    }
    return [...out.entries()];
  }, [choices, query]);

  if (!set) return null;
  const fmt = formats.find((f) => f.id === set.format);
  const sort = fmt?.sort ?? "movie";
  const hasRange = view.project.seq.markIn != null && view.project.seq.markOut != null;
  const busy = progress != null;
  const queue = view.exportQueue?.items ?? [];
  const change = (k: string, v: unknown) => setSet({ ...set, [k]: v });
  const profileKey = set.format === "mp4" ? "h264Profile" : set.format.startsWith("prores") ? "proresProfile" : "dnxProfile";

  async function destination(): Promise<string | null> {
    const n = (view.project.name || "My video").replace(/[\\/:*?"<>|]/g, "_");
    return (await save({ defaultPath: `${n}.${fmt?.ext ?? "mp4"}`, filters: [{ name: fmt?.title ?? "File", extensions: [fmt?.ext ?? "mp4"] }] })) || null;
  }
  async function start() {
    const dest = await destination();
    if (!dest) return;
    setDone(null);
    setProgress(0);
    try { await api.exportStart({ path: dest, preset: name, settings: set! }); }
    catch (e) { setProgress(null); props.toast(String(e), true); }
  }
  async function enqueue() {
    const dest = await destination();
    if (!dest) return;
    if (await props.exec("queue.add", { ...set, path: dest, start: true })) props.toast("Added to the queue.");
  }
  async function keep() {
    const n = window.prompt("Name for this export choice");
    if (!n) return;
    if (await props.exec("export.preset.save", { name: n, from: name, ...set })) { await refresh(); setName(n); props.toast("Saved."); }
  }
  const act = (id: string, p: Record<string, unknown> = {}) => props.exec(id, p);

  return (
    <div className="scrim" onMouseDown={() => !busy && props.onClose()}>
      <div className="dialog" style={{ width: 760, maxHeight: "92vh", overflow: "auto" }} onMouseDown={(e) => e.stopPropagation()}>
        <div className="form">
          <h3>Export your video</h3>
          <input className="search" placeholder="Search export choices (YouTube, vertical, sound only…)" value={query} onChange={(e) => setQuery(e.target.value)} />
          <div style={{ maxHeight: 210, overflow: "auto", display: "flex", flexDirection: "column", gap: 8 }}>
            {groups.map(([g, list]) => (
              <div key={g}>
                <div style={{ color: "var(--dim)", fontSize: 11, textTransform: "uppercase", letterSpacing: ".06em", margin: "2px 0 6px" }}>{g}</div>
                <div className="cards">
                  {list.map((c) => (
                    <button key={c.name} className={"opt" + (name === c.name ? " on" : "")} disabled={busy} onClick={() => { setName(c.name); setDone(null); }}>
                      <b>{c.title ?? c.name}{c.favorite ? " ★" : ""}</b><span>{c.description}</span>
                    </button>
                  ))}
                </div>
              </div>
            ))}
            {groups.length === 0 && <div style={{ color: "var(--dim)" }}>Nothing matches that.</div>}
          </div>

          <button className="btn" style={{ alignSelf: "flex-start", padding: "4px 0", color: "var(--dim)" }} onClick={() => setMore(!more)}>
            {more ? "Hide" : "More settings"}: file type, size, quality, sound, captions, part of the video
          </button>
          {more && (
            <div className="sec">
              <div className="field"><label>File type</label>
                <select value={set.format} onChange={(e) => change("format", e.target.value)} disabled={busy}>
                  {formats.map((f) => <option key={f.id} value={f.id}>{f.title}</option>)}
                </select></div>
              {sort !== "sound" && (
                <div className="field"><label>Size</label>
                  <select value={set.longSide ? `l${set.longSide}` : "p"} disabled={busy} onChange={(e) => {
                    const v = e.target.value;
                    setSet({ ...set, width: 0, height: 0, scale: 1, longSide: v === "p" ? 0 : Number(v.slice(1)) });
                  }}>
                    <option value="p">Same as the project ({view.project.seq.width}×{view.project.seq.height})</option>
                    {[3840, 2560, 1920, 1280, 854, 640].map((n) => <option key={n} value={`l${n}`}>{n} pixels on the long side</option>)}
                  </select></div>
              )}
              {(sort === "movie" || sort === "silent") && (
                <div className="field"><label>Frames per second</label>
                  <select value={set.fps} disabled={busy} onChange={(e) => change("fps", Number(e.target.value))}>
                    <option value={0}>Same as the project</option>
                    {[23.976, 24, 25, 29.97, 30, 50, 59.94, 60].map((n) => <option key={n} value={n}>{n}</option>)}
                  </select></div>
              )}
              {sort === "movie" && (
                <>
                  <div className="field"><div className="row"><label>Quality (lower number is better and bigger)</label><span className="val">{set.quality}</span></div>
                    <input type="range" min={10} max={36} value={set.quality} onChange={(e) => change("quality", Number(e.target.value))} disabled={busy || set.bitrateMode !== "crf"} /></div>
                  <div className="field"><label>Size of the file</label>
                    <select value={set.bitrateMode} disabled={busy} onChange={(e) => change("bitrateMode", e.target.value)}>
                      <option value="crf">Follow the quality above</option>
                      <option value="cbr">Steady bit rate</option>
                      <option value="vbr1Pass">Varying bit rate</option>
                    </select>
                    {set.bitrateMode !== "crf" && (<input type="number" min={100} step={100} value={set.bitrateKbps || 8000} disabled={busy} onChange={(e) => change("bitrateKbps", Number(e.target.value))} />)}
                    {set.bitrateMode !== "crf" && <span style={{ color: "var(--dim)" }}>kilobits per second</span>}</div>
                  {PROFILES[set.format] && (
                    <div className="field"><label>Profile</label>
                      <select value={set[profileKey] || ""} disabled={busy} onChange={(e) => change(profileKey, e.target.value)}>
                        <option value="">Default</option>
                        {PROFILES[set.format].map((p) => <option key={p} value={p}>{p}</option>)}
                      </select></div>
                  )}
                  <div className="field"><label>Use the graphics card to encode</label>
                    <select value={set.hardware} disabled={busy} onChange={(e) => change("hardware", e.target.value)}>
                      <option value="off">No</option><option value="auto">Yes, when there is one</option>
                    </select></div>
                </>
              )}
              {sort !== "frames" && sort !== "silent" && (
                <>
                  <label style={{ display: "flex", gap: 8, alignItems: "center" }}><input type="checkbox" checked={set.audio} disabled={busy} onChange={(e) => change("audio", e.target.checked)} /> Include the sound</label>
                  {set.audio && (
                    <div className="field"><label>Make the whole film this loud (LUFS; −14 is typical online)</label>
                      <div className="row">
                        <input type="checkbox" checked={set.loudnessLufs != null} disabled={busy} onChange={(e) => change("loudnessLufs", e.target.checked ? -14 : null)} />
                        <input type="number" step={1} min={-50} max={-5} value={set.loudnessLufs ?? -14} disabled={busy || set.loudnessLufs == null} onChange={(e) => change("loudnessLufs", Number(e.target.value))} />
                      </div></div>
                  )}
                </>
              )}
              {sort !== "sound" && (
                <>
                  <label style={{ display: "flex", gap: 8, alignItems: "center" }}><input type="checkbox" checked={set.burnCaptions} disabled={busy} onChange={(e) => change("burnCaptions", e.target.checked)} /> Show captions in the picture</label>
                  <div className="field"><label>Also write the captions to a text file</label>
                    <select value={set.captionSidecar} disabled={busy} onChange={(e) => change("captionSidecar", e.target.value)}>
                      <option value="">No</option><option value="srt">SubRip (.srt)</option><option value="vtt">WebVTT (.vtt)</option>
                    </select></div>
                </>
              )}
              <div className="field"><label>Which part</label>
                <select value={set.range} disabled={busy} onChange={(e) => change("range", e.target.value)}>
                  <option value="entire">The whole video</option>
                  <option value="inOut" disabled={!hasRange}>Between the In and Out points</option>
                  <option value="workArea">The work area</option>
                  <option value="custom">From and to times</option>
                </select>
                {set.range === "custom" && (
                  <div className="row">
                    <input type="number" step={0.1} min={0} value={set.startSeconds} onChange={(e) => change("startSeconds", Number(e.target.value))} /> to
                    <input type="number" step={0.1} min={0} value={set.endSeconds} onChange={(e) => change("endSeconds", Number(e.target.value))} /> seconds
                  </div>
                )}
              </div>
              <button className="btn line" style={{ alignSelf: "flex-start" }} onClick={keep} disabled={busy}>Save these settings as a choice…</button>
            </div>
          )}

          <div style={{ color: problem ? "var(--danger)" : "var(--dim)" }}>
            {problem ? problem : plan && (
              <>
                {fmt?.title}: {plan.width ? `${plan.width}×${plan.height}, ` : ""}{plan.fps ? `${plan.fps} fps, ` : ""}{plan.seconds.toFixed(1)} s
                {plan.estimatedMegabytes != null && `, about ${plan.estimatedMegabytes} MB`}
                {plan.warnings.map((w, i) => <div key={i}>• {w}</div>)}
              </>
            )}
          </div>

          {busy && (<div className="field"><div className="bar"><i style={{ width: `${(progress ?? 0) * 100}%` }} /></div><div style={{ color: "var(--dim)" }}>Exporting… {Math.round((progress ?? 0) * 100)}%</div></div>)}
          {done && !done.error && <div>Done. Saved to <b>{done.path}</b></div>}
          {done?.error && <div style={{ color: "var(--danger)" }}>{done.error}</div>}

          {queue.length > 0 && (
            <div className="sec">
              <div className="row" style={{ justifyContent: "space-between" }}>
                <b>Queue</b>
                <span>
                  {view.exportQueue.active
                    ? <button className="btn line" onClick={() => act("queue.stop")}>Pause</button>
                    : <button className="btn line" onClick={() => act("queue.start")}>Start</button>}
                  <button className="btn" onClick={() => act("queue.clear")}>Clear finished</button>
                </span>
              </div>
              {queue.map((q: QueueItem) => (
                <div key={q.id} className="field" style={{ gap: 3 }}>
                  <div className="row" style={{ justifyContent: "space-between" }}>
                    <span style={{ overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap", maxWidth: 420 }} title={q.path}>{q.title || q.path}</span>
                    <span>
                      <span style={{ color: q.state === "failed" ? "var(--danger)" : "var(--dim)", marginRight: 8 }}>{q.state}</span>
                      {(q.state === "waiting" || q.state === "running") && <button className="btn" onClick={() => act("queue.cancel", { id: q.id })}>Cancel</button>}
                      {(q.state === "failed" || q.state === "cancelled") && <button className="btn" onClick={() => act("queue.retry", { id: q.id, start: true })}>Retry</button>}
                      {q.state !== "running" && <button className="btn" onClick={() => act("queue.remove", { id: q.id })}>Remove</button>}
                    </span>
                  </div>
                  {q.state === "running" && <div className="bar"><i style={{ width: `${q.progress * 100}%` }} /></div>}
                  {q.error && <div style={{ color: "var(--danger)" }}>{q.error}</div>}
                </div>
              ))}
            </div>
          )}
        </div>
        <div className="actions">
          {busy ? <button className="btn line" onClick={() => api.exportCancel()}>Stop</button> : <button className="btn" onClick={props.onClose}>{done ? "Close" : "Cancel"}</button>}
          <button className="btn line" disabled={busy || view.duration === 0 || !!problem} onClick={enqueue}>Add to queue…</button>
          <button className="btn accent" disabled={busy || view.duration === 0 || !!problem} onClick={start}>{view.duration === 0 ? "Nothing to export yet" : "Export"}</button>
        </div>
      </div>
    </div>
  );
}
