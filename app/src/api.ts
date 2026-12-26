import { invoke } from "@tauri-apps/api/core";

export type Id = number;
export type Fps = { num: number; den: number };

export type Clip = {
  id: Id; name: string; media: Id | null; start: number; dur: number; srcIn: number; speed: number;
  enabled: boolean; link: Id | null; x: number; y: number; scale: number; rotation: number; opacity: number;
  volume: number; fadeIn: number; fadeOut: number; text: { content: string; size: number; color: string } | null;
  label: string | null; group: Id | null; keys: Record<string, Key[]>; effects: Effect[]; transition: Transition | null;
  pan: number; mixMode: string; soundType: string | null; soundSettings: Record<string, number>;
  graphic: Graphic | null; masks: Mask[]; multicam: Multicam | null;
  grade: { sections: Record<string, boolean>; values: Record<string, number>; curves: Record<string, [number, number][]>; inputLut: string | null; look: string | null; lookAmount: number } | null;
};
export type GLayer = {
  id: Id; name: string; kind: string; nums: Record<string, number>; colors: Record<string, string>; flags: Record<string, boolean>; texts: Record<string, string>;
  styles: { start: number; end: number; values: Record<string, unknown> }[]; points: [number, number][]; pin: { to: string; edges: string[] } | null; keys: Record<string, Key[]>;
};
export type GControl = { id: string; name: string; kind: string; layer: string; param: string; min: number; max: number };
export type Graphic = {
  layers: GLayer[]; roll: { mode: string; start_off: boolean; end_off: boolean; preroll: number; ease_in: number; ease_out: number; postroll: number };
  intro: number; outro: number; authored: number; template: string | null; controls: GControl[];
};
export type Vertex = { p: [number, number]; in: [number, number]; out: [number, number]; smooth: boolean };
export type Mask = {
  id: Id; name: string; vertices: Vertex[]; inverted: boolean; mode: string; feather: number; opacity: number; expansion: number;
  track_method: string; track: [number, number, number][]; effect: Id | null;
};
export type GTemplate = { id: string; name: string; category: string; description: string; tags: string[]; source: string; seconds: number; controls: { id: string; name: string; kind: string }[] };
export type Angle = { name: string; media: Id; offset: number; enabled: boolean };
export type Multicam = { name: string; angles: Angle[]; cuts: { at: number; video: number; audio: number }[]; audio: string; audio_follows: boolean; enabled: boolean; length: number };
export type McView = { layout: string; page: number; topDown: boolean; preview: boolean; autoQuality: boolean; transmit: boolean };
export type Bin = { id: Id; name: string; parent: Id | null; search: { rows: { column: string; operator: string; text: string }[]; match_all: boolean; case_sensitive: boolean } | null };
export type LibView = { view: string; iconSize: number; fontSize: string; previewArea: boolean; thumbnails: boolean; hoverScrub: boolean; sortColumn: string; descending: boolean; columns: [string, number][] };
export type Key = { t: number; v: number; ease: string };
export type TransitionDef = EffectDef & { audio: boolean };
export type Transition = { kind: string; dur: number; params: Record<string, number> };
export type Effect = { id: Id; kind: string; enabled: boolean; params: Record<string, number>; keys: Record<string, Key[]>; text?: string; track?: { start: number; rate: number; values: number[] } | null };
export type EffectDef = { audio?: boolean; kind: string; title: string; group: string; help: string; params: { name: string; title: string; min: number; max: number; default: number }[] };

