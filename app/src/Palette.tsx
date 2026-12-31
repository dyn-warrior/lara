import { keyText } from "./keys";
import React, { useEffect, useMemo, useRef, useState } from "react";
import { Cmd, Param, View } from "./api";
import { Icon } from "./icons";

export type Action = { id: string; title: string; help: string; group: string; keys?: string; run: () => void };

type Item = { key: string; title: string; help: string; group: string; keys: string; cmd?: Cmd; action?: Action };

/** Rank how well a query matches. Higher is better, 0 means no match. */
export function score(q: string, c: { title: string; help: string; id?: string; group: string }): number {
  const words = q.toLowerCase().split(/\s+/).filter(Boolean);
  if (!words.length) return 1;
  const title = c.title.toLowerCase(), rest = `${c.help} ${c.id ?? ""} ${c.group}`.toLowerCase();
  let s = 0;
  for (const w of words) {
    if (title.startsWith(w)) s += 6;
    else if (title.includes(" " + w)) s += 4;
    else if (title.includes(w)) s += 3;
    else if (rest.includes(w)) s += 1;
    else return 0;
  }
  return s;
}

const SELECTION_KINDS = new Set(["clip", "clips", "tracks"]);
export const needsForm = (c: Cmd) => c.params.some((p) => p.required && !SELECTION_KINDS.has(p.kind));
const formParams = (c: Cmd) => c.params.filter((p) => !SELECTION_KINDS.has(p.kind));

export function Palette(props: { cmds: Cmd[]; actions: Action[]; view: View; start?: Cmd; onClose: () => void; onRun: (id: string, params: Record<string, unknown>) => void }) {
  const [q, setQ] = useState("");
  const [at, setAt] = useState(0);
  const [form, setForm] = useState<Cmd | null>(props.start ?? null);
  const list = useRef<HTMLDivElement>(null);

  const items = useMemo(() => {
    const all: Item[] = [
      ...props.actions.map((a) => ({ key: "a:" + a.id, title: a.title, help: a.help, group: a.group, keys: a.keys ?? "", action: a })),
      ...props.cmds.map((c) => ({ key: c.id, title: c.title, help: c.help, group: c.group, keys: c.keys, cmd: c })),
    ];
    return all
      .map((i) => ({ i, s: score(q, { title: i.title, help: i.help, id: i.cmd?.id, group: i.group }) }))
      .filter((x) => x.s > 0)
      .sort((a, b) => b.s - a.s)
      .map((x) => x.i);
  }, [q, props.cmds, props.actions]);

  useEffect(() => setAt(0), [q]);
  useEffect(() => {
    list.current?.querySelector(".pal-item.on")?.scrollIntoView({ block: "nearest" });
  }, [at]);

  function choose(i: Item, alwaysForm = false) {
    if (i.action) { props.onClose(); i.action.run(); return; }
    const c = i.cmd!;
    if (needsForm(c) || (alwaysForm && formParams(c).length)) { setForm(c); return; }
    props.onClose();
    props.onRun(c.id, {});
  }

  function key(e: React.KeyboardEvent) {
    if (e.key === "ArrowDown") { e.preventDefault(); setAt((a) => Math.min(items.length - 1, a + 1)); }
    else if (e.key === "ArrowUp") { e.preventDefault(); setAt((a) => Math.max(0, a - 1)); }
    else if (e.key === "Enter" && items[at]) { e.preventDefault(); choose(items[at], e.shiftKey); }
    else if (e.key === "Escape") props.onClose();
  }

  if (form) return <ParamForm cmd={form} view={props.view} onBack={() => setForm(null)} onClose={props.onClose} onRun={props.onRun} />;

  let lastGroup = "";
  return (
    <div className="scrim" onMouseDown={props.onClose}>
      <div className="dialog" onMouseDown={(e) => e.stopPropagation()} onKeyDown={key}>
        <div className="pal-input">
          <Icon name="search" size={20} />
          <input autoFocus value={q} onChange={(e) => setQ(e.target.value)} placeholder="Search commands" />
        </div>
        <div className="pal-list" ref={list}>
          {items.length === 0 && <div className="empty">Nothing matches "{q}". Try a simpler word.</div>}
          {items.slice(0, 80).map((i, n) => {
            const head = i.group !== lastGroup ? <div className="pal-group">{i.group}</div> : null;
            lastGroup = i.group;
            return (
              <React.Fragment key={i.key}>
                {q === "" && head}
                <button className={"pal-item" + (n === at ? " on" : "")} onMouseEnter={() => setAt(n)} onClick={() => choose(i)}>
                  <div><div className="t">{i.title}</div><div className="h">{i.help}</div></div>
                  {i.keys && <span className="k">{keyText(i.keys)}</span>}
                </button>
              </React.Fragment>
            );
          })}
        </div>
        <div className="pal-foot"><span></span><span>Enter to run · Shift+Enter for more options</span></div>
      </div>
    </div>
  );
}

