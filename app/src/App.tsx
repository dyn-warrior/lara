import { AccountButton, AccountDialog, Welcome, type AccountState } from "./Account";
import { AddonsWindow } from "./Addons";
import { AddonJobs } from "./AddonJobs";
import Discover from "./Discover";
import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open, save } from "@tauri-apps/plugin-dialog";
import { api, clock, Cmd, decodeFrame, sec, View } from "./api";
import { Icon, Logo } from "./icons";
import Timeline, { forgetMedia, thumbUrl } from "./Timeline";
import { Action, Palette, ParamForm, needsForm, score } from "./Palette";
import { AREAS, MenuAreas, ToolGrid, ToolsContext, areaCmds } from "./Tools";
import { ThemeButton } from "./Theme";
import Board from "./Board";
import Props from "./Props";
import Export from "./Export";
import Mixer from "./Mixer";
import ColourBox, { ColourClips, Scopes } from "./Colour";
import Studio3D from "./Studio3D";
import { MaskOverlay } from "./Graphics";
import { CameraGrid, MulticamMaker, currentMulticam } from "./Multicam";
import { SendModal } from "./Interchange";
import Ask from "./Ask";
import { bindingsFor, fromEvent, isMac, keyText } from "./keys";
import { JobsChip, LinkDialog, PrefsDialog, ProjectDialog, ShortcutsDialog } from "./Library";
import Assets from "./Assets";
import Home, { Start } from "./Home";
import { AnnotateBar, AnnotateLayer, Mark } from "./Annotate";
import { onSaveFirst, UpdateButton, UpdateNotice } from "./Updates";
import type { SettingsPage } from "./AiSettings";

