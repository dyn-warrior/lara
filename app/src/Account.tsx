// Lara accounts: the welcome screen on first start (sign in, create an account, or continue without one),
// the account button in the bottom-left corner, and the Account window (profile, wallet, security).
import React, { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Icon, Logo } from "./icons";

export type AccountUser = { id: string; email: string; name?: string; country?: string; useCase?: string; marketing?: boolean; created?: string };
export type AccountState = { mode: "" | "guest" | "account"; user: AccountUser | null; serviceReady: boolean; links: Record<string, string> | null };
type Wallet = { balanceCents: number; currency: string; month: { editingCents: number; generationCents: number }; recent: { kind: string; description: string; cost_cents: number; currency: string; created_at: string }[] };

export const act = <T = any,>(action: string, p?: Record<string, unknown>) => invoke<T>("account_action", { action, p: p ?? null });
const toast = (text: string, bad = false) => window.dispatchEvent(new CustomEvent("lara-toast", { detail: { text, bad } }));
const money = (c: number, cur = "USD") => new Intl.NumberFormat(cur === "INR" ? "en-IN" : "en-US", { style: "currency", currency: cur }).format(c / 100);
/** Dollars or rupees for the wallet. It can change only while the wallet is empty. */
function CurrencySwitch({ wallet, onChange }: { wallet: Wallet; onChange: (w: Wallet) => void }) {
  const locked = wallet.balanceCents > 0;
  return (
    <div className="seg acct-cur" role="radiogroup" aria-label="Wallet currency" title={locked ? "You can change currency when the balance is zero" : undefined}>
      {([["USD", "$ USD"], ["INR", "₹ INR"]] as const).map(([c, label]) => (
        <button key={c} role="radio" aria-checked={wallet.currency === c} className={wallet.currency === c ? "on" : ""} disabled={locked && wallet.currency !== c}
          onClick={() => wallet.currency !== c && act<Wallet>("currency", { currency: c }).then(onChange).catch((e) => toast(String(e), true))}>{label}</button>
      ))}
    </div>
  );
}
export const initials = (u: AccountUser | null) => (u?.name || u?.email || "?").split(/[\s@._-]+/).filter(Boolean).slice(0, 2).map((w) => w[0]!.toUpperCase()).join("");

const COUNTRIES = ["India", "United States", "United Kingdom", "Canada", "Australia", "Germany", "France", "Spain", "Italy", "Netherlands", "Brazil", "Mexico", "Indonesia", "Philippines", "Pakistan", "Bangladesh", "Nigeria", "South Africa", "United Arab Emirates", "Saudi Arabia", "Japan", "South Korea", "Singapore", "Malaysia", "Turkey", "Poland", "Sweden", "Other"];
export const USE_CASES: [string, string][] = [["youtube", "YouTube videos"], ["short-form", "Instagram Reels and short-form"], ["agency", "Marketing team or agency"], ["education", "Courses and teaching"], ["freelance", "Freelance video editing"], ["other", "Something else"]];

/** First start (and after signing out): sign in, make an account, or use Lara without one. */
export function Welcome({ onDone }: { onDone: (s: AccountState, connect?: boolean) => void }) {
  const [step, setStep] = useState<"start" | "browser" | "keys">("start");
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState("");
  // Signing in and making an account both happen on Lara's website; this waits for the browser to come back.
  const browser = async (action: "signIn" | "signUp") => {
    setErr(""); setStep("browser");
    try { onDone(await act<AccountState>(action)); }
    catch (e) { if (String(e) !== "cancelled") { setErr(String(e)); setStep("start"); } }
  };
  const cancel = () => { act("signInCancel"); setErr(""); setStep("start"); };
  const guest = async () => { setBusy(true); setErr(""); try { await act("guest"); setStep("keys"); } catch (e) { setErr(String(e)); } setBusy(false); };

  return (
    <div className="welcome">
      <div className="welcome-card">
        <div className="welcome-logo"><Logo size={48} /><span>Lara</span></div>
        {step === "start" && (
          <>
            <h2>Welcome to Lara</h2>
            <button className="btn accent wide" disabled={busy} onClick={() => browser("signIn")}>Sign in</button>
            <button className="btn line wide" disabled={busy} onClick={() => browser("signUp")}>Create an account</button>
            <div className="or"><span>or</span></div>
            <button className="btn wide" disabled={busy} onClick={guest}>Continue without an account</button>
          </>
        )}
        {step === "browser" && (
          <>
            <h2>Continue in your browser</h2>
            <p className="dim">Sign in on the page that opened.</p>
            <button className="btn line wide" onClick={() => act("signInAgain").catch((e) => setErr(String(e)))}>Open the page again</button>
            <button className="btn wide" onClick={cancel}>Cancel</button>
          </>
        )}
        {step === "keys" && (
          <>
            <h2>Connect an AI</h2>
            <p className="dim">Use your ChatGPT or Google account, or an API key.</p>
            <button className="btn accent wide" onClick={async () => onDone(await invoke<AccountState>("account_state"), true)}>Connect</button>
            <button className="btn wide" onClick={async () => onDone(await invoke<AccountState>("account_state"))}>Skip for now</button>
          </>
        )}
        {err && <div className="ai-warn">{err}</div>}
      </div>
    </div>
  );
}

