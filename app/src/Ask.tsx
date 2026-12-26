import React, { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { offerAddonsOnce } from "./Addons";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import { api, View } from "./api";
import { Icon } from "./icons";
import { Style, StyleChips, StyleGallery } from "./Styles";
import AiSettings, { SettingsPage, Status } from "./AiSettings";

type Seg =
  | { t: "thinking"; text: string }
  | { t: "text"; text: string }
  | { t: "tool"; id: string; label: string; state: "run" | "ok" | "bad"; note: string }
  | { t: "sub"; agent: string; task: string; role: string; background: boolean; state: "run" | "ok" | "bad"; last: string; text: string }
  | { t: "plan"; text: string }
  | { t: "notice"; text: string }
  | { t: "storyboard"; board: any; thumbs?: (string | null)[]; pictures?: (string | null)[]; mode?: string }
  | { t: "aiboard"; id: string; title: string };
type Todo = { text: string; status: "pending" | "doing" | "done" };
type ChatInfo = { id: string; title: string; updated: number; asks: number };
const COMMANDS: [string, string][] = [
  ["/help", "Everything you can type"],
  ["/plan", "Plan first, change nothing until you approve"],
  ["/approve", "Carry out the plan"],
  ["/todo", "Show the to-do list"],
  ["/permission", "What Lara may do in this chat: ask every time, auto edits, don't ask…"],
  ["/workspace", "Where Lara builds things for this project"],
  ["/taste", "Save what this chat made as a style in your style library"],
];
type Attachment = { name: string; path: string; kind: "skill" | "media" | "image" | "text" | "file" | "error" | "style" | "marks"; skill?: string; media?: number; error?: string; description?: string; thumb?: string; style?: string; text?: string };
type FileTag = { name: string; kind?: string; path?: string; thumb?: string };
const KIND_LABEL: Record<string, string> = { skill: "skill installed", media: "added to library", image: "reference picture", text: "will be read", file: "attached", error: "could not be added", style: "style", marks: "marks on the preview" };
/** A failed step in a few words. The whole message, written for the model, stays in the tooltip. */
const brief = (note: string) => {
  const line = note.replace(/^[\w-]+(\.[\w-]+)+ failed: /, "").split("\n")[0].split(/ (?:Its|The) (?:parameters|settings)(?: are)?:/)[0];
  const first = line.match(/^.*?[.!?](?=\s|$)/)?.[0] ?? line;
  return first.length > 120 ? first.slice(0, 117).trimEnd() + "…" : first;
};
type Msg = { me: true; text: string; files?: FileTag[] } | { me: false; segs: Seg[]; error?: string; live?: boolean; changed?: boolean };

/** A picture's preview: the loaded one, or fetched from Lara when a saved chat is reopened. */
function Thumb({ f, size = 140 }: { f: FileTag; size?: number }) {
  const [src, setSrc] = useState(f.thumb || "");
  useEffect(() => {
    if (!src && f.path) invoke<string>("ai_thumb", { path: f.path }).then(setSrc).catch(() => {});
  }, [f.path]);
  return src ? <img className="ai-thumb" src={src} alt={f.name} title={f.name} style={{ maxWidth: size, maxHeight: size }} /> : <span className="ai-file small"><Icon name="image" size={12} /> {f.name}</span>;
}

/** The creative director's storyboard: the plan, then one card per beat with its picture. */
function Storyboard({ s, canApprove, onApprove }: { s: { board: any; thumbs?: (string | null)[]; pictures?: (string | null)[] }; canApprove: boolean; onApprove: () => void }) {
  const b = s.board || {};
  const beats: any[] = b.beats || [];
  const total = beats.reduce((n, x) => n + Math.max(0, (x.to ?? 0) - (x.from ?? 0)), 0);
  return (
    <div className="storyboard">
      <div className="sb-head">
        <b>{b.title || "Storyboard"}</b>
        <span className="dim small"> · {b.format === "short" ? "Short (9:16)" : "Long (16:9)"} · {beats.length} beats · about {Math.round(total)} s</span>
      </div>
      <div className="sb-plan small">
        {b.tone && <div><b>Tone</b> {b.tone}</div>}
        {b.music && <div><b>Music</b> {b.music}</div>}
        {b.captions && <div><b>Captions</b> {b.captions}</div>}
        {b.look && <div><b>Look</b> {b.look}</div>}
      </div>
      <div className="sb-beats">
        {beats.map((x, k) => (
          <div key={k} className="sb-beat">
            {s.thumbs?.[k] ? <img src={s.thumbs[k] as string} alt="" /> : s.pictures?.[k] ? <Thumb f={{ name: "", path: s.pictures[k] as string }} size={170} /> : <div className="sb-nopic dim small">sound</div>}
            <div className="sb-text">
              <div><b>{k + 1}. {x.purpose}</b> <span className="dim small">clip {x.media}, {Number(x.from).toFixed(1)}–{Number(x.to).toFixed(1)} s</span></div>
              {x.said && <div className="small">“{x.said}”</div>}
              {x.broll && <div className="small"><span className="dim">B-roll:</span> {x.broll}</div>}
              {x.graphics && <div className="small"><span className="dim">Graphics:</span> {x.graphics}</div>}
              {x.sound && <div className="small"><span className="dim">Sound:</span> {x.sound}</div>}
              {x.notes && <div className="small dim">{x.notes}</div>}
            </div>
          </div>
        ))}
      </div>
      {canApprove && <div className="row"><button className="btn accent" onClick={onApprove}>Approve and build the video</button></div>}
    </div>
  );
}

/** A few lines of plain markdown: paragraphs, bullets, **bold** and `code`. */
function Words({ text }: { text: string }) {
  const inline = (s: string, k: number) => {
    const parts = s.split(/(\*\*[^*]+\*\*|`[^`]+`)/g).filter(Boolean);
    return parts.map((p, i) =>
      p.startsWith("**") ? <b key={k + "-" + i}>{p.slice(2, -2)}</b> : p.startsWith("`") ? <code key={k + "-" + i}>{p.slice(1, -1)}</code> : <React.Fragment key={k + "-" + i}>{p}</React.Fragment>,
    );
  };
  const out: React.ReactNode[] = [];
  let list: string[] = [];
  const flush = () => {
    if (list.length) out.push(<ul key={"l" + out.length}>{list.map((x, i) => <li key={i}>{inline(x, i)}</li>)}</ul>);
    list = [];
  };
  text.split("\n").forEach((line, i) => {
    const m = /^\s*(?:[-*•]|\d+[.)])\s+(.*)$/.exec(line);
    if (m) list.push(m[1]);
    else {
      flush();
      if (line.trim()) out.push(<p key={"p" + i}>{inline(line, i)}</p>);
    }
  });
  flush();
  return <>{out}</>;
}

