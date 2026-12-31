import { keyText } from "./keys";
import React, { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { open, save } from "@tauri-apps/plugin-dialog";
import { api, Clip, decodeFrame, sec, View } from "./api";
import { Icon } from "./icons";
import { Slider } from "./Props";

type Exec = (id: string, params?: Record<string, unknown>) => Promise<any>;
type Control = { key: string; section: string; title: string; min: number; max: number; default: number; value: number };
type Inspect = {
  sections: { key: string; title: string; on: boolean }[]; controls: Control[]; curves: Record<string, [number, number][]> | null;
  inputLut: string | null; look: string | null; lookAmount: number;
};
type Looks = { folders: string[]; presets: { name: string; folder: string; description: string }[] };
type Luts = { luts: { id: string; name: string; builtin: boolean }[] };

export default function ColourBox(props: { clip: Clip; view: View; exec: Exec; playhead: number; wide?: boolean }) {
  const { clip, exec } = props;
  const [info, setInfo] = useState<Inspect | null>(null);
  const [looks, setLooks] = useState<Looks | null>(null);
  const [luts, setLuts] = useState<Luts | null>(null);
  // On the Colour page every section is open side by side, as Resolve shows its palettes.
  const [open_, setOpen] = useState<Record<string, boolean>>(props.wide ? { basic: true, creative: true, curves: true, wheels: true, hsl: true, vignette: true, primaries: true, huecurves: true } : { basic: true, wheels: true });
  const [numbers, setNumbers] = useState(false);
  const [busy, setBusy] = useState("");
  const [lookGallery, setLookGallery] = useState(false);
  const [aiAsk, setAiAsk] = useState("");
  const [aiOpen, setAiOpen] = useState(false);
  const value = (k: string) => info?.controls.find((c) => c.key === k)?.value ?? 0;
  const set = (key: string, v: number) => exec("grade.set", { clips: [clip.id], key, value: v });
  const sectionOn = async (key: string) => { if (!info?.sections.find((x) => x.key === key)?.on) await exec("grade.set-section", { clip: clip.id, section: key, on: true }); };

  // The eyedropper: the next click on the preview picks the colour to change on its own.
  useEffect(() => {
    const on = async (e: Event) => {
      const { r, g, b } = (e as CustomEvent<{ r: number; g: number; b: number }>).detail;
      const [h, sat, l] = hsl(r, g, b);
      await sectionOn("hsl");
      await api.group("Pick a colour to change", [
        ["grade.set", { clips: [clip.id], key: "hsl_hue", value: Math.round(h) }],
        ["grade.set", { clips: [clip.id], key: "hsl_range", value: 30 }],
        ["grade.set", { clips: [clip.id], key: "hsl_sat_min", value: Math.max(0, Math.round(sat * 100) - 35) }],
        ["grade.set", { clips: [clip.id], key: "hsl_luma_min", value: Math.max(0, Math.round(l * 100) - 40) }],
        ["grade.set", { clips: [clip.id], key: "hsl_luma_max", value: Math.min(100, Math.round(l * 100) + 40) }],
      ]).then((x) => exec("grade.inspect", { clip: clip.id }).then(() => x)).catch(() => {});
      setOpen((o) => ({ ...o, hsl: true }));
      setBusy("");
    };
    window.addEventListener("lara-picked-colour", on);
    return () => window.removeEventListener("lara-picked-colour", on);
  }, [clip.id, info]);
  const pickColour = () => { setBusy("Click the colour on the picture…"); window.dispatchEvent(new Event("lara-pick-colour")); };

  /** Quick balance: brightness to a middle level and grey to neutral, measured on the graded picture and adjusted
   * in a few steps (each step measures again, so it settles whatever the footage). */
  const balance = async () => {
    setBusy("Balancing…");
    try {
      let exp = value("exposure"), temp = value("temperature"), tint = value("tint");
      await sectionOn("basic");
      for (let i = 0; i < 4; i++) {
        const f = await decodeFrame(await invoke<ArrayBuffer>("look"));
        if (!f) break;
        const c = document.createElement("canvas");
        c.width = 96; c.height = Math.max(1, Math.round((96 * f.bitmap.height) / f.bitmap.width));
        const g = c.getContext("2d")!;
        g.drawImage(f.bitmap, 0, 0, c.width, c.height); f.bitmap.close();
        const d = g.getImageData(0, 0, c.width, c.height).data;
        let R = 0, G = 0, B = 0, n = 0;
        for (let k = 0; k < d.length; k += 4) { const l = (d[k] + d[k + 1] + d[k + 2]) / 3; if (l > 12 && l < 245) { R += d[k]; G += d[k + 1]; B += d[k + 2]; n++; } }
        if (!n) break;
        R /= n; G /= n; B /= n;
        const L = 0.2126 * R + 0.7152 * G + 0.0722 * B;
        const dExp = Math.max(-0.8, Math.min(0.8, Math.log2(112 / Math.max(8, L)) * 0.8));
        const dTemp = Math.max(-25, Math.min(25, ((B - R) / Math.max(20, L)) * 60));
        const dTint = Math.max(-25, Math.min(25, ((G - (R + B) / 2) / Math.max(20, L)) * 60));
        if (Math.abs(dExp) < 0.05 && Math.abs(dTemp) < 1.5 && Math.abs(dTint) < 1.5) break;
        exp = Math.max(-4, Math.min(4, exp + dExp)); temp = Math.max(-100, Math.min(100, temp + dTemp)); tint = Math.max(-100, Math.min(100, tint + dTint));
        await api.group("Quick balance", [["grade.set", { clips: [clip.id], key: "exposure", value: Math.round(exp * 100) / 100 }], ["grade.set", { clips: [clip.id], key: "temperature", value: Math.round(temp) }], ["grade.set", { clips: [clip.id], key: "tint", value: Math.round(tint) }]]);
      }
      await exec("grade.inspect", { clip: clip.id });
    } catch (e) { /* shown by exec */ }
    setBusy("");
  };
  const askLara = () => {
    const want = aiAsk.trim() || "make it look professional and cinematic, natural skin";
    window.dispatchEvent(new CustomEvent("lara-ask", { detail: { text: `Colour-grade clip ${clip.id} ("${clip.name}"): ${want}. Look at its frame first, then use the colour tools (exposure and balance, colour wheels for shadows, midtones and highlights, curves, one-colour changes, looks and colour tables, masks for an area). Check the scopes (scopes.read) so nothing clips and skin sits on the skin line, and look at the result.`, files: [] } }));
    setAiOpen(false); setAiAsk("");
  };
  /** Put this clip's grade on other clips (one undo). */
  const copyTo = async (which: "selected" | "all") => {
    if (!info) return;
    const ids = props.view.project.seq.tracks.filter((t) => t.kind === "video").flatMap((t) => t.clips).filter((c) => c.id !== clip.id && !c.text && (which === "all" || props.view.selection.includes(c.id))).map((c) => c.id);
    if (!ids.length) { window.dispatchEvent(new CustomEvent("lara-toast", { detail: { text: which === "all" ? "There are no other video clips." : keyText("Select the other clips on the timeline first (Ctrl+click)."), bad: true } })); return; }
    const steps: [string, Record<string, unknown>][] = [];
    for (const c of info.controls) steps.push(["grade.set", { clips: ids, key: c.key, value: c.value }]);
    for (const [name, pts] of Object.entries(info.curves ?? {})) for (const id of ids) steps.push(["grade.set-curve", { clip: id, curve: name, points: pts }]);
    for (const sct of info.sections) for (const id of ids) steps.push(["grade.set-section", { clip: id, section: sct.key, on: sct.on }]);
    if (info.look) for (const id of ids) steps.push(["grade.set-look", { clip: id, lut: info.look, amount: info.lookAmount }]);
    if (info.inputLut) for (const id of ids) steps.push(["grade.set-input-lut", { clip: id, lut: info.inputLut }]);
    await api.group(`Copy the grade to ${ids.length} clip${ids.length === 1 ? "" : "s"}`, steps).catch((e) => window.dispatchEvent(new CustomEvent("lara-toast", { detail: { text: String(e), bad: true } })));
    await exec("grade.inspect", { clip: clip.id });
    window.dispatchEvent(new CustomEvent("lara-toast", { detail: { text: `The grade is on ${ids.length} more clip${ids.length === 1 ? "" : "s"}.` } }));
  };
  const others = props.view.project.seq.tracks.filter((t) => t.kind === "video").flatMap((t) => t.clips).filter((c) => c.id !== clip.id && !c.text && !c.graphic);
  const sig = JSON.stringify(clip.grade ?? null);
  useEffect(() => {
    let live = true;
    api.run("grade.inspect", { clip: clip.id }).then((r) => live && setInfo(r.result)).catch(() => {});
    return () => { live = false; };
  }, [clip.id, sig]);
  useEffect(() => { api.run("grade.looks", {}).then((r) => setLooks(r.result)).catch(() => {}); }, []);
  useEffect(() => { api.run("lut.list", {}).then((r) => setLuts(r.result)).catch(() => {}); }, [props.view.project.luts.length]);

  const grade = clip.grade;
  const bring = async (as: "grade.set-input-lut" | "grade.set-look") => {
    const p = await open({ filters: [{ name: "Colour table", extensions: ["cube", "3dl"] }] });
    if (p && !Array.isArray(p)) exec(as, { clip: clip.id, path: p });
  };
  const matchTo = () => {
    const t = window.prompt("Match the colour to the picture at which time (seconds on the timeline)?", props.playhead.toFixed(2));
    if (t) exec("grade.apply-match", { clip: clip.id, referenceTime: Number(t) });
  };
  const saveCube = async () => {
    const p = await save({ defaultPath: `${clip.name || "grade"}.cube`, filters: [{ name: "Colour table", extensions: ["cube"] }] });
    if (p) exec("grade.save-lut", { clip: clip.id, path: p, size: 33 });
  };
  const lutSelect = (value: string | null, onChange: (v: string) => void, label: string) => (
    <select value={value ?? ""} onChange={(e) => onChange(e.target.value)}>
      <option value="">{label}: none</option>
      {luts?.luts.map((l) => <option key={l.id} value={l.id}>{label}: {l.name}</option>)}
    </select>
  );

  return (
    <div className={"sec" + (props.wide ? " colour-wide" : "")}>
      {!props.wide && <h4>Colour</h4>}
      <div className="grade-quick">
        <button className="chip" disabled={!!busy} onClick={balance} title="Auto balance"><Icon name="wand" size={13} /> Quick balance</button>
        <button className={"chip" + (aiOpen ? " on" : "")} onClick={() => setAiOpen(!aiOpen)} title="Grade with AI"><Icon name="ai" size={13} /> AI grade…</button>
        <button className="chip" onClick={() => setLookGallery(!lookGallery)} title="Every ready-made look on this picture"><Icon name="filters" size={13} /> Looks</button>
        <select className="chip" value="" onChange={(e) => { const c = others.find((x) => String(x.id) === e.target.value); if (c) exec("grade.apply-match", { clip: clip.id, referenceTime: sec(c.start + c.dur / 2) }); }} title="Match colour">
          <option value="">Match to…</option>
          {others.map((c) => <option key={c.id} value={c.id}>{c.name || `Clip ${c.id}`} ({sec(c.start).toFixed(1)} s)</option>)}
        </select>
        <button className="chip" disabled={!!busy} onClick={pickColour} title="Pick a colour to change"><Icon name="colour" size={13} /> Pick a colour</button>
      </div>
      {busy && <div className="dim small">{busy} {busy.startsWith("Click") && <button className="link" onClick={() => { setBusy(""); window.dispatchEvent(new Event("lara-pick-cancel")); }}>Cancel</button>}</div>}
      {aiOpen && (
        <div className="row">
          <input style={{ flex: 1 }} autoFocus value={aiAsk} placeholder="warm teal-orange, moody night, bright and clean…" onChange={(e) => setAiAsk(e.target.value)} onKeyDown={(e) => e.key === "Enter" && askLara()} />
          <button className="btn accent" onClick={askLara}>Grade</button>
        </div>
      )}
      {lookGallery && looks && <LookGallery looks={looks} revision={props.view.revision} onPick={(name) => exec("grade.use-look", { clips: [clip.id], name })} />}
      <select value="" onChange={(e) => e.target.value && exec("grade.use-look", { clips: [clip.id], name: e.target.value })}>
        <option value="">Use a look…</option>
        {looks?.folders.map((f) => (
          <optgroup key={f} label={f}>{looks.presets.filter((p) => p.folder === f).map((p) => <option key={p.name} value={p.name} title={p.description}>{p.name}</option>)}</optgroup>
        ))}
      </select>
      {info?.sections.map((sec) => {
        const controls = info.controls.filter((c) => c.section === sec.key);
        const shown = open_[sec.key];
        return (
          <div key={sec.key} className="gsec">
            <div className="gsec-head">
              <button className="mini" onClick={() => setOpen({ ...open_, [sec.key]: !shown })}>{shown ? "▾" : "▸"}</button>
              <b style={{ flex: 1, opacity: sec.on ? 1 : 0.45 }}>{sec.title}</b>
              <input type="checkbox" checked={sec.on} onChange={() => exec("grade.set-section", { clip: clip.id, section: sec.key })} title="Switch this section on or off" />
            </div>
            {shown && sec.key === "curves" && <CurveEditor curves={info.curves ?? {}} onChange={(name, pts) => exec("grade.set-curve", { clip: clip.id, curve: name, points: pts })} />}
            {shown && sec.key === "huecurves" && <CurveEditor names={["hue_hue", "hue_sat", "hue_lum", "lum_sat", "sat_sat"]} curves={info.curves ?? {}} onChange={(name, pts) => exec("grade.set-curve", { clip: clip.id, curve: name, points: pts })} />}
            {shown && sec.key === "primaries" && <><PrimaryWheels clip={clip} value={value} exec={exec} /><button className="link small" onClick={() => setNumbers(!numbers)}>{numbers ? "Hide the numbers" : "Show as numbers"}</button></>}
            {shown && sec.key === "wheels" && (
              <>
                <div className="wheels">
                  {([["shadows", "Shadows (lift)"], ["mid", "Midtones (gamma)"], ["high", "Highlights (gain)"]] as const).map(([k, label]) => (
                    <ColourWheel key={k} label={label} hue={value(`wheel_${k}_hue`)} amount={value(`wheel_${k}_amount`)} luma={value(`wheel_${k}_luma`)}
                      onColour={(h, a) => { sectionOn("wheels"); api.group("Colour wheel", [["grade.set", { clips: [clip.id], key: `wheel_${k}_hue`, value: Math.round(h) }], ["grade.set", { clips: [clip.id], key: `wheel_${k}_amount`, value: Math.round(a) }]]).then(() => exec("grade.inspect", { clip: clip.id })); }}
                      onLuma={(v) => { sectionOn("wheels"); set(`wheel_${k}_luma`, v); }} />
                  ))}
                </div>
                <button className="link small" onClick={() => setNumbers(!numbers)}>{numbers ? "Hide the numbers" : "Show as numbers"}</button>
              </>
            )}
            {shown && sec.key === "hsl" && <button className="chip" onClick={pickColour}><Icon name="colour" size={13} /> Pick the colour on the picture</button>}
            {shown && (sec.key !== "wheels" || numbers) && controls.filter((c) => numbers || !/^(lift|gamma|gain|offset)_/.test(c.key)).map((c) => (
              <Slider key={c.key} label={c.title} value={c.value} min={c.min} max={c.max} step={c.max - c.min > 50 ? 1 : 0.05} reset={c.default}
                onLive={(v) => exec("grade.set", { clips: [clip.id], key: c.key, value: v })} />
            ))}
          </div>
        );
      })}
      <div className="field"><label>Colour tables</label></div>
      {lutSelect(info?.inputLut ?? null, (v) => exec("grade.set-input-lut", { clip: clip.id, lut: v }), "Start")}
      {lutSelect(info?.look ?? null, (v) => exec("grade.set-look", { clip: clip.id, lut: v }), "Look")}
      {info?.look && <Slider label="Look strength" value={info.lookAmount} min={0} max={100} step={1} reset={100} onLive={(v) => exec("grade.set-look", { clip: clip.id, lut: info.look, amount: v })} />}
      <div className="chips">
        <button className="chip" onClick={() => bring("grade.set-input-lut")}>Bring in a start table…</button>
        <button className="chip" onClick={() => bring("grade.set-look")}>Bring in a look table…</button>
        <button className="chip" onClick={matchTo}>Match to another moment…</button>
        {grade && <button className="chip" onClick={saveCube}>Save grade as table…</button>}
        {grade && <button className="chip" onClick={() => exec("grade.reset", { clips: [clip.id] })}>Reset colour</button>}
        {grade && <button className="chip" onClick={() => copyTo("selected")}>Copy grade to selected clips</button>}
        {grade && <button className="chip" onClick={() => copyTo("all")}>Copy grade to all clips</button>}
      </div>
    </div>
  );
}

/** Hue (0-360), saturation and lightness (0-1) of an RGB colour (0-255). */
function hsl(r: number, g: number, b: number): [number, number, number] {
  const [R, G, B] = [r / 255, g / 255, b / 255];
  const max = Math.max(R, G, B), min = Math.min(R, G, B), l = (max + min) / 2, d = max - min;
  if (d === 0) return [0, 0, l];
  const s = d / (1 - Math.abs(2 * l - 1));
  let h = max === R ? ((G - B) / d) % 6 : max === G ? (B - R) / d + 2 : (R - G) / d + 4;
  h *= 60;
  return [(h + 360) % 360, s, l];
}

/** A colour wheel: drag the dot away from the centre towards a colour (how far = how much); the slider under it
 * is brightness. Double-click puts it back in the centre. */
export function ColourWheel(props: { label: string; hue: number; amount: number; luma: number; onColour: (hue: number, amount: number) => void; onLuma: (v: number) => void }) {
  const ref = useRef<HTMLDivElement>(null);
  const [drag, setDrag] = useState<[number, number] | null>(null);
  const [h, a] = drag ?? [props.hue, props.amount];
  const R = 46;
  const ang = (h * Math.PI) / 180, rad = (a / 100) * R;
  const at = (e: { clientX: number; clientY: number }): [number, number] => {
    const r = ref.current!.getBoundingClientRect();
    const dx = e.clientX - (r.left + r.width / 2), dy = e.clientY - (r.top + r.height / 2);
    return [((Math.atan2(-dy, dx) * 180) / Math.PI + 360) % 360, Math.min(100, (Math.hypot(dx, dy) / R) * 100)];
  };
  const held = useRef(false);
  const down = (e: React.PointerEvent) => {
    e.preventDefault();
    ref.current!.setPointerCapture(e.pointerId);
    held.current = true;
    setDrag(at(e));
  };
  return (
    <div className="cwheel">
      <div className="cw-label">{props.label}</div>
      <div ref={ref} className="cw-disc" onPointerDown={down} onPointerMove={(e) => held.current && setDrag(at(e))}
        onPointerUp={(e) => { if (held.current) { held.current = false; const [hh, aa] = at(e); props.onColour(hh, aa); } setDrag(null); }} onDoubleClick={() => props.onColour(0, 0)} title="Drag towards a colour; double-click to reset">
        <div className="cw-dot" style={{ left: `calc(50% + ${Math.cos(ang) * rad}px)`, top: `calc(50% - ${Math.sin(ang) * rad}px)` }} />
      </div>
      <input type="range" min={-100} max={100} step={1} value={props.luma} onChange={(e) => props.onLuma(Number(e.target.value))} onDoubleClick={() => props.onLuma(0)} title={`Brightness ${Math.round(props.luma)} (double-click to reset)`} />
      <div className="cw-num dim small">{Math.round(h)}° · {Math.round(a)} · {Math.round(props.luma)}</div>
    </div>
  );
}

/** Every ready-made look on the picture at the playhead; click one to use it. */
function LookGallery(props: { looks: Looks; revision: number; onPick: (name: string) => void }) {
  const [sheet, setSheet] = useState<string | null>(null);
  const W = 160, COLS = 4;
  useEffect(() => {
    let live = true, url = "";
    invoke<ArrayBuffer>("look_sheet", { width: W, columns: COLS }).then((b) => { url = URL.createObjectURL(new Blob([b], { type: "image/png" })); if (live) setSheet(url); }).catch(() => {});
    return () => { live = false; if (url) URL.revokeObjectURL(url); };
  }, [props.revision]);
  const [size, setSize] = useState<[number, number] | null>(null);
  useEffect(() => { if (!sheet) return; const i = new Image(); i.onload = () => setSize([i.width, i.height]); i.src = sheet; }, [sheet]);
  const rows = Math.ceil(props.looks.presets.length / COLS);
  const tileH = size ? size[1] / rows - 18 : 90;
  return (
    <div className="look-grid">
      {props.looks.presets.map((p, i) => (
        <button key={p.name} className="look-tile" title={p.description} onClick={() => props.onPick(p.name)}>
          <div className="look-pic" style={sheet && size ? { backgroundImage: `url(${sheet})`, backgroundSize: `${(size[0] / W) * 100}% auto`, backgroundPosition: `${((i % COLS) / Math.max(1, COLS - 1)) * 100}% ${(Math.floor(i / COLS) * (tileH + 18)) / Math.max(1, size[1] - tileH) * 100}%`, aspectRatio: `${W} / ${tileH}` } : { aspectRatio: "16 / 9" }} />
          <span>{p.name}</span>
        </button>
      ))}
    </div>
  );
}

/** A curve editor: click to add a point, drag to move, double-click a point to remove it. */
const HUE_CURVES: Record<string, string> = { hue_hue: "Hue vs hue", hue_sat: "Hue vs sat", hue_lum: "Hue vs lum", lum_sat: "Lum vs sat", sat_sat: "Sat vs sat" };

/** Curves: the four basic ones (master, red, green, blue), or with `names` the hue curves, whose flat middle
 * line changes nothing (x is the hue for the first three, brightness or colour strength for the last two). */
export function CurveEditor(props: { curves: Record<string, [number, number][]>; onChange: (name: string, pts: [number, number][]) => void; names?: string[] }) {
  const names = props.names ?? ["master", "red", "green", "blue"];
  const [which, setWhich] = useState(names[0]);
  const canvas = useRef<HTMLCanvasElement>(null);
  const flat = which in HUE_CURVES;
  const pts: [number, number][] = props.curves[which] ?? (flat ? [[0, 0.5], [0.25, 0.5], [0.5, 0.5], [0.75, 0.5], [1, 0.5]] : [[0, 0], [1, 1]]);
  const [drag, setDrag] = useState<{ i: number; pts: [number, number][] } | null>(null);
  const shown = drag ? drag.pts : pts;
  const S = 200;
  useEffect(() => {
    const g = canvas.current!.getContext("2d")!;
    g.clearRect(0, 0, S, S);
    if (flat) {
      // The hue (or brightness, or colour strength) along the bottom, so it is clear which part a point moves.
      for (let x = 0; x < S; x++) { g.fillStyle = which.startsWith("hue") ? `hsl(${(x / S) * 360} 70% 45%)` : which === "lum_sat" ? `hsl(0 0% ${(x / S) * 100}%)` : `hsl(10 ${(x / S) * 100}% 50%)`; g.fillRect(x, S - 10, 1, 10); }
      g.strokeStyle = "#555a66"; g.setLineDash([4, 4]); g.beginPath(); g.moveTo(0, S / 2); g.lineTo(S, S / 2); g.stroke(); g.setLineDash([]);
    }
    g.strokeStyle = "#33363f";
    for (let i = 1; i < 4; i++) { g.beginPath(); g.moveTo((i * S) / 4, 0); g.lineTo((i * S) / 4, S); g.moveTo(0, (i * S) / 4); g.lineTo(S, (i * S) / 4); g.stroke(); }
    const color = { master: "#f1f1ee", red: "#ff6b5e", green: "#6fd37a", blue: "#5ea0ff" }[which] ?? "#fff";
    g.strokeStyle = color; g.lineWidth = 2; g.beginPath();
    const sorted = [...shown].sort((a, b) => a[0] - b[0]);
    // A smooth line through the points (the engine draws the exact curve).
    for (let k = 0; k <= 100; k++) {
      const x = k / 100;
      let y = sorted[0][1];
      if (x >= sorted[sorted.length - 1][0]) y = sorted[sorted.length - 1][1];
      else if (x > sorted[0][0]) {
        const i = sorted.findIndex((p) => p[0] > x) - 1;
        const [a, b] = [sorted[i], sorted[i + 1]];
        const t = (x - a[0]) / Math.max(1e-6, b[0] - a[0]);
        y = a[1] + (b[1] - a[1]) * (t * t * (3 - 2 * t));
      }
      g[k === 0 ? "moveTo" : "lineTo"](x * S, (1 - y) * S);
    }
    g.stroke();
    g.fillStyle = color;
    for (const p of shown) { g.beginPath(); g.arc(p[0] * S, (1 - p[1]) * S, 5, 0, 7); g.fill(); }
  }, [shown, which]);
  const pos = (e: React.MouseEvent): [number, number] => {
    const r = canvas.current!.getBoundingClientRect();
    return [Math.min(1, Math.max(0, (e.clientX - r.left) / r.width)), Math.min(1, Math.max(0, 1 - (e.clientY - r.top) / r.height))];
  };
  const near = (p: [number, number]) => shown.findIndex((q) => Math.hypot((q[0] - p[0]) * S, (q[1] - p[1]) * S) < 9);
  return (
    <div className="field">
      <div className="chips">
        {names.map((n) => <button key={n} className={"chip" + (which === n ? " on" : "")} onClick={() => setWhich(n)}>{HUE_CURVES[n] ?? n}</button>)}
      </div>
      <canvas ref={canvas} width={S} height={S} style={{ width: "100%", maxWidth: 260, aspectRatio: "1", background: "var(--ground)", border: "1px solid var(--line)", borderRadius: 8, cursor: "crosshair" }}
        onMouseDown={(e) => {
          const p = pos(e);
          let i = near(p);
          let next = [...shown] as [number, number][];
          if (i < 0) { next.push(p); next.sort((a, b) => a[0] - b[0]); i = next.findIndex((q) => q === p); }
          setDrag({ i, pts: next });
          const move = (ev: MouseEvent) => {
            const r = canvas.current!.getBoundingClientRect();
            const q: [number, number] = [Math.min(1, Math.max(0, (ev.clientX - r.left) / r.width)), Math.min(1, Math.max(0, 1 - (ev.clientY - r.top) / r.height))];
            setDrag((d) => { if (!d) return d; const n = [...d.pts] as [number, number][]; n[d.i] = q; return { i: d.i, pts: n }; });
          };
          const up = () => {
            window.removeEventListener("mousemove", move); window.removeEventListener("mouseup", up);
            setDrag((d) => { if (d) props.onChange(which, [...d.pts].sort((a, b) => a[0] - b[0])); return null; });
          };
          window.addEventListener("mousemove", move); window.addEventListener("mouseup", up);
        }}
        onDoubleClick={(e) => { const i = near(pos(e)); if (i >= 0 && shown.length > 2) props.onChange(which, shown.filter((_, k) => k !== i)); }}
      />
      <div style={{ color: "var(--dim)", fontSize: 12 }}>Click to add a point, drag to move it, double-click to remove.{flat ? " The dotted middle line changes nothing." : ""} <button className="link" onClick={() => props.onChange(which, flat ? [[0, 0.5], [1, 0.5]] : [[0, 0], [1, 1]])}>Reset this curve</button></div>
    </div>
  );
}

/** The scopes panel: waveform, parade, histogram and vectorscope of the picture at the playhead. */
export function Scopes(props: { revision: number; playhead: number; onClose: () => void }) {
  const wave = useRef<HTMLCanvasElement>(null), parade = useRef<HTMLCanvasElement>(null), hist = useRef<HTMLCanvasElement>(null), vec = useRef<HTMLCanvasElement>(null);
  const busy = useRef(false), again = useRef(false);
  async function refresh() {
    if (busy.current) { again.current = true; return; }
    busy.current = true;
    try {
      const buf = await invoke<ArrayBuffer>("scopes_view", { columns: 128 });
      const dv = new DataView(buf);
      const cols = dv.getUint32(0, true);
      const wavePlane = (k: number) => new Uint8Array(buf, 4 + k * 256 * cols, 256 * cols);
      const histOff = 4 + 4 * 256 * cols;
      const yuv = new Uint8Array(buf, histOff + 4 * 256 * 4, 128 * 128);
      const draw = (cv: HTMLCanvasElement | null, w: number, h: number, f: (g: CanvasRenderingContext2D) => void) => {
        if (!cv) return; cv.width = w; cv.height = h;
        const g = cv.getContext("2d")!; g.fillStyle = "#0b0c0e"; g.fillRect(0, 0, w, h); f(g);
      };
      const lines = (g: CanvasRenderingContext2D, w: number, h: number) => { g.strokeStyle = "#2b2e36"; for (let i = 0; i <= 4; i++) { g.beginPath(); g.moveTo(0, (i * h) / 4); g.lineTo(w, (i * h) / 4); g.stroke(); } };
      draw(wave.current, cols * 2, 256, (g) => {
        lines(g, cols * 2, 256);
        g.globalCompositeOperation = "lighter";
        [[0, "#ff4040"], [1, "#40ff60"], [2, "#4080ff"]].forEach(([k, col]) => {
          const p = wavePlane(k as number); g.fillStyle = col as string;
          for (let y = 0; y < 256; y++) for (let x = 0; x < cols; x++) { const v = p[y * cols + x]; if (v > 0) { g.globalAlpha = v / 255; g.fillRect(x * 2, y, 2, 1); } }
        });
        g.globalAlpha = 1;
      });
      draw(parade.current, cols * 3, 256, (g) => {
        lines(g, cols * 3, 256);
        [[0, "#ff4040"], [1, "#40ff60"], [2, "#4080ff"]].forEach(([k, col]) => {
          const p = wavePlane(k as number); g.fillStyle = col as string;
          for (let y = 0; y < 256; y++) for (let x = 0; x < cols; x++) { const v = p[y * cols + x]; if (v > 0) { g.globalAlpha = v / 255; g.fillRect((k as number) * cols + x, y, 1, 1); } }
        });
        g.globalAlpha = 1;
      });
      const bins = new Uint32Array(buf.slice(histOff, histOff + 4 * 256 * 4));
      draw(hist.current, 256, 120, (g) => {
        const max = Math.max(1, ...Array.from(bins).filter((_, i) => i % 256 !== 0 && i % 256 !== 255));
        g.globalCompositeOperation = "lighter";
        [[0, "#ff4040"], [1, "#40ff60"], [2, "#4080ff"]].forEach(([k, col]) => {
          g.fillStyle = col as string; g.globalAlpha = 0.6;
          for (let x = 0; x < 256; x++) { const h = Math.min(120, (bins[(k as number) * 256 + x] / max) * 120); g.fillRect(x, 120 - h, 1, h); }
        });
        g.globalAlpha = 1;
      });
      draw(vec.current, 128, 128, (g) => {
        g.strokeStyle = "#2b2e36"; g.beginPath(); g.arc(64, 64, 62, 0, 7); g.moveTo(0, 64); g.lineTo(128, 64); g.moveTo(64, 0); g.lineTo(64, 128); g.stroke();
        // The line where skin tones fall, about 123 degrees up and to the left of the red axis.
        g.strokeStyle = "#ffc83d66"; g.beginPath(); g.moveTo(64, 64); g.lineTo(64 - Math.cos((33 * Math.PI) / 180) * 62, 64 - Math.sin((33 * Math.PI) / 180) * 62); g.stroke();
        g.fillStyle = "#9fe8ff";
        for (let y = 0; y < 128; y++) for (let x = 0; x < 128; x++) { const v = yuv[y * 128 + x]; if (v > 0) { g.globalAlpha = Math.min(1, 0.25 + v / 255); g.fillRect(x, y, 1, 1); } }
        g.globalAlpha = 1;
      });
    } catch { /* no picture yet */ }
    busy.current = false;
    if (again.current) { again.current = false; refresh(); }
  }
  useEffect(() => { refresh(); }, [props.revision, props.playhead]);
  return (
    <div className="scopes">
      <div className="mixer-head"><b>Scopes</b><span style={{ color: "var(--dim)" }}></span><span className="spacer" /><button className="btn" onClick={props.onClose}>Close</button></div>
      <div className="scope-grid">
        <div><div className="scope-title">Waveform</div><canvas ref={wave} /></div>
        <div><div className="scope-title">Parade</div><canvas ref={parade} /></div>
        <div><div className="scope-title">Histogram</div><canvas ref={hist} /></div>
        <div><div className="scope-title">Vectorscope</div><canvas ref={vec} /></div>
      </div>
    </div>
  );
}

/** The four primary wheels, Lift, Gamma, Gain and Offset: the dot moves red, green and blue apart, the ring
 * under it moves all three together. */
export function PrimaryWheels(props: { clip: Clip; value: (k: string) => number; exec: Exec; big?: boolean }) {
  const { clip, value, exec } = props;
  // The dot's hue and distance from the channel offsets, and back.
  const toWheel = (w: string): [number, number] => {
    const d = [value(`${w}_r`), value(`${w}_g`), value(`${w}_b`)];
    const m = (d[0] + d[1] + d[2]) / 3;
    const c = d.map((x) => 0.5 + (x - m));
    const [h, , ] = hsl(Math.max(0, c[0] * 255), Math.max(0, c[1] * 255), Math.max(0, c[2] * 255));
    const amount = Math.min(100, (Math.max(...d) - Math.min(...d)) * 100 / 0.6);
    return [h, amount];
  };
  const fromWheel = (w: string, hue: number, amount: number) => {
    const rad = (hue * Math.PI) / 180;
    // A balanced push towards the hue: the three channels add up to nothing, so brightness stays (the ring's job).
    const t = [Math.cos(rad), Math.cos(rad - (2 * Math.PI) / 3), Math.cos(rad + (2 * Math.PI) / 3)].map((x) => (x * amount) / 100 * 0.4);
    return api.group(`${w[0].toUpperCase()}${w.slice(1)} wheel`, (["r", "g", "b"] as const).map((ch, i) => ["grade.set", { clips: [clip.id], key: `${w}_${ch}`, value: Math.round(t[i] * 1000) / 1000 }] as [string, Record<string, unknown>])).then(() => exec("grade.inspect", { clip: clip.id }));
  };
  return (
    <div className={"wheels prim" + (props.big ? " big" : "")}>
      {([["lift", "Lift"], ["gamma", "Gamma"], ["gain", "Gain"], ["offset", "Offset"]] as const).map(([w, label]) => {
        const [h, a] = toWheel(w);
        return <ColourWheel key={w} label={label} hue={h} amount={a} luma={value(`${w}_y`) * 100} onColour={(hh, aa) => fromWheel(w, hh, aa)} onLuma={(v) => exec("grade.set", { clips: [clip.id], key: `${w}_y`, value: v / 100 })} />;
      })}
    </div>
  );
}

/** The Colour page: the clips down the left, the picture in the middle with the scopes beside
 * it, and every grading palette across the bottom. */
export function ColourClips(props: { view: View; exec: Exec; current: number | null }) {
  const clips = props.view.project.seq.tracks.filter((t) => t.kind === "video").flatMap((t) => t.clips.map((c) => ({ c, t }))).filter(({ c }) => c.media != null && !c.text).sort((a, b) => a.c.start - b.c.start);
  return (
    <div className="colour-clips">
      <div className="cc-head"><b>Clips</b><span className="dim small">{clips.length} on the timeline</span></div>
      <div className="cc-list">
        {clips.map(({ c, t }, i) => <ColourClipCard key={c.id} n={i + 1} clip={c} track={t.name} view={props.view} on={props.current === c.id} onPick={() => { props.exec("edit.select", { clips: [c.id] }); props.exec("playhead.set", { to: sec(c.start + c.dur / 2) }); }} />)}
        {!clips.length && <div className="dim small">Put clips on the timeline to grade them.</div>}
      </div>
    </div>
  );
}

function ColourClipCard(props: { n: number; clip: Clip; track: string; view: View; on: boolean; onPick: () => void }) {
  const [pic, setPic] = useState<string | null>(null);
  const m = props.view.project.media.find((x) => x.id === props.clip.media);
  useEffect(() => {
    let live = true;
    if (m && m.kind !== "audio") import("./Timeline").then(({ thumbUrl }) => thumbUrl(m.id, sec(props.clip.srcIn), 90, m.path)).then((u) => live && setPic(u)).catch(() => {});
    return () => { live = false; };
  }, [m?.id, props.clip.srcIn]);
  const graded = !!props.clip.grade;
  return (
    <button className={"cc-card" + (props.on ? " on" : "")} onClick={props.onPick} title={`${props.clip.name} on ${props.track}`}>
      <div className="cc-pic" style={pic ? { backgroundImage: `url(${pic})` } : undefined}><span className="cc-n">{props.n}</span>{graded && <span className="cc-dot" title="Graded" />}</div>
      <div className="cc-name">{props.clip.name}</div>
    </button>
  );
}
