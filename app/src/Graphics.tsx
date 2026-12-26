import React, { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { api, Clip, GControl, GLayer, GTemplate, Graphic, Mask, Media, TPS, View, sec } from "./api";
import { Icon } from "./icons";
import { Slider } from "./Props";

type Exec = (id: string, params?: Record<string, unknown>) => Promise<any>;

const FONTS = ["Segoe UI", "Arial", "Calibri", "Times New Roman", "Georgia", "Verdana", "Tahoma", "Trebuchet MS", "Consolas", "Courier New", "Impact", "Arial Black"];
const STYLES = ["Regular", "Bold", "Italic", "Bold Italic", "SemiBold", "Light"];
const KIND_NAME: Record<string, string> = { text: "Text", rectangle: "Rectangle", ellipse: "Ellipse", polygon: "Polygon", path: "Path", image: "Picture" };

const num = (l: GLayer, k: string, d: number) => l.nums[k] ?? d;
const hex6 = (c: string | undefined, d = "#ffffff") => (c && /^#[0-9a-fA-F]{6}/.test(c) ? c.slice(0, 7) : d);

function Check(props: { label: string; on: boolean; onChange: (v: boolean) => void }) {
  return (
    <label style={{ display: "flex", gap: 8, alignItems: "center" }}>
      <input type="checkbox" checked={props.on} onChange={(e) => props.onChange(e.target.checked)} /> {props.label}
    </label>
  );
}

function Colour(props: { label: string; value: string; onChange: (v: string) => void }) {
  return (
    <div className="field">
      <div className="row"><label>{props.label}</label>
        <input type="color" value={hex6(props.value)} onChange={(e) => props.onChange(e.target.value)} style={{ padding: 2, height: 28, width: 54 }} />
      </div>
    </div>
  );
}

// ---- editing one graphic -------------------------------------------------------------------

export function GraphicBox(props: { clip: Clip; view: View; exec: Exec; playhead: number }) {
  const { clip, view, exec } = props;
  const g = clip.graphic as Graphic;
  const [sel, setSel] = useState<number>(Math.max(0, (view.gfxSel[0] ?? g.layers.length - 1)));
  const seq = view.project.seq;
  const idx = Math.min(sel, g.layers.length - 1);
  const l: GLayer | undefined = g.layers[idx];
  const base = { clip: clip.id, layer: idx };
  const at = (p: Record<string, unknown>) => exec("graphics.set", { ...base, props: p });
  const pick = (i: number) => { setSel(i); exec("graphics.select-layer", { clip: clip.id, layers: [i] }); };
  const add = (id: string, p: Record<string, unknown> = {}) => exec(id, { clip: clip.id, ...p }).then((r) => r && r.layer != null && setSel(r.layer));
  const animated = (k: string) => (l?.keys[k]?.length ?? 0) > 0;
  const diamond = (k: string) => ({ keyed: animated(k), onKey: () => exec("graphics.set", { ...base, props: { [k]: num(l!, k, 0) }, keyframe: true }) });

  return (
    <div className="sec">
      <h4>Graphic{g.template ? " · from a template" : ""}</h4>
      {g.controls.length > 0 && <TemplateControls clip={clip} g={g} exec={exec} />}
      <div className="chips">
        <button className="chip" onClick={() => add("graphics.new-text", { text: "New Text" })}>+ Text</button>
        <button className="chip" onClick={() => add("graphics.new-rectangle")}>+ Rectangle</button>
        <button className="chip" onClick={() => add("graphics.new-ellipse")}>+ Ellipse</button>
        <button className="chip" onClick={() => add("graphics.new-polygon")}>+ Polygon</button>
      </div>
      <div className="layers">
        {[...g.layers].map((x, i) => i).reverse().map((i) => {
          const x = g.layers[i];
          const visible = x.flags.visible !== false;
          return (
            <div key={x.id} className={"layer" + (i === idx ? " on" : "")} onClick={() => pick(i)}>
              <span className="kind">{KIND_NAME[x.kind]?.[0] ?? "?"}</span>
              <span className="lname">{x.kind === "text" ? x.texts.content || x.name : x.name}</span>
              <button className={"mini" + (visible ? " on" : "")} title={visible ? "Hide this layer" : "Show this layer"} onClick={(e) => { e.stopPropagation(); exec("graphics.set", { clip: clip.id, layer: i, props: { visible: !visible } }); }}><Icon name={visible ? "eye" : "eyeoff"} size={14} /></button>
              <button className="mini" title="Bring forward" disabled={i === g.layers.length - 1} onClick={(e) => { e.stopPropagation(); exec("graphics.arrange-layer", { clip: clip.id, layer: i, to: "forward" }).then(() => setSel(i + 1)); }}>↑</button>
              <button className="mini" title="Send backward" disabled={i === 0} onClick={(e) => { e.stopPropagation(); exec("graphics.arrange-layer", { clip: clip.id, layer: i, to: "backward" }).then(() => setSel(i - 1)); }}>↓</button>
              <button className="mini" title="Delete this layer" onClick={(e) => { e.stopPropagation(); exec("graphics.delete-layer", { clip: clip.id, layer: i }); }}><Icon name="x" size={13} /></button>
            </div>
          );
        })}
        {g.layers.length === 0 && <div className="dim">No layers.</div>}
      </div>

      {l && (
        <>
          {l.kind === "text" && (
            <>
              <textarea key={l.id} rows={3} defaultValue={l.texts.content ?? ""} onBlur={(e) => e.target.value !== (l.texts.content ?? "") && exec("graphics.set-text", { ...base, text: e.target.value })} />
              <div className="row2">
                <select value={FONTS.includes(l.texts.font) ? l.texts.font : "Segoe UI"} onChange={(e) => at({ font: e.target.value })}>
                  {FONTS.map((f) => <option key={f}>{f}</option>)}
                </select>
                <select value={l.texts.font_style ?? "Bold"} onChange={(e) => at({ font_style: e.target.value })}>
                  {[...new Set([l.texts.font_style ?? "Bold", ...STYLES])].map((f) => <option key={f}>{f}</option>)}
                </select>
              </div>
              <div className="chips">
                {(["left", "center", "right"] as const).map((a) => (
                  <button key={a} className={"chip" + ((l.texts.align ?? "center") === a ? " on" : "")} onClick={() => at({ align: a })}>{a === "left" ? "Left" : a === "center" ? "Centre" : "Right"}</button>
                ))}
                <button className={"chip" + (l.flags.vertical ? " on" : "")} onClick={() => at({ vertical: !l.flags.vertical })}>Stacked</button>
                <button className={"chip" + (num(l, "width", 0) > 0 ? " on" : "")} onClick={() => exec("graphics.set-text-type", { ...base, type: num(l, "width", 0) > 0 ? "point" : "paragraph" })}>{num(l, "width", 0) > 0 ? "Box" : "No box"}</button>
              </div>
              <Slider label="Letter size" value={num(l, "size", 100)} min={8} max={600} step={1} unit=" px" show={(v) => String(Math.round(v))} reset={100} onLive={(v) => at({ size: v })} {...diamond("size")} />
              <Slider label="Letter spacing" value={num(l, "tracking", 0)} min={-100} max={1000} step={5} show={(v) => String(Math.round(v))} reset={0} onLive={(v) => at({ tracking: v })} />
              <Slider label="Line spacing" value={num(l, "leading", 0)} min={-100} max={400} step={1} reset={0} show={(v) => String(Math.round(v))} onLive={(v) => at({ leading: v })} />
              {num(l, "width", 0) > 0 && <Slider label="Box width" value={num(l, "width", 600)} min={40} max={seq.width} step={5} show={(v) => String(Math.round(v))} onLive={(v) => at({ width: v })} />}
              <Colour label="Colour" value={l.colors.fill_color ?? "#ffffff"} onChange={(v) => at({ fill_color: v })} />
              <CharStyles clip={clip} idx={idx} l={l} exec={exec} />
            </>
          )}
          {l.kind !== "text" && (
            <>
              <Colour label="Fill" value={l.colors.fill_color ?? "#ffc83d"} onChange={(v) => at({ fill_color: v })} />
              <Slider label="Width" value={num(l, "width", 100)} min={1} max={seq.width * 1.5} step={1} show={(v) => String(Math.round(v))} onLive={(v) => at({ width: v })} {...diamond("width")} />
              <Slider label="Height" value={num(l, "height", 100)} min={1} max={seq.height * 1.5} step={1} show={(v) => String(Math.round(v))} onLive={(v) => at({ height: v })} {...diamond("height")} />
              {l.kind === "rectangle" && <Slider label="Round corners" value={num(l, "corner_radius", 0)} min={0} max={300} step={1} reset={0} show={(v) => String(Math.round(v))} onLive={(v) => at({ corner_radius: v })} />}
            </>
          )}
          <Slider label="Across" value={num(l, "x", seq.width / 2)} min={-seq.width / 2} max={seq.width * 1.5} step={1} show={(v) => String(Math.round(v))} onLive={(v) => at({ x: v })} {...diamond("x")} />
          <Slider label="Down" value={num(l, "y", seq.height / 2)} min={-seq.height / 2} max={seq.height * 1.5} step={1} show={(v) => String(Math.round(v))} onLive={(v) => at({ y: v })} {...diamond("y")} />
          <Slider label="Size" value={num(l, "scale", 100)} min={5} max={400} step={1} unit="%" show={(v) => String(Math.round(v))} reset={100} onLive={(v) => at({ scale: v })} {...diamond("scale")} />
          <Slider label="Turn" value={num(l, "rotation", 0)} min={-180} max={180} step={1} unit="°" show={(v) => String(Math.round(v))} reset={0} onLive={(v) => at({ rotation: v })} {...diamond("rotation")} />
          <Slider label="See-through" value={100 - num(l, "opacity", 100)} min={0} max={100} step={1} unit="%" show={(v) => String(Math.round(v))} reset={0} onLive={(v) => at({ opacity: 100 - v })} {...diamond("opacity")} />
          <div className="chips">
            {([["left", "⇤"], ["hcenter", "↔"], ["right", "⇥"], ["top", "⤒"], ["vcenter", "↕"], ["bottom", "⤓"]] as const).map(([a, label]) => (
              <button key={a} className="chip" title={`Line up: ${a}`} onClick={() => exec("graphics.align", { clip: clip.id, layers: [idx], align: a })}>{label}</button>
            ))}
          </div>
          <Effects l={l} at={at} />
          <Pin clip={clip} g={g} idx={idx} l={l} exec={exec} />
        </>
      )}

      <Roll clip={clip} g={g} exec={exec} />
      <div className="chips">
        <button className="chip" onClick={() => { const n = window.prompt("Name for this template?"); if (n) exec("graphics.pack.export", { clip: clip.id, name: n }); }}>Save as template</button>
      </div>
    </div>
  );
}

function Effects(props: { l: GLayer; at: (p: Record<string, unknown>) => void }) {
  const { l, at } = props;
  return (
    <>
      <Check label="Outline" on={!!l.flags.stroke} onChange={(v) => at({ stroke: v })} />
      {l.flags.stroke && (
        <>
          <Colour label="Outline colour" value={l.colors.stroke_color ?? "#000000"} onChange={(v) => at({ stroke_color: v })} />
          <Slider label="Outline width" value={num(l, "stroke_width", 6)} min={0} max={80} step={1} show={(v) => String(Math.round(v))} onLive={(v) => at({ stroke_width: v })} />
        </>
      )}
      <Check label="Shadow" on={!!l.flags.shadow} onChange={(v) => at({ shadow: v })} />
      {l.flags.shadow && (
        <>
          <Colour label="Shadow colour" value={l.colors.shadow_color ?? "#000000"} onChange={(v) => at({ shadow_color: v })} />
          <Slider label="Soft edge" value={num(l, "shadow_blur", 8)} min={0} max={100} step={1} show={(v) => String(Math.round(v))} onLive={(v) => at({ shadow_blur: v })} />
          <Slider label="Across" value={num(l, "shadow_x", 6)} min={-60} max={60} step={1} show={(v) => String(Math.round(v))} onLive={(v) => at({ shadow_x: v })} />
          <Slider label="Down" value={num(l, "shadow_y", 6)} min={-60} max={60} step={1} show={(v) => String(Math.round(v))} onLive={(v) => at({ shadow_y: v })} />
          <Slider label="Strength" value={num(l, "shadow_opacity", 60)} min={0} max={100} step={1} unit="%" show={(v) => String(Math.round(v))} onLive={(v) => at({ shadow_opacity: v })} />
        </>
      )}
      {l.kind === "text" && (
        <>
          <Check label="Box behind the words" on={!!l.flags.background} onChange={(v) => at({ background: v })} />
          {l.flags.background && (
            <>
              <Colour label="Box colour" value={l.colors.bg_color ?? "#000000"} onChange={(v) => at({ bg_color: v })} />
              <Slider label="Space around" value={num(l, "bg_padding", 16)} min={0} max={200} step={1} show={(v) => String(Math.round(v))} onLive={(v) => at({ bg_padding: v })} />
            </>
          )}
        </>
      )}
    </>
  );
}

function Pin(props: { clip: Clip; g: Graphic; idx: number; l: GLayer; exec: Exec }) {
  const { clip, g, idx, l, exec } = props;
  return (
    <div className="field">
      <label>Stay with</label>
      <select value={l.pin?.to ?? "none"} onChange={(e) => exec("graphics.pin", { clip: clip.id, layer: idx, to: e.target.value })}>
        <option value="none">Nothing (free)</option>
        <option value="frame">The edges of the picture</option>
        {g.layers.filter((_, i) => i !== idx).map((o) => <option key={o.id} value={o.name}>{o.name}</option>)}
      </select>
    </div>
  );
}

function CharStyles(props: { clip: Clip; idx: number; l: GLayer; exec: Exec }) {
  const { clip, idx, l, exec } = props;
  const len = [...(l.texts.content ?? "")].length;
  const [range, setRange] = useState<[number, number]>([0, len]);
  const [colour, setColour] = useState("#ffc83d");
  useEffect(() => setRange([0, len]), [len, l.id]);
  const style = (s: Record<string, unknown>) => exec("graphics.set-char-style", { clip: clip.id, layer: idx, start: range[0], end: range[1], style: s });
  return (
    <details>
      <summary style={{ cursor: "pointer", color: "var(--dim)" }}>Style some of the letters ({l.styles.length} styled)</summary>
      <div style={{ display: "flex", flexDirection: "column", gap: 8, marginTop: 8 }}>
        <div className="row2">
          <input type="number" min={0} max={len} value={range[0]} onChange={(e) => setRange([Number(e.target.value), range[1]])} title="First letter (from 0)" />
          <input type="number" min={0} max={len} value={range[1]} onChange={(e) => setRange([range[0], Number(e.target.value)])} title="After the last letter" />
        </div>
        <div className="chips">
          <input type="color" value={colour} onChange={(e) => setColour(e.target.value)} style={{ padding: 2, height: 28, width: 40 }} />
          <button className="chip" onClick={() => style({ color: colour })}>Colour</button>
          <button className="chip" onClick={() => style({ bold: true })}>Bold</button>
          <button className="chip" onClick={() => style({ italic: true })}>Italic</button>
          <button className="chip" onClick={() => style({ underline: true })}>Underline</button>
          <button className="chip" onClick={() => style({ strikethrough: true })}>Strike</button>
          <button className="chip" onClick={() => style({ caps: "all caps" })}>CAPS</button>
          <button className="chip" onClick={() => exec("graphics.set-char-style", { clip: clip.id, layer: idx, start: range[0], end: range[1], clear: true })}>Clear</button>
        </div>
      </div>
    </details>
  );
}

function Roll(props: { clip: Clip; g: Graphic; exec: Exec }) {
  const { clip, g, exec } = props;
  const r = g.roll;
  const modes: [string, string][] = [["off", "Still"], ["roll", "Scroll up"], ["crawlLeft", "Crawl left"], ["crawlRight", "Crawl right"]];
  return (
    <details>
      <summary style={{ cursor: "pointer", color: "var(--dim)" }}>Movement and timing</summary>
      <div style={{ display: "flex", flexDirection: "column", gap: 10, marginTop: 8 }}>
        <div className="chips">
          {modes.map(([k, label]) => <button key={k} className={"chip" + (r.mode === k ? " on" : "")} onClick={() => exec("graphics.set-roll", { clip: clip.id, mode: k })}>{label}</button>)}
        </div>
        {r.mode !== "off" && (
          <>
            <Slider label="Speed up over" value={sec(r.ease_in)} min={0} max={Math.max(0.5, sec(clip.dur) / 2)} step={0.1} unit=" s" onLive={(v) => exec("graphics.set-roll", { clip: clip.id, easeInSeconds: v })} />
            <Slider label="Slow down over" value={sec(r.ease_out)} min={0} max={Math.max(0.5, sec(clip.dur) / 2)} step={0.1} unit=" s" onLive={(v) => exec("graphics.set-roll", { clip: clip.id, easeOutSeconds: v })} />
            <Slider label="Wait at the start" value={sec(r.preroll)} min={0} max={Math.max(0.5, sec(clip.dur) / 3)} step={0.1} unit=" s" onLive={(v) => exec("graphics.set-roll", { clip: clip.id, prerollSeconds: v })} />
            <Slider label="Wait at the end" value={sec(r.postroll)} min={0} max={Math.max(0.5, sec(clip.dur) / 3)} step={0.1} unit=" s" onLive={(v) => exec("graphics.set-roll", { clip: clip.id, postrollSeconds: v })} />
          </>
        )}
        <div className="field"><label>When made longer or shorter, keep this long at the start and end</label></div>
        <Slider label="Start" value={sec(g.intro)} min={0} max={Math.max(0.5, sec(clip.dur) / 2)} step={0.1} unit=" s" onLive={(v) => exec("graphics.set-responsive-time", { clip: clip.id, introSeconds: v })} />
        <Slider label="End" value={sec(g.outro)} min={0} max={Math.max(0.5, sec(clip.dur) / 2)} step={0.1} unit=" s" onLive={(v) => exec("graphics.set-responsive-time", { clip: clip.id, outroSeconds: v })} />
        <div className="chips"><button className="chip" onClick={() => exec("graphics.reset-duration", { clip: clip.id })}>Back to 5 seconds</button></div>
      </div>
    </details>
  );
}

function TemplateControls(props: { clip: Clip; g: Graphic; exec: Exec }) {
  const { clip, g, exec } = props;
  const value = (c: GControl) => {
    const l = g.layers.find((x) => x.name === c.layer);
    if (!l) return undefined;
    if (c.kind === "text" || c.kind === "font") return l.texts[c.param] ?? "";
    if (c.kind === "color") return l.colors[c.param] ?? "#ffffff";
    if (c.kind === "checkbox") return l.flags[c.param] ?? true;
    return l.nums[c.param] ?? c.min;
  };
  const send = (c: GControl, v: unknown) => exec("graphics.pack.set", { clip: clip.id, control: c.id, value: v });
  return (
    <div className="fxcard">
      <b>Template settings</b>
      {g.controls.map((c) => {
        const v = value(c);
        if (c.kind === "color") return <Colour key={c.id} label={c.name} value={String(v)} onChange={(x) => send(c, x)} />;
        if (c.kind === "slider") return <Slider key={c.id} label={c.name} value={Number(v)} min={c.min} max={c.max} step={1} show={(x) => String(Math.round(x))} onLive={(x) => send(c, x)} />;
        if (c.kind === "checkbox") return <Check key={c.id} label={c.name} on={!!v} onChange={(x) => send(c, x)} />;
        return (
          <div className="field" key={c.id}>
            <label>{c.name}</label>
            <input defaultValue={String(v ?? "")} key={String(v)} onBlur={(e) => e.target.value !== v && send(c, e.target.value)} onKeyDown={(e) => e.key === "Enter" && (e.target as HTMLInputElement).blur()} />
          </div>
        );
      })}
    </div>
  );
}

// ---- masks -------------------------------------------------------------------------------------

export function MaskBox(props: { clip: Clip; view: View; exec: Exec }) {
  const { clip, view, exec } = props;
  const media = view.project.media.find((m) => m.id === clip.media);
  const sel = view.maskSel && view.maskSel[0] === clip.id ? view.maskSel[1] : null;
  const m: Mask | undefined = clip.masks.find((x) => x.id === sel) ?? clip.masks[clip.masks.length - 1];
  const i = m ? clip.masks.indexOf(m) : -1;
  const base = { clip: clip.id, mask: i };
  const set = (p: Record<string, unknown>) => exec("mask.set", { ...base, ...p });
  const canTrack = !!media && media.kind === "video";
  const [busy, setBusy] = useState(false);
  return (
    <div className="sec">
      <h4>Masks</h4>
      <div className="chips">
        <button className="chip" onClick={() => exec("mask.add", { clip: clip.id, shape: "rectangle" })}>+ Rectangle</button>
        <button className="chip" onClick={() => exec("mask.add", { clip: clip.id, shape: "ellipse" })}>+ Ellipse</button>
        <button className="chip" onClick={() => exec("mask.add", { clip: clip.id, shape: "polygon", sides: 5 })}>+ Polygon</button>
      </div>
      {clip.masks.length > 0 && (
        <div className="layers">
          {clip.masks.map((x, n) => (
            <div key={x.id} className={"layer" + (x === m ? " on" : "")} onClick={() => exec("mask.select", { clip: clip.id, mask: n })}>
              <span className="kind">M</span><span className="lname">{x.name}{x.track.length ? " · follows" : ""}{x.effect != null ? " · one effect" : ""}</span>
              <button className="mini" title="Delete this mask" onClick={(e) => { e.stopPropagation(); exec("mask.remove", { clip: clip.id, mask: n }); }}><Icon name="x" size={13} /></button>
            </div>
          ))}
        </div>
      )}
      {m && (
        <>
          <div className="row2">
            <select value={m.mode} onChange={(e) => set({ mode: e.target.value })} title="How this mask combines with the ones before it">
              {["add", "subtract", "intersect", "lighten", "darken", "difference", "none"].map((x) => <option key={x}>{x}</option>)}
            </select>
            <select value={m.effect ?? "none"} onChange={(e) => {
              const n = clip.effects.findIndex((x) => x.id === Number(e.target.value));
              set({ effect: e.target.value === "none" ? "none" : String(n) });
            }} title="Limit one effect to this mask, or use it to hide the picture">
              <option value="none">Shows the picture</option>
              {clip.effects.map((x) => <option key={x.id} value={x.id}>Limits: {x.kind}</option>)}
            </select>
          </div>
          <Check label="Show what is outside instead" on={m.inverted} onChange={(v) => set({ inverted: v })} />
          <Slider label="Soft edge" value={m.feather} min={0} max={300} step={1} show={(v) => String(Math.round(v))} reset={0} onLive={(v) => set({ feather: v })} />
          <Slider label="Strength" value={m.opacity} min={0} max={100} step={1} unit="%" show={(v) => String(Math.round(v))} reset={100} onLive={(v) => set({ opacity: v })} />
          <Slider label="Grow or shrink" value={m.expansion} min={-200} max={200} step={1} show={(v) => String(Math.round(v))} reset={0} onLive={(v) => set({ expansion: v })} />
          <div className="chips">
            <button className="chip" onClick={() => exec("mask.round-corners", { ...base, amount: 1 })}>Round the corners</button>
            <button className="chip" onClick={() => exec("mask.round-corners", { ...base, amount: 0 })}>Sharp corners</button>
            {canTrack && (
              m.track.length > 0
                ? <button className="chip" onClick={() => exec("mask.track", { ...base, clear: true })}>Stop following</button>
                : <button className="chip" disabled={busy} onClick={async () => { setBusy(true); await exec("mask.track", base); setBusy(false); }}>{busy ? "Watching the clip…" : "Follow the picture"}</button>
            )}
          </div>
        </>
      )}
    </div>
  );
}

// ---- the preview overlay for reshaping a mask -----------------------------------------------

function sample(track: [number, number, number][], t: number): [number, number] {
  if (!track.length) return [0, 0];
  if (t <= track[0][0]) return [track[0][1], track[0][2]];
  const last = track[track.length - 1];
  if (t >= last[0]) return [last[1], last[2]];
  let k = 0;
  for (let n = 0; n < track.length; n++) if (track[n][0] <= t) k = n;
  const [a, b] = [track[k], track[k + 1]];
  const x = (t - a[0]) / Math.max(1, b[0] - a[0]);
  return [a[1] + (b[1] - a[1]) * x, a[2] + (b[2] - a[2]) * x];
}

export function MaskOverlay(props: { view: View; exec: Exec; playhead: number; canvas: React.RefObject<HTMLCanvasElement> }) {
  const { view, exec } = props;
  const box = useRef<SVGSVGElement>(null);
  const [, bump] = useState(0);
  useEffect(() => { const f = () => bump((n) => n + 1); window.addEventListener("resize", f); return () => window.removeEventListener("resize", f); }, []);
  const drag = useRef<{ mask: number; vertex: number; busy: boolean; next: [number, number] | null } | null>(null);
  const seq = view.project.seq;
  const clip = seq.tracks.flatMap((t) => t.clips).find((c) => view.selection.includes(c.id) && c.masks?.length > 0);
  const stage = box.current?.parentElement;
  if (!clip || clip.rotation !== 0) return <svg ref={box} className="overlay" />;
  const media = view.project.media.find((x: Media) => x.id === clip.media);
  const cv = props.canvas.current;
  const cw = cv?.width ?? 960, ch = cv?.height ?? 540;
  // Where the picture lies inside the preview, as fractions of the preview.
  const sw = (stage?.clientWidth ?? 0) - 28, sh = (stage?.clientHeight ?? 0) - 28;
  const fit = Math.min(sw / cw, sh / ch);
  const [dw, dh] = [cw * fit, ch * fit];
  const [ox, oy] = [14 + (sw - dw) / 2, 14 + (sh - dh) / 2];
  let [iw, ih] = [1, 1];
  if (media && !clip.graphic && media.width > 0) {
    const fitK = Math.min(seq.width / media.width, seq.height / media.height);
    [iw, ih] = [(media.width * fitK) / seq.width, (media.height * fitK) / seq.height];
  }
  const sc = clip.scale;
  const rect = { x: ox + dw * (0.5 + clip.x - (iw * sc) / 2), y: oy + dh * (0.5 + clip.y - (ih * sc) / 2), w: dw * iw * sc, h: dh * ih * sc };
  const srcT = clip.srcIn + (props.playhead * TPS - clip.start) * clip.speed;
  const sel = view.maskSel && view.maskSel[0] === clip.id ? view.maskSel[1] : null;
  const maskIdx = Math.max(0, clip.masks.findIndex((m) => m.id === sel));
  const m = clip.masks[maskIdx];
  const [tx, ty] = sample(m.track, srcT);
  const P = (p: [number, number]) => [rect.x + (p[0] + tx) * rect.w, rect.y + (p[1] + ty) * rect.h] as [number, number];
  const n = m.vertices.length;
  let d = "";
  m.vertices.forEach((v, k) => {
    const [a, b] = [v, m.vertices[(k + 1) % n]];
    const p0 = P(a.p);
    if (k === 0) d += `M${p0[0]},${p0[1]}`;
    const c1 = P([a.p[0] + a.out[0], a.p[1] + a.out[1]]);
    const c2 = P([b.p[0] + b.in[0], b.p[1] + b.in[1]]);
    const p1 = P(b.p);
    d += `C${c1[0]},${c1[1]} ${c2[0]},${c2[1]} ${p1[0]},${p1[1]}`;
  });
  const toFraction = (e: React.PointerEvent): [number, number] => {
    const r = box.current!.getBoundingClientRect();
    return [(e.clientX - r.left - rect.x) / rect.w - tx, (e.clientY - r.top - rect.y) / rect.h - ty];
  };
  const send = async (to: [number, number]) => {
    const dr = drag.current!;
    if (dr.busy) { dr.next = to; return; }
    dr.busy = true;
    await exec("mask.move-vertex", { clip: clip.id, mask: dr.mask, vertex: dr.vertex, to });
    dr.busy = false;
    if (dr.next) { const nx = dr.next; dr.next = null; send(nx); }
  };
  return (
    <svg ref={box} className="overlay">
      <path d={d + "Z"} fill="rgba(34,195,214,.10)" stroke="#22c3d6" strokeWidth={1.5} style={{ pointerEvents: "stroke" }}
        onDoubleClick={(e) => { const r = box.current!.getBoundingClientRect(); exec("mask.add-vertex", { clip: clip.id, mask: maskIdx, at: [(e.clientX - r.left - rect.x) / rect.w - tx, (e.clientY - r.top - rect.y) / rect.h - ty] }); }} />
      {m.vertices.map((v, k) => {
        const [x, y] = P(v.p);
        return (
          <circle key={k} cx={x} cy={y} r={6} fill={v.smooth ? "#04191c" : "#22c3d6"} stroke="#22c3d6" strokeWidth={2} style={{ cursor: "move" }}
            onPointerDown={(e) => { (e.target as Element).setPointerCapture(e.pointerId); drag.current = { mask: maskIdx, vertex: k, busy: false, next: null }; invoke("group_begin", { label: "Move a mask point" }); }}
            onPointerMove={(e) => { if (drag.current?.vertex === k) send(toFraction(e)); }}
            onPointerUp={() => { drag.current = null; invoke("group_end"); }}
            onDoubleClick={(e) => { e.stopPropagation(); exec("mask.toggle-vertex-smooth", { clip: clip.id, mask: maskIdx, vertex: k }); }}
            onContextMenu={(e) => { e.preventDefault(); exec("mask.remove-vertex", { clip: clip.id, mask: maskIdx, vertex: k }); }} />
        );
      })}
    </svg>
  );
}

// ---- the Graphics tab: new graphics and templates --------------------------------------------

export function GraphicsTab(props: { view: View; exec: Exec; playhead: number }) {
  const { view, exec, playhead } = props;
  const [list, setList] = useState<GTemplate[]>([]);
  const [q, setQ] = useState("");
  useEffect(() => {
    let live = true;
    api.run("graphics.pack.list", { query: q || undefined }).then((r) => live && setList(r.result.templates)).catch(() => {});
    return () => { live = false; };
  }, [q, Object.keys(view.project.templates ?? {}).join(",")]);
  const cats = Array.from(new Set(list.map((t) => t.category)));
  const fonts = view.project.seq.tracks.flatMap((t) => t.clips).flatMap((c) => c.graphic?.layers ?? []).filter((l) => l.kind === "text").length;
  const pic = async () => {
    const p = (await open({ filters: [{ name: "Pictures and video", extensions: ["png", "jpg", "jpeg", "webp", "bmp", "gif", "mp4", "mov", "mkv", "webm"] }] })) as string | null;
    if (p) exec("graphics.new-from-file", { path: p, time: playhead });
  };
  return (
    <div className="side-body">
      <div className="sec">
        <h4>New graphic</h4>
        <div className="chips">
          <button className="chip" onClick={() => exec("graphics.new-text", { text: "Your Title", time: playhead, newClip: true })}>Title</button>
          <button className="chip" onClick={() => exec("graphics.new-vertical-text", { text: "Title", time: playhead, newClip: true })}>Tall title</button>
          <button className="chip" onClick={() => exec("graphics.new-rectangle", { time: playhead, newClip: true })}>Rectangle</button>
          <button className="chip" onClick={() => exec("graphics.new-ellipse", { time: playhead, newClip: true })}>Ellipse</button>
          <button className="chip" onClick={() => exec("graphics.new-polygon", { time: playhead, newClip: true })}>Polygon</button>
          <button className="chip" onClick={pic}>Picture from a file…</button>
        </div>
      </div>
      <div className="sec">
        <h4>Templates</h4>
        <input placeholder="Search templates" value={q} onChange={(e) => setQ(e.target.value)} />
        {cats.map((c) => (
          <div key={c} style={{ display: "flex", flexDirection: "column", gap: 8 }}>
            <div className="dim" style={{ fontSize: 12 }}>{c}</div>
            {list.filter((t) => t.category === c).map((t) => (
              <div key={t.id} className="fxcard">
                <div className="fxhead">
                  <b style={{ flex: 1 }}>{t.name}</b>
                  {t.source === "user" && <button className="mini" title="Delete this template" onClick={() => exec("graphics.pack.remove", { template: t.id })}><Icon name="trash" size={14} /></button>}
                  <button className="chip" onClick={() => exec("graphics.pack.apply", { template: t.id, time: playhead })}>Add</button>
                </div>
                <div className="dim" style={{ fontSize: 12 }}>{t.description}</div>
              </div>
            ))}
          </div>
        ))}
        {list.length === 0 && <div className="dim">No templates match.</div>}
        <div className="chips">
          <button className="chip" onClick={async () => { const p = (await open({ filters: [{ name: "Lara template", extensions: ["larat", "json"] }] })) as string | null; if (p) exec("graphics.pack.install", { path: p }); }}>Bring in a template file…</button>
        </div>
      </div>
      {fonts > 0 && (
        <div className="dim" style={{ fontSize: 12 }}>
          <button className="chip" onClick={() => exec("graphics.fonts.used").then((r) => r && alert("Fonts in this project:\n" + r.fonts.map((f: any) => `${f.font} ${f.style}`).join("\n")))}>Fonts in use</button>
        </div>
      )}
    </div>
  );
}
