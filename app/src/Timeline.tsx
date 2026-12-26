import React, { useEffect, useMemo, useRef, useState } from "react";
import { dropStock } from "./Browse";
import { api, Clip, Media, Track, TPS, View, sec, tick } from "./api";
import { Icon } from "./icons";

const ROW = 52;
const SNAP_PX = 8;

const thumbs = new Map<string, Promise<string>>();
export function thumbUrl(media: number, at: number, h: number, path = ""): Promise<string> {
  // The file's path is part of the key: ids repeat from one project to the next.
  const key = `${media}:${path}:${at.toFixed(1)}:${h}`;
  let p = thumbs.get(key);
  if (!p) {
    p = api.thumbnail(media, at, h).then((b) => URL.createObjectURL(b));
    thumbs.set(key, p);
  }
  return p;
}

const waves = new Map<number, Promise<Uint8Array>>();
function waveOf(media: number, rev: string) {
  const key = media;
  let p = waves.get(key);
  if (!p) {
    p = api.waveform(media).catch(() => new Uint8Array(0));
    waves.set(key, p);
  }
  return p;
}
export function forgetMedia() {
  // Another project numbers its files from the same ids: pictures kept from the last one would show the wrong file.
  waves.clear();
  thumbs.clear();
}

type Exec = (id: string, params?: Record<string, unknown>) => Promise<any>;

type Drag =
  | { kind: "move"; id: number; ids: number[]; x0: number; y0: number; dx: number; dy: number; moved: boolean; start: number; end: number; trackKind: string }
  | { kind: "trim"; id: number; edge: "start" | "end"; x0: number; dx: number; clip: Clip; ripple: boolean };