/** The account button in the bottom-left corner and its menu. */
export function AccountButton({ state, onChange, onOpen, onKeys, onConnect, onAddons }: { state: AccountState; onChange: (s: AccountState) => void; onOpen: () => void; onKeys: () => void; onConnect: () => void; onAddons: () => void }) {
  const [open, setOpen] = useState(false);
  const [wallet, setWallet] = useState<Wallet | null>(null);
  const [youtube, setYoutube] = useState(false);
  const signed = state.mode === "account" && state.user;
  useEffect(() => { if (open && signed) act<Wallet>("wallet").then(setWallet).catch(() => setWallet(null)); }, [open, signed]);
  useEffect(() => { if (open) invoke<boolean>("youtube_status").then(setYoutube).catch(() => setYoutube(false)); }, [open]);
  useEffect(() => {
    let off: (() => void) | undefined;
    import("@tauri-apps/api/event").then(({ listen }) => listen("youtube-signin", () => { setYoutube(true); toast("Signed in to YouTube."); }).then((u) => { off = u; }));
    return () => off?.();
  }, []);
  const go = (fn: () => void) => () => { setOpen(false); fn(); };
  return (
    <div className="acct">
      {open && <div className="acct-shade" onClick={() => setOpen(false)} />}
      {open && (
        <div className="acct-menu">
          {signed ? (
            <>
              <div className="acct-who"><span className="avatar big">{initials(state.user)}</span><div><b>{state.user!.name || "Your account"}</b><div className="dim small">{state.user!.email}</div></div></div>
              <div className="acct-wallet">
                <div><div className="dim small">Wallet · pay as you go</div><b>{wallet ? money(wallet.balanceCents, wallet.currency) : "…"}</b></div>
                <button className="btn accent" onClick={go(() => act("open", { page: "topUp" }).catch((e) => toast(String(e), true)))}>Top up</button>
              </div>
              {wallet && <CurrencySwitch wallet={wallet} onChange={setWallet} />}
              {wallet && <div className="dim small acct-month">This month: AI editing {money(wallet.month.editingCents, wallet.currency)} · AI generation {money(wallet.month.generationCents, wallet.currency)}</div>}
              <button onClick={go(onOpen)}><Icon name="gear" size={15} /> Account settings</button>
            </>
          ) : (
            <>
              <div className="acct-who"><span className="avatar big guest"><Icon name="box" size={16} /></span><div><b>Free version</b><div className="dim small">Using your own API keys</div></div></div>
              <button className="acct-cta" onClick={go(async () => onChange(await act<AccountState>("signOut")))}>Sign in or create an account</button>
            </>
          )}
          <button onClick={go(onKeys)}><Icon name="ai" size={15} /> AI settings</button>
          <button onClick={go(onConnect)}><Icon name="link" size={15} /> Use Lara from another app</button>
          <button onClick={go(onAddons)}><Icon name="plus" size={15} /> Add-ons</button>
          {youtube
            ? <button title="Stored on this computer" onClick={go(async () => { await invoke("youtube_signout"); setYoutube(false); toast("Signed out of YouTube in Lara."); })}><Icon name="globe" size={15} /> YouTube downloads: signed in · sign out</button>
            : <button title="Stored on this computer" onClick={go(() => invoke("youtube_signin").catch((e) => toast(String(e), true)))}><Icon name="globe" size={15} /> Sign in to YouTube for downloads</button>}
          <button onClick={go(() => window.dispatchEvent(new Event("lara-discover")))}><Icon name="globe" size={15} /> Discover workflows and skills</button>
          {state.links?.help && <button onClick={go(() => act("open", { page: "help" }))}><Icon name="note" size={15} /> Help</button>}
          {signed && <button onClick={go(async () => { onChange(await act<AccountState>("signOut")); toast("Signed out."); })}><Icon name="arrow" size={15} /> Sign out</button>}
        </div>
      )}
      <button className={"acct-btn" + (open ? " on" : "")} title={signed ? `${state.user!.name || state.user!.email} · account` : "Free version · sign in"} onClick={() => setOpen(!open)}>
        <span className={"avatar" + (signed ? "" : " guest")}>{signed ? initials(state.user) : <Icon name="box" size={13} />}</span>
        <span className="acct-name">{signed ? (state.user!.name || state.user!.email) : "Free version"}</span>
      </button>
    </div>
  );
}

