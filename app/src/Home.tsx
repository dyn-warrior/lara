import React, { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Icon, Logo } from "./icons";
import { Style, StyleCard, StyleChips, StyleGallery, useStyles } from "./Styles";

type Recent = { path: string; name: string; opened: number; seconds: number; width: number; height: number; thumb?: string };
export type Start = { text: string; style: Style | null; ratio: [number, number] | null; files: boolean };

const RATIOS: [string, number, number][] = [["16:9", 1920, 1080], ["9:16", 1080, 1920], ["1:1", 1080, 1080], ["4:5", 1080, 1350]];
const QUICK: { title: string; about: string; icon: string; text?: string; files?: boolean; ratio?: [number, number] }[] = [
  { title: "Reel from footage", about: "Your clips → a 9:16 reel with captions and music", icon: "film", text: "Make a punchy vertical reel from my footage: best moments, captions, music and sound effects.", files: true, ratio: [1080, 1920] },
  { title: "YouTube video", about: "Raw footage → a finished 16:9 edit", icon: "media", text: "Edit my raw footage into a finished YouTube video: tight cuts, B-roll, titles, captions and music.", files: true, ratio: [1920, 1080] },
  { title: "Auto captions", about: "Words on screen, timed to the voice", icon: "captions", text: "Add stylish auto captions to my video, timed to the voice.", files: true },
  { title: "Video from an idea", about: "No footage: script, voice, visuals", icon: "spark", text: "Make a short video about: " },
  { title: "AI video clip", about: "Generate a shot from words", icon: "ai", text: "Generate an AI video clip of: " },
  { title: "Explainer", about: "Animated diagrams and text", icon: "shapes", text: "Make an animated explainer video about: " },
];

/** The first thing Lara shows: say what to make, pick a style, start from a ready-made kind of video, or open a
 * project. The editor opens once something is chosen. */