export default function Timeline(props: {
  view: View;
  playhead: number;
  zoom: number;
  setZoom: (z: number) => void;
  seek: (s: number) => void;
  exec: Exec;
  play: boolean;
}) {
  const { view, playhead, zoom, seek, exec } = props;
  const seq = view.project.seq;
  const scroller = useRef<HTMLDivElement>(null);
  const [drag, setDrag] = useState<Drag | null>(null);
  const [hot, setHot] = useState<number | null>(null);
  const dragRef = useRef<Drag | null>(null);
  dragRef.current = drag;

  const total = Math.max(sec(view.duration) + 20, 40);
  const width = total * zoom;
  const selected = useMemo(() => new Set(view.selection), [view.selection]);
  const mediaById = useMemo(() => new Map(view.project.media.map((m) => [m.id, m])), [view.project.media]);

  // Points a dragged edge may stick to.
  function snapPoints(skip: Set<number>): number[] {
    const pts = [0, playhead];
    for (const t of seq.tracks) for (const c of t.clips) if (!skip.has(c.id)) pts.push(sec(c.start), sec(c.start + c.dur));
    for (const m of seq.markers) pts.push(sec(m.at));
    if (seq.markIn != null) pts.push(sec(seq.markIn));
    if (seq.markOut != null) pts.push(sec(seq.markOut));
    return pts;
  }
  function snapTo(t: number, pts: number[]): number {
    if (!view.snapping) return t;
    let best = t, bd = SNAP_PX / zoom;
    for (const p of pts) if (Math.abs(p - t) < bd) { bd = Math.abs(p - t); best = p; }
    return best;
  }

  // Where a drag currently lands, in seconds and rows.
  function landing(d: Drag): { by: number; rows: number; guide: number | null } {
    if (d.kind !== "move") return { by: 0, rows: 0, guide: null };
    const skip = new Set(seq.tracks.flatMap((t) => t.clips.map((c) => c.id)).filter((id) => d.ids.includes(id)));
    const pts = snapPoints(skip);
    let by = d.dx / zoom;
    let guide: number | null = null;
    const a = snapTo(d.start + by, pts), b = snapTo(d.end + by, pts);
    const da = Math.abs(a - (d.start + by)), db = Math.abs(b - (d.end + by));
    if (a !== d.start + by && (da <= db || b === d.end + by)) { by = a - d.start; guide = a; }
    else if (b !== d.end + by) { by = b - d.end; guide = b; }
    if (d.start + by < 0) by = -d.start;
    return { by, rows: Math.round(d.dy / ROW), guide };
  }

  useEffect(() => {
    if (!drag) return;
    const move = (e: MouseEvent) => {
      setDrag((d) => {
        if (!d) return d;
        const dx = e.clientX - d.x0;
        if (d.kind === "move") {
          const dy = e.clientY - d.y0;
          return { ...d, dx, dy, moved: d.moved || Math.abs(dx) > 3 || Math.abs(dy) > 3 };
        }
        return { ...d, dx, ripple: e.shiftKey };
      });
    };
    const up = async () => {
      const d = dragRef.current;
      setDrag(null);
      if (!d) return;
      if (d.kind === "move" && d.moved) {
        const { by, rows } = landing(d);
        if (Math.abs(by) > 1e-6 || rows !== 0) await exec("clip.move", { clips: d.ids, by, trackBy: rows });
      } else if (d.kind === "trim" && Math.abs(d.dx) > 1) {
        const edge = d.edge === "start" ? sec(d.clip.start) : sec(d.clip.start + d.clip.dur);
        const pts = snapPoints(new Set([d.clip.id]));
        await exec("clip.trim", { clip: d.id, edge: d.edge, to: snapTo(edge + d.dx / zoom, pts), ripple: d.ripple });
      }
    };
    window.addEventListener("mousemove", move);
    window.addEventListener("mouseup", up);
    return () => {
      window.removeEventListener("mousemove", move);
      window.removeEventListener("mouseup", up);
    };
  }, [!!drag, zoom, view]);

  function pressClip(e: React.MouseEvent, c: Clip, t: Track) {
    if (e.button !== 0 || t.locked) return;
    e.stopPropagation();
    let ids = view.selection;
    if (e.shiftKey || e.ctrlKey || e.metaKey) {
      exec("edit.select", { clips: [c.id], toggle: true });
      return;
    }
    if (!selected.has(c.id)) {
      ids = [c.id];
      exec("edit.select", { clips: ids });
    }
    setDrag({ kind: "move", id: c.id, ids, x0: e.clientX, y0: e.clientY, dx: 0, dy: 0, moved: false, start: sec(c.start), end: sec(c.start + c.dur), trackKind: t.kind });
  }

  function pressGrip(e: React.MouseEvent, c: Clip, edge: "start" | "end") {
    if (e.button !== 0) return;
    e.stopPropagation();
    if (e.altKey) {
      // Alt-click chooses the cut for keyboard trimming instead of dragging it.
      const tr = seq.tracks.find((t) => t.clips.some((x) => x.id === c.id));
      if (tr) exec("trim.select-edit-point", { at: sec(edge === "start" ? c.start : c.start + c.dur), track: tr.id, side: edge === "start" ? "in" : "out", add: e.shiftKey });
      return;
    }
    exec("edit.select", { clips: [c.id] });
    setDrag({ kind: "trim", id: c.id, edge, x0: e.clientX, dx: 0, clip: c, ripple: e.shiftKey });
  }

  function timeAt(clientX: number) {
    const r = scroller.current!.getBoundingClientRect();
    return Math.max(0, (clientX - r.left + scroller.current!.scrollLeft) / zoom);
  }

  function scrub(e: React.MouseEvent) {
    seek(timeAt(e.clientX));
    const move = (ev: MouseEvent) => seek(timeAt(ev.clientX));
    const up = () => {
      window.removeEventListener("mousemove", move);
      window.removeEventListener("mouseup", up);
    };
    window.addEventListener("mousemove", move);
    window.addEventListener("mouseup", up);
  }

  function dropOn(e: React.DragEvent, t: Track) {
    e.preventDefault();
    setHot(null);
    if (e.dataTransfer.types.includes("application/x-lara-stock")) {
      dropStock(e, t.id, Math.max(0, timeAt(e.clientX)), view.project.snapTogether, exec);
      return;
    }
    const m = Number(e.dataTransfer.getData("application/x-lara-media"));
    if (!m) return;
    const at = Math.max(0, timeAt(e.clientX));
    exec("clip.add", { media: m, at, track: t.id, mode: view.project.snapTogether ? "insert" : "overwrite" });
  }

  // Keep the playhead in view when it moves.
  useEffect(() => {
    const s = scroller.current;
    if (!s) return;
    const x = playhead * zoom;
    if (x > s.scrollLeft + s.clientWidth - 40 || x < s.scrollLeft) s.scrollLeft = Math.max(0, x - 80);
  }, [playhead, props.play]);

  function onWheel(e: React.WheelEvent) {
    if (e.ctrlKey || e.metaKey) {
      const f = e.deltaY < 0 ? 1.15 : 1 / 1.15;
      const t = timeAt(e.clientX);
      const z = Math.min(600, Math.max(4, zoom * f));
      props.setZoom(z);
      requestAnimationFrame(() => {
        const r = scroller.current!.getBoundingClientRect();
        scroller.current!.scrollLeft = t * z - (e.clientX - r.left);
      });
    }
  }

  const step = [0.1, 0.25, 0.5, 1, 2, 5, 10, 15, 30, 60, 120, 300, 600].find((s) => s * zoom >= 80) ?? 600;
  const ticks: number[] = [];
  for (let t = 0; t < total; t += step) ticks.push(t);
  const label = (t: number) => `${Math.floor(t / 60)}:${String(Math.floor(t % 60)).padStart(2, "0")}${step < 1 ? "." + String(Math.round((t % 1) * 10)) : ""}`;

  const land = drag && drag.kind === "move" && drag.moved ? landing(drag) : null;

  return (
    <div className="tl-main">
      <div className="heads">
        <div className="corner" />
        {seq.tracks.map((t) => (
          <div className="head" key={t.id}>
            <span className="tn" title={t.name}>{t.name}</span>
            <button className={"mini" + (t.locked ? " on" : "")} title={t.locked ? "Unlock track" : "Lock track"} onClick={() => exec("track.set", { track: t.id, locked: !t.locked })}><Icon name={t.locked ? "lock" : "unlock"} size={15} /></button>
            {t.kind === "audio" ? (
              <button className={"mini" + (t.muted ? " on" : "")} title={t.muted ? "Unmute" : "Mute"} onClick={() => exec("track.set", { track: t.id, muted: !t.muted })}><Icon name={t.muted ? "mute" : "sound"} size={15} /></button>
            ) : (
              <button className={"mini" + (t.hidden ? " on" : "")} title={t.hidden ? "Show in picture" : "Hide from picture"} onClick={() => exec("track.set", { track: t.id, hidden: !t.hidden })}><Icon name={t.hidden ? "eyeoff" : "eye"} size={15} /></button>
            )}
          </div>
        ))}
        {seq.captions.map((ct, i) => (
          <div className="head" style={{ height: 34 }} key={"ch" + ct.id}><span className="tn">C{i + 1} {ct.name}</span></div>
        ))}
      </div>
      <div className="tl-scroll" ref={scroller} onWheel={onWheel}>
        <div className="tl-inner" style={{ width }}>
          <div className="ruler" onMouseDown={scrub}>
            {seq.markIn != null && seq.markOut != null && <div className="range" style={{ left: sec(seq.markIn) * zoom, width: (sec(seq.markOut) - sec(seq.markIn)) * zoom }} />}
            {!seq.options.workBarHidden && (
              <div className={"workbar" + (seq.workIn != null && seq.workOut != null ? "" : " off")} title={seq.workIn != null && seq.workOut != null ? "Work area" : "Work area: the whole timeline"}
                style={seq.workIn != null && seq.workOut != null ? { left: sec(seq.workIn) * zoom, width: (sec(seq.workOut) - sec(seq.workIn)) * zoom } : { left: 0, width }} />
            )}
            {(["videoIn", "videoOut", "audioIn", "audioOut"] as const).map((k) => seq.options.split[k] != null && (
              <div key={k} className={"splitmark " + k} title={{ videoIn: "Picture In", videoOut: "Picture Out", audioIn: "Sound In", audioOut: "Sound Out" }[k]} style={{ left: sec(seq.options.split[k]!) * zoom }} />
            ))}
            {(view.renderBar ?? []).map((r, i) => (<div key={"rb" + i} className={"renderbar " + r.state} title={r.state === "rendered" ? "Rendered: plays smoothly" : "Has effects: not rendered yet"} style={{ left: sec(r.start) * zoom, width: (sec(r.end) - sec(r.start)) * zoom }} />))}
            {ticks.map((t) => (<div className="tick" key={t} style={{ left: t * zoom }}>{label(t)}</div>))}
            {seq.markers.filter((m) => !seq.options.hiddenMarkerColors.includes(m.color.trim().toLowerCase())).map((m) => (<div className="flag" key={m.id} title={m.name || "Marker"} style={{ left: sec(m.at) * zoom, background: m.color }} />))}
          </div>
          {seq.tracks.map((t, ti) => (
            <div
              key={t.id}
              className={"lane" + (t.locked ? " locked" : "") + (hot === t.id ? " hot" : "")}
              onMouseDown={(e) => { if (e.button === 0) { exec("edit.deselect"); scrub(e); } }}
              onDragOver={(e) => { if (e.dataTransfer.types.includes("application/x-lara-media") || e.dataTransfer.types.includes("application/x-lara-stock")) { e.preventDefault(); setHot(t.id); } }}
              onDragLeave={() => setHot(null)}
              onDrop={(e) => dropOn(e, t)}
            >
              {view.gapSel && view.gapSel.track === t.id && <div className="gapsel" style={{ left: sec(view.gapSel.start) * zoom, width: sec(view.gapSel.end - view.gapSel.start) * zoom }} title="Gap: use Close gap" />}
              {view.throughEdits.filter((q) => q.track === t.id).map((q, i) => (<div key={"te" + i} className="through" style={{ left: sec(q.at) * zoom }} title="Through edit: the shot carries on unchanged" />))}
              {view.duplicateFrames.flatMap((d, di) => d.uses.filter((u) => u.track === t.id).map((u, ui) => (
                <div key={`df${di}-${ui}`} className="repeat" title={`Frames of ${d.name} used more than once`} style={{ left: sec(u.from) * zoom, width: Math.max(3, sec(u.to - u.from) * zoom) }} />
              )))}
              {view.trim.filter((q) => q.track === t.id).map((q, i) => (
                <div key={"trim" + i} className={"trimpt " + q.side} style={{ left: sec(q.at) * zoom }} title="Trim edge selected" />
              ))}
              {t.clips.map((c, ci) => c.transition ? (
                <div key={"tx" + c.id} className="tx" title={"Transition: " + c.transition.kind.replace(/_/g, " ")}
                  style={{ left: sec(c.start - (ci > 0 && t.clips[ci - 1].start + t.clips[ci - 1].dur === c.start ? c.transition.dur / 2 : 0)) * zoom, width: Math.max(8, sec(c.transition.dur) * zoom) }}
                  onMouseDown={(e) => { e.stopPropagation(); exec("edit.select", { clips: [c.id] }); }} />
              ) : null)}
              {t.clips.map((c) => {
                const trimming = drag && drag.kind === "trim" && drag.id === c.id ? drag : null;
                const moving = land && drag!.kind === "move" && (drag as any).ids.includes(c.id);
                let left = sec(c.start) * zoom, w = sec(c.dur) * zoom;
                let dy = 0;
                if (moving) { left += land!.by * zoom; dy = land!.rows * ROW; }
                if (trimming) {
                  const d = trimming.dx;
                  if (trimming.edge === "start") { left += d; w -= d; } else w += d;
                }
                return (
                  <ClipView
                    key={c.id}
                    clip={c}
                    media={c.media != null ? mediaById.get(c.media) : undefined}
                    kind={t.kind}
                    selected={selected.has(c.id)}
                    dragging={!!moving}
                    style={{ left, width: Math.max(4, w), transform: dy ? `translateY(${dy}px)` : undefined }}
                    onPress={(e) => pressClip(e, c, t)}
                    onGrip={(e, edge) => pressGrip(e, c, edge)}
                    zoom={zoom}
                  />
                );
              })}
            </div>
          ))}
          {seq.captions.map((ct) => (
            <div className="lane capl" key={"cl" + ct.id} onMouseDown={(e) => { if (e.button === 0) scrub(e); }}>
              {ct.captions.map((c) => (
                <div key={c.id} className={"capbox" + (view.captionSel.includes(c.id) ? " sel" : "")} title={c.text}
                  style={{ left: sec(c.start) * zoom, width: Math.max(4, sec(c.end - c.start) * zoom) }}
                  onMouseDown={(e) => { e.stopPropagation(); exec("captions.go-to", { caption: c.id }); }}>{c.text.replace(/\n/g, " ")}</div>
              ))}
            </div>
          ))}
          {land?.guide != null && <div className="snapline" style={{ left: land.guide * zoom }} />}
          <div className="playhead" style={{ left: playhead * zoom }} />
        </div>
      </div>
    </div>
  );
}

