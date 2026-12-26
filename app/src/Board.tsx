import React, { useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { Icon } from "./icons";

/** The AI video storyboard, beside the chat: one card per shot with its keyframe picture (from the picture model),
 * what is seen, the camera, its length and its spoken line. The person edits, makes new pictures, reorders, and
 * approves; only then does the video model make each shot from its picture, and the clips go onto the timeline. */

type Shot = { id: string; what: string; camera: string; seconds: number; voice: string; picture: string | null; video: string | null; status: string; error: string; picture_cost?: number | null; video_cost?: number | null };
type BoardT = { id: string; title: string; shape: string; look: string; state: string; shots: Shot[] };

const toast = (text: string, bad = false) => window.dispatchEvent(new CustomEvent("lara-toast", { detail: { text, bad } }));
const urls = new Map<string, string>();
function fileUrl(id: string, path: string, type: string): Promise<string> {
  const known = urls.get(path);
  if (known) return Promise.resolve(known);
  return invoke<ArrayBuffer>("board_file", { id, path }).then((b) => { const u = URL.createObjectURL(new Blob([b], { type })); urls.set(path, u); return u; });
}

export default function Board(props: { id: string; onClose: () => void }) {
  const [board, setBoard] = useState<BoardT | null>(null);
  const [est, setEst] = useState<{ cost: number | null; settings: string; shots: number } | null>(null);
  const [estErr, setEstErr] = useState("");
  const [pics, setPics] = useState<Record<string, string>>({});
  const [vids, setVids] = useState<Record<string, string>>({});
  const [confirm, setConfirm] = useState(false);

  useEffect(() => {
    invoke<BoardT>("board_get", { id: props.id }).then(setBoard).catch((e) => toast(String(e), true));
    const offs = [
      listen<BoardT>("board-changed", ({ payload }) => { if (payload.id === props.id) setBoard(payload); }),
      listen<any>("lara-board-done", ({ payload }) => { if (payload.id === props.id) toast(`${payload.placed} shot${payload.placed === 1 ? "" : "s"} put on the timeline${payload.failed ? `; ${payload.failed} failed (try them again)` : ""}.`, !!payload.failed); }),
      listen<any>("lara-board-error", ({ payload }) => { if (payload.id === props.id) toast(payload.error, true); }),
    ];
    return () => { offs.forEach((p) => p.then((f) => f())); };
  }, [props.id]);

  // The agent draws pictures in its own work, without telling the panel: while anything is being drawn or filmed,
  // or the chat opens the same board again, read it again.
  useEffect(() => {
    const again = (e: Event) => { if ((e as CustomEvent).detail?.id === props.id) invoke<BoardT>("board_get", { id: props.id }).then(setBoard).catch(() => {}); };
    window.addEventListener("lara-board", again);
    return () => window.removeEventListener("lara-board", again);
  }, [props.id]);
  const working = !!board && (board.state === "pictures" || board.state === "rendering" || board.shots.some((s) => s.status === "drawing" || s.status === "filming"));
  useEffect(() => {
    if (!working) return;
    const t = setInterval(() => invoke<BoardT>("board_get", { id: props.id }).then(setBoard).catch(() => {}), 2000);
    return () => clearInterval(t);
  }, [working, props.id]);

  // Pictures and finished videos, read once each.
  useEffect(() => {
    if (!board) return;
    for (const s of board.shots) {
      if (s.picture && !pics[s.picture]) fileUrl(board.id, s.picture, s.picture.endsWith(".jpg") ? "image/jpeg" : s.picture.endsWith(".webp") ? "image/webp" : "image/png").then((u) => setPics((p) => ({ ...p, [s.picture!]: u }))).catch(() => {});
      if (s.video && !vids[s.video]) fileUrl(board.id, s.video, "video/mp4").then((u) => setVids((v) => ({ ...v, [s.video!]: u }))).catch(() => {});
    }
  }, [board]);

  // The price of making every shot, again whenever the lengths or the number of shots change.
  const sig = board ? board.shape + board.shots.map((s) => s.seconds).join(",") : "";
  useEffect(() => {
    if (!board) return;
    let live = true;
    invoke<any>("board_estimate", { id: board.id }).then((e) => { if (live) { setEst(e); setEstErr(""); } }).catch((e) => live && setEstErr(String(e)));
    return () => { live = false; };
  }, [sig]);

  const save = (patch: Partial<BoardT>) => board && invoke<BoardT>("board_update", { id: board.id, patch }).then(setBoard).catch((e) => toast(String(e), true));
  const saveShots = (shots: Shot[]) => save({ shots: shots.map(({ id, what, camera, seconds, voice }) => ({ id, what, camera, seconds, voice })) as any });
  const setShot = (i: number, p: Partial<Shot>) => { if (!board) return; const shots = board.shots.map((s, k) => (k === i ? { ...s, ...p } : s)); setBoard({ ...board, shots }); return shots; };

  if (!board) return <div className="board-panel"><div className="empty">Opening the storyboard…</div></div>;
  const rendering = board.state === "rendering";
  const missing = board.shots.filter((s) => !s.picture).length;
  const drawing = board.shots.some((s) => s.status === "drawing");
  const total = board.shots.reduce((t, s) => t + (Number(s.seconds) || 0), 0);
  const madeAll = board.shots.length > 0 && board.shots.every((s) => s.video);
  const toMake = board.shots.filter((s) => !s.video).length;

  return (
    <div className="board-panel">
      <div className="bp-head">
        <Icon name="film" size={18} />
        <input className="bp-title" defaultValue={board.title} key={board.title} onBlur={(e) => e.target.value !== board.title && save({ title: e.target.value })} />
        <select value={board.shape} onChange={(e) => save({ shape: e.target.value })} title="Shape of every shot" disabled={rendering}>
          {["16:9", "9:16", "1:1", "4:5", "21:9"].map((s) => <option key={s}>{s}</option>)}
        </select>
        <span className="dim small">{board.shots.length} shots · {total.toFixed(0)} s</span>
        <span className="spacer" />
        <button className="ibtn" onClick={props.onClose} title="Close"><Icon name="x" size={16} /></button>
      </div>
      <div className="bp-look">
        <label>Look of every shot</label>
        <textarea rows={2} defaultValue={board.look} key={board.look} placeholder="Style words every picture shares: medium, palette, light, era, lens…" onBlur={(e) => e.target.value !== board.look && save({ look: e.target.value })} />
      </div>
      <div className="bp-cards">
        {board.shots.map((s, i) => (
          <div key={s.id} className={"bp-card" + (s.status === "failed" ? " bad" : "")}>
            <div className="bp-pic" style={{ aspectRatio: board.shape.replace(":", " / ") }}>
              {s.video && vids[s.video] ? <video src={vids[s.video]} controls muted loop /> : s.picture && pics[s.picture] ? <img src={pics[s.picture]} alt="" /> : null}
              <span className="bp-n">{i + 1}</span>
              {(s.status === "drawing" || s.status === "filming") && <span className="bp-busy">{s.status === "drawing" ? "Drawing the picture…" : "Making the video…"}</span>}
              {s.video && <span className="bp-done">Video made</span>}
            </div>
            <textarea rows={3} value={s.what} placeholder="What is seen: who, where, the action" disabled={rendering} onChange={(e) => setShot(i, { what: e.target.value })} onBlur={() => saveShots(board.shots)} />
            <input value={s.camera} placeholder="Camera: wide / close-up, push in, pan…" disabled={rendering} onChange={(e) => setShot(i, { camera: e.target.value })} onBlur={() => saveShots(board.shots)} />
            <input value={s.voice} placeholder="Spoken line (optional)" disabled={rendering} onChange={(e) => setShot(i, { voice: e.target.value })} onBlur={() => saveShots(board.shots)} />
            <div className="bp-row">
              <label className="dim small">Seconds <input type="number" min={1} max={20} step={1} value={s.seconds} disabled={rendering} onChange={(e) => setShot(i, { seconds: Number(e.target.value) })} onBlur={() => saveShots(board.shots)} /></label>
              <span className="spacer" />
              <button className="ibtn" title="Move earlier" disabled={i === 0 || rendering} onClick={() => { const a = [...board.shots]; [a[i - 1], a[i]] = [a[i], a[i - 1]]; saveShots(a); }}><Icon name="chevL" size={14} /></button>
              <button className="ibtn" title="Move later" disabled={i === board.shots.length - 1 || rendering} onClick={() => { const a = [...board.shots]; [a[i + 1], a[i]] = [a[i], a[i + 1]]; saveShots(a); }}><Icon name="chevR" size={14} /></button>
              <button className="ibtn" title="Remove this shot" disabled={rendering} onClick={() => saveShots(board.shots.filter((_, k) => k !== i))}><Icon name="trash" size={14} /></button>
            </div>
            <button className="chip" disabled={rendering || s.status === "drawing" || !s.what.trim()} onClick={() => { saveShots(board.shots)?.then(() => invoke("board_picture", { id: board.id, shot: s.id }).catch((e) => toast(String(e), true))); }} title="Redraw">
              <Icon name="wand" size={13} /> {s.picture ? "New picture" : "Draw the picture"}
            </button>
            {s.error && <div className="bp-err">{s.error}</div>}
          </div>
        ))}
        <button className="bp-add" disabled={rendering} onClick={() => saveShots([...board.shots, { id: `s${Date.now()}`, what: "", camera: "", seconds: 5, voice: "", picture: null, video: null, status: "", error: "" }])}>
          <Icon name="plus" size={20} /> Add a shot
        </button>
      </div>
      <div className="bp-foot">
        {missing > 0 && !drawing && <button className="btn" disabled={rendering} onClick={() => invoke("board_pictures", { id: board.id }).catch((e) => toast(String(e), true))}>Draw the {missing} missing picture{missing === 1 ? "" : "s"}</button>}
        <span className="dim small">
          {estErr ? estErr : est ? <>Making the {toMake === board.shots.length ? "" : toMake + " remaining "}videos: {est.settings}{est.cost != null ? <> · about <b>${est.cost.toFixed(2)}</b></> : " · price unknown"}</> : "Working out the price…"}
        </span>
        <span className="spacer" />
        {madeAll ? <span className="bp-ok"><Icon name="check" size={14} /> All shots are made and on the timeline</span> : (
          <button className="btn accent" disabled={rendering || drawing || missing > 0 || toMake === 0} onClick={() => setConfirm(true)}>
            {rendering ? "Making the videos…" : `Approve and make ${toMake} video${toMake === 1 ? "" : "s"}`}
          </button>
        )}
      </div>
      {confirm && (
        <div className="bp-confirm">
          <div>
            <b>Make {toMake} AI video{toMake === 1 ? "" : "s"}?</b>
            <div className="dim">{est?.settings}. {est?.cost != null ? `Estimated cost: $${est.cost.toFixed(2)}.` : ""}</div>
          </div>
          <div className="row">
            <button className="btn" onClick={() => setConfirm(false)}>Not yet</button>
            <button className="btn accent" onClick={() => { setConfirm(false); invoke("board_render", { id: board.id }).catch((e) => toast(String(e), true)); }}>Make them</button>
          </div>
        </div>
      )}
    </div>
  );
}