/** The Account window: profile, wallet and spending, security. */
export function AccountDialog({ state, onChange, onClose }: { state: AccountState; onChange: (s: AccountState) => void; onClose: () => void }) {
  const u = state.user!;
  const [f, setF] = useState({ name: u.name ?? "", country: u.country ?? "", useCase: u.useCase ?? "", marketing: !!u.marketing });
  const [wallet, setWallet] = useState<Wallet | null>(null);
  const [werr, setWerr] = useState("");
  const [busy, setBusy] = useState(false);
  useEffect(() => { act<Wallet>("wallet").then(setWallet).catch((e) => setWerr(String(e))); }, []);
  const dirty = f.name !== (u.name ?? "") || f.country !== (u.country ?? "") || f.useCase !== (u.useCase ?? "") || f.marketing !== !!u.marketing;
  const save = async () => { setBusy(true); try { onChange(await act<AccountState>("profile", f)); toast("Saved."); } catch (e) { toast(String(e), true); } setBusy(false); };
  const page = (p: string) => act("open", { page: p }).catch((e) => toast(String(e), true));
  return (
    <div className="modal acct-modal" onClick={onClose}>
      <div className="dialog acct-dialog" onClick={(e) => e.stopPropagation()}>
        <div style={{ display: "flex", alignItems: "center", gap: 12 }}><span className="avatar big">{initials(u)}</span><div style={{ flex: 1 }}><h3 style={{ margin: 0 }}>{u.name || "Your account"}</h3><div className="dim small">{u.email}{u.created ? ` · member since ${new Date(u.created).toLocaleDateString()}` : ""}</div></div><button className="mini" onClick={onClose}>×</button></div>

        <section>
          <h4>Wallet <span className="dim small">pay as you go</span></h4>
          {werr ? <div className="ai-warn">{werr}</div> : (
            <>
              <div className="acct-stats">
                <div><div className="dim small">Balance</div><b className="big-num">{wallet ? money(wallet.balanceCents, wallet.currency) : "…"}</b></div>
                <div><div className="dim small">AI editing this month</div><b>{wallet ? money(wallet.month.editingCents, wallet.currency) : "…"}</b></div>
                <div><div className="dim small">AI generation this month</div><b>{wallet ? money(wallet.month.generationCents, wallet.currency) : "…"}</b></div>
                <button className="btn accent" onClick={() => page("topUp")}>Top up</button>
              </div>
              {wallet && <CurrencySwitch wallet={wallet} onChange={setWallet} />}
              <div className="acct-recent">
                {wallet && !wallet.recent.length && <div className="dim small">Nothing spent yet this month.</div>}
                {wallet?.recent.map((r, i) => <div key={i} className="acct-row"><span className={"tag " + r.kind}>{r.kind === "ai_editing" ? "Editing" : "Generation"}</span><span style={{ flex: 1 }}>{r.description}</span><span className="dim small">{new Date(r.created_at).toLocaleString()}</span><b>{money(r.cost_cents, r.currency)}</b></div>)}
              </div>
              <button className="link accent-link" onClick={() => page("manage")}>Full history and receipts on the website ↗</button>
            </>
          )}
        </section>

        <section>
          <h4>Profile</h4>
          <div className="two">
            <label>Full name<input value={f.name} onChange={(e) => setF({ ...f, name: e.target.value })} /></label>
            <label>Email<input value={u.email} readOnly title="Change your email on the website" /></label>
            <label>Country<select value={f.country} onChange={(e) => setF({ ...f, country: e.target.value })}><option value="">Choose…</option>{COUNTRIES.map((c) => <option key={c}>{c}</option>)}</select></label>
            <label>What you make<select value={f.useCase} onChange={(e) => setF({ ...f, useCase: e.target.value })}><option value="">Choose…</option>{USE_CASES.map(([id, n]) => <option key={id} value={id}>{n}</option>)}</select></label>
          </div>
          <label className="check"><input type="checkbox" checked={f.marketing} onChange={(e) => setF({ ...f, marketing: e.target.checked })} /> Email me about new Lara features</label>
          <div style={{ display: "flex", gap: 8 }}><button className="btn accent" disabled={!dirty || busy} onClick={save}>Save changes</button></div>
        </section>

        <section>
          <h4>Security</h4>
          <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
            <button className="btn line" onClick={() => act<string>("reset", { email: u.email }).then((t) => toast(t)).catch((e) => toast(String(e), true))}>Change password (email me a link)</button>
            <button className="btn line" onClick={() => page("manage")}>Manage account on the website ↗</button>
            <button className="btn line" onClick={async () => { onChange(await act<AccountState>("signOut")); onClose(); }}>Sign out</button>
          </div>
          <div className="dim small">Account deletion is on the website.</div>
        </section>
      </div>
    </div>
  );
}
