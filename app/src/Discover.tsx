// Discover: find workflows, skills and tools, read about them, and install them with one click, inside Lara.
// Nothing here uses the AI: searching, reading and installing are plain downloads, so they cost no tokens.
import React, { useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { Icon } from "./icons";

type Item = {
  key: string; name: string; by: string; description: string; licence: string; homepage: string; kind: string;
  category?: string; installed: boolean; stars?: number; updated?: string; repo?: string; recommended?: boolean; size?: string; entry?: any;
};
type Section = "workflows" | "addons" | "installed" | "github";

const call = <T = any,>(action: string, p?: Record<string, unknown>) => invoke<T>("addons", { action, p: p ?? null });
const toast = (text: string, bad = false) => window.dispatchEvent(new CustomEvent("lara-toast", { detail: { text, bad } }));
const web = (url: string) => url && invoke("open_web", { url }).catch((e) => toast(String(e), true));
const KIND: Record<string, string> = { workflow: "Workflow", skills: "Skills", program: "Program", reference: "Reference", app: "App", repo: "Repository" };

type Need = { name: string; ok: boolean; auto?: boolean; detail: string };
type Plan = { kind: string; framework?: string; needs: Need[]; steps: string[]; start: { label: string; url?: string } | null; readmeNeeds: string[]; envKeys: string[]; starters: string[]; manual: boolean };
type Run = { running: boolean; url?: string; ready: boolean; log: string };

const fromCatalog = (a: any): Item => ({ key: a.id, name: a.name, by: a.by, description: a.description, licence: a.licence, homepage: a.homepage, kind: a.kind ?? "skills",
  category: a.category, installed: a.installed, recommended: a.recommended, size: a.size, entry: a });
const fromInstalled = (a: any): Item => ({ key: a.id, name: a.name ?? a.id, by: a.by ?? "", description: a.description ?? "", licence: a.licence ?? "", homepage: a.homepage ?? "",
  kind: a.kind ?? "skills", category: a.category, installed: true, repo: a.repo, entry: a });

/** A small Markdown reader for READMEs: headings, paragraphs, lists, code and links (links open in Lara's browser). */
function Readme({ text, repo }: { text: string; repo?: string }) {
  const inline = (s: string, k: string): React.ReactNode[] => {
    const out: React.ReactNode[] = [];
    const re = /(\*\*[^*]+\*\*|`[^`]+`|!?\[[^\]]*\]\([^)]+\))/g;
    let last = 0, m: RegExpExecArray | null, i = 0;
    while ((m = re.exec(s))) {
      out.push(s.slice(last, m.index));
      const t = m[0];
      if (t.startsWith("**")) out.push(<b key={k + i++}>{t.slice(2, -2)}</b>);
      else if (t.startsWith("`")) out.push(<code key={k + i++}>{t.slice(1, -1)}</code>);
      else if (t.startsWith("!")) { /* pictures are left out */ }
      else {
        const [, label, href] = /\[([^\]]*)\]\(([^)]+)\)/.exec(t)!;
        const url = /^https?:/.test(href) ? href : repo ? `https://github.com/${repo}/blob/HEAD/${href.replace(/^\.\//, "")}` : "";
        out.push(<button key={k + i++} className="link" onClick={() => web(url)}>{label || href}</button>);
      }
      last = m.index + t.length;
    }
    out.push(s.slice(last));
    return out;
  };
  const blocks: React.ReactNode[] = [];
  // Badges and pictures are left out (they need the web); links around them go too.
  const lines = text.replace(/<[^>]+>/g, "").replace(/\[!\[[^\]]*\]\([^)]*\)\]\([^)]*\)/g, "").replace(/!\[[^\]]*\]\([^)]*\)/g, "").split(/\r?\n/);
  let para: string[] = [], list: string[] = [], code: string[] | null = null;
  const flush = () => {
    if (para.length) { blocks.push(<p key={blocks.length}>{inline(para.join(" "), "p" + blocks.length)}</p>); para = []; }
    if (list.length) { blocks.push(<ul key={blocks.length}>{list.map((l, i) => <li key={i}>{inline(l, "l" + blocks.length + "-" + i)}</li>)}</ul>); list = []; }
  };
  for (const l of lines) {
    if (code) { if (l.trim().startsWith("```")) { blocks.push(<pre key={blocks.length}>{code.join("\n")}</pre>); code = null; } else code.push(l); continue; }
    if (l.trim().startsWith("```")) { flush(); code = []; continue; }
    const h = /^(#{1,4})\s+(.*)/.exec(l);
    if (h) { flush(); const T = (["h3", "h3", "h4", "h5"] as const)[h[1].length - 1]; blocks.push(<T key={blocks.length}>{inline(h[2], "h" + blocks.length)}</T>); continue; }
    const li = /^\s*([-*]|\d+\.)\s+(.*)/.exec(l);
    if (li) { if (para.length) flush(); list.push(li[2]); continue; }
    if (!l.trim()) { flush(); continue; }
    if (/^\s*\|/.test(l)) { if (/^\s*\|[\s|:-]+\|\s*$/.test(l)) continue; flush(); blocks.push(<div key={blocks.length} className="dim small">{l.split("|").filter((c) => c.trim()).join(" · ")}</div>); continue; }
    para.push(l.trim());
  }
  flush();
  if (code) blocks.push(<pre key={blocks.length}>{(code as string[]).join("\n")}</pre>);
  return <div className="readme">{blocks}</div>;
}