/** Value of a setting with keys at source time t (same rule as the engine). */
export function glide(keys: Key[] | undefined, t: number, base: number): number {
  if (!keys || keys.length === 0) return base;
  if (t <= keys[0].t) return keys[0].v;
  const last = keys[keys.length - 1];
  if (t >= last.t) return last.v;
  let i = 0;
  for (let k = 0; k < keys.length; k++) if (keys[k].t <= t) i = k;
  const a = keys[i], b = keys[i + 1];
  let x = (t - a.t) / Math.max(1, b.t - a.t);
  if (a.ease === "hold") return a.v;
  if (a.ease === "smooth") x = x * x * (3 - 2 * x);
  else if (a.ease === "slow-start") x = x * x;
  else if (a.ease === "slow-end") x = 1 - (1 - x) * (1 - x);
  return a.v + (b.v - a.v) * x;
}
export const srcTime = (c: Clip, t: number) => c.srcIn + (t - c.start) * c.speed;
export type Strip = { volume: number; pan: number; effects: Effect[]; keys: Record<string, Key[]>; modes: Record<string, string> };
export type Send = { id: Id; bus: Id; level: number };
export type Bus = { id: Id; name: string; strip: Strip };
export type Track = { id: Id; kind: "video" | "audio"; name: string; clips: Clip[]; locked: boolean; muted: boolean; solo: boolean; hidden: boolean; strip: Strip; output: Id | null; sends: Send[] };
export type Media = {
  id: Id; name: string; path: string; kind: "video" | "audio" | "image"; duration: number; width: number; height: number;
  fps: Fps; start?: number | null; bin?: Id | null; fields?: Record<string, string>; markIn?: number | null; markOut?: number | null; subclipOf?: Id | null; poster?: number | null; offline?: boolean; proxy?: string | null; hasVideo: boolean; hasAudio: boolean; seq?: Id | null; colorSpace: string; transcript: { language: string; words: { text: string; start: number; end: number }[] } | null;
};
export type CaptionStyle = { font: string; fontStyle: string; size: number; color: string; background: boolean; backgroundColor: string; align: string; anchor: string; margin: number; lineSpacing: number; outline: number; outlineColor: string };
export type Caption = { id: Id; start: number; end: number; text: string; speaker: string | null };
export type CaptionTrack = { id: Id; name: string; format: string; language: string; enabled: boolean; locked: boolean; syncLock: boolean; showActiveOnly: boolean; style: CaptionStyle; captions: Caption[] };
export type Marker = { id: Id; at: number; name: string; color: string };
export type SplitMarks = { videoIn: number | null; videoOut: number | null; audioIn: number | null; audioOut: number | null };
export type SeqOptions = {
  rippleMarkers: boolean; markersTravelWithClips: boolean; hiddenMarkerColors: string[]; workBarHidden: boolean; selectionFollowsPlayhead: boolean;
  showThroughEdits: boolean; showDuplicateFrames: boolean; split: SplitMarks;
};
export type Sequence = {
  id?: Id; name?: string;
  workIn: number | null; workOut: number | null; options: SeqOptions;
  width: number; height: number; fps: Fps; sampleRate: number; tracks: Track[]; markers: Marker[]; markIn: number | null; markOut: number | null; buses: Bus[]; master: Strip; captions: CaptionTrack[];
};
export type FreeOptions = { grid: number; snap: boolean; showNames: boolean; showDurations: boolean; cardSize: number };
export type ViewPreset = { name: string; view: LibView; options: FreeOptions };
export type Project = { name: string; media: Media[]; seq: Sequence; snapTogether: boolean; luts: { id: string; name: string; size: number }[]; workingSpace: string; templates: Record<string, unknown>; bins: Bin[]; notes: string; lib: LibView; freeform: { options: FreeOptions }; viewPresets: Record<string, ViewPreset>; proxiesOn: boolean; others?: { id: Id; name: string }[]; tabs?: Id[]; ingest: { enabled: boolean; action: string; destination: string; preset: string } };
export type QueueItem = { id: number; title: string; path: string; state: "waiting" | "running" | "done" | "failed" | "cancelled"; progress: number; error: string; format: string; seconds: number; job: number | null };
export type View = {
  project: Project; playhead: number; selection: Id[]; snapping: boolean; duration: number; canUndo: boolean; canRedo: boolean;
  trim: { track: Id; at: number; side: "in" | "out" | "both" }[]; dynamic: number | null;
  keys: Record<string, { keys: string; panel: string }[]>; prefs: Record<string, unknown>; libSel: Id[]; mc: McView; mcRec: [Id, number] | null; gfxSel: number[]; maskSel: [Id, Id] | null; captionSel: Id[]; wordSel: [number, number] | null; source: { media: Id; playhead: number; markIn: number | null; markOut: number | null; split: SplitMarks } | null;
  gapSel: { track: Id; start: number; end: number } | null; effectSel: [Id, Id] | null; throughEdits: { track: Id; at: number }[];
  renderBar: { start: number; end: number; state: "needs" | "rendered" }[]; duplicateFrames: { media: Id; name: string; uses: { clip: Id; track: Id; from: number; to: number }[] }[]; recordingVoice: { track: Id; at: number } | null; scrubbing: boolean;
  exportQueue: { active: boolean; items: QueueItem[] };
  undoLabel: string | null; redoLabel: string | null; canPaste: boolean; dirty: boolean; path: string | null; revision: number; tps: number;
};
export type Param = { name: string; kind: string; required: boolean; help: string };
export type Cmd = { id: string; title: string; group: string; help: string; keys: string; edits: boolean; params: Param[] };