export default function Home(props: { unsaved: { id: string; name: string; modified: number } | null; onRecover: (keep: boolean) => void; canGoBack: string | null; onBack: () => void; onStart: (s: Start) => void; onNew: (ratio: [number, number]) => void; onOpen: () => void; onOpenPath: (p: string) => void }) {
  const [text, setText] = useState("");
  const [style, setStyle] = useState<Style | null>(null);
  const [ratio, setRatio] = useState<[number, number] | null>(null);
  const [gallery, setGallery] = useState(false);
  const [recent, setRecent] = useState<Recent[]>([]);
  const { styles } = useStyles();
  const load = () => invoke<Recent[]>("recent_projects").then(setRecent).catch(() => {});
  useEffect(() => { load(); }, []);
  const go = (files = false, t = text) => props.onStart({ text: t.trim() || (style ? "Make a video in this style." : ""), style, ratio, files });
  const shown = [...styles].sort((a, b) => Number(b.pinned) - Number(a.pinned) || (b.lastUsed ?? b.created ?? 0) - (a.lastUsed ?? a.created ?? 0)).slice(0, 10);
  return (
    <div className="home">
      <div className="home-top">
        <div className="brand"><Logo size={30} /> Lara</div>
        <span className="spacer" />
        {props.canGoBack && <button className="btn" onClick={props.onBack}>Back to {props.canGoBack} <Icon name="chevR" size={14} /></button>}
      </div>
      <div className="home-body">
        <div className="hero">
          <h1>What do you want to make?</h1>
          <div className="hero-box">
            <textarea rows={3} value={text} autoFocus placeholder={style ? `Describe your video (${style.name} style)` : "Describe your video or paste a link"}
              onChange={(e) => setText(e.target.value)} onKeyDown={(e) => { if (e.key === "Enter" && !e.shiftKey) { e.preventDefault(); if (text.trim() || style) go(); } }} />
            <StyleChips chosen={style} onChoose={setStyle} onMore={() => setGallery(true)} />
            <div className="hero-row">
              <div className="ratios-mini">
                {RATIOS.map(([l, w, h]) => <button key={l} className={"chip" + (ratio && ratio[0] === w && ratio[1] === h ? " on" : "")} onClick={() => setRatio(ratio && ratio[0] === w && ratio[1] === h ? null : [w, h])} title={`${w}×${h}`}>{l}</button>)}
              </div>
              <span className="spacer" />
              <button className="btn" onClick={() => go(true)} title="Choose your footage, then Lara starts"><Icon name="attach" size={14} /> Add footage and start</button>
              <button className="btn accent big" disabled={!text.trim() && !style} onClick={() => go()}>Start <Icon name="chevR" size={14} /></button>
            </div>
          </div>
        </div>

        {props.unsaved && (
          <div className="home-recover">
            <Icon name="film" size={20} />
            <div><b>Continue where you left off</b><div className="dim small">“{props.unsaved.name}”, not saved, from {new Date(props.unsaved.modified * 1000).toLocaleString()}</div></div>
            <span className="spacer" />
            <button className="btn accent" onClick={() => props.onRecover(true)}>Continue editing</button>
            <button className="btn" onClick={() => { if (window.confirm("Throw away the unsaved copy? This cannot be undone.")) props.onRecover(false); }}>Discard</button>
          </div>
        )}
        <div className="home-sec">
          <div className="home-sec-head"><b>Start from</b></div>
          <div className="quick">
            <button className="qcard new" onClick={() => props.onNew(ratio ?? [1920, 1080])}><Icon name="plus" size={22} /><b>New project</b><span>Empty timeline, edit by hand</span></button>
            {QUICK.map((q) => (
              <button key={q.title} className="qcard" onClick={() => { if (q.ratio) setRatio(q.ratio); if (q.text?.endsWith(": ")) setText(q.text); else props.onStart({ text: q.text ?? "", style, ratio: q.ratio ?? ratio, files: !!q.files }); }}>
                <Icon name={q.icon} size={20} /><b>{q.title}</b><span>{q.about}</span>
              </button>
            ))}
          </div>
        </div>

        <div className="home-sec">
          <div className="home-sec-head"><b>Styles</b><span className="dim small">{styles.length ? "Pick one by its example; it travels with your request" : ""}</span><span className="spacer" /><button className="link accent-link" onClick={() => setGallery(true)}>{styles.length ? `See all ${styles.length}` : "Open the style library"}</button></div>
          {shown.length ? (
            <div className="home-styles">{shown.map((s) => <StyleCard key={s.slug} s={s} selected={style?.slug === s.slug} onPick={(x) => setStyle(style?.slug === x.slug ? null : x)} />)}</div>
          ) : (
            <div className="home-empty">No styles yet.</div>
          )}
        </div>

        <div className="home-sec">
          <div className="home-sec-head"><b>Recent projects</b><span className="spacer" /><button className="link accent-link" onClick={props.onOpen}>Open a project…</button></div>
          {recent.length ? (
            <div className="recent">
              {recent.map((r) => (
                <div key={r.path} className="rcard" onClick={() => props.onOpenPath(r.path)} title={r.path}>
                  <div className="rpic" style={r.thumb ? { backgroundImage: `url(${r.thumb})` } : undefined}>{!r.thumb && <Icon name="film" size={22} />}<span className="rdur">{Math.floor(r.seconds / 60)}:{String(Math.floor(r.seconds % 60)).padStart(2, "0")}</span></div>
                  <div className="rname"><span>{r.name || r.path.split(/[\\/]/).pop()}</span><button className="link dim" title="Remove from this list (the file stays)" onClick={(e) => { e.stopPropagation(); invoke("forget_recent", { path: r.path }).then(load); }}>✕</button></div>
                  <div className="rwhen">{new Date(r.opened * 1000).toLocaleDateString()} · {r.width}×{r.height}</div>
                </div>
              ))}
            </div>
          ) : <div className="home-empty">Projects you open or save show up here.</div>}
        </div>
      </div>
      {gallery && <StyleGallery chosen={style} onPick={(s) => setStyle(s)} onClose={() => setGallery(false)} />}
    </div>
  );
}
