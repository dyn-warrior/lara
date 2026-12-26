import React, { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Clip, decodeFrame, glide, srcTime, tick, View } from "./api";
import { Icon } from "./icons";

/** A mark drawn on the preview: where (fractions of the frame, 0,0 top left), when, and what to change there. */
export type Mark = { id: number; tool: "box" | "arrow" | "free" | "note"; pts: [number, number][]; t: number; until: number | null; note: string };
type Tool = Mark["tool"];

const COLORS = ["#ff3b5c", "#22c3d6", "#ffc531", "#7cf27c", "#c58bff", "#ff8a3d"];
const color = (i: number) => COLORS[(i - 1) % COLORS.length];
const clock = (s: number) => `${Math.floor(s / 60)}:${(s % 60).toFixed(2).padStart(5, "0")}`;

/** The area a mark covers, as fractions of the frame. */
function bounds(m: Mark): [number, number, number, number] {
  const xs = m.pts.map((p) => p[0]), ys = m.pts.map((p) => p[1]);
  return [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)];
}

/** Where the picture sits inside the canvas element (the canvas keeps its shape inside its box). */
function pictureRect(cv: HTMLCanvasElement) {
  const r = cv.getBoundingClientRect();
  const k = Math.min(r.width / cv.width, r.height / cv.height);
  const w = cv.width * k, h = cv.height * k;
  return { left: r.left + (r.width - w) / 2, top: r.top + (r.height - h) / 2, width: w, height: h };
}

/** The clips seen at time `t` (seconds) under a frame area, top first, each with the area in its own picture. */
export function clipsUnder(view: View, t: number, area: [number, number, number, number]) {
  const seq = view.project.seq;
  const at = tick(t);
  const video = seq.tracks.filter((tr) => tr.kind === "video");
  const out: { clip: Clip; track: string; local: [number, number, number, number]; kind: string; rotated: boolean }[] = [];
  for (let i = video.length - 1; i >= 0; i--) {
    const tr = video[i];
    if (tr.hidden) continue;
    for (const c of tr.clips) {
      if (!c.enabled || at < c.start || at >= c.start + c.dur) continue;
      const m = view.project.media.find((x) => x.id === c.media);
      let [iw, ih] = [1, 1];
      if (m && !c.graphic && !c.text && m.width > 0) {
        const fit = Math.min(seq.width / m.width, seq.height / m.height);
        [iw, ih] = [(m.width * fit) / seq.width, (m.height * fit) / seq.height];
      }
      const st = srcTime(c, at);
      const sc = glide(c.keys?.scale, st, c.scale), x = glide(c.keys?.x, st, c.x), y = glide(c.keys?.y, st, c.y);
      const L = 0.5 + x - (iw * sc) / 2, T = 0.5 + y - (ih * sc) / 2, W = iw * sc, H = ih * sc;
      if (area[2] < L || area[0] > L + W || area[3] < T || area[1] > T + H) continue;
      const f = (v: number) => Math.round(v * 1000) / 1000;
      out.push({ clip: c, track: `V${i + 1}`, local: [f((area[0] - L) / W), f((area[1] - T) / H), f((area[2] - L) / W), f((area[3] - T) / H)], kind: c.graphic ? "graphic" : c.text ? "text" : m?.kind ?? "clip", rotated: glide(c.keys?.rotation, st, c.rotation) !== 0 });
    }
  }
  return out;
}

