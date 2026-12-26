import React, { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { open, save } from "@tauri-apps/plugin-dialog";
import { Icon } from "./icons";
import { Style, StyleCard, StyleGallery, useStyles } from "./Styles";

type Kind = "comfyui" | "comfyui-api" | "salad-queue";
type Service = { name: string; kind: Kind; url: string; hasToken?: boolean; enabled: boolean; token?: string; org?: string; project?: string; queue?: string };
type Probe = { name: string; url: string; online: boolean; gpu?: string; vramTotal?: number; vramFree?: number; running?: number; pending?: number; inflight?: number; comfyui?: string; error?: string };
const gb = (b?: number) => (b ? `${(b / 1e9).toFixed(1)} GB` : "");
const KINDS: [Kind, string, string][] = [
  ["comfyui-api", "ComfyUI API server", "comfyui-api server (e.g. SaladCloud). Best for images."],
  ["salad-queue", "SaladCloud job queue", "SaladCloud job queue. Best for video."],
  ["comfyui", "ComfyUI machine", "ComfyUI started with --listen, e.g. http://127.0.0.1:8188."],
];
const EMPTY: Service = { name: "", kind: "comfyui-api", url: "", enabled: true, token: "", org: "", project: "", queue: "" };

/** Where open-model styles run: ComfyUI API servers (SaladCloud), SaladCloud job queues, ComfyUI machines. */
export function GpuServices() {
  const [list, setList] = useState<Service[]>([]);
  const [probes, setProbes] = useState<Probe[]>([]);
  const [probing, setProbing] = useState(false);
  const [draft, setDraft] = useState<Service>(EMPTY);
  const [err, setErr] = useState("");
  const [note, setNote] = useState("");
  const load = () => invoke<Service[]>("gpu_get").then(setList).catch(() => {});
  const test = async () => { setProbing(true); try { setProbes(await invoke<Probe[]>("gpu_probe")); } catch (e) { setErr(String(e)); } setProbing(false); };
  useEffect(() => { load().then(test); }, []);
  const saveAll = async (next: Service[]) => {
    setErr("");
    try { setList(await invoke<Service[]>("gpu_set", { list: next })); test(); return true; } catch (e) { setErr(String(e)); return false; }
  };
  const add = async () => {
    if (draft.kind !== "salad-queue" && !draft.url.trim()) return;
    if (await saveAll([...list, { ...draft, name: draft.name || (draft.kind === "salad-queue" ? `Queue ${draft.queue}` : draft.url) }])) setDraft({ ...EMPTY, kind: draft.kind });
  };
  const deployList = async () => {
    const p = await save({ defaultPath: "lara-styles-manifest.json", filters: [{ name: "JSON", extensions: ["json"] }] });
    if (!p) return;
    try {
      const r = await invoke<{ packs: number; models: number; missing: { style: string; file: string }[] }>("comfy_manifest", { path: p });
      setNote(`Saved: ${r.packs} node pack${r.packs === 1 ? "" : "s"} and ${r.models} model${r.models === 1 ? "" : "s"}, for the server's MANIFEST_JSON.` + (r.missing.length ? ` No download address yet for: ${r.missing.map((m) => `${m.file} (${m.style})`).join(", ")}.` : ""));
    } catch (e) { setErr(String(e)); }
  };
  const about = KINDS.find((k) => k[0] === draft.kind)!;
  return (
    <div className="gpu">
      {list.map((m, i) => {
        const p = probes.find((x) => x.url === m.url && x.name === m.name) ?? probes[i];
        return (
          <div key={i} className={"gpu-row" + (m.enabled ? "" : " off")}>
            <span className={"dot " + (!p ? "wait" : p.online ? "good" : "bad")} />
            <div className="gpu-text">
              <b>{m.name}</b> <span className="dim small">{KINDS.find((k) => k[0] === m.kind)?.[1]} · {m.kind === "salad-queue" ? `${m.org}/${m.project}/${m.queue}` : m.url}{m.hasToken ? " · key saved" : ""}</span>
              <div className="dim small">{!p ? (probing ? "Checking…" : "") : p.online ? [p.gpu, p.vramFree ? `${gb(p.vramFree)} free of ${gb(p.vramTotal)}` : "", m.kind === "comfyui" ? `queue ${(p.running ?? 0) + (p.pending ?? 0)}` : "", p.inflight ? `${p.inflight} from Lara` : ""].filter(Boolean).join(" · ") : p.error}</div>
            </div>
            <label className="check small"><input type="checkbox" checked={m.enabled} onChange={(e) => saveAll(list.map((x, k) => (k === i ? { ...x, enabled: e.target.checked } : x)))} /> Use</label>
            <button className="link dim" title="Remove" onClick={() => saveAll(list.filter((_, k) => k !== i))}>✕</button>
          </div>
        );
      })}
      <div className="gpu-kinds">{KINDS.map(([k, label]) => <button key={k} type="button" className={"chip" + (draft.kind === k ? " on" : "")} onClick={() => setDraft({ ...draft, kind: k })}>{label}</button>)}</div>
      <div className="dim small">{about[2]}</div>
      <div className="gpu-add">
        <input placeholder="Name" value={draft.name} onChange={(e) => setDraft({ ...draft, name: e.target.value })} />
        {draft.kind === "salad-queue" ? (
          <>
            <input placeholder="Organisation" value={draft.org} onChange={(e) => setDraft({ ...draft, org: e.target.value })} />
            <input placeholder="Project" value={draft.project} onChange={(e) => setDraft({ ...draft, project: e.target.value })} />
            <input placeholder="Queue" value={draft.queue} onChange={(e) => setDraft({ ...draft, queue: e.target.value })} />
          </>
        ) : <input placeholder={draft.kind === "comfyui" ? "http://127.0.0.1:8188" : "https://….salad.cloud"} value={draft.url} onChange={(e) => setDraft({ ...draft, url: e.target.value })} onKeyDown={(e) => e.key === "Enter" && add()} />}
        <input type="password" autoComplete="off" placeholder={draft.kind === "comfyui" ? "Token (only if asked)" : "SaladCloud API key"} value={draft.token} onChange={(e) => setDraft({ ...draft, token: e.target.value })} />
        <button className="btn" onClick={add}>Add</button>
      </div>
      <div className="row">
        <button className="btn" disabled={probing || !list.length} onClick={test}>{probing ? "Checking…" : "Check all"}</button>
        <button className="btn" onClick={deployList} title="Export MANIFEST_JSON for a ComfyUI API server">Save the deploy list…</button>
      </div>
      {note && <div className="dim small">{note}</div>}
      {err && <div className="ai-warn">{err}</div>}
    </div>
  );
}

const SHAPES: [string, string][] = [["", "Like the video"], ["16:9", "16:9 wide"], ["9:16", "9:16 tall"], ["1:1", "1:1 square"], ["4:5", "4:5"]];

/** Open-model styles, used the way people use any style: pick one by its example, say what to make. */
export function StyleRunner(props: { say: (t: string, bad?: boolean) => void; playhead: number }) {
  const { styles } = useStyles();
  const flows = styles.filter((s) => s.kind === "comfyui");
  const [pick, setPick] = useState<Style | null>(null);
  const [gallery, setGallery] = useState(false);
  const [prompt, setPrompt] = useState("");
  const [files, setFiles] = useState<Record<string, string>>({});
  const [shape, setShape] = useState("");
  const [seconds, setSeconds] = useState(5);
  const [count, setCount] = useState(1);
  const [busy, setBusy] = useState(false);
  useEffect(() => { if (!pick && flows.length) setPick(flows[0]); }, [flows.length]);
  const asks = (pick?.inputs ?? [{ key: "prompt", kind: "text", label: "What to make" }]) as { key: string; kind: string; label: string }[];
  const has = (k: string) => asks.some((a) => a.kind === k);
  const run = async () => {
    if (!pick) return;
    setBusy(true);
    try {
      const args: Record<string, unknown> = { style: pick.slug, prompt, count, at: props.playhead, ...files };
      if (has("shape") && shape) args.shape = shape;
      if (has("seconds")) args.seconds = seconds;
      const r = await invoke<any>("panel_tool", { name: "run_workflow", args });
      props.say(`Made ${r.files?.length ?? 0} with “${pick.name}”: in the library${r.failed?.length ? `; ${r.failed.length} did not finish` : ""}.`);
    } catch (e) { props.say(String(e), true); }
    setBusy(false);
  };
  if (!flows.length) {
    return (
      <div className="pscroll pad">
        <div className="pempty left">No open-model styles installed.<div className="row"><button className="pbtn" onClick={() => setGallery(true)}>Open the style library</button></div></div>
        {gallery && <StyleGallery onPick={() => {}} onClose={() => setGallery(false)} />}
      </div>
    );
  }
  return (
    <div className="pscroll pad">
      <div className="wf-pick">{flows.map((s) => <StyleCard key={s.slug} s={s} selected={pick?.slug === s.slug} onPick={setPick} />)}</div>
      {pick && (
        <>
          <label className="plabel">What to make</label>
          <textarea rows={4} value={prompt} placeholder={`Describe it; Lara writes the detailed prompt for “${pick.name}”`} onChange={(e) => setPrompt(e.target.value)} />
          {asks.filter((a) => ["image", "video", "audio"].includes(a.kind)).map((a) => (
            <div key={a.key} className="row">
              <span className="plabel">{a.label}</span>
              <button className="pbtn" onClick={async () => { const p = await open({}); if (p && !Array.isArray(p)) setFiles({ ...files, [a.key]: p }); }}>Choose…</button>
              <span className="dim small">{files[a.key] ? files[a.key].split(/[\\/]/).pop() : ""}</span>
            </div>
          ))}
          <div className="row2">
            {has("shape") && <div><label className="plabel">Shape</label><select value={shape} onChange={(e) => setShape(e.target.value)}>{SHAPES.map(([v, l]) => <option key={v} value={v}>{l}</option>)}</select></div>}
            {has("seconds") && <div><label className="plabel">Length</label><select value={seconds} onChange={(e) => setSeconds(Number(e.target.value))}>{[2, 3, 4, 5, 6, 8, 10].map((s) => <option key={s} value={s}>{s} seconds</option>)}</select></div>}
            <div><label className="plabel">Versions</label><select value={count} onChange={(e) => setCount(Number(e.target.value))}>{[1, 2, 3, 4].map((n) => <option key={n} value={n}>{n}</option>)}</select></div>
          </div>
          <button className="import" disabled={busy || !prompt.trim()} onClick={run}><Icon name="ai" size={16} /> {busy ? "Making…" : "Make it"}</button>
        </>
      )}
    </div>
  );
}