const MEDIA_TYPES = ["mp4", "mov", "mkv", "avi", "webm", "m4v", "mp3", "wav", "aac", "m4a", "flac", "ogg", "png", "jpg", "jpeg", "webp", "bmp", "gif", "tif", "tiff"];
const mmss = (s: number) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, "0")}`;

export default function App() {
  const [view, setView] = useState<View | null>(null);
  const [cmds, setCmds] = useState<Cmd[]>([]);
  // A tool button that needs settings (or asked for its options) opens this form.
  const [formCmd, setFormCmd] = useState<Cmd | null>(null);
  const [proTools, setProTools] = useState<string | null>(null);
  // A Pro tools list closes when the pointer presses anywhere outside it.
  useEffect(() => {
    if (!proTools) return;
    const away = (e: MouseEvent) => { if (!(e.target as HTMLElement).closest(".protools")) setProTools(null); };
    window.addEventListener("mousedown", away);
    return () => window.removeEventListener("mousedown", away);
  }, [proTools]);
  // Edit (the everyday layout) or Colour (the full colour page).
  const [page, setPage] = useState<"edit" | "colour" | "studio" | "discover">("edit");
  // The AI video storyboard open beside the chat (its id), or none.
  const [boardId, setBoardId] = useState<string | null>(null);
  useEffect(() => {
    const open = (e: Event) => { setBoardId((e as CustomEvent).detail.id); setPage("edit"); };
    window.addEventListener("lara-board", open);
    return () => window.removeEventListener("lara-board", open);
  }, []);
  const [playhead, setPlayhead] = useState(0);
  const [playing, setPlaying] = useState(false);
  const [zoom, setZoom] = useState(60);
  /** Zoom so the whole timeline shows, from its start. */
  const fitTimeline = () => {
    const row = document.querySelector(".tl-scroll");
    setZoom(Math.max(4, Math.min(600, ((row?.clientWidth ?? 900) - 24) / Math.max(5, sec(view?.duration ?? 0)))));
    if (row) row.scrollLeft = 0;
  };
  // The Ask Lara panel sits on the right edge, beside Details; it folds to a thin strip.
  const [chatOpen, setChatOpenState] = useState(() => { try { return localStorage.getItem("lara.chat") !== "closed"; } catch { return true; } });
  const setChatOpen = (open: boolean) => { setChatOpenState(open); try { localStorage.setItem("lara.chat", open ? "open" : "closed"); } catch { /* not kept */ } };
  const [ratioMenu, setRatioMenu] = useState(false);
  const stageRef = useRef<HTMLDivElement>(null);
  // The picture clips the picture tools act on: the selected ones on picture tracks, and the picture of a selected
  // sound clip (choosing a clip's sound and pressing Mirror means its picture).
  const pictureSel = useMemo(() => {
    if (!view) return [] as number[];
    const onVideo = new Set(view.project.seq.tracks.filter((t) => t.kind === "video").flatMap((t) => t.clips.map((c) => c.id)));
    const all = view.project.seq.tracks.flatMap((t) => t.clips);
    const out = new Set<number>();
    for (const id of view.selection) {
      if (onVideo.has(id)) out.add(id);
      else { const c = all.find((x) => x.id === id); if (c?.link != null && onVideo.has(c.link)) out.add(c.link); }
    }
    return [...out];
  }, [view]);

  // Full screen for the player: the window goes full screen and the picture fills it (Esc or double-click leaves).
  // The browser's own element full screen is refused inside the app's window ("not granted").
  const [full, setFull] = useState(false);
  const setFullScreen = useCallback((on: boolean) => { setFull(on); getCurrentWindow().setFullscreen(on).catch(() => {}); }, []);
  const [palette, setPalette] = useState<null | { start?: Cmd }>(null);
  const [exporting, setExporting] = useState(false);
  const [mixer, setMixer] = useState(false);
  const [scopes, setScopes] = useState(false);
  const [menu, setMenu] = useState(false);
  const [toast, setToast] = useState<{ text: string; bad: boolean } | null>(null);
  const [veil, setVeil] = useState(false);
  const canvas = useRef<HTMLCanvasElement>(null);
  const playingRef = useRef(false);
  const viewRef = useRef<View | null>(null);
  viewRef.current = view;
  const playheadRef = useRef(0);
  playheadRef.current = playhead;
  const [makingMulticam, setMakingMulticam] = useState(false);
  const [sending, setSending] = useState(false);
  const [dialog, setDialog] = useState<null | "link" | "keys" | "prefs" | "project" | "about">(null);
  const [missing, setMissing] = useState(0);
  // The home screen comes first; a project opened from Explorer (or brought back) goes straight to the editor.
  const [home, setHome] = useState(true);
  const [account, setAccount] = useState<AccountState | null>(null);
  const [addons, setAddons] = useState<{ first: boolean; essential?: boolean; done?: () => void } | null>(null);
  const [accountOpen, setAccountOpen] = useState(false);
  // The settings window belongs to the chat, so the chat is shown with it.
  const openSettings = (page: SettingsPage) => { setHome(false); setChatOpen(true); setTimeout(() => window.dispatchEvent(new CustomEvent("lara-ai-settings", { detail: page })), 50); };
  // At start, once the welcome screen is done: if Lara is missing a program it needs (FFmpeg), offer the essential add-ons.
  const checkedNeeds = useRef(false);
  // "Connect" on the welcome screen: the settings open after that, one window at a time.
  const connectNext = useRef(false);
  const openAi = () => { if (connectNext.current) { connectNext.current = false; window.dispatchEvent(new Event("lara-ai-settings")); } };
  useEffect(() => {
    if (!account || account.mode === "" || checkedNeeds.current) return;
    checkedNeeds.current = true;
    // Also once on a new computer: the essential add-ons (programs and core skills) in one click.
    invoke<{ video: boolean; essentialsOffered: boolean }>("addons", { action: "needs", p: null }).then((n) => {
      if (!n.video || !n.essentialsOffered) { setAddons({ first: false, essential: true, done: openAi }); invoke("addons", { action: "markEssentials", p: null }).catch(() => {}); }
      else openAi();
    }).catch(openAi);
  }, [account]);
  useEffect(() => { invoke<AccountState>("account_state").then(setAccount).catch(() => {}); }, []);
  const homeDecided = useRef(false);
  // Drawing on the preview to tell Lara what to change.
  const [annot, setAnnot] = useState(false);
  const [marks, setMarks] = useState<Mark[]>([]);
  const [markTool, setMarkTool] = useState<Mark["tool"]>("box");
  const [editingMark, setEditingMark] = useState<number | null>(null);
  // The colour panel's eyedropper: the next click on the picture picks a colour.
  const [picking, setPicking] = useState(false);
  useEffect(() => {
    const on = () => setPicking(true), off = () => setPicking(false);
    window.addEventListener("lara-pick-colour", on);
    window.addEventListener("lara-pick-cancel", off);
    return () => { window.removeEventListener("lara-pick-colour", on); window.removeEventListener("lara-pick-cancel", off); };
  }, []);
  const pickAt = (e: React.MouseEvent) => {
    const cv = canvas.current;
    setPicking(false);
    if (!cv) return;
    const r = cv.getBoundingClientRect();
    const k = Math.min(r.width / cv.width, r.height / cv.height);
    const x = Math.floor((e.clientX - (r.left + (r.width - cv.width * k) / 2)) / k), y = Math.floor((e.clientY - (r.top + (r.height - cv.height * k) / 2)) / k);
    if (x < 0 || y < 0 || x >= cv.width || y >= cv.height) return;
    const d = cv.getContext("2d")!.getImageData(Math.max(0, x - 2), Math.max(0, y - 2), 5, 5).data;
    let [R, G, B, n] = [0, 0, 0, 0];
    for (let i = 0; i < d.length; i += 4) { R += d[i]; G += d[i + 1]; B += d[i + 2]; n++; }
    window.dispatchEvent(new CustomEvent("lara-picked-colour", { detail: { r: R / n, g: G / n, b: B / n } }));
  };

  const say = useCallback((text: string, bad = false) => {
    setToast({ text, bad });
    window.clearTimeout((say as any).t);
    (say as any).t = window.setTimeout(() => setToast(null), bad ? 6000 : 3500);
  }, []);

  // ---- preview ----
  const gate = useRef({ busy: false, next: null as null | (() => Promise<ArrayBuffer>) });
  const show = useCallback(async (get: () => Promise<ArrayBuffer>) => {
    const g = gate.current;
    if (g.busy) { g.next = get; return; }
    g.busy = true;
    try {
      const f = await decodeFrame(await get());
      const cv = canvas.current;
      if (f && cv) {
        if (cv.width !== f.bitmap.width || cv.height !== f.bitmap.height) { cv.width = f.bitmap.width; cv.height = f.bitmap.height; }
        cv.getContext("2d")!.drawImage(f.bitmap, 0, 0);
        f.bitmap.close();
      }
    } catch (e) {
      /* a missing frame is not worth interrupting the person */
    } finally {
      g.busy = false;
    }
    if (g.next) { const n = g.next; g.next = null; show(n); }
  }, []);

  const take = useCallback((v: View) => {
    setView(v);
    if (!playingRef.current) setPlayhead(sec(v.playhead));
  }, []);

  const exec = useCallback(async (id: string, params: Record<string, unknown> = {}) => {
    try {
      const r = await api.run(id, params);
      take(r.view);
      return r.result;
    } catch (e) {
      say(String(e), true);
      return null;
    }
  }, [take, say]);
  // Every command as a button (Tools tab, menu, Pro tools, More tools): run it on the selection, or ask for its
  // settings first when it needs some or the person asked for its options.
  const tools = useMemo(() => ({ cmds, run: (c: Cmd, withOptions = false) => { if (needsForm(c) || withOptions) setFormCmd(c); else exec(c.id, {}); } }), [cmds, exec]);

  // Other parts of the window show a message, or hand a request to Ask Lara (which opens the chat).
  useEffect(() => {
    const toastOn = (e: Event) => { const d = (e as CustomEvent).detail; say(d.text, !!d.bad); };
    const askOn = () => { setChatOpen(true); setHome(false); };
    window.addEventListener("lara-toast", toastOn);
    const addonsOn = (e: Event) => setAddons((e as CustomEvent).detail ?? { first: false });
    const discoverOn = () => { setHome(false); setPage("discover"); };
    window.addEventListener("lara-discover", discoverOn);
    window.addEventListener("lara-addons", addonsOn);
    window.addEventListener("lara-ask", askOn);
    return () => { window.removeEventListener("lara-toast", toastOn); window.removeEventListener("lara-ask", askOn); window.removeEventListener("lara-addons", addonsOn); window.removeEventListener("lara-discover", discoverOn); };
  }, [say]);

  // Work in the background (such as making proxies) tells the window when it changed something.
  useEffect(() => {
    const off = listen<View>("view-changed", (e) => setView(e.payload));
    return () => { off.then((f) => f()); };
  }, []);

  useEffect(() => {
    api.view().then((v) => { setView(v); if (!homeDecided.current && v.path) { homeDecided.current = true; setHome(false); } });
    api.commands().then((c) => setCmds(c.filter((x) => x.id !== "project.new")));
  }, []);

  // Work that was not saved last time is offered on the home screen (Continue), not in a box before it.
  const [unsaved, setUnsaved] = useState<{ id: string; name: string; modified: number }[]>([]);
  useEffect(() => {
    api.run("file.recovery-list", {}).then((r) => {
      if (!r.view.dirty && !r.view.project.media.length) setUnsaved(r.result.recoverable ?? []);
    }).catch(() => {});
  }, []);
  const recover = useCallback(async (keep: boolean) => {
    const list = unsaved;
    setUnsaved([]);
    if (!list.length) return;
    if (keep) {
      await api.run("file.recover", { id: list[0].id }).then((x) => { setView(x.view); setHome(false); }).catch((e) => say(String(e), true));
      // The older copies are earlier states of the same work: the one opened replaces them. It is itself deleted once saved.
      for (const old of list.slice(1)) await api.run("file.discard-recovery", { id: old.id }).catch(() => {});
    } else {
      await api.run("file.discard-recovery", { all: true }).catch(() => {});
    }
  }, [unsaved, say]);

  // Files that went missing are noticed when the project opens, the files change and the window comes back.
  const checkMissing = useCallback(() => { api.run("media.find-missing", {}).then((r) => setMissing(r.result.count)).catch(() => {}); }, []);
  useEffect(() => { checkMissing(); }, [view?.project.media.length, view?.path]);
  useEffect(() => { window.addEventListener("focus", checkMissing); return () => window.removeEventListener("focus", checkMissing); }, [checkMissing]);

  useEffect(() => {
    if (view && !playingRef.current) show(api.look);
  }, [view?.revision]);

  const seek = useCallback((s: number) => {
    if (playingRef.current) return;
    const t = Math.max(0, s);
    setPlayhead(t);
    show(() => api.seek(t));
  }, [show]);

  // ---- playback ----
  const stop = useCallback(async () => {
    playingRef.current = false;
    setPlaying(false);
    take(await api.pause());
  }, [take]);

  const togglePlay = useCallback(async () => {
    if (playingRef.current) { await stop(); return; }
    await api.play();
    playingRef.current = true;
    setPlaying(true);
    (async () => {
      while (playingRef.current) {
        const f = await decodeFrame(await api.tick());
        if (!f) break;
        const cv = canvas.current;
        if (cv) {
          if (cv.width !== f.bitmap.width || cv.height !== f.bitmap.height) { cv.width = f.bitmap.width; cv.height = f.bitmap.height; }
          cv.getContext("2d")!.drawImage(f.bitmap, 0, 0);
        }
        f.bitmap.close();
        setPlayhead(f.t);
        await new Promise((r) => requestAnimationFrame(r));
      }
      if (playingRef.current) await stop();
    })();
  }, [stop]);

  // ---- files and projects ----
  const addFiles = useCallback(async (paths?: string[]) => {
    const chosen = paths ?? ((await open({ multiple: true, filters: [{ name: "Videos, sound and pictures", extensions: MEDIA_TYPES }] })) as string[] | null);
    if (!chosen || chosen.length === 0) return;
    const r = await api.importFiles(chosen);
    take(r.view);
    if (r.problems.length) say(r.problems[0], true);
    else say(`Added ${r.added.length} file${r.added.length === 1 ? "" : "s"} to the library.`);
  }, [take, say]);

  const confirmLoss = () => !viewRef.current?.dirty || window.confirm("This project has changes that are not saved. Continue anyway?");
  const newProject = useCallback(async () => { if (confirmLoss()) { forgetMedia(); take(await api.newProject()); } }, [take]);
  const openProject = useCallback(async () => {
    if (!confirmLoss()) return;
    const p = await open({ filters: [{ name: "Lara project", extensions: ["lara"] }] });
    if (!p || Array.isArray(p)) return;
    try { forgetMedia(); take(await api.openProject(p)); } catch (e) { say(String(e), true); }
  }, [take, say]);
  const saveProject = useCallback(async (as = false): Promise<boolean> => {
    try {
      let path: string | undefined;
      if (as || !viewRef.current?.path) {
        const p = await save({ defaultPath: `${viewRef.current?.project.name || "My video"}.lara`, filters: [{ name: "Lara project", extensions: ["lara"] }] });
        if (!p) return false;
        path = p;
      }
      take(await api.saveProject(path));
      say("Saved.");
      return true;
    } catch (e) { say(String(e), true); return false; }
  }, [take, say]);
  // Before the restart that installs an update.
  useEffect(() => onSaveFirst(async () => !viewRef.current?.dirty || saveProject(false)), [saveProject]);

  const openPath = useCallback(async (p: string) => {
    if (!confirmLoss()) return;
    try { forgetMedia(); take(await api.openProject(p)); setHome(false); } catch (e) { say(String(e), true); }
  }, [take, say]);
  const blankProject = useCallback(async (ratio: [number, number] | null) => {
    if (viewRef.current && (viewRef.current.project.media.length || viewRef.current.duration || viewRef.current.path)) {
      if (!confirmLoss()) return false;
      forgetMedia();
      take(await api.newProject());
    }
    if (ratio) await exec("project.settings", { width: ratio[0], height: ratio[1] });
    return true;
  }, [take, exec]);
  const startFromHome = useCallback(async (st: Start) => {
    if (!(await blankProject(st.ratio))) return;
    if (st.files) {
      const chosen = (await open({ multiple: true, filters: [{ name: "Videos, sound and pictures", extensions: MEDIA_TYPES }] })) as string[] | null;
      if (chosen && chosen.length) await addFiles(chosen);
    }
    setHome(false);
    if (!st.text.trim() && !st.style) return;
    setChatOpen(true);
    const files = st.style ? [{ kind: "style", name: st.style.name, style: st.style.slug, path: "" }] : [];
    // The chat is already on screen under the home screen; it sends once it hears this.
    setTimeout(() => window.dispatchEvent(new CustomEvent("lara-ask", { detail: { text: st.text, files } })), 50);
  }, [blankProject, addFiles]);

  useEffect(() => {
    let off: (() => void) | undefined;
    getCurrentWebview().onDragDropEvent((e) => {
      const p = e.payload;
      if (p.type === "enter" || p.type === "over") setVeil(true);
      else if (p.type === "leave") setVeil(false);
      else if (p.type === "drop") {
        setVeil(false);
        // Dropped on the chat: attached to the message. Anywhere else: into the library.
        const at = document.elementFromPoint(p.position.x / window.devicePixelRatio, p.position.y / window.devicePixelRatio);
        const chat = at?.closest(".chat") as HTMLElement | null;
        if (chat && chat.offsetParent !== null) window.dispatchEvent(new CustomEvent("lara-chat-drop", { detail: p.paths }));
        else addFiles(p.paths);
      }
    }).then((f) => (off = f));
    return () => off?.();
  }, [addFiles]);

  useEffect(() => {
    if (!view) return;
    getCurrentWindow().setTitle(`${view.project.name || "Untitled"}${view.dirty ? " •" : ""} - Lara`).catch(() => {});
  }, [view?.project.name, view?.dirty]);

  // ---- tools list for search ----
  const actions: Action[] = useMemo(() => [
    { id: "open", title: "Open project", help: "Open a Lara project file.", group: "Project", keys: "Ctrl+O", run: openProject },
    { id: "new", title: "New project", help: "Start with an empty timeline.", group: "Project", keys: "Ctrl+N", run: newProject },
    { id: "save", title: "Save project", help: "Save your work.", group: "Project", keys: "Ctrl+S", run: () => saveProject(false) },
    { id: "saveas", title: "Save project as", help: "Save under a new name or place.", group: "Project", keys: "Ctrl+Shift+S", run: () => saveProject(true) },
    { id: "files", title: "Add files", help: "Bring videos, sound and pictures into the library.", group: "Library", keys: "Ctrl+I", run: () => addFiles() },
    { id: "export", title: "Export video", help: "Write your finished video to a file.", group: "Project", keys: "Ctrl+E", run: () => setExporting(true) },
    { id: "play", title: "Play or pause", help: "Watch your video.", group: "Playhead", keys: "Space", run: togglePlay },
    { id: "zin", title: "Zoom timeline in", help: "See less time in more detail.", group: "Timeline", keys: "Ctrl+Wheel", run: () => setZoom((z) => Math.min(600, z * 1.5)) },
    { id: "zout", title: "Zoom timeline out", help: "See more time at once.", group: "Timeline", run: () => setZoom((z) => Math.max(4, z / 1.5)) },
    { id: "zfit", title: "Fit the whole video in the timeline", help: "Zoom so everything is visible.", group: "Timeline", run: fitTimeline },
  ], [openProject, newProject, saveProject, addFiles, togglePlay]);

  // ---- keyboard ----
  // Keys come from the engine's list, with what the person changed on top.
  const keyMap = useMemo(() => {
    const m = new Map<string, { cmd: Cmd; panel: string }[]>();
    for (const c of cmds) {
      if (needsForm(c)) continue;
      for (const b of bindingsFor(c.keys ?? "", view?.keys, c.id)) {
        const list = m.get(b.keys) ?? [];
        list.push({ cmd: c, panel: b.panel });
        m.set(b.keys, list);
      }
    }
    return m;
  }, [cmds, view?.keys]);
  const hoverPanel = useRef("global");

  useEffect(() => {
    // The welcome screen covers the editor; no key may change the project behind it.
    if (account?.mode === "") return;
    const onKey = (e: KeyboardEvent) => {
      const t = e.target as HTMLElement;
      if (["INPUT", "TEXTAREA", "SELECT"].includes(t.tagName) && !(e.key === "Escape")) {
        if (!((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k")) return;
      }
      const ctrl = e.ctrlKey || e.metaKey, k = e.key.toLowerCase();
      if (ctrl && k === "k") { e.preventDefault(); setPalette((p) => (p ? null : {})); return; }
      if (palette || exporting || home || document.querySelector(".modal, .modal-veil, .ai-modal")) return;
      if (annot && k === "escape") { setAnnot(false); setEditingMark(null); return; }
      if (picking && k === "escape") { setPicking(false); return; }
      if (/^[1-9]$/.test(e.key) && !e.altKey && !e.shiftKey) {
        // With a multicam clip in view, the number keys are the camera buttons.
        const v = viewRef.current;
        const clip = v ? currentMulticam(v, playheadRef.current) : undefined;
        if (v && clip) {
          e.preventDefault();
          const camera = Number(e.key), time = playheadRef.current;
          if (v.mcRec && v.mcRec[0] === clip.id) exec("multicam.cut", { camera, time });
          else exec(ctrl ? "multicam.switch-angle" : "multicam.cut-to-camera", { clip: clip.id, camera, time });
          return;
        }
      }
      if (k === "escape") { setMenu(false); setMixer(false); setScopes(false); if (full) setFullScreen(false); }
      if (ctrl && k === "s") { e.preventDefault(); saveProject(e.shiftKey); return; }
      if (ctrl && k === "o") { e.preventDefault(); openProject(); return; }
      if (ctrl && k === "n") { e.preventDefault(); newProject(); return; }
      if (ctrl && k === "e") { e.preventDefault(); setExporting(true); return; }
      if (ctrl && k === "i") { e.preventDefault(); addFiles(); return; }
      if (ctrl && k === "y") { e.preventDefault(); exec("edit.redo"); return; }
      if (k === " ") { e.preventDefault(); togglePlay(); return; }
      if (k === "backspace") { e.preventDefault(); exec("clip.delete"); return; }
      if ((k === "arrowleft" || k === "arrowright") && !ctrl) {
        e.preventDefault();
        if (!playingRef.current) exec("playhead.step", { frames: (k === "arrowleft" ? -1 : 1) * (e.shiftKey ? 10 : 1) });
        return;
      }
      const pressed = fromEvent(e);
      const options = pressed ? keyMap.get(pressed) : undefined;
      // A key made for the panel under the pointer beats one that works everywhere.
      const hit = options?.find((x) => x.panel === hoverPanel.current) ?? options?.find((x) => x.panel === "global");
      if (hit) { e.preventDefault(); if (!playingRef.current || !hit.cmd.edits) exec(hit.cmd.id); }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [keyMap, palette, exporting, exec, togglePlay, saveProject, openProject, newProject, addFiles, home, annot, picking, full, setFullScreen, account?.mode]);

  if (!view) return <div className="empty">Starting Lara…</div>;
  const seq = view.project.seq;
  const fps = seq.fps.num / seq.fps.den;
  const empty = view.project.media.length === 0 && view.duration === 0;
  // The clip the Colour page grades: the chosen picture clip, else the top picture under the playhead.
  const colourClip = (() => {
    const all = view.project.seq.tracks.filter((t) => t.kind === "video");
    const byId = (id: number) => all.flatMap((t) => t.clips).find((c) => c.id === id);
    if (pictureSel.length) return byId(pictureSel[0]) ?? null;
    const at = Math.round(playhead * view.tps);
    for (const t of all) { const c = t.clips.find((c) => c.media != null && !c.text && c.start <= at && at < c.start + c.dur); if (c) return c; }
    return null;
  })();

  const ratios: [string, number, number][] = [["16:9", 1920, 1080], ["9:16", 1080, 1920], ["1:1", 1080, 1080], ["4:5", 1080, 1350], ["4:3", 1440, 1080], ["21:9", 2560, 1080]];
  const ratioNow = ratios.find(([, w, h]) => w * seq.height === h * seq.width)?.[0] ?? `${seq.width}×${seq.height}`;
  const zoomPos = Math.log(zoom / 4) / Math.log(600 / 4);

  return (
    <ToolsContext.Provider value={tools}>
    <div className={"app" + (chatOpen ? " chat-open" : " chat-folded") + (page === "colour" ? " page-colour" : "")}>
      <div className="top">
        <button className="brand" onClick={() => setHome(true)} title="Home"><Logo size={28} /> Lara</button>
        <button className="ibtn" onClick={() => setHome(true)} title="Home"><Icon name="home" size={17} /></button>
        <div className="menu">
          <button className={"tbtn" + (menu ? " on" : "")} onClick={() => setMenu(!menu)}><Icon name="menu" size={16} /> Menu</button>
          {menu && (
            <div className="menu-pop" onMouseLeave={() => setMenu(false)} onClick={() => setMenu(false)}>
              <div className="mgroup">Project</div>
              <button onClick={newProject}>New project <small>{keyText("Ctrl+N")}</small></button>
              <button onClick={openProject}>Open… <small>{keyText("Ctrl+O")}</small></button>
              <button onClick={() => saveProject(false)}>Save <small>{keyText("Ctrl+S")}</small></button>
              <button onClick={() => saveProject(true)}>Save as… <small>{keyText("Ctrl+Shift+S")}</small></button>
              <button onClick={async () => { const p = await save({ defaultPath: `${view.project.name || "Untitled"} copy.lara`, filters: [{ name: "Lara project", extensions: ["lara"] }] }); if (p) { const r = await exec("file.save-copy", { path: p }); if (r) say("Saved a copy."); } }}>Save a copy…</button>
              <button onClick={() => setDialog("project")}>Project details…</button>
              <button onClick={() => exec("file.new-sequence")}>New sequence</button>
              <div className="mgroup">Media</div>
              <button onClick={() => addFiles()}>Import media… <small>{keyText("Ctrl+I")}</small></button>
              <button onClick={() => setDialog("link")}>Relink missing media…</button>
              <div className="mgroup">Output</div>
              <button onClick={() => setExporting(true)}>Export… <small>{keyText("Ctrl+E")}</small></button>
              <button onClick={async () => { const p = await save({ defaultPath: `${view.project.name || "Untitled"} still.png`, filters: [{ name: "Picture", extensions: ["png", "jpg", "tif", "bmp"] }] }); if (p) { const ext = p.split(".").pop()!.toLowerCase(); const r = await exec("file.export-frame", { path: p, time: playhead, format: ({ jpg: "jpeg", tif: "tiff" } as Record<string, string>)[ext] ?? ext }); if (r) say("Saved the picture."); } }}>Export still frame…</button>
              <button onClick={() => setSending(true)}>Send to another editor (XML, EDL, AAF)…</button>
              <div className="mgroup">Every tool, by area</div>
              <div onClick={(e) => e.stopPropagation()}><MenuAreas onDone={() => setMenu(false)} /></div>
              <div className="mgroup">Lara</div>
              <button onClick={() => setPalette({})}>All tools and commands… <small>{keyText("Ctrl+K")}</small></button>
              <button onClick={() => setDialog("keys")}>Keyboard shortcuts…</button>
              <button onClick={() => setDialog("prefs")}>Preferences…</button>
              <button onClick={() => openSettings("updates")}>Check for updates…</button>
              <button onClick={() => setDialog("about")}>About Lara…</button>
            </div>
          )}
        </div>
        <span className="tsep" />
        <button className="ibtn" disabled={!view.canUndo} onClick={() => exec("edit.undo")} title={keyText(view.undoLabel ? `Undo: ${view.undoLabel} (Ctrl+Z)` : "Undo (Ctrl+Z)")}><Icon name="undo" size={17} /></button>
        <button className="ibtn" disabled={!view.canRedo} onClick={() => exec("edit.redo")} title={keyText(view.redoLabel ? `Redo: ${view.redoLabel} (Ctrl+Shift+Z)` : "Redo (Ctrl+Shift+Z)")}><Icon name="redo" size={17} /></button>
        <div className="spacer" />
        <div className="pages" title="Edit">
          <button className={page === "edit" ? "on" : ""} onClick={() => setPage("edit")}><Icon name="scissors" size={14} /> Edit</button>
          <button className={page === "colour" ? "on" : ""} onClick={() => setPage("colour")}><Icon name="colour" size={14} /> Colour</button>
          <button className={page === "studio" ? "on" : ""} onClick={() => setPage("studio")} title="3D Studio"><Icon name="cube" size={14} /> 3D Studio</button>
          <button className={page === "discover" ? "on" : ""} onClick={() => setPage("discover")} title="Discover"><Icon name="globe" size={14} /> Discover</button>
          <button onClick={() => invoke("open_web", { url: "https://www.google.com/" }).catch(() => {})} title="Lara browser"><Icon name="search" size={14} /> Browser</button>
        </div>
        <div className="title-center">
          <input className="name" value={view.project.name} onChange={(e) => setView({ ...view, project: { ...view.project, name: e.target.value } })} onBlur={(e) => exec("project.rename", { name: e.target.value || "Untitled" })} onKeyDown={(e) => e.key === "Enter" && (e.target as HTMLInputElement).blur()} title="Project name" />
          <span className={"savestate" + (view.dirty ? " dirty" : "")} onClick={() => view.dirty && saveProject(false)} title={view.dirty ? keyText("Save (Ctrl+S)") : undefined}>{view.dirty ? "Unsaved" : view.path ? "Saved" : ""}</span>
        </div>
        <div className="spacer" />
        <ThemeButton />
        <button className="search-btn" onClick={() => setPalette({})} title="Find any tool or command"><Icon name="search" size={14} /> Search tools <kbd>{isMac ? "⌘K" : "Ctrl K"}</kbd></button>
        <JobsChip exec={exec} />
        <UpdateButton />
        <button className={"tbtn ask" + (chatOpen ? " on" : "")} onClick={() => setChatOpen(!chatOpen)} title={chatOpen ? "Hide Ask Lara" : "Show Ask Lara, the AI editor"}><Icon name="ai" size={16} /> Ask Lara</button>
        <button className="btn accent" onClick={() => setExporting(true)}><Icon name="export" size={15} /> Export</button>
      </div>

      <div className="lib" onMouseEnter={() => (hoverPanel.current = "library")} onMouseLeave={() => (hoverPanel.current = "global")}>
        {page === "colour" ? <ColourClips view={view} exec={exec} current={colourClip?.id ?? null} /> : <Assets view={view} exec={exec} say={say} playhead={playhead} missing={missing} openLink={() => setDialog("link")} addFiles={() => addFiles()} multicam={() => setMakingMulticam(true)} />}
      </div>

      <div className="prev" onMouseEnter={() => (hoverPanel.current = "viewer")} onMouseLeave={() => (hoverPanel.current = "global")}>
        <div className="panel-title"><span>Player</span>{view.source && <span className="dim small">Source monitor open</span>}</div>
        {view.source && <SourceBar view={view} exec={exec} />}
        <div className={"stage" + (full ? " full" : "")} ref={stageRef} onDoubleClick={() => full && setFullScreen(false)} style={currentMulticam(view, playhead) && !view.mc.preview ? { display: "none" } : undefined}><canvas ref={canvas} width={960} height={540} />{!annot && !empty && !playing && <button className="mark-cta" onClick={() => { setAnnot(true); setEditingMark(null); }} title="Mark what to change"><Icon name="pen" size={14} /> Mark & tell Lara</button>}<MaskOverlay view={view} exec={exec} playhead={playhead} canvas={canvas} />{annot && !playing && <AnnotateLayer view={view} playhead={playhead} canvas={canvas} marks={marks} setMarks={setMarks} tool={markTool} editing={editingMark} setEditing={setEditingMark} />}{picking && <div className="pickveil" onClick={pickAt} title="Click the colour to change"><span>Click the colour to change · Esc to cancel</span></div>}{empty && <div className="stage-empty">Import media on the left, then drag it to the timeline</div>}</div>
        {annot && <AnnotateBar view={view} playhead={playhead} marks={marks} setMarks={setMarks} tool={markTool} setTool={setMarkTool} setEditing={setEditingMark} seek={seek} onClose={() => { setAnnot(false); setEditingMark(null); }} say={say} />}
        {currentMulticam(view, playhead) && <CameraGrid view={view} exec={exec} playhead={playhead} playing={playing} />}
        <div className="transport">
          <div className="tleft"><span className="tc">{clock(playhead, fps)}</span><span className="tc dim">/ {clock(sec(view.duration), fps)}</span></div>
          <div className="tmid">
            <button className="ibtn" title="Go to start (Home)" onClick={() => exec("playhead.start")}><Icon name="skipS" size={16} /></button>
            <button className="ibtn" title="Back one frame (←)" onClick={() => exec("playhead.step", { frames: -1 })}><Icon name="chevL" size={16} /></button>
            <button className="round" onClick={togglePlay} title="Play or pause (Space)"><Icon name={playing ? "pause" : "play"} size={18} /></button>
            <button className="ibtn" title="Forward one frame (→)" onClick={() => exec("playhead.step", { frames: 1 })}><Icon name="chevR" size={16} /></button>
            <button className="ibtn" title="Go to end (End)" onClick={() => exec("playhead.end")}><Icon name="skipE" size={16} /></button>
          </div>
          <div className="tright">
            <div className="menu">
              <button className={"tbtn small" + (ratioMenu ? " on" : "")} onClick={() => setRatioMenu(!ratioMenu)} title="Canvas shape"><Icon name="ratio" size={14} /> <span className="lbl">{ratioNow}</span></button>
              {ratioMenu && (
                <div className="menu-pop up" onMouseLeave={() => setRatioMenu(false)} onClick={() => setRatioMenu(false)}>
                  {ratios.map(([label, w, h]) => <button key={label} onClick={() => exec("project.settings", { width: w, height: h })}>{label} <small>{w} × {h}</small></button>)}
                </div>
              )}
            </div>
            <button className={"tbtn small" + (annot ? " on" : "")} onClick={async () => { if (!annot && playingRef.current) await stop(); setAnnot(!annot); setEditingMark(null); }} title="Mark what to change"><Icon name="pen" size={14} /> <span className="lbl">Mark{marks.length ? ` (${marks.length})` : ""}</span></button>
            <button className={"tbtn small" + (scopes ? " on" : "")} onClick={() => setScopes(!scopes)} title="Colour scopes: waveform, parade, histogram, vectorscope"><Icon name="scope" size={14} /> <span className="lbl">Scopes</span></button>
            <button className="ibtn" title="Full screen" onClick={() => setFullScreen(!full)}><Icon name="full" size={15} /></button>
          </div>
        </div>
      </div>

      <div className="side">
        {page === "colour" ? (
          <div className="scroll colour-scopes"><Scopes revision={view.revision} playhead={playhead} onClose={() => setPage("edit")} /></div>
        ) : (
          <>
            <div className="panel-title"><span>Details</span></div>
            <div className="scroll"><Props view={view} exec={exec} playhead={playhead} /></div>
          </>
        )}
      </div>

      <div className={"chatcol" + (chatOpen ? "" : " folded")}>
        {!chatOpen && (
          <button className="chat-strip" onClick={() => setChatOpen(true)} title="Open Ask Lara, the AI editor">
            <Icon name="chevL" size={14} />
            <Icon name="ai" size={16} />
            <span>Ask Lara</span>
          </button>
        )}
        <Ask view={view} onView={setView} hidden={!chatOpen} onFold={() => setChatOpen(false)} />
      </div>

      <div className="time" onMouseEnter={() => (hoverPanel.current = "timeline")} onMouseLeave={() => (hoverPanel.current = "global")}>
        <div className="tl-bar">
          <button className="ibtn" onClick={() => exec("clip.split")} title="Split at the playhead (S)"><Icon name="scissors" size={17} /></button>
          <button className="ibtn" onClick={() => exec("edit.ripple-delete-head")} title="Delete left: from the clip start to the playhead (Q)"><Icon name="splitL" size={17} /></button>
          <button className="ibtn" onClick={() => exec("trim.ripple-next")} title="Delete right: from the playhead to the clip end (W)"><Icon name="splitR" size={17} /></button>
          <button className="ibtn" onClick={() => exec("clip.delete")} title="Delete (Delete)"><Icon name="trash" size={17} /></button>
          <span className="sep" />
          <button className="ibtn" onClick={() => exec("clip.duplicate")} title={keyText("Duplicate (Ctrl+D)")}><Icon name="copy" size={17} /></button>
          <button className="ibtn" onClick={() => exec("clip.insert-frame-hold-segment")} title="Freeze frame at the playhead"><Icon name="freeze" size={17} /></button>
          <button className="ibtn" disabled={!pictureSel.length} onClick={() => exec("effect.add", { kind: "flip_horizontal", clips: pictureSel })} title={pictureSel.length ? "Mirror the selected clip" : "Mirror: select a picture clip first"}><Icon name="flip" size={17} /></button>
          <button className="ibtn" disabled={!pictureSel.length} onClick={() => exec("effect.add", { kind: "crop", clips: pictureSel })} title={pictureSel.length ? "Crop the selected clip (settings in Details → Effects)" : "Crop: select a picture clip first"}><Icon name="crop" size={17} /></button>
          <button className="ibtn" onClick={() => exec("marker.add")} title="Add a marker (M)"><Icon name="marker" size={17} /></button>
          <span className="sep" />
          {/* The deeper editing tools: trimming modes, In and Out, markers, tracks, sequences. */}
          {[["trim", "Trim"], ["timeline", "Timeline"], ["markers", "Markers"], ["play", "Source"]].map(([id, label]) => (
            <div key={id} className="protools">
              <button className={"tbtn small" + (proTools === id ? " on" : "")} onClick={() => setProTools(proTools === id ? null : id)} title={`All ${label.toLowerCase()} tools`}>{label} <Icon name="chevD" size={12} /></button>
              {proTools === id && (
                <div className="pt-pop" onMouseLeave={() => setProTools(null)} onClick={(e) => { if ((e.target as HTMLElement).closest(".tb-main, .tb-more")) setProTools(null); }}>
                  <ToolGrid cmds={areaCmds(cmds, AREAS.find((a) => a.id === id)!.groups)} />
                </div>
              )}
            </div>
          ))}
          <span className="spacer" />
          <button className={"ibtn" + (view.project.snapTogether ? " on" : "")} onClick={() => exec("timeline.snap-together")} title={`Ripple: removing a clip closes the gap (${view.project.snapTogether ? "on" : "off"})`}><Icon name="link" size={17} /></button>
          <button className={"ibtn" + (view.snapping ? " on" : "")} onClick={() => exec("timeline.snapping")} title={`Snapping: edges stick to cuts, markers and the playhead (N) (${view.snapping ? "on" : "off"})`}><Icon name="magnet" size={17} /></button>
          <span className="sep" />
          <button className={"tbtn small" + (mixer ? " on" : "")} onClick={() => setMixer(!mixer)} title="Faders, submixes and track effects"><Icon name="sliders" size={15} /> Mixer</button>
          <button className="tbtn small" onClick={() => exec("track.add", { kind: "video" })} title="Add a video track"><Icon name="plus" size={14} /> Video track</button>
          <button className="tbtn small" onClick={() => exec("track.add", { kind: "audio" })} title="Add an audio track"><Icon name="plus" size={14} /> Audio track</button>
          <span className="sep" />
          <button className="ibtn" onClick={() => setZoom((z) => Math.max(4, z / 1.4))} title="Zoom out (-)"><Icon name="zoomOut" size={16} /></button>
          <input className="zoomer" type="range" min={0} max={1} step={0.01} value={zoomPos} onChange={(e) => setZoom(4 * Math.pow(600 / 4, Number(e.target.value)))} title="Timeline zoom" />
          <button className="ibtn" onClick={() => setZoom((z) => Math.min(600, z * 1.4))} title="Zoom in (+)"><Icon name="zoomIn" size={16} /></button>
          <button className="ibtn" onClick={fitTimeline} title="Fit the whole timeline"><Icon name="fit" size={16} /></button>
        </div>
        {(() => {
          const pr = view.project;
          const names: Record<number, string> = { [pr.seq.id ?? 0]: pr.seq.name || "Sequence 01" };
          (pr.others ?? []).forEach((o) => { names[o.id] = o.name; });
          const tabs = pr.tabs && pr.tabs.length ? pr.tabs : [pr.seq.id ?? 0];
          if (tabs.length < 2 && !(pr.others ?? []).length) return null;
          return (
            <div className="seqtabs">
              {tabs.map((id) => (
                <div key={id} className={"seqtab" + (id === pr.seq.id ? " on" : "")} onClick={() => id !== pr.seq.id && exec("sequence.open", { item: id })}>
                  <span>{names[id] ?? "Sequence"}</span>
                  {tabs.length > 1 && <button className="x" title="Close this tab" onClick={(e) => { e.stopPropagation(); exec("sequence.close", { item: id }); }}>×</button>}
                </div>
              ))}
              <button className="seqtab add" title="Make a new sequence" onClick={() => exec("file.new-sequence")}>+</button>
            </div>
          );
        })()}
        <Timeline view={view} playhead={playhead} zoom={zoom} setZoom={setZoom} seek={seek} exec={exec} play={playing} />
      </div>
      {page === "colour" && (
        <div className="colour-bottom">
          {colourClip ? <ColourBox key={colourClip.id} clip={colourClip} view={view} exec={exec} playhead={playhead} wide /> : <div className="empty">Click a clip in the timeline to grade it.</div>}
        </div>
      )}

      {page === "studio" && <Studio3D playhead={playhead} say={say} onClose={() => setPage("edit")} />}
      {page === "discover" && <Discover onClose={() => setPage("edit")} />}
      {scopes && <Scopes revision={view.revision} playhead={playhead} onClose={() => setScopes(false)} />}
      {mixer && <Mixer view={view} exec={exec} playhead={playhead} onClose={() => setMixer(false)} />}
      {palette && <Palette cmds={cmds} actions={actions} view={view} start={palette.start} onClose={() => setPalette(null)} onRun={(id, p) => exec(id, p)} />}
      {makingMulticam && <MulticamMaker view={view} exec={exec} playhead={playhead} onClose={() => setMakingMulticam(false)} />}
      {dialog === "link" && <LinkDialog exec={exec} refresh={checkMissing} onClose={() => setDialog(null)} />}
      {dialog === "keys" && <ShortcutsDialog exec={exec} say={say} onClose={() => setDialog(null)} />}
      {dialog === "prefs" && <PrefsDialog exec={exec} onClose={() => setDialog(null)} />}
      {dialog === "about" && <AboutDialog onClose={() => setDialog(null)} />}
      {dialog === "project" && <ProjectDialog exec={exec} view={view} onClose={() => setDialog(null)} />}
      {sending && <SendModal exec={exec} name={view.project.name || "Untitled"} onClose={() => setSending(false)} />}
      {exporting && <Export view={view} exec={exec} onClose={() => setExporting(false)} toast={say} />}
      {veil && <div className="dropveil">Drop to add to your library</div>}
      {home && <Home unsaved={unsaved[0] ?? null} onRecover={recover} canGoBack={view.project.media.length || view.duration || view.path ? view.project.name || "Untitled" : null} onBack={() => setHome(false)} onStart={startFromHome}
        onNew={async (r) => { if (await blankProject(r)) setHome(false); }} onOpen={async () => { await openProject(); if (viewRef.current?.path) setHome(false); }} onOpenPath={openPath} />}
      {boardId && <Board id={boardId} onClose={() => setBoardId(null)} />}
      {formCmd && <ParamForm cmd={formCmd} view={view} onBack={() => setFormCmd(null)} onClose={() => setFormCmd(null)} onRun={(id, p) => exec(id, p)} />}
      {account && account.mode !== "" && <AccountButton state={account} onChange={setAccount} onOpen={() => setAccountOpen(true)}
        onKeys={() => openSettings("chat")}
        onConnect={() => openSettings("apps")}
        onAddons={() => setAddons({ first: false })} />}
      <AddonJobs />
      {addons && <AddonsWindow first={addons.first} essential={addons.essential} onClose={() => { addons.done?.(); setAddons(null); }} />}
      {accountOpen && account?.mode === "account" && account.user && <AccountDialog state={account} onChange={(s) => { setAccount(s); if (s.mode !== "account") setAccountOpen(false); }} onClose={() => setAccountOpen(false)} />}
      {account && account.mode === "" && <Welcome onDone={(s, connect) => { connectNext.current = !!connect; setAccount(s); }} />}
      <UpdateNotice dirty={view.dirty} hold={!account || account.mode === ""} />
      {toast && <div className={"toast" + (toast.bad ? " bad" : "")}>{toast.text}</div>}
    </div>
    </ToolsContext.Provider>
  );
}

function SourceBar({ view, exec }: { view: View; exec: (id: string, p?: Record<string, unknown>) => Promise<any> }) {
  const src = view.source!;
  const m = view.project.media.find((x) => x.id === src.media);
  const [pic, setPic] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    if (m && m.kind !== "audio") thumbUrl(m.id, sec(src.playhead), 90, m.path).then((u) => live && setPic(u)).catch(() => {});
    return () => { live = false; };
  }, [m?.id, Math.round(src.playhead / 70560000)]);
  if (!m) return null;
  const len = Math.max(0.1, sec(m.duration));
  return (
    <div className="sourcebar">
      <div className="spic" style={pic ? { backgroundImage: `url(${pic})` } : undefined} />
      <div style={{ flex: 1, minWidth: 0 }}>
        <div style={{ fontWeight: 600, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>Source: {m.name}</div>
        <input type="range" min={0} max={len} step={0.04} value={sec(src.playhead)} style={{ width: "100%" }} onChange={(e) => exec("viewer.set-playhead", { seconds: Number(e.target.value) })} />
        <div className="chips">
          <button className="chip" onClick={() => exec("viewer.mark-in")}>In {src.markIn != null ? sec(src.markIn).toFixed(1) : "—"}</button>
          <button className="chip" onClick={() => exec("viewer.mark-out")}>Out {src.markOut != null ? sec(src.markOut).toFixed(1) : "—"}</button>
          <button className="chip" onClick={() => exec("viewer.insert")}>Insert</button>
          <button className="chip" onClick={() => exec("viewer.overwrite")}>Overwrite</button>
          <button className="chip" onClick={() => exec("viewer.close")}>Close</button>
        </div>
      </div>
    </div>
  );
}

/** About Lara: the version, and the notices of the third-party programs and skills installed with it. */
function AboutDialog({ onClose }: { onClose: () => void }) {
  const [info, setInfo] = useState<{ name: string; company: string; version: string; notices: string } | null>(null);
  useEffect(() => { invoke<any>("about_info").then(setInfo).catch(() => {}); }, []);
  return (
    <div className="modal" onClick={onClose}>
      <div className="dialog" style={{ width: 720 }} onClick={(e) => e.stopPropagation()}>
        <div style={{ display: "flex", alignItems: "center" }}><h3 style={{ margin: 0, flex: 1 }}>About Lara</h3><button className="mini" onClick={onClose}>×</button></div>
        <p style={{ margin: "8px 0" }}><b>Lara</b> {info ? `version ${info.version}` : ""} · © 2026 {info?.company ?? "VDiT Labs"}. Open source, Apache License 2.0.</p>
        <div className="dim small" style={{ marginBottom: 6 }}>Third-party licences:</div>
        <pre style={{ maxHeight: "50vh", overflow: "auto", whiteSpace: "pre-wrap", fontSize: 11.5, background: "var(--ground)", padding: 10, borderRadius: 8, margin: 0 }}>{info?.notices || "No notices found."}</pre>
      </div>
    </div>
  );
}
