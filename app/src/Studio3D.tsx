import React, { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { save } from "@tauri-apps/plugin-dialog";
import { Icon } from "./icons";
import Viewport3D, { Live } from "./Viewport3D";

/** 3D Studio, for people who do not write code: describe a scene and Lara's AI builds it with Lara's 3D engine; the
 *  live three.js view shows it at once, where the person frames the camera and sets camera keys; then it goes to the
 *  timeline as a picture or a video, or becomes the motion of an AI video. The scene is the 3D session the AI works
 *  in, so what the AI builds appears here and camera keys set here are what the AI goes on from. */

const EXAMPLES: [string, string][] = [
  ["Person, set change (one take)", `# A person at a desk; at 3 s the office flies apart and a train carriage forms around them.
wall = material("wall", color="#d9d9d9", roughness=0.9)
dark = material("dark", color="#1b1c20", roughness=0.6)
wood = material("wood", color="#6b3f22", roughness=0.6)
seat = material("seat", color="#1f5a3a", roughness=0.8)
lamp = material("lamp", color="#ffd9a0", emissive="#ffb060", emissive_strength=3)
desk = block(1.4, 0.7, 0.04, place=(0, -0.55, 0.74)).plus(block(0.04, 0.66, 0.74, place=(-0.66, -0.55, 0.37))).plus(block(0.04, 0.66, 0.74, place=(0.66, -0.55, 0.37))).material(wall)
monitor = block(0.6, 0.03, 0.36, place=(0, -0.8, 1.04)).plus(block(0.05, 0.05, 0.2, place=(0, -0.78, 0.84))).material(dark)
chair = block(0.48, 0.48, 0.06, place=(0, 0.05, 0.44)).plus(block(0.48, 0.06, 0.62, place=(0, 0.3, 0.8))).plus(cylinder(0.03, 0.42, place=(0, 0.05, 0.2))).material(dark)
me = figure(pose="type", top="#7a1424", bottom=dark, skin="#c99a78", hair=dark, place=(0, 0.02, 0))
office_back = block(5, 0.1, 2.7, place=(0, -1.6, 0), base_z=0).material(wall).group("office")
office_left = block(0.1, 4, 2.7, place=(-2.5, 0.4, 0), base_z=0).material(wall).group("office")
office_floor = block(5, 4, 0.04, place=(0, 0.4, -0.02)).material(wall).group("office")
train_floor = block(2.6, 9, 0.05, place=(0, 0.5, -0.03)).material(wood).group("train")
train_walls = block(0.16, 9, 2.4, place=(-1.3, 0.5, 0), base_z=0).mirror(x).material(wood).group("train")
train_roof = block(2.6, 9, 0.08, place=(0, 0.5, 2.4)).material(wood).group("train")
train_seats = block(0.5, 1.2, 0.45, base_z=0, place=(-1.0, 0.5, 0)).mirror(x).repeat(3, (0, 2.6, 0)).shift(0, -2.6, 0).material(seat).group("train")
train_lamps = ball(0.06, place=[(0, y, 2.3) for y in [-3, -1.5, 0, 1.5, 3, 4.5]]).material(lamp).group("train")
duration(8)
animate("me", t=0, pose="type")
animate("me", t=2.5, pose="type")
animate("me", t=3.5, pose="relax")
scatter("office", t=3, duration=1.4, mode="out")
scatter("train", t=3.6, duration=1.6, mode="in")
camera(position=(1.7, 2.2, 1.7), target=(0, -0.3, 0.9), fov=70, fisheye=0.55)
animate("camera", t=0, position=(1.7, 2.2, 1.7), target=(0, -0.3, 0.9))
animate("camera", t=8, position=(-0.9, 2.6, 1.3), target=(0, -0.2, 1.0), ease="inout")
world(background="dark", floor="none")
lights("soft")`],
  ["Coffee mug", `# A mug on a wooden table
clay = material("clay", color="#d9653b", roughness=0.4)
mug = cylinder(0.35, 0.8, base_z=0).hollow(0.04).plus(arc_rod(center=(0.38, 0, 0.4), rx=0.18, rz=0.22, r=0.045)).material(clay)
table = block(2.4, 1.6, 0.06, base_z=-0.06, round=0.02).color("#8a6448")
camera(azimuth=-30, elevation=28)`],
  ["Product on a pedestal", `marble = material("marble", color="#f1efea", roughness=0.35)
pedestal = cylinder(0.9, 0.3, base_z=0, round=0.04).material(marble)
bottle = lathe([(0, 0), (0.3, 0), (0.32, 0.05), (0.32, 0.8), (0.18, 1.0), (0.1, 1.05), (0.1, 1.25), (0, 1.25)]).rest_on(pedestal).material("glass", color="#2f8f74", roughness=0.15)
cap = cylinder(0.12, 0.18).rest_on(bottle).material("gold", color="gold", metallic=1, roughness=0.25)
camera(azimuth=-25, elevation=15)
world(background="dark")`],
  ["3D title", `title = letters("LARA", height=0.6, depth=0.15).shift(0, 0, 0.45).material("gold", color="#f2c12e", metallic=1, roughness=0.35)
base = block(3.2, 1.2, 0.1, base_z=0, round=0.03).color("#2a2d35")
world(background=("#2a2d35", "#14161b"), floor="#5a5f6b")
camera(azimuth=-20, elevation=12)
duration(4)
animate("title", t=0, rotate=(0, 0, -25))
animate("title", t=4, rotate=(0, 0, 25))`],
  ["Machined flange", `steel = material("steel", color=(0.55, 0.68, 0.85), metallic=0.9, roughness=0.25)
n = 6
flange = block(4, 2.6, 0.4, base_z=0)
  .soften(vertical, 0.2, facets=4)
  .minus(cylinder(0.55, 1))
  .minus(cylinder(0.18, 1), place=[(1.4 * cos(2 * pi * i / n), 0.85 * sin(2 * pi * i / n), 0) for i in range(n)])
  .material(steel)
boss = hollow_cylinder(0.75, 0.55, 0.5).rest_on(flange).material(steel)
gear1 = gear(18, m=0.08, h=0.15, bore=0.2).shift(-2.9, -0.6, 0.075).material("brass", color="#c9a24a", metallic=1, roughness=0.3)`],
  ["Little house", `walls = block(2, 1.6, 1.2, base_z=0).color("#eee8dc")
roof = raise_outline([(-1.2, 0), (1.2, 0), (0, 0.8)], -0.95, 0.95).turn(90, 0, 0).shift(0, 0, 1.2).color("#a5402f")
door = block(0.4, 0.1, 0.75, base_z=0).shift(0, -0.8, 0).color("#5b3a1e")
windows = block(0.35, 0.1, 0.35).shift(-0.55, -0.8, 0.75).mirror(x).color("#9fd3f0")
trees = cone(0.35, 0, 1.2, base_z=0.25).plus(cylinder(0.08, 0.3, base_z=0)).shift(2.2, 0.6, 0).mirror(x).color("#3f8f4a")
ground = block(7, 5, 0.05, base_z=-0.05).color("#6aa84f")`],
  ["Workshop parts", `steel = material("steel", color=(0.62, 0.64, 0.68), metallic=1, roughness=0.28)
brass = material("brass", color="#c9a24a", metallic=1, roughness=0.3)
base = block(4, 2, 0.15, base_z=0).soften(all, 0.03, facets=3).material("slate", color="#3b4048", roughness=0.6)
bolt = screw(0.12, 0.16, 0.08, 8, place=(-1.2, 0, 0.47)).plus(cylinder(0.26, 0.15, facets=6, place=(-1.2, 0, 0.87))).soften(top_edge, 0.02, facets=2).material(steel)
cog = gear(14, module=0.07, h=0.15, bore=0.15, place=(0, 0, 0)).rest_on(base).soften(outer_edge, 0.01).material(brass)
vase = blend_outlines([(0, [(0.3 * cos(2 * pi * k / 24), 0.3 * sin(2 * pi * k / 24)) for k in range(24)]), (0.5, [(0.42 * cos(2 * pi * k / 24), 0.42 * sin(2 * pi * k / 24)) for k in range(24)]), (1.0, [(0.15 * cos(2 * pi * k / 24), 0.15 * sin(2 * pi * k / 24)) for k in range(24)])], place=(1.3, 0.2, 0.15)).material("clay", color="#d9825b", roughness=0.7)
bar = block(0.2, 0.2, 1.1, base_z=0.15, place=(0.6, -0.6, 0)).soften(all, 0.02, facets=3).warp("twist", angle=120).material(steel)
camera(azimuth=-28, elevation=24, fov=30)`],
  ["Printable bracket (mm)", `units("mm")
_plate = block(60, 40, 5, base_z=0).soften(vertical, 4, facets=4).minus(cylinder(2.6, 20), place=[(-22, -12, 0), (22, -12, 0)])
_wall = block(60, 5, 35, base_z=0, place=(0, 17.5, 0)).soften(top_edge, 1, facets=2)
bracket = _plate.plus(_wall).soften(seam, 3).minus(cylinder(3.2, 20, axis=y), place=[(-15, 17.5, 22), (15, 17.5, 22)]).material("PLA", color="#e8e8ea", roughness=0.45)
camera(azimuth=-35, elevation=28)`],
];

const tool = (name: string, args: Record<string, unknown>) => invoke<any>("panel_tool", { name, args });
const load = (k: string, d: string) => { try { return localStorage.getItem(k) ?? d; } catch { return d; } };
const keep = (k: string, v: string) => { try { localStorage.setItem(k, v); } catch { /* private window */ } };
const IDEAS = ["A person at a desk; the office flies apart and a train carriage forms around them", "A perfume bottle turning on a marble pedestal", "Our logo in gold letters, the camera sweeping past", "A small house on a hill at sunset"];

export default function Studio3D({ playhead, say, onClose }: { playhead: number; say: (t: string, bad?: boolean) => void; onClose: () => void }) {
  const [code, setCode] = useState("");
  const [live, setLive] = useState<Live | null>(null);
  const [liveBusy, setLiveBusy] = useState(false);
  const [time, setTime] = useState(0);
  const [aspect, setAspectState] = useState(() => load("lara-3d-aspect", "16:9"));
  const setAspect = (a: string) => { setAspectState(a); keep("lara-3d-aspect", a); };
  const [error, setError] = useState("");
  const [busy, setBusy] = useState("");
  const [seconds, setSeconds] = useState(6);
  const [aiPrompt, setAiPrompt] = useState("");
  const [ask, setAsk] = useState("");
  const [waiting, setWaiting] = useState(false);
  const shown = useRef("");

  const show = async (src: string) => {
    shown.current = src; setCode(src);
    if (!src.trim()) { setLive(null); return; }
    setLiveBusy(true); setError("");
    try { setLive(await invoke<Live>("studio3d_live", { code: src })); } catch (e) { setError(String(e)); }
    setLiveBusy(false);
  };
  // The scene is the AI's 3D session: show it now, and again whenever the AI changes it.
  useEffect(() => {
    let on = true;
    const look = async () => {
      const s = await invoke<{ script: string }>("studio3d_session").catch(() => null);
      if (on && s && s.script !== shown.current) { setWaiting(false); show(s.script); }
    };
    look();
    const t = setInterval(look, 1500);
    return () => { on = false; clearInterval(t); };
  }, []);

  const useScene = async (src: string) => {
    try { await invoke("studio3d_set", { code: src }); await show(src); } catch (e) { say(String(e), true); }
  };
  const keyCamera = (pos: number[], target: number[], t: number) => {
    const f = (v: number[]) => `(${v.join(", ")})`;
    useScene(code.replace(/\s*$/, "") + `\nanimate("camera", t=${t}, position=${f(pos)}, target=${f(target)})\n`);
    say(`Camera key at ${t} s.`);
  };
  const askLara = (text = ask) => {
    if (!text.trim()) return;
    const msg = code.trim()
      ? `In the 3D Studio, change the scene: ${text.trim()}`
      : `In the 3D Studio, build this scene: ${text.trim()}`;
    window.dispatchEvent(new CustomEvent("lara-ask", { detail: { text: msg, files: [] } }));
    setAsk(""); setWaiting(true);
  };
  const run = async (label: string, f: () => Promise<string>) => {
    setBusy(label);
    try { say(await f()); } catch (e) { say(String(e), true); }
    setBusy("");
  };
  const exportFile = () => run("export", async () => {
    const p = await save({ defaultPath: "model.glb", filters: [{ name: "3D model", extensions: ["glb", "obj", "stl", "3mf", "step", "blend"] }, { name: "Picture", extensions: ["png"] }] });
    if (!p) return "Not saved.";
    await invoke("studio3d_export", { code, path: p });
    return `Saved ${p.split(/[\\/]/).pop()}.`;
  });
  const pictureToTimeline = () => run("picture", async () => {
    await tool("model3d_picture", { code, view: "camera", quality: "final", add: true, at: playhead, time });
    return "Picture added to the timeline.";
  });
  const videoToTimeline = () => run("video", async () => {
    await tool("model3d_video", { code, seconds: live && live.duration > 0 ? live.duration : seconds, at: playhead });
    return "Video added to the timeline.";
  });
  const aiFromAnimation = () => run("ai", async () => {
    if (!window.confirm("Generate an AI video from this animation? Estimated cost: $0.10 to $3.")) return "Not made.";
    const ratio = ({ "16:9": 16 / 9, "9:16": 9 / 16, "1:1": 1, "4:5": 4 / 5, "21:9": 21 / 9 } as Record<string, number>)[aspect] ?? 16 / 9;
    const even = (n: number) => Math.round(n / 2) * 2;
    const [w, h] = ratio >= 1 ? [832, even(832 / ratio)] : [even(832 * ratio), 832];
    const v = await tool("model3d_video", { code, quality: "draft", width: w, height: h, fps: 24 });
    const ref = v?.video ?? v?.result?.video;
    if (!ref) throw new Error("The 3D video did not render.");
    const r = await tool("generate_video", { prompt: aiPrompt, reference_video: ref, at: playhead });
    return `AI video added to the timeline${r?.cost != null ? ` ($${Number(r.cost).toFixed(3)})` : ""}.`;
  });

  const empty = !code.trim();
  const animated = !!live && live.duration > 0;
  return (
    <div className="studio3d">
      <div className="s3-head">
        <Icon name="cube" size={16} /><b>3D Studio</b>
        <span className="s3-flow dim small"><b>1</b> Describe <span>›</span> <b>2</b> Frame the camera <span>›</span> <b>3</b> Send to the timeline</span>
        <span className="spacer" />
        {!empty && <button className="btn" disabled={!!busy} onClick={exportFile}>{busy === "export" ? "Saving…" : "Export 3D file"}</button>}
        <button className="btn" onClick={onClose}>Back to Edit</button>
      </div>
      <div className="s3-body">
        <div className="s3-side">
          <label className="plabel">{empty ? "Describe the scene" : "Change the scene"}</label>
          <textarea rows={4} value={ask} placeholder={empty ? "A person typing at a desk at night; the camera slowly pushes in…" : "Make the desk wooden, add a lamp, slow the camera…"}
            onChange={(e) => setAsk(e.target.value)} onKeyDown={(e) => { if (e.key === "Enter" && !e.shiftKey) { e.preventDefault(); askLara(); } }} />
          <button className="btn accent" disabled={!ask.trim()} onClick={() => askLara()}><Icon name="ai" size={13} /> {empty ? "Build it" : "Change it"}</button>
          {waiting && <div className="dim small">Lara is building it in the chat. The view updates when it is done.</div>}
          {empty && (
            <div className="s3-ideas">
              <label className="plabel">Or start from</label>
              {IDEAS.map((i) => <button key={i} className="chip" onClick={() => askLara(i)}>{i}</button>)}
              {EXAMPLES.slice(0, 4).map(([n, src]) => <button key={n} className="chip ghost" onClick={() => useScene(src)}>Ready-made: {n}</button>)}
            </div>
          )}
          {!empty && (
            <div className="s3-send">
              <label className="plabel">Send to the timeline</label>
              <button className="btn" disabled={!!busy || !!error} onClick={pictureToTimeline}><Icon name="image" size={13} /> {busy === "picture" ? "Adding…" : "Picture (this frame)"}</button>
              <span className="row tight">
                <button className="btn" disabled={!!busy || !!error} onClick={videoToTimeline}><Icon name="film" size={13} /> {busy === "video" ? "Rendering…" : "Video"}</button>
                {!animated && <select value={seconds} onChange={(e) => setSeconds(Number(e.target.value))} title="Length">{[4, 6, 8, 12].map((s) => <option key={s} value={s}>{s} s</option>)}</select>}
              </span>
              <label className="plabel">AI video from this animation</label>
              <textarea rows={2} value={aiPrompt} placeholder="The final look: film, lighting, style" onChange={(e) => setAiPrompt(e.target.value)} />
              <button className="btn accent" disabled={!!busy || !!error || !aiPrompt.trim()} onClick={aiFromAnimation}><Icon name="ai" size={13} /> {busy === "ai" ? "Making it…" : "Make the AI video"}</button>
            </div>
          )}
        </div>
        <div className="s3-view">
          {empty
            ? <div className="s3-empty dim">The scene appears here. Drag to look around; set camera keys under the view.</div>
            : <Viewport3D live={live} busy={liveBusy} time={time} setTime={setTime} aspect={aspect} setAspect={setAspect} onKeyCamera={keyCamera} onPick={() => {}} />}
          {error && <pre className="s3-report bad">{error}</pre>}
        </div>
      </div>
    </div>
  );
}
