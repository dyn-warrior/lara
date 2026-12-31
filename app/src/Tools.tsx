import { keyText } from "./keys";
import React, { createContext, useContext, useMemo, useState } from "react";
import { Cmd } from "./api";
import { Icon } from "./icons";
import { needsForm } from "./Palette";

/** Every command Lara has, as buttons a person can press: everything the simple controls have no button for is
 * added to these lists, not left to Ctrl+K.
 * The buttons are made from the command list itself, so a command added to Lara shows up here by itself. */

export type ToolsApi = { cmds: Cmd[]; run: (c: Cmd, withOptions?: boolean) => void };
export const ToolsContext = createContext<ToolsApi>({ cmds: [], run: () => {} });
export const useTools = () => useContext(ToolsContext);

/** Areas in the order people look for them, each holding command groups. Every group appears
 * in one area; a group Lara gains later lands in "More". */
export const AREAS: { id: string; title: string; icon: string; groups: string[] }[] = [
  { id: "edit", title: "Edit", icon: "scissors", groups: ["Edit", "Clips"] },
  { id: "timeline", title: "Timeline and tracks", icon: "track", groups: ["Timeline", "Tracks", "Sequence"] },
  { id: "trim", title: "Trim", icon: "crop", groups: ["Trim", "In and Out"] },
  { id: "play", title: "Playback and source", icon: "play", groups: ["Playhead", "Source"] },
  { id: "markers", title: "Markers", icon: "marker", groups: ["Markers"] },
  { id: "effects", title: "Effects and keyframes", icon: "effects", groups: ["Effects", "Keys", "Transitions"] },
  { id: "colour", title: "Colour", icon: "colour", groups: ["Colour"] },
  { id: "masks", title: "Masks", icon: "mask", groups: ["Masks"] },
  { id: "audio", title: "Audio", icon: "audio", groups: ["Mixer", "Sound types", "Speech"] },
  { id: "captions", title: "Captions and transcript", icon: "captions", groups: ["Captions", "Transcript"] },
  { id: "graphics", title: "Text and graphics", icon: "textT", groups: ["Graphics"] },
  { id: "multicam", title: "Multicam", icon: "film", groups: ["Multicam"] },
  { id: "library", title: "Library and files", icon: "media", groups: ["Library", "Files", "Browser"] },
  { id: "project", title: "Project, export and sharing", icon: "export", groups: ["File", "Project", "Export"] },
  { id: "settings", title: "Settings and help", icon: "gear", groups: ["Settings", "Help"] },
];

export function areaCmds(cmds: Cmd[], groups: string[]) {
  return cmds.filter((c) => groups.includes(c.group));
}

/** The commands no area lists (a group added later): shown under "More" so nothing is ever hidden. */
export function unplaced(cmds: Cmd[]) {
  const known = new Set(AREAS.flatMap((a) => a.groups));
  return cmds.filter((c) => !known.has(c.group));
}

/** One command as a button: a click runs it on the selection (or opens its settings when it needs some); the small
 * "…" opens every optional setting. */
export function ToolButton(props: { c: Cmd }) {
  const { run } = useTools();
  const c = props.c;
  const optional = c.params.some((p) => !["clip", "clips", "tracks"].includes(p.kind));
  return (
    <div className="toolbtn">
      <button className="tb-main" data-cmd={c.id} onClick={() => run(c)} title={c.help}>
        <span className="tb-t">{c.title}{needsForm(c) ? "…" : ""}</span>
        {c.keys && <kbd>{keyText(c.keys)}</kbd>}
      </button>
      {optional && !needsForm(c) && <button className="tb-more" onClick={() => run(c, true)} title={`${c.title}, with its settings`}>⋯</button>}
    </div>
  );
}

