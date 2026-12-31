import React, { useEffect, useRef, useState } from "react";
import { keyText, useEscape } from "./keys";
import { api, Clip, decodeFrame, Media, View, sec } from "./api";

type Exec = (id: string, params?: Record<string, unknown>) => Promise<any>;

/** The multicam clip the controls apply to: the selected one, or the one under the playhead. */
export function currentMulticam(view: View, playhead: number): Clip | undefined {
  const all = view.project.seq.tracks.flatMap((t) => t.clips).filter((c) => c.multicam);
  return all.find((c) => view.selection.includes(c.id)) ?? all.find((c) => sec(c.start) <= playhead && playhead < sec(c.start + c.dur));
}

/** What camera is on air at a timeline time. */
function onAir(c: Clip, playhead: number) {
  const m = c.multicam!;
  const at = c.srcIn + (playhead * 705_600_000 - c.start) * c.speed;
  const cut = [...m.cuts].reverse().find((x) => x.at <= at) ?? m.cuts[0];
  return cut;
}

/** Every camera of the clip, side by side. Click a camera to cut to it. */
export function CameraGrid(props: { view: View; exec: Exec; playhead: number; playing: boolean }) {
  const { view, exec, playhead } = props;
  const clip = currentMulticam(view, playhead);
  const canvas = useRef<HTMLCanvasElement>(null);
  const gate = useRef({ busy: false, next: null as null | (() => Promise<void>) });
  const [size, setSize] = useState<[number, number]>([0, 0]);
  const draw = (t: number, playing: boolean) => {
    const g = gate.current;
    const job = async () => {
      try {
        const f = await decodeFrame(await api.multicamGrid(t, playing));
        const cv = canvas.current;
        if (f && cv) {
          if (cv.width !== f.bitmap.width || cv.height !== f.bitmap.height) { cv.width = f.bitmap.width; cv.height = f.bitmap.height; setSize([f.bitmap.width, f.bitmap.height]); }
          cv.getContext("2d")!.drawImage(f.bitmap, 0, 0);
          f.bitmap.close();
        }
      } catch { /* a missing picture is not worth interrupting anyone */ }
    };
    if (g.busy) { g.next = job; return; }
    g.busy = true;
    job().finally(() => { g.busy = false; if (g.next) { const n = g.next; g.next = null; g.busy = true; n().finally(() => { g.busy = false; }); } });
  };
  useEffect(() => { if (clip) draw(playhead, props.playing); }, [view.revision, Math.round(playhead * 30), clip?.id, view.mc.layout, view.mc.page, view.mc.topDown, view.mc.autoQuality, props.playing]);
  if (!clip) return null;
  const m = clip.multicam!;
  const n = m.angles.length;
  const cut = onAir(clip, playhead);
  const recording = view.mcRec != null && view.mcRec[0] === clip.id;
  const pages = view.mc.layout === "auto" ? 1 : Math.ceil(n / ({ "2x2": 4, "3x3": 9, "4x4": 16 } as Record<string, number>)[view.mc.layout]);
  const choose = (e: React.MouseEvent) => {
    // Work out which cell was clicked from where the click landed on the picture.
    const cv = canvas.current!;
    const r = cv.getBoundingClientRect();
    const [gw, gh] = [cv.width, cv.height];
    const cols = view.mc.layout === "auto" ? Math.ceil(Math.sqrt(Math.min(n, 16))) : ({ "2x2": 2, "3x3": 3, "4x4": 4 } as Record<string, number>)[view.mc.layout];
    const per = view.mc.layout === "auto" ? Math.min(n, 16) : cols * cols;
    const rows = Math.ceil(Math.min(n, per) / cols);
    const gap = 6;
    const cw = (gw - (cols + 1) * gap) / cols, ch = (gh - (rows + 1) * gap) / rows;
    const x = ((e.clientX - r.left) / r.width) * gw, y = ((e.clientY - r.top) / r.height) * gh;
    const col = Math.floor((x - gap / 2) / (cw + gap)), row = Math.floor((y - gap / 2) / (ch + gap));
    if (col < 0 || row < 0 || col >= cols || row >= rows) return;
    const camera = view.mc.page * per + row * cols + col + 1;
    if (camera > n) return;
    pick(camera, e.shiftKey);
  };
  const pick = (camera: number, section: boolean) => {
    if (recording) exec("multicam.cut", { camera, time: playhead });
    else exec(section ? "multicam.switch-angle" : "multicam.cut-to-camera", { clip: clip.id, camera, time: playhead });
  };
  const toggle = (id: string) => exec(id);
  return (
    <div className={"mcgrid" + (view.mc.transmit ? " full" : "") + (view.mc.preview ? "" : " tall")}>
      <div className="mcbar">
        <b>Cameras</b>
        <select value={view.mc.layout} onChange={(e) => exec("multicam.grid-layout", { layout: e.target.value })} title="How many cameras show at once">
          {["auto", "2x2", "3x3", "4x4"].map((l) => <option key={l} value={l}>{l === "auto" ? "Fit all" : l}</option>)}
        </select>
        {pages > 1 && (
          <>
            <button className="mini" onClick={() => exec("multicam.prev-page")} title="Previous page of cameras">‹</button>
            <span className="dim">{view.mc.page + 1} / {pages}</span>
            <button className="mini" onClick={() => exec("multicam.next-page")} title="Next page of cameras">›</button>
          </>
        )}
        <span className="spacer" />
        <button className={"chip" + (recording ? " on" : "")} title="Record cuts (1, 2, 3…)" onClick={async () => {
          if (recording) { await exec("multicam.record-stop"); } else { await exec("multicam.record-start", { clip: clip.id }); }
        }}>{recording ? "■ Stop cutting" : "● Cut live"}</button>
        <button className={"chip" + (view.mc.preview ? " on" : "")} onClick={() => toggle("multicam.show-preview-monitor")} title="Show the result of the cuts above the cameras">Result</button>
        <button className={"chip" + (view.mc.transmit ? " on" : "")} onClick={() => toggle("multicam.transmit-view")} title="Fill the window with the cameras">Big</button>
        <button className={"chip" + (view.mc.topDown ? " on" : "")} onClick={() => toggle("multicam.selection-top-down")} title="Camera 1 is the first camera (on) or the last (off)">1 = first</button>
        <button className={"chip" + (view.mc.autoQuality ? " on" : "")} onClick={() => toggle("multicam.auto-adjust-quality")} title="Draw small pictures when many cameras show">Light</button>
      </div>
      <canvas ref={canvas} width={size[0] || 640} height={size[1] || 200} onClick={choose} title="Click to cut · Shift-click to switch this section" />
      <div className="chips">
        {m.angles.map((a, i) => {
          const camera = view.mc.topDown ? i + 1 : n - i;
          return (
            <button key={i} className={"chip" + (cut.video === i ? " on" : "")} disabled={!a.enabled} onClick={(e) => pick(camera, e.shiftKey)} title={`${a.name}. Click to cut here; shift-click changes this stretch.`}>{camera} {a.name}</button>
          );
        })}
      </div>
    </div>
  );
}

