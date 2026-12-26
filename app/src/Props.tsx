import React, { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { api, Clip, Effect, EffectDef, TransitionDef, glide, srcTime, TPS, View, sec } from "./api";
import { Icon } from "./icons";
import { MoreTools } from "./Tools";
import ColourBox from "./Colour";
import { GraphicBox, MaskBox } from "./Graphics";
import { MulticamBox } from "./Multicam";
import { startJob, useJobBusy } from "./AddonJobs";

type Exec = (id: string, params?: Record<string, unknown>) => Promise<any>;

export function Slider(props: {
  label: string; value: number; min: number; max: number; step: number; unit?: string; show?: (v: number) => string;
  onLive: (v: number) => void; reset?: number; keyed?: boolean; onKey?: () => void;
}) {
  const [v, setV] = useState(props.value);
  const [held, setHeld] = useState(false);
  useEffect(() => { if (!held) setV(props.value); }, [props.value, held]);
  return (
    <div className="field">
      <div className="row">
        <label>{props.label}</label>
        <span style={{ display: "flex", gap: 6, alignItems: "center" }}>
          <span className="val" onDoubleClick={() => { if (props.reset != null) { setV(props.reset); props.onLive(props.reset); } }} title={props.reset != null ? "Double-click to reset" : undefined}>
            {props.show ? props.show(v) : v.toFixed(props.step < 0.1 ? 2 : 1)}{props.unit ?? ""}
          </span>
          {props.onKey && (
            <button className={"diamond" + (props.keyed ? " on" : "")} onClick={props.onKey} title={props.keyed ? "Stop changing over time" : "Make this change over time"}>◆</button>
          )}
        </span>
      </div>
      <input
        type="range" min={props.min} max={props.max} step={props.step} value={Math.min(props.max, Math.max(props.min, v))}
        onPointerDown={() => { setHeld(true); invoke("group_begin", { label: `Change ${props.label.toLowerCase()}` }); }}
        onPointerUp={() => { setHeld(false); invoke("group_end"); }}
        onChange={(e) => { const n = Number(e.target.value); setV(n); props.onLive(n); }}
      />
    </div>
  );
}

export let defs: EffectDef[] | null = null;
let tdefs: TransitionDef[] | null = null;

type Tab = "text" | "graphic" | "multicam" | "video" | "audio" | "speed" | "colour" | "effects" | "transition" | "mask";
const TAB_LABEL: Record<Tab, string> = { text: "Text", graphic: "Graphic", multicam: "Multicam", video: "Video", audio: "Audio", speed: "Speed", colour: "Colour", effects: "Effects", transition: "Transition", mask: "Mask" };
let lastTab: Tab = "video";

export default function Props(props: { view: View; exec: Exec; playhead: number }) {
  const { view, exec } = props;
  const seq = view.project.seq;
  const working = useJobBusy();
  const [catalog, setCatalog] = useState<EffectDef[]>(defs ?? []);
  const [tcat, setTcat] = useState<TransitionDef[]>(tdefs ?? []);
  const [tab, setTabState] = useState<Tab>(lastTab);
  const setTab = (t: Tab) => { lastTab = t; setTabState(t); };
  useEffect(() => { if (!defs) api.effects().then((d) => { defs = d; setCatalog(d); }); }, []);
  useEffect(() => { if (!tdefs) api.transitions().then((d) => { tdefs = d; setTcat(d); }); }, []);
  const all = seq.tracks.flatMap((t) => t.clips.map((c) => ({ c, kind: t.kind })));
  const picked = all.filter((x) => view.selection.includes(x.c.id));
  const first = picked[0];

  if (!first) return <ProjectBox view={view} exec={exec} />;

  const c: Clip = first.c;
  const ids = picked.map((p) => p.c.id);
  const set = (p: Record<string, unknown>) => exec("clip.set", { clips: ids, ...p });
  const seeing = picked.some((p) => p.kind === "video");
  const hearing = picked.some((p) => p.kind === "audio");
  const now = props.playhead * TPS;
  const src = srcTime(c, now);
  const animated = (k: string) => (c.keys[k]?.length ?? 0) > 0;
  const valueOf = (k: "x" | "y" | "scale" | "rotation" | "opacity" | "volume") => glide(c.keys[k], src, c[k]);
  const diamond = (k: string) => ({ keyed: animated(k), onKey: () => exec("key.animate", { clip: c.id, prop: k }) });
  const canFx = !!c.text || c.media != null || !!c.graphic || !!c.multicam;
  const soundClip = first.kind === "audio";
  const fxList = catalog.filter((d) => !!d.audio === soundClip);
  const groups = Array.from(new Set(fxList.map((d) => d.group)));
  const one = picked.length === 1;
  // The add-on jobs work on one clip: a picture and its linked sound count as one.
  const only = (k: string) => { const f = picked.filter((p) => p.kind === k); return f.length === 1 ? f[0].c : undefined; };
  const picture = only("video"), sound = only("audio");
  const cutOut = async () => { const r = await invoke<any>("panel_tool", { name: "remove_background", args: { clip: picture!.id } }); return r.note || "Background removed."; };
  const split = async () => { await invoke("panel_tool", { name: "split_sound", args: { clip: sound!.id } }); return "The voice and the music are on separate tracks."; };

  const tabs: Tab[] = [];
  if (c.text) tabs.push("text");
  if (c.graphic && one) tabs.push("graphic");
  if (c.multicam && one) tabs.push("multicam");
  if (seeing) tabs.push("video");
  if (hearing) tabs.push("audio");
  if (!c.text) tabs.push("speed");
  if (seeing && !hearing && !c.text && !c.graphic && !c.multicam) tabs.push("colour");
  if (canFx && (seeing || hearing)) tabs.push("effects");
  if (one) tabs.push("transition");
  if (seeing && !hearing && one && (c.media != null || c.graphic || c.text || c.multicam)) tabs.push("mask");
  const shown: Tab = tabs.includes(tab) ? tab : tabs[0];
  const kind = c.text ? "Text" : c.graphic ? "Graphic" : c.multicam ? "Multicam" : soundClip ? "Audio" : "Video";

  return (
    <div className="inspector">
      <div className="insp-head">
        <span className={"kindtag " + kind.toLowerCase()}>{kind}</span>
        <input key={c.id} className="insp-name" defaultValue={c.name} onBlur={(e) => e.target.value !== c.name && set({ name: e.target.value })} onKeyDown={(e) => e.key === "Enter" && (e.target as HTMLInputElement).blur()} title="Clip name" />
        {picked.length > 1 && <span className="dim small">{picked.length} clips</span>}
      </div>
      <div className="itabs">
        {tabs.map((t) => <button key={t} className={shown === t ? "on" : ""} onClick={() => setTab(t)}>{TAB_LABEL[t]}</button>)}
      </div>
      <div className="side-body">
        {shown === "text" && c.text && (
          <div className="sec">
            <h4>Words</h4>
            <textarea key={c.id} rows={3} defaultValue={c.text.content} onBlur={(e) => e.target.value !== c.text!.content && set({ text: e.target.value })} />
            <Slider label="Font size" value={c.text.size} min={0.02} max={0.4} step={0.005} show={(v) => `${Math.round(v * 100)}`} onLive={(v) => set({ textSize: v })} />
            <div className="field inline">
              <label>Colour</label>
              <input type="color" value={c.text.color.length === 7 ? c.text.color : "#ffffff"} onChange={(e) => set({ textColor: e.target.value })} />
            </div>
          </div>
        )}
        {shown === "graphic" && <GraphicBox clip={c} view={view} exec={exec} playhead={props.playhead} />}
        {shown === "multicam" && <MulticamBox clip={c} view={view} exec={exec} playhead={props.playhead} />}
        {(shown === "video" || (shown === "text" && seeing)) && (
          <>
            <div className="sec">
              <h4>Transform</h4>
              <Slider label="Scale" value={valueOf("scale")} min={0.1} max={3} step={0.01} show={(v) => `${Math.round(v * 100)}%`} reset={1} onLive={(v) => set({ scale: v })} {...diamond("scale")} />
              <Slider label="Position X" value={valueOf("x")} min={-0.5} max={0.5} step={0.005} show={(v) => `${Math.round(v * 100)}`} reset={0} onLive={(v) => set({ x: v })} {...diamond("x")} />
              <Slider label="Position Y" value={valueOf("y")} min={-0.5} max={0.5} step={0.005} show={(v) => `${Math.round(v * 100)}`} reset={0} onLive={(v) => set({ y: v })} {...diamond("y")} />
              <Slider label="Rotation" value={valueOf("rotation")} min={-180} max={180} step={1} unit="°" show={(v) => String(Math.round(v))} reset={0} onLive={(v) => set({ rotation: v })} {...diamond("rotation")} />
              <Slider label="Opacity" value={valueOf("opacity")} min={0} max={1} step={0.01} show={(v) => `${Math.round(v * 100)}%`} reset={1} onLive={(v) => set({ opacity: v })} {...diamond("opacity")} />
              {shown === "video" && (
                <div className="btnrow">
                  <button className="pbtn" onClick={() => exec("clip.fit", { clips: ids })} title="Show the whole picture inside the frame"><Icon name="fit" size={14} /> Fit</button>
                  <button className="pbtn" onClick={() => exec("clip.fill", { clips: ids })} title="Fill the frame, cropping the edges"><Icon name="full" size={14} /> Fill</button>
                  <button className="pbtn" onClick={() => exec("effect.add", { clips: ids, kind: "flip_horizontal" })} title="Mirror left and right"><Icon name="flip" size={14} /> Flip</button>
                  <button className="pbtn" onClick={() => exec("effect.add", { clips: ids, kind: "crop" })} title="Crop the edges (settings under Effects)"><Icon name="crop" size={14} /> Crop</button>
                </div>
              )}
              {shown === "video" && picture?.media != null && (
                <div className="btnrow">
                  <button className="pbtn" disabled={working} onClick={() => startJob({ slot: "cutout", label: "Removing the background", go: cutOut })} title="Keep the subject and make the rest transparent"><Icon name="mask" size={14} /> Remove background</button>
                </div>
              )}
            </div>
            {shown === "video" && (
              <div className="sec">
                <h4>Fade</h4>
                <Slider label="Fade in" value={sec(c.fadeIn)} min={0} max={Math.min(5, sec(c.dur))} step={0.1} unit=" s" reset={0} onLive={(v) => set({ fadeIn: v })} />
                <Slider label="Fade out" value={sec(c.fadeOut)} min={0} max={Math.min(5, sec(c.dur))} step={0.1} unit=" s" reset={0} onLive={(v) => set({ fadeOut: v })} />
              </div>
            )}
          </>
        )}
        {shown === "audio" && (
          <>
            <div className="sec">
              <h4>Volume</h4>
              <Slider label="Volume" value={valueOf("volume")} min={-40} max={12} step={0.5} unit=" dB" show={(v) => (v > 0 ? "+" : "") + v.toFixed(1)} reset={0} onLive={(v) => set({ volume: v })} {...diamond("volume")} />
              <Slider label="Fade in" value={sec(c.fadeIn)} min={0} max={Math.min(5, sec(c.dur))} step={0.1} unit=" s" reset={0} onLive={(v) => set({ fadeIn: v })} />
              <Slider label="Fade out" value={sec(c.fadeOut)} min={0} max={Math.min(5, sec(c.dur))} step={0.1} unit=" s" reset={0} onLive={(v) => set({ fadeOut: v })} />
            </div>
            {sound?.media != null && (
              <div className="btnrow">
                <button className="pbtn" disabled={working} onClick={() => startJob({ slot: "stems", label: "Splitting the sound", go: split })} title="Put the voice and the music on separate tracks"><Icon name="wave" size={14} /> Split voice and music</button>
              </div>
            )}
            {!seeing && <SoundTypeBox clip={c} ids={ids} exec={exec} />}
          </>
        )}
        {shown === "speed" && (
          <div className="sec">
            <h4>Speed</h4>
            <div className="seg2">
              {[0.25, 0.5, 1, 1.5, 2, 4].map((s) => (
                <button key={s} className={Math.abs(c.speed - s) < 1e-6 ? "on" : ""} onClick={() => exec("clip.speed", { clips: ids, speed: s })}>{s}×</button>
              ))}
            </div>
            <Slider label="Custom" value={c.speed} min={0.1} max={10} step={0.05} show={(v) => `${v.toFixed(2)}×`} reset={1} onLive={(v) => exec("clip.speed", { clips: ids, speed: v })} />
            <div className="btnrow">
              <button className="pbtn" onClick={() => exec("clip.frame-hold", { clips: ids })} title="Freeze the picture for the whole clip"><Icon name="freeze" size={14} /> Hold whole clip</button>
            </div>
          </div>
        )}
        {shown === "colour" && <ColourBox clip={c} view={view} exec={exec} playhead={props.playhead} />}
        {shown === "effects" && (
          <div className="sec">
            <h4>Effects on this clip</h4>
            {c.effects.length === 0 && <div className="dim small">None</div>}
            {c.effects.map((e, n) => (
              <EffectCard key={e.id} clip={c} e={e} index={n} count={c.effects.length} def={catalog.find((d) => d.kind === e.kind)} exec={exec} src={src} />
            ))}
            <select value="" onChange={(ev) => ev.target.value && exec("effect.add", { clips: ids, kind: ev.target.value })}>
              <option value="">+ Add an effect…</option>
              {groups.map((g) => (
                <optgroup key={g} label={g}>
                  {fxList.filter((d) => d.group === g).map((d) => <option key={d.kind} value={d.kind}>{d.title}</option>)}
                </optgroup>
              ))}
            </select>
          </div>
        )}
        {shown === "transition" && <TransitionBox clip={c} audio={first.kind === "audio"} cat={tcat} exec={exec} />}
        {shown === "mask" && <MaskBox clip={c} view={view} exec={exec} />}
        {/* The deeper tools for this kind of clip, beyond the simple controls above. */}
        {shown === "video" && <MoreTools groups={["Clips"]} title="More clip tools" />}
        {shown === "text" && <MoreTools groups={["Clips", "Graphics"]} title="More text tools" />}
        {shown === "graphic" && <MoreTools groups={["Graphics"]} title="More graphic tools" />}
        {shown === "multicam" && <MoreTools groups={["Multicam"]} title="More multicam tools" />}
        {shown === "audio" && <MoreTools groups={["Sound types", "Mixer", "Speech"]} title="More sound tools" />}
        {shown === "speed" && <MoreTools groups={["Clips"]} match={/speed|time|reverse|freeze|hold|remap|interpol|stretch|frame/i} title="More speed and time tools" />}
        {shown === "colour" && <MoreTools groups={["Colour"]} title="More colour tools" />}
        {shown === "effects" && <MoreTools groups={["Effects", "Keys"]} title="More effect and keyframe tools" />}
        {shown === "transition" && <MoreTools groups={["Transitions"]} title="More transition tools" />}
        {shown === "mask" && <MoreTools groups={["Masks"]} title="More mask tools" />}
      </div>
      <div className="insp-foot">
        <button className="pbtn" onClick={() => exec("clip.duplicate")}><Icon name="copy" size={14} /> Duplicate</button>
        <button className="pbtn" onClick={() => set({ enabled: !c.enabled })}><Icon name={c.enabled ? "eyeoff" : "eye"} size={14} /> {c.enabled ? "Disable" : "Enable"}</button>
        {c.link != null ? <button className="pbtn" onClick={() => exec("clip.unlink")}><Icon name="link" size={14} /> Unlink</button> : picked.length > 1 && <button className="pbtn" onClick={() => exec("clip.link")}><Icon name="link" size={14} /> Link</button>}
        <button className="pbtn danger" onClick={() => exec("clip.delete")}><Icon name="trash" size={14} /> Delete</button>
      </div>
    </div>
  );
}

/** Nothing selected: the project's canvas, frame rate and what is in it. */
function ProjectBox(props: { view: View; exec: Exec }) {
  const { view, exec } = props;
  const seq = view.project.seq;
  const fps = seq.fps.num / seq.fps.den;
  const ratios: [string, number, number][] = [["16:9", 1920, 1080], ["9:16", 1080, 1920], ["1:1", 1080, 1080], ["4:5", 1080, 1350], ["4:3", 1440, 1080], ["21:9", 2560, 1080]];
  const clips = seq.tracks.reduce((n, t) => n + t.clips.length, 0);
  return (
    <div className="inspector">
      <div className="insp-head"><span className="kindtag project">Project</span><span className="insp-title">{view.project.name || "Untitled"}</span></div>
      <div className="side-body">
        <div className="sec">
          <h4>Canvas</h4>
          <div className="ratios">
            {ratios.map(([label, w, h]) => (
              <button key={label} className={"ratio" + (seq.width === w && seq.height === h ? " on" : "")} onClick={() => exec("project.settings", { width: w, height: h })} title={`${w} × ${h}`}>
                <i style={{ aspectRatio: `${w} / ${h}` }} />
                <span>{label}</span>
              </button>
            ))}
          </div>
          <div className="field inline"><label>Resolution</label><span className="val">{seq.width} × {seq.height}</span></div>
          <div className="field inline">
            <label>Frame rate</label>
            <select value={[23.976, 24, 25, 29.97, 30, 50, 59.94, 60].find((f) => Math.abs(f - fps) < 0.01) ?? fps} onChange={(e) => exec("project.settings", { fps: Number(e.target.value) })}>
              {[23.976, 24, 25, 29.97, 30, 50, 59.94, 60].map((f) => <option key={f} value={f}>{f} fps</option>)}
            </select>
          </div>
        </div>
        <div className="sec">
          <h4>Contents</h4>
          <div className="field inline"><label>Length</label><span className="val">{sec(view.duration).toFixed(1)} s</span></div>
          <div className="field inline"><label>Clips</label><span className="val">{clips}</span></div>
          <div className="field inline"><label>Files in the library</label><span className="val">{view.project.media.length}</span></div>
          <div className="field inline"><label>Tracks</label><span className="val">{seq.tracks.length}</span></div>
        </div>
        <div className="dim small" style={{ padding: "0 2px" }}>No clip selected</div>
      </div>
    </div>
  );
}

function EffectCard(props: { clip: Clip; e: Effect; index: number; count: number; def?: EffectDef; exec: Exec; src: number }) {
  const { clip, e, def, exec } = props;
  const [open, setOpen] = useState(true);
  const [busy, setBusy] = useState(false);
  const base = { clip: clip.id, effect: e.id };
  return (
    <div className="fxcard">
      <div className="fxhead">
        <button className="mini" onClick={() => setOpen(!open)} title="Show or hide settings">{open ? "▾" : "▸"}</button>
        <b style={{ flex: 1, opacity: e.enabled ? 1 : 0.45 }}>{def?.title ?? e.kind}</b>
        <button className={"mini" + (e.enabled ? " on" : "")} onClick={() => exec("effect.toggle", base)} title={e.enabled ? "Switch off" : "Switch on"}><Icon name={e.enabled ? "eye" : "eyeoff"} size={15} /></button>
        <button className="mini" disabled={props.index === 0} onClick={() => exec("effect.move", { ...base, by: -1 })} title="Do this earlier">↑</button>
        <button className="mini" disabled={props.index === props.count - 1} onClick={() => exec("effect.move", { ...base, by: 1 })} title="Do this later">↓</button>
        <button className="mini" onClick={() => exec("effect.reset", base)} title="Reset settings"><Icon name="undo" size={14} /></button>
        <button className="mini" onClick={() => exec("effect.remove", base)} title="Remove effect"><Icon name="x" size={14} /></button>
      </div>
      {open && (e.kind === "steady_shot" || e.kind === "follow_action") && (
        <div className="fxwatch">
          <button className="chip" disabled={busy} onClick={async () => { setBusy(true); try { await exec("effect.analyze", base); } finally { setBusy(false); } }}>
            {busy ? "Watching the clip…" : e.track ? "Analyse again" : "Analyse the clip"}
          </button>
          <span style={{ opacity: 0.7, fontSize: 12 }}>{e.track ? `Watched: ${Math.floor(e.track.values.length / 2)} samples` : "Not analysed yet."}</span>
        </div>
      )}
      {open && (e.kind === "plain_text" || e.kind === "metadata_burn_in") && (
        <label className="fxtext">
          {e.kind === "plain_text" ? "Words" : "Label before the reading"}
          <input type="text" key={e.id + ":" + (e.text ?? "")} defaultValue={e.text ?? ""} placeholder={e.kind === "plain_text" ? "Type the words to show" : "For example: Take "}
            onBlur={(ev) => ev.target.value !== (e.text ?? "") && exec("effect.set-text", { ...base, text: ev.target.value })}
            onKeyDown={(ev) => { if (ev.key === "Enter") (ev.target as HTMLInputElement).blur(); }} />
        </label>
      )}
      {open && def?.params.map((p) => {
        const prop = `fx.${e.id}.${p.name}`;
        const keys = e.keys[p.name];
        const v = glide(keys, props.src, e.params[p.name] ?? p.default);
        const toggle = p.max - p.min === 1 && p.min === 0 && Number.isInteger(p.default);
        if (toggle) {
          return (
            <label key={p.name} style={{ display: "flex", gap: 8, alignItems: "center" }}>
              <input type="checkbox" checked={v > 0.5} onChange={(ev) => exec("effect.set", { ...base, param: p.name, value: ev.target.checked ? 1 : 0 })} /> {p.title}
            </label>
          );
        }
        const step = (p.max - p.min) > 50 ? 1 : (p.max - p.min) > 5 ? 0.1 : 0.01;
        return (
          <Slider key={p.name} label={p.title} value={v} min={p.min} max={p.max} step={step} reset={p.default}
            onLive={(x) => exec("effect.set", { ...base, param: p.name, value: x })}
            keyed={(keys?.length ?? 0) > 0} onKey={def?.audio ? undefined : () => exec("key.animate", { clip: clip.id, prop })} />
        );
      })}
    </div>
  );
}

function TransitionBox(props: { clip: Clip; audio: boolean; cat: TransitionDef[]; exec: Exec }) {
  const { clip, exec } = props;
  const list = props.cat.filter((d) => d.audio === props.audio);
  const groups = Array.from(new Set(list.map((d) => d.group)));
  const t = clip.transition;
  const def = t ? props.cat.find((d) => d.kind === t.kind) : undefined;
  return (
    <div className="sec">
      <h4>{props.audio ? "Crossfade into this clip" : "Transition into this clip"}</h4>
      <select value={t?.kind ?? ""} onChange={(e) => (e.target.value ? exec("transition.add", { clips: [clip.id], kind: e.target.value, duration: t ? sec(t.dur) : 1 }) : exec("transition.remove", { clips: [clip.id] }))}>
        <option value="">None</option>
        {groups.map((g) => (
          <optgroup key={g} label={g}>{list.filter((d) => d.group === g).map((d) => <option key={d.kind} value={d.kind}>{d.title}</option>)}</optgroup>
        ))}
      </select>
      {t && (
        <>
          <Slider label="Length" value={sec(t.dur)} min={0.1} max={Math.max(0.2, Math.min(5, sec(clip.dur) * 2))} step={0.1} unit=" s" onLive={(v) => exec("transition.set", { clip: clip.id, duration: v })} />
          {def?.params.map((p) => (
            <Slider key={p.name} label={p.title} value={t.params[p.name] ?? p.default} min={p.min} max={p.max} step={p.max - p.min > 50 ? 1 : p.max - p.min > 5 ? 0.1 : 0.01} reset={p.default}
              onLive={(v) => exec("transition.set", { clip: clip.id, param: p.name, value: v })} />
          ))}
        </>
      )}
    </div>
  );
}

type SoundTypeInfo = { type: string | null; values: Record<string, number> | null; settings: { key: string; label: string; min: number; max: number; default: number }[] | null; presets: { name: string; type: string }[] };

function SoundTypeBox(props: { clip: Clip; ids: number[]; exec: Exec }) {
  const { clip, exec } = props;
  const [info, setInfo] = useState<SoundTypeInfo | null>(null);
  useEffect(() => {
    let live = true;
    api.run("sound-role.inspect", { clip: clip.id }).then((r) => live && setInfo(r.result)).catch(() => {});
    return () => { live = false; };
  }, [clip.id, clip.soundType, JSON.stringify(clip.soundSettings)]);
  const types: [string, string][] = [["dialogue", "Speech"], ["music", "Music"], ["sfx", "Effects"], ["ambience", "Ambience"]];
  return (
    <div className="sec">
      <h4>Sound type</h4>
      <div className="chips">
        {types.map(([k, label]) => (
          <button key={k} className="chip" style={clip.soundType === k ? { borderColor: "var(--accent)", color: "var(--accent)" } : undefined}
            onClick={() => exec(clip.soundType === k ? "sound-role.clear-type" : "sound-role.set-type", { clips: props.ids, type: k })}>{label}</button>
        ))}
      </div>
      {clip.soundType && info?.settings?.filter((x) => x.key !== "duck_fade").map((x) => (
        <Slider key={x.key} label={x.label} value={clip.soundSettings[x.key] ?? x.default} min={x.min} max={x.max} step={x.max - x.min > 50 ? 1 : 0.1} reset={x.default}
          onLive={(v) => exec("sound-role.set", { clip: clip.id, key: x.key, value: v })} />
      ))}
      {clip.soundType && (
        <div className="chips">
          <button className="chip" onClick={() => exec("sound-role.auto-match", { clips: props.ids })}>Match loudness</button>
          {clip.soundType === "music" && <button className="chip" onClick={() => exec("sound-role.generate-ducking", { clips: props.ids })}>Lower under speech</button>}
          <button className="chip" onClick={() => exec("audio.loudness", { clip: clip.id }).then((m) => m && alert(`Loudness: ${m.lufs.toFixed(1)} LUFS\nHighest peak: ${m.peak.toFixed(1)} dB`))}>Measure</button>
        </div>
      )}
      {(info?.presets.length ?? 0) > 0 && (
        <select value="" onChange={(e) => e.target.value && exec("sound-role.apply-preset", { clips: props.ids, preset: e.target.value })}>
          <option value="">Use a preset…</option>
          {info!.presets.map((p) => <option key={p.name} value={p.name}>{p.name} ({p.type})</option>)}
        </select>
      )}
    </div>
  );
}