const SUGGESTIONS = [
  "What is on my timeline right now?",
  "Cut the selected clip at the playhead",
  "Add a fade in and fade out to every clip",
  "Put the title “My Film” at the start",
  "Make the whole project black and white",
];

export default function Ask({ view, onView, hidden, onFold }: { view: View; onView: (v: View) => void; hidden: boolean; onFold: () => void }) {
  const [status, setStatus] = useState<Status | null>(null);
  const [msgs, setMsgs] = useState<Msg[]>([]);
  const [busy, setBusy] = useState(false);
  const [text, setText] = useState("");
  // Settings open as a window over Lara, on one of its pages.
  const [settings, setSettings] = useState<null | SettingsPage>(null);
  useEffect(() => { const on = (e: Event) => setSettings((e as CustomEvent<SettingsPage>).detail || "chat"); window.addEventListener("lara-ai-settings", on); return () => window.removeEventListener("lara-ai-settings", on); }, []);
  const [question, setQuestion] = useState<{ id: number; kind?: string; title: string; detail: string } | null>(null);
  const [todo, setTodo] = useState<Todo[]>([]);
  const [planMode, setPlanMode] = useState(false);
  const [chats, setChats] = useState<ChatInfo[]>([]);
  const [chatsOpen, setChatsOpen] = useState(false);
  const [files, setFiles] = useState<Attachment[]>([]);
  const [attaching, setAttaching] = useState(false);
  const [attachMenu, setAttachMenu] = useState(false);
  const [listening, setListening] = useState(false);
  const [listenSecs, setListenSecs] = useState(0);
  const [hearing, setHearing] = useState(false);
  const [micError, setMicError] = useState("");
  const [style, setStyle] = useState<Style | null>(null);
  const [gallery, setGallery] = useState(false);
  const [enhancing, setEnhancing] = useState(false);
  const box = useRef<HTMLTextAreaElement>(null);
  const end = useRef<HTMLDivElement>(null);
  const changed = useRef(false);
  // Whether the project really changed during a turn: its undo history moved (not just a tool that ran).
  const viewNow = useRef(view);
  viewNow.current = view;
  const startedAt = useRef("");
  const undoMark = (v: View) => `${v.canUndo}|${v.undoLabel}|${v.revision}`;

  const refresh = useCallback(() => invoke<Status>("ai_status").then((s) => { setStatus(s); setBusy(s.busy); return s; }), []);
  const loadTranscript = useCallback((t: any) => {
    setMsgs((t.messages || []).map((m: any) => (m.me ? { me: true, text: m.text, files: m.files || undefined } : { me: false, segs: m.segs || [], error: m.error })));
    setTodo(t.todo || []);
    setPlanMode(!!t.planMode);
  }, []);
  useEffect(() => { invoke<any>("ai_transcript").then(loadTranscript).catch(() => {}); }, [loadTranscript]);
  const listChats = () => invoke<{ sessions: ChatInfo[] }>("ai_sessions").then((r) => setChats(r.sessions)).catch(() => {});
  useEffect(() => { refresh(); }, [refresh]);
  // Keys or the chat's AI changed elsewhere (the welcome screen, the account menu).
  useEffect(() => {
    const on = () => refresh();
    window.addEventListener("lara-ai-changed", on);
    return () => window.removeEventListener("lara-ai-changed", on);
  }, [refresh]);
  // What the helper is doing arrives as events; each one changes the message being written.
  useEffect(() => {
    const live = (f: (m: Extract<Msg, { me: false }>) => Extract<Msg, { me: false }>) =>
      setMsgs((all) => {
        const i = all.length - 1;
        const last = all[i];
        if (!last || last.me) return all;
        return [...all.slice(0, i), f(last)];
      });
    const subs = [
      listen<any>("ai-event", ({ payload: e }) => {
        // The AI asked to show a page: open it in Lara's browser window.
        if (e.kind === "openWeb") { invoke("open_web", { url: e.url }).catch(() => {}); if (!e.agent) live((m) => ({ ...m, segs: [...m.segs, { t: "notice", text: `Opened ${e.url} in Lara's browser.` }] })); return; }
        if (e.agent && e.kind !== "subStart" && e.kind !== "subDone") {
          // Something a helper did: shown as its latest step under the helper's line.
          const last = e.kind === "tool" ? e.label : e.kind === "text" ? "Writing its report…" : e.kind === "toolDone" && !e.ok ? "A step failed: " + brief(e.note) : null;
          if (last) live((m) => ({ ...m, segs: m.segs.map((s) => (s.t === "sub" && (e.agent === s.agent || e.agent.startsWith(s.agent + "/")) ? { ...s, last } : s)) }));
          return;
        }
        if (e.kind === "subStart") {
          live((m) => ({ ...m, segs: [...m.segs, { t: "sub", agent: e.agent, task: e.task, role: e.role, background: e.background, state: "run", last: "", text: "" }] }));
        } else if (e.kind === "subDone") {
          live((m) => ({ ...m, segs: m.segs.map((s) => (s.t === "sub" && s.agent === e.agent ? { ...s, state: e.ok ? "ok" : "bad", text: e.text, last: "" } : s)) }));
        } else if (e.kind === "todo") {
          setTodo(e.items);
        } else if (e.kind === "plan") {
          live((m) => ({ ...m, segs: [...m.segs, { t: "plan", text: e.text }] }));
        } else if (e.kind === "storyboard") {
          live((m) => ({ ...m, segs: [...m.segs, { t: "storyboard", board: e.board, thumbs: e.thumbs, mode: e.mode }] }));
        } else if (e.kind === "board") {
          // The AI video storyboard opens beside the chat; the chat keeps a card that opens it again.
          window.dispatchEvent(new CustomEvent("lara-board", { detail: { id: e.id } }));
          live((m) => (m.segs.some((x) => x.t === "aiboard" && x.id === e.id) ? m : { ...m, segs: [...m.segs, { t: "aiboard", id: e.id, title: e.title }] }));
        } else if (e.kind === "notice") {
          live((m) => ({ ...m, segs: [...m.segs, { t: "notice", text: e.text }] }));
        } else if (e.kind === "text" || e.kind === "thinking") {
          live((m) => {
            const segs = [...m.segs];
            const last = segs[segs.length - 1];
            if (last && last.t === (e.kind as "text" | "thinking")) segs[segs.length - 1] = { ...last, text: last.text + e.text };
            else segs.push({ t: e.kind, text: e.text });
            return { ...m, segs };
          });
        } else if (e.kind === "tool") {
          live((m) => ({ ...m, segs: [...m.segs, { t: "tool", id: e.id, label: e.label, state: "run", note: "" }] }));
        } else if (e.kind === "progress") {
          // How far the step under way is.
          live((m) => { const n = m.segs.map((s) => s.t === "tool" && s.state === "run").lastIndexOf(true); return n < 0 ? m : { ...m, segs: m.segs.map((s, i) => (i === n ? { ...s, note: e.text } as Seg : s)) }; });
        } else if (e.kind === "toolDone") {
          live((m) => ({ ...m, segs: m.segs.map((s) => (s.t === "tool" && s.id === e.id ? { ...s, state: e.ok ? "ok" : "bad", note: e.note } : s)) }));
        }
      }),
      listen<{ id: number; kind?: string; title: string; detail: string }>("ai-ask", ({ payload }) => setQuestion(payload)),
      listen<{ id: number }>("ai-asked", ({ payload }) => setQuestion((q) => (q && q.id === payload.id ? null : q))),
      listen<{ text: string; error: string | null; command?: boolean }>("ai-done", ({ payload }) => {
        invoke<any>("ai_transcript").then((t) => setPlanMode(!!t.planMode)).catch(() => {});
        live((m) => {
          // Words said between tool calls stay; the final answer is already in the stream.
          const segs: Seg[] = m.segs.map((s) => ((s.t === "tool" || s.t === "sub") && s.state === "run" ? ({ ...s, state: "bad" as const, ...(s.t === "tool" ? { note: "Did not finish." } : {}) } as Seg) : s));
          const hasText = segs.some((s) => (s.t === "text" && s.text.trim()) || s.t === "plan");
          if (!hasText && payload.text) segs.push({ t: "text", text: payload.text });
          return { ...m, segs, live: false, error: payload.error && payload.error !== "Stopped." ? payload.error : undefined, changed: undoMark(viewNow.current) !== startedAt.current };
        });
        setBusy(false);
        refresh(); // a plan's sign-in may have ended
      }),
    ];
    return () => { subs.forEach((s) => s.then((f) => f())); };
  }, []);

  useEffect(() => { end.current?.scrollIntoView({ block: "end" }); }, [msgs]);

  // ---- attaching files: skills install, media goes to the library, text goes with the message ----
  async function attach(paths: string[]) {
    if (!paths.length) return;
    setAttaching(true);
    try {
      const got = await invoke<Attachment[]>("ai_attach", { paths });
      setFiles((f) => [...f, ...got]);
      onView(await api.view());
    } catch (e) { setFiles((f) => [...f, { name: String(e), path: "", kind: "error", error: String(e) }]); }
    setAttaching(false);
  }
  /** Ctrl+V of a screenshot (or of files copied in Explorer): they become attachments. */
  async function pasteFiles(list: File[]) {
    setAttaching(true);
    for (const file of list) {
      const data = await new Promise<string>((res, rej) => { const r = new FileReader(); r.onload = () => res(String(r.result)); r.onerror = () => rej(r.error); r.readAsDataURL(file); });
      const name = !file.name || file.name === "image.png" ? `screenshot-${new Date().toISOString().slice(0, 19).replace(/[:T]/g, "-")}.png` : file.name;
      try {
        const got = await invoke<Attachment[]>("ai_paste", { name, data });
        setFiles((f) => [...f, ...got]);
      } catch (e) { setFiles((f) => [...f, { name, path: "", kind: "error", error: String(e) }]); }
    }
    onView(await api.view());
    setAttaching(false);
  }
  async function toLibrary(i: number) {
    const f = files[i];
    try {
      const id = await invoke<number>("ai_to_library", { path: f.path });
      setFiles((all) => all.map((x, k) => (k === i ? { ...x, media: id } : x)));
      onView(await api.view());
    } catch (e) { setFiles((all) => all.map((x, k) => (k === i ? { ...x, error: String(e) } : x))); }
  }
  async function pickFiles(folder: boolean) {
    setAttachMenu(false);
    const r = await open({ multiple: !folder, directory: folder, title: folder ? "Choose a skill folder" : "Attach files" });
    if (!r) return;
    attach(Array.isArray(r) ? r : [r]);
  }
  useEffect(() => {
    const on = (e: Event) => attach((e as CustomEvent<string[]>).detail);
    window.addEventListener("lara-chat-drop", on);
    // A request from elsewhere in the window: marks drawn on the preview, the home screen's Start.
    const ask = (e: Event) => { const d = (e as CustomEvent<{ text: string; files?: Attachment[] }>).detail; send(d.text, d.files ?? [], false); };
    window.addEventListener("lara-ask", ask);
    return () => { window.removeEventListener("lara-chat-drop", on); window.removeEventListener("lara-ask", ask); };
  });
  // A finished turn may have saved a style (/taste): the chips look again.
  useEffect(() => { if (!busy) window.dispatchEvent(new Event("lara-styles-changed")); }, [busy]);
  async function enhance() {
    if (!text.trim()) return;
    setEnhancing(true);
    try {
      const r = await invoke<{ prompt: string; negative?: string | null }>("ai_enhance", { text, kind: "video" });
      setText(r.prompt + (r.negative ? `\nNegative: ${r.negative}` : ""));
    } catch (e) { setMicError(String(e)); }
    setEnhancing(false);
  }

  // ---- talking: record from the microphone, then Whisper writes it into the box ----
  useEffect(() => {
    if (!listening) return;
    const t = setInterval(() => setListenSecs((s) => s + 1), 1000);
    return () => clearInterval(t);
  }, [listening]);
  async function mic() {
    setMicError("");
    if (!listening) {
      try { await invoke("ai_listen_start"); setListenSecs(0); setListening(true); } catch (e) { setMicError(String(e)); }
      return;
    }
    setListening(false);
    setHearing(true);
    try {
      const said = await invoke<string>("ai_listen_stop", { discard: false });
      if (said) setText((t) => (t.trim() ? t.trimEnd() + " " : "") + said);
    } catch (e) { setMicError(String(e)); }
    setHearing(false);
  }

  async function send(raw: string, extra: Attachment[] = [], useBox = true) {
    let t = raw.trim();
    // The style chosen above the box travels with the message (its recipe goes to the model, never on screen).
    const chosenStyle: Attachment[] = useBox && style && !t.startsWith("/") ? [{ kind: "style", name: style.name, style: style.slug, path: "" }] : [];
    const sending = [...(useBox ? files : []), ...extra, ...chosenStyle];
    if (!t && sending.some((f) => f.kind === "style")) t = "Make a video in this style.";
    if ((!t && !sending.length) || listening || hearing) return;
    if (busy) { window.dispatchEvent(new CustomEvent("lara-toast", { detail: { text: "Lara is still working on the last request. Wait for it, or press Stop.", bad: true } })); return; }
    if (!status?.claude?.ready && !t.startsWith("/")) { if (!useBox) setText(t); setSettings("chat"); return; }
    // The first AI request: offer the add-on suggestions once (no AI is used for that), then go on.
    if (!t.startsWith("/")) await offerAddonsOnce();
    changed.current = false;
    startedAt.current = undoMark(view);
    if (useBox) { setText(""); setFiles([]); setStyle(null); }
    setBusy(true);
    setMsgs((m) => [...m, { me: true, text: t, files: sending.map((f) => ({ name: f.kind === "skill" ? f.skill || f.name : f.name, kind: f.kind, path: f.path, thumb: f.thumb })) }, { me: false, segs: [], live: true }]);
    if (sending.some((f) => f.kind === "style")) setTimeout(() => window.dispatchEvent(new Event("lara-styles-changed")), 500);
    try { await invoke("ai_send", { text: t, attachments: sending }); } catch (e) {
      setMsgs((m) => [...m.slice(0, -1), { me: false, segs: [], error: String(e) }]);
      setBusy(false);
    }
  }

  // A new chat always opens: a request that is still running is stopped first.
  const newChat = async () => {
    setChatsOpen(false);
    if (busy) {
      await invoke("ai_stop").catch(() => {});
      for (let i = 0; i < 40 && (await refresh()).busy; i++) await new Promise((ok) => setTimeout(ok, 200));
    }
    try { await invoke("ai_reset"); } catch (e) { window.dispatchEvent(new CustomEvent("lara-toast", { detail: { text: String(e), bad: true } })); return; }
    setMsgs([]); setTodo([]); setPlanMode(false); setQuestion(null); setFiles([]); setStyle(null);
    box.current?.focus();
  };
  const modelName = status?.claude?.ready ? (status.claude.models.find((m) => m.id === status.claude!.model)?.name ?? status.claude.modelId ?? "").replace(/ \(.*\)$/, "") : "";

  const undoable = view.undoLabel?.startsWith("Ask Lara");

  return (
    <div className="chat" style={hidden ? { display: "none" } : undefined}
      onDragOver={(e) => { if (e.dataTransfer.types.includes("application/x-lara-style")) e.preventDefault(); }}
      onDrop={(e) => { const raw = e.dataTransfer.getData("application/x-lara-style"); if (raw) { e.preventDefault(); const d = JSON.parse(raw); setStyle({ slug: d.slug, name: d.name, category: "", tags: [], kind: "", pinned: false, preview: false, poster: true }); box.current?.focus(); } }}>
      <div className="ai-head">
        <button className="ai-model" onClick={() => setSettings("chat")} title={status?.claude?.modelId ? `${status.claude.modelId} · effort ${status.claude.effort}` : "Choose the AI"}>
          <span className={"dot" + (status?.claude?.ready ? " on" : "")} />{modelName || "No AI connected"}<Icon name="chevD" size={12} />
        </button>
        <span style={{ flex: 1 }} />
        <button className="ibtn" title="New chat" onClick={newChat}><Icon name="plus" size={16} /></button>
        <div className="ai-chats">
          <button className={"ibtn" + (chatsOpen ? " on" : "")} title="Earlier chats" disabled={busy} onClick={() => { if (!chatsOpen) listChats(); setChatsOpen(!chatsOpen); }}><Icon name="menu" size={16} /></button>
          {chatsOpen && (
            <div className="ai-chat-list" onMouseLeave={() => setChatsOpen(false)}>
              {!chats.length && <div className="dim small">No earlier chats.</div>}
              {chats.map((c) => (
                <div key={c.id} className="ai-chat-row">
                  <button className="link" onClick={() => invoke<any>("ai_open", { id: c.id }).then((t) => { loadTranscript(t); setChatsOpen(false); }).catch((e) => alert(String(e)))}>{c.title || "Untitled"}</button>
                  <span className="dim small">{new Date(c.updated).toLocaleDateString()}</span>
                  <button className="link dim" title="Delete this chat" onClick={() => invoke("ai_delete", { id: c.id }).then(listChats)}>✕</button>
                </div>
              ))}
            </div>
          )}
        </div>
        <button className={"ibtn" + (settings ? " on" : "")} title="Settings" onClick={() => setSettings(settings ? null : "chat")}><Icon name="gear" size={16} /></button>
        <button className="ibtn" title="Hide the chat" onClick={onFold}><Icon name="chevR" size={16} /></button>
      </div>

      {settings && status && <AiSettings status={status} page={settings} setPage={setSettings} refresh={refresh} onClose={() => { setSettings(null); box.current?.focus(); }} />}

      {todo.length > 0 && todo.some((t) => t.status !== "done") && (
        <div className="ai-todo">
          {todo.map((t, i) => <div key={i} className={"item " + t.status} title={t.text}><span className="mark">{t.status === "done" ? "✓" : t.status === "doing" ? "▸" : "○"}</span> {t.text}</div>)}
        </div>
      )}
      {planMode && <div className="ai-planbar">Plan mode</div>}
      <div className="msgs">
        {status && !status.claude?.ready && !msgs.length && (
          <div className="ai-setup">
            <b>Connect an AI to start chatting</b>
            <div className="dim small">Use your ChatGPT or Google account, or an API key.</div>
            <button className="btn accent" onClick={() => setSettings("chat")}>Connect</button>
          </div>
        )}
        {status?.claude?.ready && !msgs.length && (
          <div className="ai-intro">
            <b>What should I do with your video?</b>
            <div className="chips">{SUGGESTIONS.map((s) => <button key={s} className="chip" onClick={() => send(s)}>{s}</button>)}</div>
          </div>
        )}
        {msgs.map((m, i) =>
          m.me ? (
            <div key={i} className="bubble me">
              {m.files && m.files.length > 0 && (
                <div className="ai-sent-files">
                  {m.files.map((f, k) => (f.kind === "image" ? <Thumb key={k} f={f} /> : <span key={k} className={"ai-file small" + (f.kind === "style" ? " style" : "")}><Icon name={f.kind === "media" ? "film" : f.kind === "skill" ? "spark" : f.kind === "style" ? "spark" : f.kind === "marks" ? "pen" : "attach"} size={12} /> {f.kind === "style" ? `Style: ${f.name}` : f.name}</span>))}
                </div>
              )}
              {m.text}
            </div>
          ) : (
            <div key={i} className="bubble lara">
              {m.segs.map((s, j) =>
                s.t === "text" ? <div key={j} className="words"><Words text={s.text} /></div>
                : s.t === "thinking" ? <details key={j} className="think"><summary>{m.live && j === m.segs.length - 1 ? "Thinking…" : "Thoughts"}</summary>{s.text}</details>
                : s.t === "sub" ? (
                  <details key={j} className={"sub " + s.state}>
                    <summary><span className="mark">{s.state === "run" ? "…" : s.state === "ok" ? "✓" : "✕"}</span> Helper ({s.role === "editor" ? "editing" : "looking"}{s.background ? ", in the background" : ""}): {s.task}{s.last ? <span className="note"> — {s.last}</span> : null}</summary>
                    {s.text && <div className="words"><Words text={s.text} /></div>}
                  </details>
                )
                : s.t === "plan" ? (
                  <div key={j} className="ai-plan">
                    <b>The plan</b>
                    <Words text={s.text} />
                    {!m.live && i === msgs.length - 1 && <div className="row"><button className="btn accent" onClick={() => send("/approve")}>Approve and do it</button><span className="dim small">or say what to change</span></div>}
                  </div>
                )
                : s.t === "notice" ? <div key={j} className="ai-notice dim small">{s.text}</div>
                : s.t === "aiboard" ? <button key={j} className="aiboard-card" onClick={() => window.dispatchEvent(new CustomEvent("lara-board", { detail: { id: s.id } }))}><Icon name="film" size={16} /> <span><b>Storyboard: {s.title}</b></span></button>
                : s.t === "storyboard" ? <Storyboard key={j} s={s} canApprove={!m.live && i === msgs.length - 1 && s.mode !== "dont-ask"} onApprove={() => send("/approve")} />
                : <div key={j} className={"tool " + s.state} title={s.note}><span className="mark">{s.state === "run" ? "…" : s.state === "ok" ? "✓" : "✕"}</span> {s.label}{s.note ? <span className="note"> — {brief(s.note)}</span> : null}</div>,
              )}
              {m.live && !m.segs.length && <span className="dim">Working…</span>}
              {m.live && m.segs.length > 0 && m.segs[m.segs.length - 1].t === "tool" && <span className="dim"> </span>}
              {m.error && <div className="ai-error">{m.error}</div>}
              {m.changed && !m.live && undoable && i === msgs.length - 1 && (
                <button className="hit" onClick={() => api.undoRedo(false).then((r) => onView(r.view))}><Icon name="undo" size={14} /> Undo all of that</button>
              )}
            </div>
          ),
        )}
        <div ref={end} />
      </div>

      {text.startsWith("/") && !text.includes(" ") && (
        <div className="ai-slash">
          {COMMANDS.filter(([c]) => c.startsWith(text.trim())).map(([c, d]) => <button key={c} className="chip" onClick={() => setText(c + " ")}><b>{c}</b> <span className="dim">{d}</span></button>)}
        </div>
      )}
      {(files.length > 0 || attaching) && (
        <div className="ai-files">
          {files.map((f, i) => (
            <span key={i} className={"ai-file " + f.kind} title={f.error || f.description || f.path}>
              {f.kind === "image" && f.thumb ? <img className="ai-thumb small" src={f.thumb} alt="" /> : <Icon name={f.kind === "media" ? "film" : f.kind === "skill" ? "spark" : "attach"} size={13} />} {f.kind === "skill" ? f.skill : f.name} <span className="dim">· {KIND_LABEL[f.kind]}{f.kind === "image" && f.media !== undefined ? ", also in the library" : ""}{f.error ? ": " + f.error : ""}</span>
              {f.kind === "image" && f.media === undefined && <button className="link" title="Add to library" onClick={() => toLibrary(i)}>+ Library</button>}
              <button className="link" title="Do not send this" onClick={() => setFiles((x) => x.filter((_, k) => k !== i))}>✕</button>
            </span>
          ))}
          {attaching && <span className="dim small">Adding…</span>}
        </div>
      )}
      {question && (
        <div className="ai-question">
          <b>{question.title}</b>
          <pre>{question.detail}</pre>
          <div className="row">
            <button className="btn accent" onClick={() => { invoke("ai_answer", { id: question.id, answer: "once" }); setQuestion(null); }}>{question.kind === "addon" ? "Install" : "Allow once"}</button>
            {question.kind !== "addon" && <button className="btn" onClick={() => { invoke("ai_answer", { id: question.id, answer: "chat" }); setQuestion(null); }}>Allow for this chat</button>}
            <button className="btn" onClick={() => { invoke("ai_answer", { id: question.id, answer: "no" }); setQuestion(null); }}>{question.kind === "addon" ? "Not now" : "Don't allow"}</button>
          </div>
        </div>
      )}
      {(listening || hearing || micError) && (
        <div className={"ai-mic-state" + (micError ? " bad" : "")}>
          {listening ? <>● Listening… {listenSecs}s — click the microphone again when you are done <button className="link" onClick={() => { setListening(false); invoke("ai_listen_stop", { discard: true }).catch(() => {}); }}>Cancel</button></> : hearing ? "Writing down what you said…" : micError}
        </div>
      )}
      <StyleChips chosen={style} onChoose={(s) => { setStyle(s); if (s) box.current?.focus(); }} onMore={() => setGallery(true)} />
      {gallery && <StyleGallery chosen={style} onPick={(s) => { setStyle(s); box.current?.focus(); }} onClose={() => setGallery(false)} />}
      <form className="ask" onSubmit={(e) => { e.preventDefault(); send(text); }}>
        <textarea
          ref={box}
          rows={2}
          value={text}
          placeholder={style ? `What should Lara make in the “${style.name}” style? (or just Send)` : "What do you want to do?"}
          onChange={(e) => setText(e.target.value)}
          onPaste={(e) => {
            const pasted = Array.from(e.clipboardData?.files || []);
            if (pasted.length) { e.preventDefault(); pasteFiles(pasted); }
          }}
          onKeyDown={(e) => { if (e.key === "Enter" && !e.shiftKey) { e.preventDefault(); send(text); } }}
        />
        <div className="ai-tools">
          <div className="ai-attach">
            <button type="button" className="btn icon" title="Attach files" disabled={busy || attaching} onClick={() => setAttachMenu(!attachMenu)}><Icon name="attach" size={16} /></button>
            {attachMenu && (
              <div className="ai-attach-menu">
                <button className="link" type="button" onClick={() => pickFiles(false)}>Files…</button>
                <button className="link" type="button" onClick={() => pickFiles(true)}>A skill folder…</button>
              </div>
            )}
          </div>
          <button type="button" className="btn icon" title="Enhance prompt" disabled={busy || enhancing || !text.trim()} onClick={enhance}><Icon name={enhancing ? "spark" : "wand"} size={16} /></button>
          <button type="button" className={"btn icon" + (listening ? " rec" : "")} title={listening ? "Stop and write it down" : "Dictate"} disabled={busy || hearing} onClick={mic}><Icon name={listening ? "stop" : "mic"} size={16} /></button>
          <span className="spacer" />
          <button type="button" className={"btn icon plan" + (planMode ? " on" : "")} title="Plan first: Lara shows a plan to approve before changing anything" disabled={busy} onClick={() => send("/plan")}>Plan</button>
          {busy ? <button className="btn" type="button" onClick={() => invoke("ai_stop")}>Stop</button> : <button className="btn accent" type="submit" disabled={(!text.trim() && !files.length && !style) || listening || hearing}>Send</button>}
        </div>
      </form>
    </div>
  );
}