/** The cameras and cuts of the selected multicam clip. */
export function MulticamBox(props: { clip: Clip; view: View; exec: Exec; playhead: number }) {
  const { clip, view, exec } = props;
  const m = clip.multicam!;
  const base = { clip: clip.id };
  const cams = (list: { angle: number; name?: string; enabled?: boolean }[]) => exec("multicam.edit-cameras", { ...base, cameras: list });
  const cut = onAir(clip, props.playhead);
  return (
    <div className="sec">
      <h4>Multicam</h4>
      <div className="chips">
        <button className={"chip" + (m.enabled ? " on" : "")} onClick={() => exec("clip.multicam-enable", base)} title="Disable multicam">{m.enabled ? "Cutting is on" : "Cutting is off"}</button>
        <button className="chip" onClick={() => exec("clip.multicam-flatten", base)} title="Flatten to clips">Turn into clips</button>
      </div>
      <div className="field">
        <label>Sound</label>
        <select value={m.audio} onChange={(e) => exec("multicam.edit-cameras", { ...base, audio: e.target.value })}>
          <option value="switch">Follows the cuts</option>
          <option value="camera1">Always the first camera</option>
          <option value="all">Every camera together</option>
        </select>
      </div>
      <label style={{ display: "flex", gap: 8, alignItems: "center" }}>
        <input type="checkbox" checked={m.audio_follows} onChange={() => exec("multicam.audio-follows-video", base)} /> A cut also switches to that camera&apos;s sound
      </label>
      <div className="layers">
        {m.angles.map((a, i) => {
          const media = view.project.media.find((x: Media) => x.id === a.media);
          return (
            <div key={i} className={"layer" + (cut.video === i ? " on" : "")}>
              <span className="kind">{view.mc.topDown ? i + 1 : m.angles.length - i}</span>
              <input className="lname" style={{ background: "transparent", border: "1px solid transparent", padding: "2px 4px" }} key={a.name} defaultValue={a.name}
                title={media ? `${media.name}, starts ${a.offset.toFixed(2)} s into the multicam` : undefined}
                onBlur={(e) => e.target.value && e.target.value !== a.name && cams([{ angle: i, name: e.target.value }])} onKeyDown={(e) => e.key === "Enter" && (e.target as HTMLInputElement).blur()} />
              <button className={"mini" + (a.enabled ? " on" : "")} title={a.enabled ? "Switch this camera off" : "Switch this camera on"} onClick={() => cams([{ angle: i, enabled: !a.enabled }])}>{a.enabled ? "●" : "○"}</button>
            </div>
          );
        })}
      </div>
      <div className="dim" style={{ fontSize: 12 }}>
        {m.cuts.length} cut{m.cuts.length === 1 ? "" : "s"}. Press 1–9 to cut to a camera at the playhead; {keyText("Ctrl+1–9")} changes the stretch under the playhead.
      </div>
    </div>
  );
}

