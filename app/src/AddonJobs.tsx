// Jobs that an installed add-on does for Lara's own buttons (removing a background, splitting sound). When no add-on
// does the job yet, the one that would is offered first. A job goes on when its clip is no longer selected.
import React, { useEffect, useSyncExternalStore, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { Addon } from "./Addons";

type Job = { slot: string; label: string; go: () => Promise<string | void> };
type State = { asking: { job: Job; addon: Addon } | null; busy: string; stop: (() => void) | null };

const call = <T = any,>(action: string, p?: Record<string, unknown>) => invoke<T>("addons", { action, p: p ?? null });
const toast = (text: string, bad = false) => window.dispatchEvent(new CustomEvent("lara-toast", { detail: { text, bad } }));

let state: State = { asking: null, busy: "", stop: null };
const heard = new Set<() => void>();
const set = (p: Partial<State>) => { state = { ...state, ...p }; heard.forEach((f) => f()); };
const useJobs = () => useSyncExternalStore((f) => { heard.add(f); return () => { heard.delete(f); }; }, () => state);

/** Whether a job or an install is under way (one at a time). */
export const useJobBusy = () => useJobs().busy !== "";

const failed = (e: unknown) => { if (String(e) !== "Stopped.") toast(String(e), true); };

async function work(job: Job) {
  set({ busy: `${job.label}…`, stop: () => invoke("panel_stop") });
  const off = await listen<{ kind: string; text: string }>("panel-event", ({ payload }) => payload.kind === "progress" && set({ busy: payload.text }));
  try {
    const said = await job.go();
    if (said) toast(said);
  } catch (e) { failed(e); }
  off();
  set({ busy: "", stop: null });
}

/** Run a job, offering the add-on it needs first when that is not installed. */
export async function startJob(job: Job) {
  if (state.busy) return;
  try {
    const r = await call<{ ready: boolean; addon: Addon }>("offer", { slot: job.slot });
    if (r.ready) await work(job); else set({ asking: { job, addon: r.addon } });
  } catch (e) { toast(String(e), true); }
}

async function install(job: Job, addon: Addon) {
  set({ asking: null, busy: `Installing ${addon.name}…`, stop: () => call("stopInstall") });
  const off = await listen<string>("addon-progress", (e) => set({ busy: `${addon.name}: ${e.payload}` }));
  let ok = false;
  try { await call("install", { addon }); ok = true; } catch (e) { failed(e); }
  off();
  set({ busy: "", stop: null });
  if (ok) await work(job);
}

/** The offer to install, and the progress line with its Stop button. */
export function AddonJobs() {
  const { asking, busy, stop } = useJobs();
  const [stopping, setStopping] = useState(false);
  useEffect(() => { if (!busy) setStopping(false); }, [busy]);
  const a = asking?.addon;
  return (
    <>
      {asking && a && (
        <div className="modal acct-modal" onClick={() => set({ asking: null })}>
          <div className="dialog" onClick={(e) => e.stopPropagation()}>
            <h3 style={{ margin: 0 }}>Install {a.name}?</h3>
            <div>{a.description}</div>
            <div className="dim small">
              {a.size && <div>Size: {a.size}</div>}
              <div>Licence: {a.licence}{a.homepage && <> · <button className="link" onClick={() => invoke("open_web", { url: a.homepage }).catch((e) => toast(String(e), true))}>Maker's page ↗</button></>}</div>
              {a.terms && <div>{a.terms}</div>}
            </div>
            <div style={{ display: "flex", gap: 8, justifyContent: "flex-end" }}>
              <button className="btn" onClick={() => set({ asking: null })}>Not now</button>
              <button className="btn accent" onClick={() => install(asking.job, a)}>Install</button>
            </div>
          </div>
        </div>
      )}
      {busy && (
        <div className="jobline" role="status">
          <span>{stopping ? "Stopping…" : busy}</span>
          {stop && <button className="mini" disabled={stopping} onClick={() => { setStopping(true); stop(); }}>Stop</button>}
        </div>
      )}
    </>
  );
}