function ClipView(props: {
  clip: Clip; media?: Media; kind: string; selected: boolean; dragging: boolean; style: React.CSSProperties; zoom: number;
  onPress: (e: React.MouseEvent) => void; onGrip: (e: React.MouseEvent, edge: "start" | "end") => void;
}) {
  const { clip: c, media: m } = props;
  const words = !!c.text;
  const cls = ["clip", words ? "words" : m?.kind === "image" ? "image" : props.kind, props.selected ? "sel" : "", props.dragging ? "drag" : "", c.enabled ? "" : "off"].join(" ");
  const [pic, setPic] = useState<string | null>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const pixels = Math.max(4, sec(c.dur) * props.zoom);

  useEffect(() => {
    let live = true;
    if (props.kind === "video" && m && m.kind !== "audio") thumbUrl(m.id, sec(c.srcIn), 64, m.path).then((u) => live && setPic(u)).catch(() => {});
    return () => { live = false; };
  }, [m?.id, c.srcIn, props.kind]);

  useEffect(() => {
    if (props.kind !== "audio" || !m) return;
    let live = true;
    waveOf(m.id, "").then((peaks) => {
      const cv = canvas.current;
      if (!live || !cv || peaks.length === 0) return;
      const w = Math.min(4000, Math.ceil(pixels)), h = cv.clientHeight || 40;
      cv.width = w; cv.height = h;
      const g = cv.getContext("2d")!;
      g.clearRect(0, 0, w, h);
      g.fillStyle = "#6fd3bd";
      const from = sec(c.srcIn) * 20, span = sec(c.dur) * c.speed * 20;
      for (let x = 0; x < w; x++) {
        const a = Math.floor(from + (x / w) * span), b = Math.max(a + 1, Math.floor(from + ((x + 1) / w) * span));
        let p = 0;
        for (let i = a; i < b && i < peaks.length; i++) p = Math.max(p, peaks[i]);
        const bar = Math.max(1, (p / 255) * h * 0.9);
        g.globalAlpha = 0.85;
        g.fillRect(x, (h - bar) / 2, 1, bar);
      }
    });
    return () => { live = false; };
  }, [m?.id, c.srcIn, c.dur, c.speed, Math.round(pixels / 4)]);

  return (
    <div
      className={cls}
      style={{ ...props.style, backgroundImage: pic ? `url(${pic})` : undefined, backgroundSize: "auto 100%", backgroundRepeat: "repeat-x" }}
      onMouseDown={props.onPress}
      title={c.name}
    >
      {props.kind === "audio" && <canvas ref={canvas} />}
      <span className="lbl">{c.name}{c.speed !== 1 ? `  ${c.speed}x` : ""}</span>
      {c.link != null && <span className="lk"><Icon name="link" size={11} /></span>}
      <div className="grip l" onMouseDown={(e) => props.onGrip(e, "start")} />
      <div className="grip r" onMouseDown={(e) => props.onGrip(e, "end")} />
    </div>
  );
}
