import React, { useState } from "react";
import { save } from "@tauri-apps/plugin-dialog";
import { useEscape } from "./keys";

type Exec = (id: string, params?: Record<string, unknown>) => Promise<any>;

const FORMATS: { id: string; cmd: string; title: string; ext: string; help: string }[] = [
  { id: "xml", cmd: "exchange.export-fcp7-xml", title: "Final Cut Pro 7 / Premiere XML", ext: "xml", help: "Layered tracks, dissolves, speed changes and markers. Opens in Premiere Pro, DaVinci Resolve, Final Cut 7 and more." },
  { id: "fcpxml", cmd: "exchange.export-fcpxml", title: "Final Cut Pro X (FCPXML)", ext: "fcpxml", help: "A main storyline with connected clips. Opens in Final Cut Pro and DaVinci Resolve." },
  { id: "otio", cmd: "exchange.export-otio", title: "OpenTimelineIO", ext: "otio", help: "An open format many tools read. Keeps tracks, gaps, transitions, speed and markers." },
  { id: "edl", cmd: "exchange.export-edl", title: "Edit list (EDL)", ext: "edl", help: "The simplest list of cuts and dissolves. Layers cannot be kept." },
  { id: "ale", cmd: "exchange.export-ale", title: "Footage log (ALE)", ext: "ale", help: "A log of the video and sound files in the library, for Avid-style programs." },
];

/** Write the timeline for another program, then say what could not be carried over. */
export function SendModal(props: { exec: Exec; onClose: () => void; name: string }) {
  useEscape(props.onClose);
  const [format, setFormat] = useState("xml");
  const [done, setDone] = useState<null | { path: string; warnings: string[] }>(null);
  const f = FORMATS.find((x) => x.id === format)!;
  const go = async () => {
    const path = await save({ defaultPath: `${props.name}.${f.ext}`, filters: [{ name: f.title, extensions: [f.ext] }] });
    if (!path) return;
    const r = await props.exec(f.cmd, { path });
    if (r) setDone({ path: r.path, warnings: r.warnings ?? [] });
  };
  return (
    <div className="modal" onClick={props.onClose}>
      <div className="dialog" onClick={(e) => e.stopPropagation()}>
        <h3 style={{ margin: 0 }}>Send to another program</h3>
        {!done ? (
          <>
            <div className="layers" style={{ maxHeight: 260 }}>
              {FORMATS.map((x) => (
                <label key={x.id} className={"layer" + (x.id === format ? " on" : "")} style={{ cursor: "pointer" }}>
                  <input type="radio" name="fmt" checked={x.id === format} onChange={() => setFormat(x.id)} />
                  <span className="lname">{x.title}</span>
                </label>
              ))}
            </div>
            <div className="dim">{f.help}</div>
            <div className="chips" style={{ justifyContent: "flex-end" }}>
              <button className="btn line" onClick={props.onClose}>Cancel</button>
              <button className="btn accent" onClick={go}>Save…</button>
            </div>
          </>
        ) : (
          <>
            <div>Saved to <b style={{ wordBreak: "break-all" }}>{done.path}</b></div>
            {done.warnings.length > 0 ? (
              <>
                <div className="dim">The other program will not get:</div>
                <ul style={{ margin: 0, paddingLeft: 18, display: "flex", flexDirection: "column", gap: 4 }}>{done.warnings.map((w, i) => <li key={i}>{w}</li>)}</ul>
              </>
            ) : <div className="dim">Everything on the timeline was carried over.</div>}
            <div className="chips" style={{ justifyContent: "flex-end" }}><button className="btn accent" onClick={props.onClose}>Done</button></div>
          </>
        )}
      </div>
    </div>
  );
}