/** What a repository needs, what this computer has, and the steps Lara takes to set it up. */
function SetupPlan({ plan, err, installed, run, onStarter, onAsk }: { plan: Plan | null; err: string; installed: boolean; run: Run | null; onStarter: (s: string) => void; onAsk: () => void }) {
  if (err) return <div className="dim small">{err}</div>;
  if (!plan) return <div className="dim small">Checking what it needs…</div>;
  const missing = plan.needs.some((n) => !n.ok && !n.auto);
  return (
    <div className="dc-plan">
      {plan.needs.length > 0 && (<>
        <h4>Needs</h4>
        <ul className="dc-needs">{plan.needs.map((n) => (
          <li key={n.name} className={n.ok ? "ok" : n.auto ? "auto" : "no"}><span>{n.ok ? "✓" : n.auto ? "↓" : "✕"}</span><b>{n.name}</b><span className="dim">{n.detail}</span></li>
        ))}</ul>
      </>)}
      {!installed && (<>
        <h4>Install</h4>
        <ol className="dc-steps">{plan.steps.map((s) => <li key={s}>{s}</li>)}</ol>
        {plan.start && <div className="dim small">Then start it with {plan.start.label}{plan.start.url ? ` (opens ${plan.start.url} in Lara's browser)` : ""}.</div>}
      </>)}
      {plan.envKeys.length > 0 && <div className="dim small">Settings: {plan.envKeys.join(", ")}</div>}
      {plan.readmeNeeds.length > 0 && (<>
        <h4>From its README</h4>
        <ul className="dc-readme-needs">{plan.readmeNeeds.map((r) => <li key={r}>{r}</li>)}</ul>
      </>)}
      {installed && plan.starters.length > 0 && (
        <div className="dc-starters">{plan.starters.map((s) => <button key={s} className="btn" onClick={() => onStarter(s)}>Run {s}</button>)}</div>
      )}
      {(missing || plan.manual) && <button className="btn" onClick={onAsk}>Ask Lara to finish the setup</button>}
      {run && (run.running || run.log) && (
        <div className="dc-run">
          <div className="small">{run.running ? (run.ready ? `Running at ${run.url}` : "Starting…") : "Stopped"}</div>
          {run.log && <pre>{run.log}</pre>}
        </div>
      )}
    </div>
  );
}

