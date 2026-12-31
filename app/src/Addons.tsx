// Add-ons: other people's skills and tools, suggested on Lara's website and installed with one click.
// Lara ships none of them; this window only shows the website's list and downloads what the person picks.
import { useEscape } from "./keys";
import React, { useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { Icon } from "./icons";

export type Addon = { id: string; name: string; by: string; description: string; category: string; licence: string; homepage: string; download: string; recommended: boolean; installed: boolean; essential?: boolean; size?: string; terms?: string; provides?: Record<string, string[]>; setup?: { python: string[]; after: string[][] } | null };

const call = <T = any,>(action: string, p?: Record<string, unknown>) => invoke<T>("addons", { action, p: p ?? null });
const toast = (text: string, bad = false) => window.dispatchEvent(new CustomEvent("lara-toast", { detail: { text, bad } }));

/** Before the first AI request: show the suggestions once. Resolves when the window is closed (or at once when it was
 * already shown, or there is no list). */
export async function offerAddonsOnce(): Promise<void> {
  try {
    if (await call<boolean>("offered")) return;
    await call("markOffered");
  } catch { return; }
  await new Promise<void>((done) => window.dispatchEvent(new CustomEvent("lara-addons", { detail: { first: true, done } })));
}

/** Jobs whose add-on is offered when the person first uses the button for it, not at the first start. */
const LATER = ["cutout", "stems", "voice-make"];

/** first: before the first AI request. essential: at start, when Lara is missing a program it needs (FFmpeg). */
export function AddonsWindow({ first, essential, onClose }: { first: boolean; essential?: boolean; onClose: () => void }) {
  const [list, setList] = useState<Addon[] | null>(null);
  const [error, setError] = useState("");
  const [signIn, setSignIn] = useState(false);
  const [pick, setPick] = useState<Set<string>>(new Set());
  const [busy, setBusy] = useState("");
  const [done, setDone] = useState<string[]>([]);

  const load = async () => {
    try {
      const r = await call<{ addons: Addon[]; signIn: boolean }>("catalog");
      setSignIn(r.signIn);
      const shown = essential ? r.addons.filter((a) => a.essential && !a.installed && !LATER.some((s) => a.provides?.[s])) : r.addons;
      setList(shown);
      if (first || essential) setPick(new Set(shown.filter((a) => (essential ? a.essential : a.recommended) && !a.installed && !a.setup?.python?.length).map((a) => a.id)));
    } catch (e) {
      // No list (offline, or no website set up): show what is installed.
      setError(String(e));
      const inst = await call<any[]>("installed").catch(() => []);
      setList(inst.map((a) => ({ id: a.id, name: a.name ?? a.id, by: a.by ?? "", description: a.description ?? "", category: a.category ?? "Installed", licence: a.licence ?? "", homepage: a.homepage ?? "", download: a.download ?? "", recommended: false, installed: true })));
    }
  };
  useEffect(() => { load(); }, []);

  const groups = useMemo(() => {
    const m = new Map<string, Addon[]>();
    for (const a of list ?? []) m.set(a.category, [...(m.get(a.category) ?? []), a]);
    return [...m.entries()];
  }, [list]);

  const toggle = (id: string) => setPick((s) => { const n = new Set(s); n.has(id) ? n.delete(id) : n.add(id); return n; });

  const installPicked = async () => {
    const todo = (list ?? []).filter((a) => pick.has(a.id) && !a.installed);
    const ready: string[] = [];
    for (const a of todo) {
      setBusy(`Installing ${a.name}…`);
      const off = await listen<string>("addon-progress", (e) => setBusy(`${a.name}: ${e.payload}…`));
      try {
        await call("install", { addon: a });
        ready.push(a.name);
        setDone((d) => [...d, a.name]);
        setList((l) => l?.map((x) => (x.id === a.id ? { ...x, installed: true } : x)) ?? l);
      } catch (e) {
        off();
        if (String(e) === "Stopped.") break;
        toast(`${a.name}: ${e}`, true);
        continue;
      }
      off();
    }
    setBusy("");
    setPick(new Set());
    if (ready.length) toast(`Installed ${ready.length === 1 ? ready[0] : `${ready.length} add-ons`}. Lara's AI can use them from your next request.`);
  };

  const remove = async (a: Addon) => {
    try { await call("remove", { id: a.id }); setList((l) => l?.map((x) => (x.id === a.id ? { ...x, installed: false } : x)) ?? l); toast(`Removed ${a.name}.`); }
    catch (e) { toast(String(e), true); }
  };

  useEscape(() => { if (!busy) onClose(); });

  // Pages open in Lara's own browser window.
  const open = (url: string) => url && invoke("open_web", { url }).catch((e) => toast(String(e), true));
  const chosen = (list ?? []).filter((a) => pick.has(a.id) && !a.installed).length;

  return (
    <div className="modal acct-modal" onClick={busy ? undefined : onClose}>
      <div className="dialog addons-dialog" onClick={(e) => e.stopPropagation()}>
        <div style={{ display: "flex", alignItems: "flex-start", gap: 12 }}>
          <div style={{ flex: 1 }}>
            <h3 style={{ margin: 0 }}>{essential ? "Finish setting up Lara" : first ? "Recommended add-ons" : "Add-ons"}</h3>
            <div className="dim small" style={{ marginTop: 4 }}>
              {essential && "Required components and recommended skills. Downloaded from their makers. "}
              {signIn && "Sign in to Lara to see all add-ons."}
            </div>
          </div>
          {!busy && <button className="mini" onClick={onClose}>×</button>}
        </div>

        {error && <div className="ai-warn">{error}</div>}
        {!list && !error && <div className="dim">Loading the suggestions…</div>}
        {list && !list.length && <div className="dim">No add-ons to show.</div>}

        <div className="addons-list">
          {groups.map(([cat, items]) => (
            <section key={cat}>
              <h4>{cat}</h4>
              {items.map((a) => (
                <label key={a.id} className={"addon" + (a.installed ? " installed" : "")}>
                  {a.installed ? <span className="addon-tick"><Icon name="check" size={14} /></span> : <input type="checkbox" checked={pick.has(a.id)} disabled={!!busy} onChange={() => toggle(a.id)} />}
                  <div style={{ flex: 1, minWidth: 0 }}>
                    <div><b>{a.name}</b>{a.by && <span className="dim small"> · by {a.by}</span>}{a.recommended && !a.installed && <span className="tag">Suggested</span>}</div>
                    {a.description && <div className="dim small">{a.description}</div>}
                    {a.setup?.python?.length ? <div className="dim small">{a.size ? `About ${a.size}.` : ""}</div> : null}
                    <div className="dim small">Licence: {a.licence}{a.homepage && <> · <button className="link" onClick={(e) => { e.preventDefault(); open(a.homepage); }}>Maker's page ↗</button></>}</div>
                    {a.terms && <div className="dim small">{a.terms}</div>}
                  </div>
                  {a.installed && <button className="chip" disabled={!!busy} onClick={(e) => { e.preventDefault(); remove(a); }}>Remove</button>}
                </label>
              ))}
            </section>
          ))}
        </div>

        <div className="dim small addons-note">
          Third-party add-ons. Each keeps its own licence.
          {" "}<button className="link" onClick={() => { onClose(); window.dispatchEvent(new Event("lara-discover")); }}>Browse everything in Discover</button>
        </div>

        <div style={{ display: "flex", gap: 8, alignItems: "center" }}>
          <span className="dim small" style={{ flex: 1 }}>{busy || (done.length ? `Installed: ${done.join(", ")}` : "")}</span>
          {busy && <button className="btn" onClick={() => call("stopInstall")}>Stop</button>}
          <button className="btn" disabled={!!busy} onClick={onClose}>{first || essential ? (done.length ? "Continue" : "Not now") : "Close"}</button>
          <button className="btn accent" disabled={!!busy || !chosen} onClick={installPicked}>{chosen ? `Install ${chosen} selected` : "Install selected"}</button>
        </div>
      </div>
    </div>
  );
}