/** What the agent is told about the marks: exact places, times, the clips under them, and how to act. */
export function describeMarks(view: View, marks: Mark[], general: string): string {
  const seq = view.project.seq;
  const fps = seq.fps.num / seq.fps.den;
  const r = (v: number) => v.toFixed(3);
  const lines: string[] = [`[The person drew ${marks.length} mark${marks.length === 1 ? "" : "s"} on the video preview and wrote what to change at each. Positions are fractions of the ${seq.width}x${seq.height} frame: (0,0) top left, (1,1) bottom right. The attached marked frame(s) show each mark drawn and numbered in its colour.`];
  for (const m of marks) {
    const [x0, y0, x1, y1] = bounds(m);
    const what = m.tool === "box" ? "Box" : m.tool === "arrow" ? "Arrow" : m.tool === "free" ? "Drawn outline" : "Pin";
    const when = m.until != null && m.until > m.t ? `from ${clock(m.t)} to ${clock(m.until)} (${m.t.toFixed(2)}–${m.until.toFixed(2)} s)` : `at ${clock(m.t)} (${m.t.toFixed(2)} s, frame ${Math.round(m.t * fps)})`;
    lines.push("");
    lines.push(`Mark ${m.id}: ${what} ${when}.`);
    lines.push(`  Change: ${m.note.trim() ? `"${m.note.trim()}"` : "(no note: see the general request)"}`);
    if (m.tool === "arrow") {
      lines.push(`  Arrow from (${r(m.pts[0][0])}, ${r(m.pts[0][1])}) pointing to (${r(m.pts[1][0])}, ${r(m.pts[1][1])}) = ${Math.round(m.pts[1][0] * seq.width)},${Math.round(m.pts[1][1] * seq.height)} px; it points at what to change, or shows a direction to move something.`);
    } else if (m.tool === "note") {
      lines.push(`  At (${r(x0)}, ${r(y0)}) = ${Math.round(x0 * seq.width)},${Math.round(y0 * seq.height)} px.`);
    } else {
      lines.push(`  Area x ${r(x0)}–${r(x1)}, y ${r(y0)}–${r(y1)} = ${Math.round(x0 * seq.width)},${Math.round(y0 * seq.height)} to ${Math.round(x1 * seq.width)},${Math.round(y1 * seq.height)} px; centre (${r((x0 + x1) / 2)}, ${r((y0 + y1) / 2)}).`);
      if (m.tool === "free") lines.push(`  Outline points: ${m.pts.filter((_, i) => i % Math.max(1, Math.floor(m.pts.length / 16)) === 0).map((p) => `(${r(p[0])}, ${r(p[1])})`).join(" ")}`);
    }
    const under = clipsUnder(view, m.t, m.tool === "note" || m.tool === "arrow" ? [m.pts[m.pts.length - 1][0], m.pts[m.pts.length - 1][1], m.pts[m.pts.length - 1][0], m.pts[m.pts.length - 1][1]] : [x0, y0, x1, y1]);
    if (under.length) {
      lines.push(`  Under it, top first: ${under.map((u) => `clip ${u.clip.id} "${u.clip.name}" on ${u.track} (${u.kind}${u.rotated ? ", rotated" : ""}), the mark at x ${u.local[0]}–${u.local[2]}, y ${u.local[1]}–${u.local[3]} of that clip's own picture`).join("; ")}.`);
    } else lines.push("  No clip is under it at that moment (empty frame).");
  }
  if (general.trim()) { lines.push(""); lines.push(`General request: "${general.trim()}"`); }
  lines.push("");
  lines.push("How to act: change only what is marked, as the notes say, and leave the rest of the video alone. Use the editor first: move, scale or crop the clip (position and scale are offsets from the frame centre), edit the text or graphic under the mark, or limit an effect, blur, colour change or brightness to the area with a mask on that clip (mask.add with the area in the clip's own picture, then mask.track so it follows movement; mask effects work inside it). For a change the editor cannot make (remove or replace an object, change what is in the picture), make that part again with AI: export the frame (file.export-frame), edit it with generate_image using it as a reference and the mark as the place, then generate_video from it as first_frame and cut it in for that moment (paid: the person is asked). A mark with a time range applies to that range; a single-moment mark on a clip applies to that clip where it makes sense, else ask. Look at the result (look at the frame) and say what you changed.]");
  return lines.join("\n");
}

/** Draw the marks for one moment onto a picture of the frame (for the model to see), as a PNG data URL. */
async function markedFrame(t: number, marks: Mark[]): Promise<string | null> {
  const f = await decodeFrame(await invoke<ArrayBuffer>("seek", { t }));
  if (!f) return null;
  const c = document.createElement("canvas");
  c.width = f.bitmap.width; c.height = f.bitmap.height;
  const g = c.getContext("2d")!;
  g.drawImage(f.bitmap, 0, 0);
  f.bitmap.close();
  const W = c.width, H = c.height, lw = Math.max(3, W / 300);
  for (const m of marks) {
    g.strokeStyle = g.fillStyle = color(m.id);
    g.lineWidth = lw; g.lineJoin = g.lineCap = "round";
    const P = m.pts.map(([x, y]) => [x * W, y * H] as [number, number]);
    if (m.tool === "box") g.strokeRect(P[0][0], P[0][1], P[1][0] - P[0][0], P[1][1] - P[0][1]);
    else if (m.tool === "arrow") {
      const [a, b] = P;
      g.beginPath(); g.moveTo(a[0], a[1]); g.lineTo(b[0], b[1]); g.stroke();
      const ang = Math.atan2(b[1] - a[1], b[0] - a[0]), hl = lw * 5;
      g.beginPath(); g.moveTo(b[0], b[1]); g.lineTo(b[0] - hl * Math.cos(ang - 0.45), b[1] - hl * Math.sin(ang - 0.45)); g.lineTo(b[0] - hl * Math.cos(ang + 0.45), b[1] - hl * Math.sin(ang + 0.45)); g.closePath(); g.fill();
    } else if (m.tool === "free") { g.beginPath(); P.forEach((p, i) => (i ? g.lineTo(p[0], p[1]) : g.moveTo(p[0], p[1]))); g.stroke(); }
    else { g.beginPath(); g.arc(P[0][0], P[0][1], lw * 3, 0, Math.PI * 2); g.fill(); }
    // The number, with the note beside it.
    const [bx, by] = [Math.min(...P.map((p) => p[0])), Math.min(...P.map((p) => p[1]))];
    const fs = Math.max(14, W / 50);
    g.font = `bold ${fs}px system-ui, sans-serif`;
    const label = `${m.id}${m.note.trim() ? "  " + m.note.trim().slice(0, 60) : ""}`;
    const tw = g.measureText(label).width + fs * 0.8;
    const lx = Math.min(Math.max(0, bx), W - tw), ly = Math.max(fs * 1.4, by - fs * 0.4);
    g.fillStyle = "rgba(0,0,0,.72)"; g.fillRect(lx, ly - fs * 1.15, tw, fs * 1.45);
    g.fillStyle = color(m.id); g.fillText(label, lx + fs * 0.4, ly);
  }
  return c.toDataURL("image/png");
}

/** Drawing on the preview: boxes, arrows, outlines and pins, each with a note, sent to Ask Lara to edit there. */
export function AnnotateLayer(props: { view: View; playhead: number; canvas: React.RefObject<HTMLCanvasElement>; marks: Mark[]; setMarks: (m: Mark[]) => void; tool: Tool; editing: number | null; setEditing: (id: number | null) => void }) {
  const { marks, setMarks, tool } = props;
  const svg = useRef<SVGSVGElement>(null);
  const [draft, setDraft] = useState<Mark | null>(null);
  const [, bump] = useState(0);
  // The stage changes size (the bar under it, the window, the panels): draw again whenever it does.
  useEffect(() => {
    const f = () => bump((n) => n + 1);
    const ro = new ResizeObserver(f);
    const stage = svg.current?.parentElement;
    if (stage) ro.observe(stage);
    if (props.canvas.current) ro.observe(props.canvas.current);
    window.addEventListener("resize", f);
    const t = setTimeout(f, 50);
    return () => { ro.disconnect(); window.removeEventListener("resize", f); clearTimeout(t); };
  }, []);
  const cv = props.canvas.current;
  const box = svg.current?.getBoundingClientRect();
  if (!cv) return <svg ref={svg} className="annotate" />;
  const pr = pictureRect(cv);
  const ox = pr.left - (box?.left ?? 0), oy = pr.top - (box?.top ?? 0);
  const fps = props.view.project.seq.fps.num / props.view.project.seq.fps.den;
  const near = (m: Mark) => Math.abs(m.t - props.playhead) < 0.75 / fps || (m.until != null && props.playhead >= m.t && props.playhead <= m.until);
  // Measured at the moment of the click, never from an earlier layout.
  const toFrac = (e: React.PointerEvent): [number, number] => { const q = pictureRect(cv); return [Math.min(1, Math.max(0, (e.clientX - q.left) / q.width)), Math.min(1, Math.max(0, (e.clientY - q.top) / q.height))]; };
  const nextId = () => (marks.length ? Math.max(...marks.map((m) => m.id)) + 1 : 1);
  const down = (e: React.PointerEvent) => {
    if (e.button !== 0) return;
    const p = toFrac(e);
    if (tool === "note") {
      const m: Mark = { id: nextId(), tool, pts: [p], t: props.playhead, until: null, note: "" };
      setMarks([...marks, m]); props.setEditing(m.id); return;
    }
    (e.target as Element).setPointerCapture(e.pointerId);
    setDraft({ id: nextId(), tool, pts: tool === "free" ? [p] : [p, p], t: props.playhead, until: null, note: "" });
  };
  const move = (e: React.PointerEvent) => {
    if (!draft) return;
    const p = toFrac(e);
    setDraft(draft.tool === "free" ? { ...draft, pts: [...draft.pts, p] } : { ...draft, pts: [draft.pts[0], p] });
  };
  const up = () => {
    if (!draft) return;
    const [x0, y0, x1, y1] = bounds(draft);
    const big = (x1 - x0) * pr.width > 6 || (y1 - y0) * pr.height > 6;
    let m = draft;
    if (m.tool === "box") m = { ...m, pts: [[x0, y0], [x1, y1]] };
    if (big) { setMarks([...marks, m]); props.setEditing(m.id); }
    setDraft(null);
  };
  const P = (p: [number, number]) => [ox + p[0] * pr.width, oy + p[1] * pr.height] as [number, number];
  const shape = (m: Mark, live = false) => {
    const col = color(m.id);
    const pts = m.pts.map(P);
    const sw = live ? 2 : 2.5;
    let el: React.ReactNode = null;
    if (m.tool === "box") { const [a, b] = [pts[0], pts[1]]; el = <rect x={Math.min(a[0], b[0])} y={Math.min(a[1], b[1])} width={Math.abs(b[0] - a[0])} height={Math.abs(b[1] - a[1])} fill={col + "1a"} stroke={col} strokeWidth={sw} />; }
    else if (m.tool === "arrow") el = <line x1={pts[0][0]} y1={pts[0][1]} x2={pts[1][0]} y2={pts[1][1]} stroke={col} strokeWidth={sw + 0.5} markerEnd={`url(#ah${m.id % COLORS.length})`} />;
    else if (m.tool === "free") el = <polyline points={pts.map((p) => p.join(",")).join(" ")} fill="none" stroke={col} strokeWidth={sw} strokeLinejoin="round" strokeLinecap="round" />;
    else el = <circle cx={pts[0][0]} cy={pts[0][1]} r={7} fill={col} stroke="#000" strokeWidth={1} />;
    const lx = Math.min(...pts.map((p) => p[0])), ly = Math.min(...pts.map((p) => p[1]));
    return (
      <g key={m.id + (live ? "d" : "")}>
        {el}
        {!live && (
          <g style={{ cursor: "pointer" }} onPointerDown={(e) => { e.stopPropagation(); props.setEditing(m.id); }}>
            <rect x={lx - 1} y={ly - 22} width={20} height={18} rx={4} fill={col} />
            <text x={lx + 9} y={ly - 9} textAnchor="middle" fontSize={12} fontWeight={700} fill="#000">{m.id}</text>
          </g>
        )}
      </g>
    );
  };
  const editing = marks.find((m) => m.id === props.editing && near(m));
  return (
    <>
      <svg ref={svg} className="annotate on" onPointerDown={down} onPointerMove={move} onPointerUp={up} style={{ cursor: tool === "note" ? "copy" : "crosshair" }}>
        <defs>{COLORS.map((c, i) => <marker key={i} id={`ah${(i + 1) % COLORS.length}`} viewBox="0 0 10 10" refX="7" refY="5" markerWidth="5" markerHeight="5" orient="auto-start-reverse"><path d="M0,0 L10,5 L0,10 z" fill={c} /></marker>)}</defs>
        <rect x={ox} y={oy} width={pr.width} height={pr.height} fill="none" stroke="rgba(255,255,255,.25)" strokeDasharray="4 4" />
        {marks.filter(near).map((m) => shape(m))}
        {draft && shape(draft, true)}
      </svg>
      {editing && (() => {
        const [x0, , , y1] = bounds(editing);
        const [px, py] = P([x0, y1]);
        return (
          <div className="mark-note" style={{ left: Math.min(px, (box?.width ?? 400) - 280), top: Math.min(py + 8, (box?.height ?? 300) - 90), borderColor: color(editing.id) }} onPointerDown={(e) => e.stopPropagation()}>
            <b style={{ color: color(editing.id) }}>{editing.id}</b>
            <textarea autoFocus rows={2} value={editing.note} placeholder="What should change here?" onChange={(e) => setMarks(marks.map((m) => (m.id === editing.id ? { ...m, note: e.target.value } : m)))}
              onKeyDown={(e) => { if (e.key === "Enter" && !e.shiftKey) { e.preventDefault(); props.setEditing(null); } if (e.key === "Escape") { e.stopPropagation(); props.setEditing(null); } }} />
            <button className="link dim" title="Remove this mark" onClick={() => { setMarks(marks.filter((m) => m.id !== editing.id)); props.setEditing(null); }}>✕</button>
          </div>
        );
      })()}
    </>
  );
}

/** The bar under the preview while drawing: tools, the list of marks with their notes, and Send to Lara. */
export function AnnotateBar(props: { view: View; playhead: number; marks: Mark[]; setMarks: (m: Mark[]) => void; tool: Tool; setTool: (t: Tool) => void; setEditing: (id: number | null) => void; seek: (s: number) => void; onClose: () => void; say: (t: string, bad?: boolean) => void }) {
  const { marks, setMarks } = props;
  const [general, setGeneral] = useState("");
  const [sending, setSending] = useState(false);
  const tools: [Tool, string, string][] = [["box", "box", "Box: drag around what to change"], ["arrow", "arrow", "Arrow: point at something, or show where it should move"], ["free", "free", "Draw: circle or outline any shape"], ["note", "pin", "Pin: click a spot and write a note"]];
  const send = async () => {
    if (!marks.length) return;
    setSending(true);
    const back = props.playhead;
    try {
      const times = Array.from(new Set(marks.map((m) => Math.round(m.t * 1000) / 1000)));
      const files: any[] = [];
      for (const t of times) {
        const url = await markedFrame(t, marks.filter((m) => Math.abs(m.t - t) < 0.001));
        if (!url) continue;
        const got = await invoke<any[]>("ai_paste", { name: `marked-frame-${t.toFixed(2)}s.png`, data: url });
        files.push(...got);
      }
      await invoke("seek", { t: back });
      const detail = describeMarks(props.view, marks, general);
      files.push({ kind: "marks", name: `${marks.length} mark${marks.length === 1 ? "" : "s"} on the preview`, path: "", text: detail });
      const said = general.trim() || marks.map((m) => `${m.id}. ${m.note.trim() || "(see the mark)"}`).join("\n");
      window.dispatchEvent(new CustomEvent("lara-ask", { detail: { text: said, files } }));
      setMarks([]); setGeneral(""); props.onClose();
    } catch (e) { props.say(String(e), true); }
    setSending(false);
  };
  return (
    <div className="annotate-bar">
      <div className="ab-row">
        <b>Mark what to change</b>
        <div className="ab-tools">{tools.map(([t, icon, tip]) => <button key={t} className={"ibtn" + (props.tool === t ? " on" : "")} title={tip} onClick={() => props.setTool(t)}><Icon name={icon} size={16} /></button>)}</div>
        <span className="spacer" />
        {marks.length > 0 && <button className="link dim" onClick={() => setMarks([])}>Clear</button>}
        <button className="ibtn" title="Stop drawing (Esc)" onClick={props.onClose}>✕</button>
      </div>
      {marks.length > 0 && (
        <div className="ab-marks">
          {marks.map((m) => (
            <div key={m.id} className="ab-mark">
              <span className="ab-num" style={{ background: color(m.id) }} onClick={() => { props.seek(m.t); props.setEditing(m.id); }} title="Go to this mark">{m.id}</span>
              <button className="link small" onClick={() => props.seek(m.t)}>{clock(m.t)}</button>
              <input value={m.note} placeholder="What to change here" onChange={(e) => setMarks(marks.map((x) => (x.id === m.id ? { ...x, note: e.target.value } : x)))} />
              {m.until != null ? (
                <span className="small">until <button className="link small" onClick={() => props.seek(m.until!)}>{clock(m.until)}</button> <button className="link dim small" title="Only this moment" onClick={() => setMarks(marks.map((x) => (x.id === m.id ? { ...x, until: null } : x)))}>✕</button></span>
              ) : (
                <button className="link small" title="Make the change last from the mark until the playhead" disabled={props.playhead <= m.t} onClick={() => setMarks(marks.map((x) => (x.id === m.id ? { ...x, until: props.playhead } : x)))}>until playhead</button>
              )}
              <button className="link dim" title="Remove" onClick={() => setMarks(marks.filter((x) => x.id !== m.id))}>✕</button>
            </div>
          ))}
        </div>
      )}
      <div className="ab-row">
        <input className="ab-general" value={general} placeholder="Anything else for Lara (optional)" onChange={(e) => setGeneral(e.target.value)} onKeyDown={(e) => e.key === "Enter" && send()} />
        <button className="btn accent" disabled={!marks.length || sending} onClick={send}><Icon name="ai" size={14} /> {sending ? "Sending…" : `Send to Lara${marks.length ? ` (${marks.length})` : ""}`}</button>
      </div>
    </div>
  );
}