/** Pick camera files and line them up. */
export function MulticamMaker(props: { view: View; exec: Exec; playhead: number; onClose: () => void }) {
  useEscape(props.onClose);
  const { view, exec } = props;
  const files = view.project.media.filter((m) => m.kind === "video");
  const [picked, setPicked] = useState<number[]>(files.map((f) => f.id));
  const [method, setMethod] = useState("audio");
  const [name, setName] = useState("Multicam");
  const [busy, setBusy] = useState(false);
  const toggle = (id: number) => setPicked((p) => (p.includes(id) ? p.filter((x) => x !== id) : [...p, id]));
  return (
    <div className="modal" onClick={props.onClose}>
      <div className="dialog" onClick={(e) => e.stopPropagation()}>
        <h3 style={{ margin: 0 }}>Make a multicam clip</h3>
        <div className="dim"></div>
        <div className="layers" style={{ maxHeight: 220 }}>
          {files.map((f) => (
            <label key={f.id} className="layer" style={{ cursor: "pointer" }}>
              <input type="checkbox" checked={picked.includes(f.id)} onChange={() => toggle(f.id)} />
              <span className="lname">{f.name}</span>
              <span className="dim">{f.start != null ? "timecode" : ""}</span>
            </label>
          ))}
        </div>
        <div className="field"><label>Line them up by</label>
          <select value={method} onChange={(e) => setMethod(e.target.value)}>
            <option value="audio">Sound (Lara listens to every file)</option>
            <option value="timecode">Timecode (the time of day the camera wrote)</option>
            <option value="in">The start of each file</option>
            <option value="out">The end of each file</option>
          </select>
        </div>
        <div className="field"><label>Name</label><input value={name} onChange={(e) => setName(e.target.value)} /></div>
        <div className="chips" style={{ justifyContent: "flex-end" }}>
          <button className="btn line" onClick={props.onClose}>Cancel</button>
          <button className="btn accent" disabled={picked.length < 2 || busy} onClick={async () => {
            setBusy(true);
            const r = await exec("clip.create-multicam", { items: picked, method, name, at: props.playhead });
            setBusy(false);
            if (r) props.onClose();
          }}>{busy ? "Listening…" : "Make it"}</button>
        </div>
      </div>
    </div>
  );
}