/** A list of tool buttons, with the area's groups as small headings. */
export function ToolGrid(props: { cmds: Cmd[]; heads?: boolean }) {
  const groups = Array.from(new Set(props.cmds.map((c) => c.group)));
  return (
    <div className="toolgrid">
      {groups.map((g) => (
        <React.Fragment key={g}>
          {props.heads !== false && groups.length > 1 && <div className="tg-head">{g}</div>}
          {props.cmds.filter((c) => c.group === g).map((c) => <ToolButton key={c.id} c={c} />)}
        </React.Fragment>
      ))}
    </div>
  );
}

/** "More tools" under a panel: the commands of the given groups that the panel above has no button for. */
export function MoreTools(props: { groups: string[]; title?: string; skip?: string[]; match?: RegExp; open?: boolean }) {
  const { cmds } = useTools();
  const [open, setOpen] = useState(!!props.open);
  const list = areaCmds(cmds, props.groups).filter((c) => !(props.skip ?? []).includes(c.id) && (!props.match || props.match.test(c.id + " " + c.title)));
  if (!list.length) return null;
  return (
    <div className="moretools">
      <button className="mt-head" onClick={() => setOpen(!open)}>
        <Icon name={open ? "chevD" : "chevR"} size={13} /> {props.title ?? "More tools"} <span className="dim">({list.length})</span>
      </button>
      {open && <ToolGrid cmds={list} />}
    </div>
  );
}

/** The Tools tab of the left panel: every area, searchable, every command a button. */
export function ToolsPanel() {
  const { cmds } = useTools();
  const [q, setQ] = useState("");
  const [open, setOpen] = useState<string | null>(() => { try { return localStorage.getItem("lara.tools.open"); } catch { return null; } });
  const words = q.toLowerCase().split(/\s+/).filter(Boolean);
  const hit = (c: Cmd) => words.every((w) => `${c.title} ${c.help} ${c.group} ${c.id}`.toLowerCase().includes(w));
  const areas = useMemo(() => [...AREAS, { id: "more", title: "More", icon: "plus", groups: Array.from(new Set(unplaced(cmds).map((c) => c.group))) }], [cmds]);
  const toggle = (id: string) => { const n = open === id ? null : id; setOpen(n); try { localStorage.setItem("lara.tools.open", n ?? ""); } catch { /* not kept */ } };
  return (
    <div className="pscroll tools-panel">
      <div className="search"><Icon name="search" size={14} /><input value={q} onChange={(e) => setQ(e.target.value)} placeholder={`Search all ${cmds.length} tools`} /></div>
      <div className="phint"></div>
      {areas.map((a) => {
        const list = areaCmds(cmds, a.groups).filter(hit);
        if (!list.length) return null;
        const shown = words.length > 0 || open === a.id;
        return (
          <div key={a.id} className="tool-area">
            <button className={"ta-head" + (shown ? " on" : "")} onClick={() => toggle(a.id)}>
              <Icon name={a.icon} size={15} /> <b>{a.title}</b> <span className="dim">{list.length}</span><span className="spacer" /><Icon name={shown ? "chevD" : "chevR"} size={13} />
            </button>
            {shown && <ToolGrid cmds={list} />}
          </div>
        );
      })}
    </div>
  );
}

/** A menu flyout: each area on the left, its tools on the right while the pointer is on it. */
export function MenuAreas(props: { onDone: () => void }) {
  const { cmds } = useTools();
  const [at, setAt] = useState<string | null>(null);
  const area = AREAS.find((a) => a.id === at);
  return (
    <div className="menu-areas">
      <div className="ma-list">
        {AREAS.map((a) => (
          <button key={a.id} className={at === a.id ? "on" : ""} onMouseEnter={() => setAt(a.id)} onClick={() => setAt(a.id)}>
            <Icon name={a.icon} size={14} /> {a.title} <span className="spacer" /><Icon name="chevR" size={12} />
          </button>
        ))}
      </div>
      {area && (
        <div className="ma-tools" onClick={(e) => { if ((e.target as HTMLElement).closest(".tb-main, .tb-more")) props.onDone(); }}>
          <ToolGrid cmds={areaCmds(cmds, area.groups)} />
        </div>
      )}
    </div>
  );
}