export default function Discover({ onClose }: { onClose: () => void }) {
  const [section, setSection] = useState<Section>("workflows");
  const [catalog, setCatalog] = useState<Item[]>([]);
  const [installed, setInstalled] = useState<Item[]>([]);
  const [flows, setFlows] = useState<Item[]>([]);
  const [results, setResults] = useState<Item[] | null>(null);
  const [q, setQ] = useState("");
  const [plan, setPlan] = useState<Plan | null>(null);
  const [planErr, setPlanErr] = useState("");
  const [run, setRun] = useState<Run | null>(null);
  const [filter, setFilter] = useState("");
  const [sel, setSel] = useState<Item | null>(null);
  const [readme, setReadme] = useState<string>("");
  const [busy, setBusy] = useState("");
  const [note, setNote] = useState("");

  const refresh = async () => {
    const inst = await call<any[]>("installed").catch(() => []);
    setInstalled(inst.map(fromInstalled));
    setFlows((await call<any[]>("workflows").catch(() => [])).map(fromInstalled));
    try { const c = await call<{ addons: any[]; signIn: boolean }>("catalog"); setCatalog(c.addons.map(fromCatalog)); setNote(c.signIn ? "Sign in to Lara to see all add-ons." : ""); }
    catch (e) { setNote(String(e)); }
  };
  useEffect(() => { refresh(); }, []);

  const search = async (text = q) => {
    if (!text.trim()) return;
    setQ(text); setBusy("Searching GitHub…"); setSection("github"); setSel(null); setFilter("");
    try {
      const r = await call<{ total: number; items: any[] }>("search", { q: text, scope: "all" });
      if (!r.items.length) toast("Nothing on GitHub matches that.");
      setResults(r.items.map((x) => ({ key: x.repo, name: x.name, by: x.by, description: x.description, licence: x.licence, homepage: x.homepage, kind: "repo",
        installed: x.installed || installed.some((i) => i.repo === x.repo), stars: x.stars, updated: x.updated, repo: x.repo })));
    } catch (e) { toast(String(e), true); }
    setBusy("");
  };

  // The README of what is selected: from GitHub for repositories (kept a day), none for programs.
  useEffect(() => {
    setReadme("");
    const repo = sel?.repo ?? (/github\.com\/([^/]+\/[^/#?]+)/.exec(sel?.homepage ?? "")?.[1]);
    if (!repo || sel?.kind === "program") return;
    call<string>("readme", { repo }).then(setReadme).catch(() => setReadme(""));
  }, [sel?.key]);

  // For a repository: what it needs on this computer and what Lara will do to set it up.
  const repoOf = (it: Item | null) => it?.repo ?? it?.entry?.repo;
  useEffect(() => {
    setPlan(null); setPlanErr(""); setRun(null);
    const repo = repoOf(sel);
    if (!repo || sel?.entry?.builtin) return;
    call<Plan>("inspect", { repo }).then(setPlan).catch((e) => setPlanErr(String(e)));
    const id = appId(sel!);
    if (id && sel?.installed) call<Run>("appStatus", { id }).then(setRun).catch(() => {});
  }, [sel?.key]);

  const appId = (it: Item) => it.entry?.id ?? installed.find((i) => i.repo === it.repo)?.key;

  // Start an app and open it in Lara's browser once its address answers.
  const startApp = async (it: Item, starter?: string) => {
    const id = appId(it);
    if (!id) return;
    try {
      let r = await call<Run>("appStart", { id, starter });
      setRun(r);
      for (let i = 0; i < 240 && r.running && !r.ready; i++) {
        await new Promise((ok) => setTimeout(ok, 1500));
        r = await call<Run>("appStatus", { id });
        setRun(r);
      }
      if (r.ready && r.url) web(r.url);
      else if (!r.running) toast(`${it.name} stopped. See its output below.`, true);
    } catch (e) { toast(String(e), true); }
  };
  const stopApp = async (it: Item) => {
    const id = appId(it);
    if (id) setRun(await call<Run>("appStop", { id }).catch(() => null));
  };
  const askToFinish = (it: Item) => {
    const id = appId(it);
    const needs = (plan?.needs ?? []).filter((n) => !n.ok).map((n) => n.name).join(", ");
    const text = `Finish setting up ${it.name} (github.com/${repoOf(it)})${id ? `, installed in Lara's add-ons folder as "${id}"` : ""}. Still missing on this computer: ${needs || "nothing Lara could find"}. Read its README, check what this computer has, and set up what is missing step by step. Ask me before each download or install.`;
    window.dispatchEvent(new CustomEvent("lara-ask", { detail: { text, files: [] } }));
    onClose();
  };

  const install = async (it: Item) => {
    setBusy(`Installing ${it.name}…`);
    const off = await listen<string>("addon-progress", (e) => setBusy(`${it.name}: ${e.payload}…`));
    try {
      const rec = it.repo && !it.entry ? await call("setupRepo", { repo: it.repo, licence: it.licence, description: it.description }) : await call("install", { addon: it.entry });
      toast(`Installed ${it.name}.`);
      await refresh();
      setResults((r) => r?.map((x) => (x.key === it.key ? { ...x, installed: true } : x)) ?? r);
      setSel((s) => (s && s.key === it.key ? { ...s, installed: true, kind: rec?.kind ?? s.kind, entry: s.repo ? rec : s.entry } : s));
    } catch (e) { toast(`${it.name}: ${e}`, true); }
    off(); setBusy("");
  };

  const remove = async (it: Item) => {
    const id = it.entry?.id ?? installed.find((i) => i.repo === it.repo)?.key;
    if (!id) return;
    try { await call("remove", { id }); toast(`Removed ${it.name}.`); await refresh(); setSel(null); } catch (e) { toast(String(e), true); }
  };

  const start = async (it: Item) => {
    const id = it.entry?.id ?? it.key;
    try {
      const r = await call<{ folder: string; message: string }>("startWorkflow", { id });
      window.dispatchEvent(new CustomEvent("lara-ask", { detail: { text: r.message, files: [] } }));
      toast("Workflow started in Ask Lara.");
      onClose();
    } catch (e) { toast(String(e), true); }
  };

  const shown: Item[] = useMemo(() => {
    const f = filter.trim().toLowerCase();
    const match = (i: Item) => !f || `${i.name} ${i.description} ${i.by} ${i.category ?? ""}`.toLowerCase().includes(f);
    const isInstalled = (i: Item) => installed.some((x) => x.key === i.key || (i.repo && x.repo === i.repo));
    const mark = (i: Item) => ({ ...i, installed: i.installed || isInstalled(i) });
    if (section === "workflows") {
      const inst = flows;
      const cat = catalog.filter((i) => i.kind === "workflow" && !inst.some((x) => x.key === i.key));
      return [...inst, ...cat].map(mark).filter(match);
    }
    if (section === "addons") return catalog.filter((i) => i.kind !== "workflow").map(mark).filter(match);
    if (section === "installed") return installed.filter(match);
    return (results ?? []).map(mark).filter(match);
  }, [section, catalog, installed, flows, results, filter]);

  // Nothing here matches what was typed: look on GitHub after a short pause.
  useEffect(() => {
    const f = filter.trim();
    if (!f || section === "github" || shown.length || busy) return;
    const t = setTimeout(() => search(f), 700);
    return () => clearTimeout(t);
  }, [filter, section, shown.length]);

  const groups = useMemo(() => {
    const m = new Map<string, Item[]>();
    for (const i of shown) { const g = section === "github" ? "Results" : i.category ?? KIND[i.kind] ?? "Other"; m.set(g, [...(m.get(g) ?? []), i]); }
    return [...m.entries()];
  }, [shown, section]);

  return (
    <div className="discover">
      <div className="s3-head">
        <Icon name="globe" size={16} /><b>Discover</b>
        <span className="dim small"></span>
        <span className="spacer" />
        <button className="mini" onClick={onClose} title="Back to the edit">×</button>
      </div>
      <div className="dc-body">
        <nav className="dc-nav">
          {([["workflows", "Workflows", "film"], ["addons", "Suggested add-ons", "spark"], ["installed", `Installed (${installed.length})`, "check"], ["github", "Search GitHub", "search"]] as [Section, string, string][]).map(([id, label, icon]) => (
            <button key={id} className={section === id ? "on" : ""} onClick={() => { setSection(id); setSel(null); }}><Icon name={icon} size={14} /> {label}</button>
          ))}
          <div className="dc-search">
            <input value={q} placeholder="Search GitHub or paste a link" onChange={(e) => setQ(e.target.value)} onKeyDown={(e) => e.key === "Enter" && search()} />
            <button className="btn" disabled={!!busy} onClick={() => search()}>Search</button>
          </div>
          <div className="dim small dc-fine">Third-party content. Each item keeps its own licence.</div>
        </nav>
        <div className="dc-list">
          <input className="dc-filter" value={filter} placeholder="Search workflows, add-ons and GitHub" onChange={(e) => setFilter(e.target.value)} onKeyDown={(e) => { if (e.key === "Enter" && filter.trim()) search(filter); }} />
          {note && section !== "github" && section !== "installed" && <div className="ai-warn">{note}</div>}
          {section === "github" && !results && <div className="dim pad"></div>}
          {section === "workflows" && !shown.length && !filter && <div className="dim pad">No workflows.</div>}
          {filter.trim() && section !== "github" && <button className="btn dc-gh" disabled={!!busy} onClick={() => search(filter)}><Icon name="search" size={13} /> Search GitHub for “{filter.trim()}”</button>}
          {groups.map(([g, items]) => (
            <section key={g}>
              <h4>{g}</h4>
              {items.map((i) => (
                <button key={i.key} className={"dc-card" + (sel?.key === i.key ? " on" : "")} onClick={() => setSel(i)}>
                  <div className="dc-title"><b>{i.name}</b><span className="tag">{KIND[i.kind] ?? i.kind}</span>{i.installed && <span className="tag ok">Installed</span>}{i.recommended && !i.installed && <span className="tag">Suggested</span>}</div>
                  <div className="dim small">{i.by && `by ${i.by}`}{i.stars != null && ` · ★ ${i.stars.toLocaleString()}`}{i.licence ? ` · ${i.licence}` : " · no licence given"}</div>
                  {i.description && <div className="small dc-desc">{i.description}</div>}
                </button>
              ))}
            </section>
          ))}
        </div>
        <div className="dc-detail">
          {!sel ? <div className="dim pad"></div> : (
            <>
              <div className="dc-dhead">
                <div style={{ flex: 1, minWidth: 0 }}>
                  <h3 style={{ margin: 0 }}>{sel.name}</h3>
                  <div className="dim small">{KIND[sel.kind] ?? sel.kind}{sel.by && ` · by ${sel.by}`} · {sel.licence || "no licence given"}{sel.size && ` · ${sel.size}`}</div>
                  {sel.entry?.terms && <div className="dim small">{sel.entry.terms}</div>}
                </div>
                {sel.installed && sel.kind === "workflow" && <button className="btn accent" onClick={() => start(sel)}>Start this workflow</button>}
                {sel.installed && sel.kind === "app" && (run?.running
                  ? <>{run.url && <button className="btn accent" onClick={() => web(run.url!)}>Open</button>}<button className="btn" onClick={() => stopApp(sel)}>Stop</button></>
                  : <button className="btn accent" onClick={() => startApp(sel)}>Start</button>)}
                {!sel.installed && <button className="btn accent" disabled={!!busy || (!!repoOf(sel) && !plan && !planErr)} onClick={() => install(sel)}>{plan?.kind === "app" ? "Install and set up" : "Install"}</button>}
                {sel.installed && appId(sel) && !sel.entry?.builtin && <button className="btn" onClick={() => call("openFolder", { id: appId(sel) }).catch((e) => toast(String(e), true))}>Folder</button>}
                {sel.installed && !sel.entry?.builtin && <button className="btn" disabled={!!busy} onClick={() => remove(sel)}>Remove</button>}
                {sel.homepage && <button className="btn" onClick={() => web(sel.homepage)}>Open page</button>}
              </div>
              {sel.description && <p>{sel.description}</p>}
              {busy && <div className="dim small">{busy}</div>}
              {repoOf(sel) && !sel.entry?.builtin && <SetupPlan plan={plan} err={planErr} installed={sel.installed} run={run}
                onStarter={(s) => startApp(sel, s)} onAsk={() => askToFinish(sel)} />}
              {readme ? <Readme text={readme} repo={sel.repo ?? /github\.com\/([^/]+\/[^/#?]+)/.exec(sel.homepage)?.[1]} /> : sel.kind === "program" ? <div className="dim small">Program</div> : (sel.repo || /github\.com\//.test(sel.homepage ?? "")) ? <div className="dim small">Loading the description…</div> : null}
            </>
          )}
        </div>
      </div>
      {busy && <div className="dc-busy">{busy}</div>}
    </div>
  );
}