export function ParamForm(props: { cmd: Cmd; view: View; onBack: () => void; onClose: () => void; onRun: (id: string, p: Record<string, unknown>) => void }) {
  const { cmd, view } = props;
  const [vals, setVals] = useState<Record<string, string | boolean>>({});
  const set = (k: string, v: string | boolean) => setVals((o) => ({ ...o, [k]: v }));
  const missing = formParams(cmd).filter((p) => p.required && (vals[p.name] === undefined || vals[p.name] === ""));

  function run() {
    const out: Record<string, unknown> = {};
    for (const p of formParams(cmd)) {
      const v = vals[p.name];
      if (v === undefined || v === "") continue;
      if (p.kind === "bool") out[p.name] = !!v;
      else if (["seconds", "number", "media", "track", "marker"].includes(p.kind)) out[p.name] = Number(v);
      else out[p.name] = v;
    }
    props.onClose();
    props.onRun(cmd.id, out);
  }

  return (
    <div className="scrim" onMouseDown={props.onClose}>
      <div className="dialog" onMouseDown={(e) => e.stopPropagation()} onKeyDown={(e) => { if (e.key === "Escape") props.onClose(); if (e.key === "Enter" && !missing.length && (e.target as HTMLElement).tagName !== "TEXTAREA") run(); }}>
        <div className="form">
          <h3>{cmd.title}</h3>
          <div style={{ color: "var(--dim)" }}>{cmd.help}</div>
          {formParams(cmd).map((p, n) => (
            <div className="field" key={p.name}>
              <label>{p.help || p.name}{p.required ? "" : " (optional)"}</label>
              <Input p={p} view={view} value={vals[p.name]} onChange={(v) => set(p.name, v)} autoFocus={n === 0} />
            </div>
          ))}
        </div>
        <div className="actions">
          <button className="btn" onClick={props.onBack}>Back</button>
          <button className="btn accent" disabled={missing.length > 0} onClick={run}>{cmd.title}</button>
        </div>
      </div>
    </div>
  );
}

function Input(props: { p: Param; view: View; value: string | boolean | undefined; onChange: (v: string | boolean) => void; autoFocus?: boolean }) {
  const { p, view, value, onChange } = props;
  if (p.kind === "bool") return <label style={{ display: "flex", gap: 8, alignItems: "center" }}><input type="checkbox" checked={!!value} onChange={(e) => onChange(e.target.checked)} /> Yes</label>;
  if (p.kind.startsWith("choice:")) {
    return (
      <select value={(value as string) ?? ""} onChange={(e) => onChange(e.target.value)} autoFocus={props.autoFocus}>
        <option value="">Choose…</option>
        {p.kind.slice(7).split("|").map((o) => <option key={o} value={o}>{o}</option>)}
      </select>
    );
  }
  const pick: Record<string, { id: number; name: string }[]> = {
    media: view.project.media.map((m) => ({ id: m.id, name: m.name })),
    track: view.project.seq.tracks.map((t) => ({ id: t.id, name: t.name })),
    marker: view.project.seq.markers.map((m) => ({ id: m.id, name: m.name || `Marker at ${(m.at / view.tps).toFixed(1)} s` })),
  };
  if (pick[p.kind]) {
    return (
      <select value={(value as string) ?? ""} onChange={(e) => onChange(e.target.value)} autoFocus={props.autoFocus}>
        <option value="">Choose…</option>
        {pick[p.kind].map((o) => <option key={o.id} value={o.id}>{o.name}</option>)}
      </select>
    );
  }
  const numeric = p.kind === "seconds" || p.kind === "number";
  return <input type={numeric ? "number" : "text"} step="any" value={(value as string) ?? ""} onChange={(e) => onChange(e.target.value)} autoFocus={props.autoFocus} placeholder={p.kind === "seconds" ? "seconds" : ""} />;
}