export const TPS = 705_600_000;
export const sec = (t: number) => t / TPS;
export const tick = (s: number) => Math.round(s * TPS);

export const api = {
  view: () => invoke<View>("view"),
  commands: () => invoke<Cmd[]>("command_list"),
  run: (id: string, params: Record<string, unknown> = {}) => invoke<{ result: any; view: View }>("run", { id, params }),
  group: (label: string, steps: [string, Record<string, unknown>][]) => invoke<{ results: any[]; view: View }>("run_group", { label, steps }),
  undoRedo: (redo: boolean) => invoke<{ label: string; view: View }>("undo_redo", { redo }),
  importFiles: (paths: string[]) => invoke<{ added: number[]; problems: string[]; view: View }>("import_files", { paths }),
  thumbnail: async (media: Id, at: number, height: number) => new Blob([await invoke<ArrayBuffer>("thumbnail", { media, at, height })], { type: "image/jpeg" }),
  waveform: async (media: Id) => new Uint8Array(await invoke<ArrayBuffer>("waveform", { media })),
  seek: (t: number) => invoke<ArrayBuffer>("seek", { t }),
  look: () => invoke<ArrayBuffer>("look"),
  multicamGrid: (t: number, playing: boolean) => invoke<ArrayBuffer>("multicam_grid", { t, playing }),
  play: () => invoke<void>("play"),
  tick: () => invoke<ArrayBuffer>("tick"),
  pause: () => invoke<View>("pause"),
  newProject: () => invoke<View>("new_project"),
  openProject: (path: string) => invoke<View>("open_project", { path }),
  saveProject: (path?: string) => invoke<View>("save_project", { path }),
  exportFormats: () =>
    invoke<{ formats: { id: string; title: string; ext: string; sort: string }[]; presets: { id: string; title: string; help: string; format: string }[] }>("export_formats"),
  exportStart: (o: { path: string; preset?: string; settings?: Record<string, unknown> }) =>
    invoke<void>("export_start", o),
  exportCancel: () => invoke<void>("export_cancel"),
  transitions: () => invoke<{ result: TransitionDef[]; view: View }>("run", { id: "transition.list", params: {} }).then((r) => r.result),
  effects: () => invoke<{ result: EffectDef[]; view: View }>("run", { id: "effect.list", params: {} }).then((r) => r.result),
};

/** A returned picture is 8 bytes of time followed by a JPEG. Empty means playback ended. */
export async function decodeFrame(buf: ArrayBuffer): Promise<{ t: number; bitmap: ImageBitmap } | null> {
  if (buf.byteLength <= 8) return null;
  const t = new DataView(buf).getFloat64(0, true);
  const bitmap = await createImageBitmap(new Blob([buf.slice(8)], { type: "image/jpeg" }));
  return { t, bitmap };
}

export function clock(s: number, fps = 30): string {
  const f = Math.floor(s * fps + 1e-6);
  const fr = f % Math.round(fps);
  const total = Math.floor(f / Math.round(fps));
  const m = Math.floor(total / 60);
  const ss = total % 60;
  const p = (n: number, d = 2) => String(n).padStart(d, "0");
  return `${p(m)}:${p(ss)}:${p(fr)}`;
}
