// Updates: the notice in the corner, the button in the top bar and the page in Settings. The work is in updates.rs.
import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { Icon } from "./icons";
import { api } from "./api";

type Update = {
  phase: "idle" | "checking" | "latest" | "available" | "downloading" | "ready" | "installing";
  current: string; version: string; notes: string; done: number; size: number; error: string; updatedFrom: string; installed: boolean;
};

const toast = (text: string, bad = false) => window.dispatchEvent(new CustomEvent("lara-toast", { detail: { text, bad } }));
const mb = (n: number) => `${Math.round(n / 1048576)} MB`;
const waiting = (u: Update | null) => !!u && ["available", "downloading", "ready", "installing"].includes(u.phase);

function useUpdate() {
  const [u, setU] = useState<Update | null>(null);
  useEffect(() => {
    invoke<Update>("update_state").then(setU).catch(() => {});
    const off = listen<Update>("lara-update", (e) => setU(e.payload));
    return () => { off.then((f) => f()); };
  }, []);
  return u;
}

/** Saving belongs to the main window: it answers whether the project was saved. */
let saveFirst: () => Promise<boolean> = async () => true;
export const onSaveFirst = (f: () => Promise<boolean>) => { saveFirst = f; };

const download = () => invoke("update_download").catch((e) => toast(String(e), true));
async function restart() {
  if (!(await saveFirst())) return;
  await invoke("update_install").catch((e) => toast(String(e), true));
}

function Actions({ u, dirty }: { u: Update; dirty: boolean }) {
  if (u.phase === "available") return <button className="btn accent" onClick={download}>Update{u.size ? ` (${mb(u.size)})` : ""}</button>;
  if (u.phase === "ready") return <button className="btn accent" onClick={restart}>{dirty ? "Save and restart" : "Restart to update"}</button>;
  return null;
}

function Progress({ u }: { u: Update }) {
  if (u.phase === "installing") return <div className="dim small">Lara closes and opens again by itself.</div>;
  if (u.phase !== "downloading") return null;
  return (
    <>
      <div className="upd-bar"><i style={{ width: `${u.size ? Math.min(100, (u.done / u.size) * 100) : 0}%` }} /></div>
      <div className="dim small">{u.size ? `${mb(u.done)} of ${mb(u.size)}` : mb(u.done)} · you can keep working</div>
    </>
  );
}

const title = (u: Update) =>
  u.phase === "downloading" ? `Downloading Lara ${u.version}` : u.phase === "ready" ? `Lara ${u.version} is ready` : u.phase === "installing" ? `Installing Lara ${u.version}` : `Lara ${u.version} is available`;

/** The notice in the corner and the button in the top bar that brings it back. */
export function UpdateNotice({ dirty, hold }: { dirty: boolean; hold: boolean }) {
  const u = useUpdate();
  // "Later" hides the notice until Lara starts again, or until the download is done.
  const [later, setLater] = useState("");
  useEffect(() => { if (u?.updatedFrom) toast(`Lara was updated to ${u.current}.`); }, [u?.updatedFrom]);
  useEffect(() => {
    const show = () => setLater("");
    window.addEventListener("lara-update-show", show);
    return () => window.removeEventListener("lara-update-show", show);
  }, []);
  if (!u || hold || !waiting(u)) return null;
  const key = `${u.version} ${u.phase === "ready" ? "ready" : ""}`;
  if (later === key && u.phase !== "installing") return null;
  return (
    <div className="upd-card" role="status">
      <div className="upd-head"><b>{title(u)}</b><span className="spacer" />{u.phase !== "installing" && <button className="ibtn" title="Close" onClick={() => setLater(key)}><Icon name="x" size={14} /></button>}</div>
      {u.phase === "available" && u.notes && <div className="upd-notes">{u.notes}</div>}
      {u.phase === "ready" && <div className="dim small">Your project opens again after the restart.</div>}
      <Progress u={u} />
      {u.error && <div className="ai-warn">{u.error}</div>}
      {(u.phase === "available" || u.phase === "ready") && <div className="upd-row"><Actions u={u} dirty={dirty} /><button className="btn" onClick={() => setLater(key)}>Later</button></div>}
    </div>
  );
}

export function UpdateButton() {
  const u = useUpdate();
  if (!u || !waiting(u)) return null;
  return <button className="tbtn upd-btn" title={title(u)} onClick={() => window.dispatchEvent(new Event("lara-update-show"))}><Icon name="download" size={15} /> {u.phase === "downloading" && u.size ? `${Math.floor((u.done / u.size) * 100)}%` : "Update"}</button>;
}

/** Settings › Updates. */
export function UpdatesPage() {
  const u = useUpdate();
  const [auto, setAuto] = useState(true);
  const [dirty, setDirty] = useState(false);
  useEffect(() => {
    api.run("settings.get", { key: "updates.check" }).then((r) => setAuto(!!(r.result.preferences?.[0] ?? r.result).value)).catch(() => {});
    api.view().then((v) => setDirty(v.dirty)).catch(() => {});
  }, []);
  if (!u) return null;
  return (
    <>
      <h3>Updates</h3>
      <div className="set-card">
        <div className="set-line">
          <div className="app-name"><b>{waiting(u) ? title(u) : `Lara ${u.current}`}</b><span className="dim small">{waiting(u) ? `You have ${u.current}` : u.phase === "latest" ? "This is the newest version." : u.phase === "checking" ? "Checking…" : !u.installed ? "Built from source. Updates come with the installed version." : ""}</span></div>
          {u.installed && !waiting(u) && <button className="btn" disabled={u.phase === "checking"} onClick={() => invoke("update_check").catch((e) => toast(String(e), true))}>Check for updates</button>}
          <Actions u={u} dirty={dirty} />
        </div>
        <Progress u={u} />
        {waiting(u) && u.notes && <div className="upd-notes">{u.notes}</div>}
        {u.error && <div className="ai-warn">{u.error}</div>}
      </div>
      <div className="set-card">
        <label className="set-line"><input type="checkbox" checked={auto} onChange={async (e) => { const on = e.target.checked; setAuto(on); await api.run("settings.set", { key: "updates.check", value: on }).catch((x) => toast(String(x), true)); }} /> Check for updates automatically</label>
      </div>
    </>
  );
}
