// Settings: one window, five pages. Every choice is saved as it is made.
//   Chat               which AI runs Lara's chat: a ChatGPT or Google plan, or an API key
//   Pictures and video the models for generated pictures and video
//   Other apps         Lara's editing tools inside Claude Desktop, Claude Code, Codex and Antigravity
//   Advanced           permissions, stock keys, GPU services, MCP details
//   Updates            this version, a newer one, and whether Lara looks for it by itself
import React, { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { Icon } from "./icons";
import { GpuServices } from "./Gpu";
import { UpdatesPage } from "./Updates";

type KeyInfo = { id: string; name: string; keyUrl: string; hasKey: boolean; keyHint: string };
type Gen = { imageModel: string; imageQuality: string; imageAspect: string; imageResolution: string; videoModel: string; videoResolution: string; videoAspect: string; videoSeconds: number; videoAudio: boolean };
type ClaudeInfo = { ready: boolean; service: string | null; model: string; modelId: string | null; problem?: string | null; effort: string; efforts: string[]; models: { id: string; name: string; maker?: string }[]; mcp: string; mcpJson: string; mcpHttp: { url: string; header: string }; agentReady: boolean };
export type Status = { permission: string; permissions: { id: string; name: string; about: string }[]; busy: boolean; commands: number; stock: KeyInfo[]; ai: KeyInfo[]; generation: Gen; claude?: ClaudeInfo };
export type SettingsPage = "chat" | "media" | "apps" | "advanced" | "updates";
type ImageModel = { id: string; name: string; aspects: string[]; resolutions: string[]; qualities: string[] };
type VideoModel = { id: string; name: string; resolutions: string[]; aspects: string[]; durations: number[]; audio: boolean | null; prices: Record<string, string> };
type Media = { images: ImageModel[]; videos: VideoModel[]; credit: number | null; error: string | null };
type Plan = { id: string; name: string; on: string; installed: boolean; connected: boolean };
type OtherApps = Record<string, { installed: boolean; connected: boolean }>;
const GEN: Gen = { imageModel: "openai/gpt-image-2", imageQuality: "low", imageAspect: "auto", imageResolution: "", videoModel: "google/veo-3.1-lite", videoResolution: "720p", videoAspect: "auto", videoSeconds: 4, videoAudio: true };

const toast = (text: string, bad = false) => window.dispatchEvent(new CustomEvent("lara-toast", { detail: { text, bad } }));
const copy = (text: string) => navigator.clipboard.writeText(text).then(() => toast("Copied.")).catch(() => {});
// The chat model a key starts with.
const FAMILY: Record<string, string> = { anthropic: "opus", openai: "gpt", google: "gemini", openrouter: "opus" };
const serviceOf = (k: string) => (k.startsWith("sk-ant-") ? "anthropic" : k.startsWith("sk-or-") ? "openrouter" : k.startsWith("AIza") ? "google" : k.startsWith("sk-") ? "openai" : "openrouter");

function Row({ label, children }: { label: string; children: React.ReactNode }) {
  return <label className="set-row"><span>{label}</span>{children}</label>;
}
function Pick({ value, options, onChange }: { value: string; options: [string, string][]; onChange: (v: string) => void }) {
  return <select value={value} onChange={(e) => onChange(e.target.value)}>{!options.some(([v]) => v === value) && <option value={value}>{value}</option>}{options.map(([v, label]) => <option key={v} value={v}>{label}</option>)}</select>;
}
const same = (list: string[]): [string, string][] => list.map((x) => [x, x]);

/** One box for any AI key; saved keys are listed under it, each with Remove. */
function KeyField({ status, onSaved }: { status: Status; onSaved: (service: string) => Promise<void> }) {
  const [key, setKey] = useState("");
  const [busy, setBusy] = useState(false);
  const save = async () => {
    const k = key.trim();
    if (!k) return;
    setBusy(true);
    try {
      const s = serviceOf(k);
      await invoke("ai_settings", { patch: { keys: { [s]: k } } });
      setKey("");
      await onSaved(s);
    } catch (e) { toast(String(e), true); }
    setBusy(false);
  };
  return (
    <>
      <form className="row" onSubmit={(e) => { e.preventDefault(); save(); }}>
        <input type="password" autoComplete="off" style={{ flex: 1 }} value={key} placeholder="Claude, OpenAI, Google or OpenRouter key" onChange={(e) => setKey(e.target.value)} />
        <button className="btn accent" disabled={busy || !key.trim()}>{busy ? "Checking…" : "Save"}</button>
      </form>
      {status.ai.filter((k) => k.hasKey).map((k) => (
        <div key={k.id} className="set-saved">
          <span>{k.name}</span><span className="dim">{k.keyHint}</span><span className="spacer" />
          <button type="button" className="link dim" onClick={async () => { await invoke("ai_settings", { patch: { clearKey: k.id } }); await onSaved(""); }}>Remove</button>
        </div>
      ))}
    </>
  );
}

function StockKey({ k, onSave }: { k: KeyInfo; onSave: (v: string) => Promise<void> }) {
  const [v, setV] = useState("");
  return (
    <form className="set-row" onSubmit={async (e) => { e.preventDefault(); if (v.trim()) { await onSave(v.trim()); setV(""); } }}>
      <span>{k.name}</span>
      <input type="password" autoComplete="off" value={v} placeholder={k.hasKey ? `Saved ${k.keyHint}` : "Key"} onChange={(e) => setV(e.target.value)} />
      {v.trim() ? <button className="btn accent">Save</button> : <button type="button" className="link accent-link" onClick={() => invoke("open_key_page", { url: k.keyUrl })}>Get a free key</button>}
    </form>
  );
}

type PageProps = { status: Status; patch: (p: Record<string, unknown>) => Promise<void>; changed: () => Promise<void>; setPage: (p: SettingsPage) => void };

function ChatPage({ status, patch, changed, setPage }: PageProps) {
  const c = status.claude;
  const [plans, setPlans] = useState<Plan[]>([]);
  const [going, setGoing] = useState<{ id: string; text: string } | null>(null);
  const [failed, setFailed] = useState<{ id: string; text: string } | null>(null);
  const [test, setTest] = useState<{ ok: boolean; text: string } | null>(null);
  const loadPlans = useCallback(() => invoke<Plan[]>("plan_status").then(setPlans).catch(() => {}), []);
  useEffect(() => { loadPlans(); }, [loadPlans]);
  useEffect(() => {
    const u = listen<{ id: string; text: string }>("plan-progress", ({ payload }) => setGoing((g) => (g && g.id === payload.id ? payload : g)));
    return () => { u.then((f) => f()); };
  }, []);

  const keys = status.ai.filter((k) => k.hasKey);
  const keyModel = FAMILY[keys.find((k) => FAMILY[k.id])?.id ?? "anthropic"];
  const onPlan = !!c?.model.startsWith("acp:");

  const connect = async (p: Plan) => {
    setFailed(null);
    setGoing({ id: p.id, text: "Starting…" });
    try { toast(await invoke<string>("plan_connect", { id: p.id })); await changed(); }
    catch (e) { if (String(e) !== "Stopped.") setFailed({ id: p.id, text: String(e) }); }
    setGoing(null);
    loadPlans();
  };
  const disconnect = async (p: Plan, inUse: boolean) => {
    await invoke("plan_disconnect", { id: p.id });
    if (inUse) await patch({ claudeModel: keyModel });
    else await changed();
    loadPlans();
  };
  const keySaved = async (service: string) => {
    setTest(null);
    // The chat goes to the key just added, unless a connected plan is in use.
    if (service && !(onPlan && c?.ready)) {
      const maker = c?.models.find((m) => m.id === c.model)?.maker;
      if (onPlan || (service !== "openrouter" && maker !== service)) await invoke("ai_settings", { patch: { claudeModel: FAMILY[service] } });
      await changed();
      try { await invoke<string>("ai_check"); setTest({ ok: true, text: "The key works. Lara's chat is ready." }); }
      catch (e) { setTest({ ok: false, text: String(e) }); }
    } else await changed();
  };

  return (
    <>
      <h3>Choose the AI for Lara's chat</h3>
      {plans.map((p) => {
        const inUse = p.connected && c?.model === `acp:${p.id}`;
        const busy = going?.id === p.id;
        return (
          <div key={p.id} className={"set-card" + (inUse ? " on" : "")}>
            <div className="set-line">
              <div className="app-name"><b>{p.name}</b><span className="dim small">{busy ? going!.text : p.on + (inUse ? " · in use" : p.connected ? " · connected" : "")}</span></div>
              {busy ? <button className="btn" onClick={() => invoke("plan_cancel")}>Cancel</button>
                : !p.connected ? <button className="btn accent" disabled={!!going} onClick={() => connect(p)}>Connect</button>
                : <>
                    {!inUse && <button className="btn accent" onClick={() => patch({ claudeModel: `acp:${p.id}` })}>Use</button>}
                    <button className="btn" onClick={() => disconnect(p, inUse)}>Disconnect</button>
                  </>}
            </div>
            {!p.connected && !busy && !p.installed && <div className="dim small">{p.id === "codex" ? "Installs OpenAI's Codex, then opens ChatGPT sign-in." : "Installs Google's Antigravity CLI, then opens Google sign-in."}</div>}
            {failed?.id === p.id && <div className="ai-warn">{failed.text}</div>}
          </div>
        );
      })}
      <div className={"set-card" + (!onPlan && c?.ready ? " on" : "")}>
        <div className="set-line">
          <div className="app-name"><b>API key</b><span className="dim small">{!onPlan && c?.ready ? "Pay per use · in use" : "Pay per use · Claude, GPT and Gemini models"}</span></div>
          {onPlan && keys.length > 0 && <button className="btn accent" onClick={() => patch({ claudeModel: keyModel })}>Use</button>}
        </div>
        <KeyField status={status} onSaved={keySaved} />
        {test && <div className={"ai-test " + (test.ok ? "good" : "bad")}>{test.text}</div>}
        {!onPlan && keys.length > 0 && c && (
          <>
            <Row label="Model">
              <select value={c.model} onChange={(e) => { setTest(null); patch({ claudeModel: e.target.value }); }}>
                {[["anthropic", "Claude"], ["openai", "GPT"], ["google", "Gemini"]].map(([maker, label]) => (
                  <optgroup key={maker} label={label}>{c.models.filter((m) => m.maker === maker).map((m) => <option key={m.id} value={m.id}>{m.name}</option>)}</optgroup>
                ))}
                {!c.models.some((m) => m.id === c.model) && <option value={c.model}>{c.model}</option>}
              </select>
            </Row>
            <Row label="Thinking"><Pick value={c.effort} options={same(c.efforts)} onChange={(v) => patch({ claudeEffort: v })} /></Row>
            {!c.ready && c.problem && <div className="ai-warn">{c.problem} Choose another model or add a key.</div>}
          </>
        )}
      </div>
      <div className="dim small">Have a Claude plan? Use it from Claude's own apps: <button className="link accent-link" onClick={() => setPage("apps")}>Other apps</button></div>
      {c && !c.agentReady && <div className="ai-warn">Lara AI is missing files. Reinstall Lara.</div>}
    </>
  );
}

function MediaPage({ status, patch, changed }: PageProps) {
  const [media, setMedia] = useState<Media | null>(null);
  const [cost, setCost] = useState<number | null>(null);
  const gen: Gen = { ...GEN, ...(status.generation || {}) };
  const canMake = status.ai.some((k) => ["openrouter", "openai", "google"].includes(k.id) && k.hasKey);
  useEffect(() => {
    if (canMake) invoke<Media>("ai_media_models", { fresh: false }).then(setMedia).catch((e) => setMedia({ images: [], videos: [], credit: null, error: String(e) }));
  }, [canMake]);
  const set = (g: Partial<Gen>) => patch({ generation: { ...gen, ...g } });
  const im = media?.images.find((m) => m.id === gen.imageModel);
  const vm = media?.videos.find((m) => m.id === gen.videoModel);
  useEffect(() => {
    if (!vm) { setCost(null); return; }
    invoke<number | null>("ai_video_estimate", { model: vm, resolution: gen.videoResolution, aspect: gen.videoAspect === "auto" ? "16:9" : gen.videoAspect, seconds: gen.videoSeconds, audio: gen.videoAudio && vm.audio !== false }).then(setCost).catch(() => setCost(null));
  }, [vm?.id, gen.videoResolution, gen.videoAspect, gen.videoSeconds, gen.videoAudio]);
  /** A new video model: keep the choices it can make, else take its nearest. */
  const pickVideo = (id: string) => {
    const m = media?.videos.find((v) => v.id === id);
    if (!m) return set({ videoModel: id });
    set({
      videoModel: id,
      videoResolution: m.resolutions.includes(gen.videoResolution) ? gen.videoResolution : m.resolutions.find((r) => r === "720p") || m.resolutions[0] || "720p",
      videoSeconds: m.durations.length && !m.durations.includes(gen.videoSeconds) ? m.durations.reduce((a, b) => (Math.abs(b - gen.videoSeconds) < Math.abs(a - gen.videoSeconds) ? b : a)) : gen.videoSeconds,
      videoAspect: gen.videoAspect === "auto" || m.aspects.includes(gen.videoAspect) ? gen.videoAspect : "auto",
    });
  };
  const shapes = (list?: string[]): [string, string][] => [["auto", "Same as the video"], ...same((list ?? []).filter((a) => a !== "auto"))];

  return (
    <>
      <h3>Pictures and video</h3>
      {!canMake ? (
        <div className="set-card">
          <div className="dim small">Generating pictures and video needs an OpenAI, Google or OpenRouter key.</div>
          <KeyField status={status} onSaved={changed} />
        </div>
      ) : !media ? <div className="dim small">Loading…</div> : media.error && !media.images.length ? <div className="ai-warn">{media.error}</div> : (
        <>
          <div className="set-card">
            <b>Pictures</b>
            <Row label="Model"><Pick value={gen.imageModel} options={media.images.map((m) => [m.id, m.name])} onChange={(v) => set({ imageModel: v })} /></Row>
            {!!im?.qualities.length && <Row label="Quality"><Pick value={gen.imageQuality} options={same(im.qualities)} onChange={(v) => set({ imageQuality: v })} /></Row>}
            <Row label="Shape"><Pick value={gen.imageAspect} options={shapes(im?.aspects)} onChange={(v) => set({ imageAspect: v })} /></Row>
            {!!im?.resolutions.length && <Row label="Resolution"><Pick value={gen.imageResolution} options={[["", "Automatic"], ...same(im.resolutions)]} onChange={(v) => set({ imageResolution: v })} /></Row>}
          </div>
          <div className="set-card">
            <b>Video</b>
            <Row label="Model"><Pick value={gen.videoModel} options={media.videos.map((m) => [m.id, m.name])} onChange={pickVideo} /></Row>
            <Row label="Resolution"><Pick value={gen.videoResolution} options={same(vm?.resolutions ?? [])} onChange={(v) => set({ videoResolution: v })} /></Row>
            <Row label="Shape"><Pick value={gen.videoAspect} options={shapes(vm?.aspects)} onChange={(v) => set({ videoAspect: v })} /></Row>
            <Row label="Length"><Pick value={String(gen.videoSeconds)} options={(vm?.durations.length ? vm.durations : [gen.videoSeconds]).map((d) => [String(d), `${d} s`])} onChange={(v) => set({ videoSeconds: Number(v) })} /></Row>
            {vm?.audio !== false && <Row label="Sound"><input type="checkbox" checked={gen.videoAudio} onChange={(e) => set({ videoAudio: e.target.checked })} /></Row>}
            {cost != null && <div className="dim small">About ${cost.toFixed(2)} a clip</div>}
          </div>
          <div className="dim small">{media.credit != null ? `$${media.credit.toFixed(2)} credit left. ` : ""}Lara asks before it spends.</div>
        </>
      )}
    </>
  );
}

function AppsPage() {
  const [apps, setApps] = useState<OtherApps | null>(null);
  const [busy, setBusy] = useState("");
  const load = useCallback(() => invoke<OtherApps>("claude_apps").then(setApps).catch(() => {}), []);
  useEffect(() => { load(); }, [load]);
  const go = async (id: string, cmd: string, args: Record<string, unknown>) => {
    setBusy(id);
    try { toast(await invoke<string>(cmd, args)); } catch (e) { toast(String(e), true); }
    await load();
    setBusy("");
  };
  return (
    <>
      <h3>Use Lara from another app</h3>
      <div className="dim small">You chat in that app, and it edits the project open in Lara.</div>
      {([["desktop", "Claude Desktop", "https://claude.ai/download"], ["code", "Claude Code", "https://claude.com/claude-code"], ["codex", "Codex", ""], ["antigravity", "Antigravity", "https://antigravity.google/"]] as const).map(([id, name, site]) => {
        const a = apps?.[id];
        return (
          <div key={id} className={"set-card" + (a?.connected ? " on" : "")}>
            <div className="set-line">
              <div className="app-name"><b>{name}</b><span className="dim small">{!a ? "Checking…" : !a.installed ? "Not installed" : a.connected ? "Connected. Restart it to see Lara's tools." : "Installed, not connected"}</span></div>
              {!a ? null : !a.installed
                ? id === "codex"
                  ? <button className="btn" disabled={!!busy} onClick={() => go(id, "agent_app_install", { app: id })}>{busy === id ? "Installing…" : "Install"}</button>
                  : <button className="btn" onClick={() => invoke("open_key_page", { url: site }).catch(() => {})}>Download</button>
                : a.connected
                  ? <button className="btn" disabled={!!busy} onClick={() => go(id, "claude_connect", { app: id, on: false })}>Disconnect</button>
                  : <button className="btn accent" disabled={!!busy} onClick={() => go(id, "claude_connect", { app: id, on: true })}>{busy === id ? "Connecting…" : "Connect"}</button>}
            </div>
            {id === "code" && a?.installed && (
              <div className="set-line">
                <div className="app-name"><span>Claude on your phone</span><span className="dim small">Keep this computer on. On the phone: Claude › Code › Lara.</span></div>
                <button className="btn" disabled={!!busy} onClick={() => go(id, "claude_phone", {})}>Start</button>
              </div>
            )}
          </div>
        );
      })}
    </>
  );
}

function AdvancedPage({ status, patch }: PageProps) {
  const c = status.claude;
  return (
    <>
      <h3>Advanced</h3>
      <div className="set-card">
        <Row label="In new chats"><Pick value={status.permission} options={status.permissions.map((p) => [p.id, p.name])} onChange={(v) => patch({ permission: v })} /></Row>
        <div className={status.permission === "full-access" ? "ai-warn" : "dim small"}>{status.permissions.find((p) => p.id === status.permission)?.about}</div>
      </div>
      <div className="set-card">
        <b>Stock library keys</b>
        {status.stock.map((p) => <StockKey key={p.id} k={p} onSave={(v) => patch({ keys: { [p.id]: v } })} />)}
      </div>
      <details className="set-card"><summary>GPU services</summary><GpuServices /></details>
      <details className="set-card">
        <summary>MCP server</summary>
        <Row label="Address"><input readOnly value={c?.mcpHttp?.url ?? ""} onFocus={(e) => e.target.select()} /></Row>
        <div className="row">
          <button className="btn" onClick={() => copy(c?.mcpJson ?? "")}>Copy configuration</button>
          <button className="btn" onClick={() => copy(c?.mcp ?? "")}>Copy Claude Code command</button>
          <button className="btn" onClick={() => copy(c?.mcpHttp?.header ?? "")}>Copy HTTP header</button>
        </div>
      </details>
    </>
  );
}

const PAGES: [SettingsPage, string][] = [["chat", "Chat"], ["media", "Pictures and video"], ["apps", "Other apps"], ["advanced", "Advanced"], ["updates", "Updates"]];

export default function AiSettings({ status, page, setPage, refresh, onClose }: { status: Status; page: SettingsPage; setPage: (p: SettingsPage) => void; refresh: () => Promise<unknown>; onClose: () => void }) {
  const changed = async () => { await refresh(); };
  const patch = async (p: Record<string, unknown>) => { try { await invoke("ai_settings", { patch: p }); } catch (e) { toast(String(e), true); } await changed(); };
  const props: PageProps = { status, patch, changed, setPage };
  return (
    <div className="ai-veil" onMouseDown={(e) => { if (e.target === e.currentTarget) onClose(); }}>
      <div className="ai-modal">
        <div className="ai-modal-head"><b>Settings</b><span className="spacer" /><button className="ibtn" title="Close" onClick={onClose}><Icon name="x" size={16} /></button></div>
        <div className="ai-modal-body">
          <nav className="ai-modal-nav">{PAGES.map(([id, label]) => <button key={id} className={page === id ? "on" : ""} onClick={() => setPage(id)}>{label}</button>)}</nav>
          <div className="set-page">
            {page === "chat" ? <ChatPage {...props} /> : page === "media" ? <MediaPage {...props} /> : page === "apps" ? <AppsPage /> : page === "updates" ? <UpdatesPage /> : <AdvancedPage {...props} />}
          </div>
        </div>
      </div>
    </div>
  );
}
