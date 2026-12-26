import React, { useEffect, useState } from "react";
import { api, Effect, EffectDef, glide, Strip, TPS, View } from "./api";
import { Icon } from "./icons";
import { Slider } from "./Props";

type Exec = (id: string, params?: Record<string, unknown>) => Promise<any>;

let soundFx: EffectDef[] | null = null;

export default function Mixer(props: { view: View; exec: Exec; playhead: number; onClose: () => void }) {
  const { view, exec } = props;
  const seq = view.project.seq;
  const [fx, setFx] = useState<EffectDef[]>(soundFx ?? []);
  useEffect(() => { if (!soundFx) api.effects().then((d) => { soundFx = d.filter((x) => x.audio); setFx(soundFx); }); }, []);
  const tracks = seq.tracks.filter((t) => t.kind === "audio");
  const now = props.playhead * TPS;

  return (
    <div className="mixer">
      <div className="mixer-head">
        <b>Mixer</b>
        <span style={{ color: "var(--dim)" }}>Each strip is a sound track. Submixes play several tracks together.</span>
        <span className="spacer" />
        <button className="btn" onClick={() => exec("mix.add-submix")}><Icon name="plus" size={15} /> Submix</button>
        <button className="btn" onClick={props.onClose}><Icon name="x" size={16} /> Close</button>
      </div>
      <div className="strips">
        {tracks.map((t) => (
          <StripCard key={t.id} spec={`track:${t.id}`} name={t.name} strip={t.strip} now={now} exec={exec} fx={fx}
            track={t} buses={seq.buses} />
        ))}
        {seq.buses.map((b) => (
          <StripCard key={"b" + b.id} spec={`bus:${b.id}`} name={b.name} strip={b.strip} now={now} exec={exec} fx={fx} bus={b.id} />
        ))}
        <StripCard spec="master" name="Main output" strip={seq.master} now={now} exec={exec} fx={fx} master />
      </div>
    </div>
  );
}

function StripCard(props: {
  spec: string; name: string; strip: Strip; now: number; exec: Exec; fx: EffectDef[];
  track?: View["project"]["seq"]["tracks"][number]; buses?: View["project"]["seq"]["buses"]; bus?: number; master?: boolean;
}) {
  const { spec, strip, exec, now } = props;
  const vol = glide(strip.keys.volume, now, strip.volume);
  const pan = glide(strip.keys.pan, now, strip.pan);
  const mode = strip.modes.volume ?? "read";
  const set = (param: string, value: number) => exec("mix.set-value", { strip: spec, param, value });
  return (
    <div className={"strip" + (props.master ? " master" : "")}>
      <div className="strip-name">
        {props.bus != null ? (
          <input defaultValue={props.name} onBlur={(e) => exec("mix.set-strip", { strip: spec, name: e.target.value })} />
        ) : <b>{props.name}</b>}
        {props.bus != null && <button className="mini" title="Delete submix" onClick={() => exec("mix.delete-submix", { bus: props.bus })}><Icon name="trash" size={14} /></button>}
      </div>
      <Slider label="Loudness" value={vol} min={-60} max={12} step={0.5} unit=" dB" reset={0} show={(v) => (v > 0 ? "+" : "") + v.toFixed(1)}
        onLive={(v) => set("volume", v)} keyed={(strip.keys.volume?.length ?? 0) > 0} onKey={() => exec("mix.animate", { strip: spec, param: "volume" })} />
      {(strip.keys.volume?.length ?? 0) > 0 && (
        <select value={mode} onChange={(e) => exec("mix.set-mode", { strip: spec, param: "volume", mode: e.target.value })} title="What moving the fader does to its automation">
          {["read", "write", "touch", "latch", "off"].map((m) => <option key={m} value={m}>Automation: {m}</option>)}
        </select>
      )}
      <Slider label="Pan" value={pan} min={-100} max={100} step={1} reset={0} show={(v) => (v === 0 ? "centre" : v < 0 ? `${-Math.round(v)} left` : `${Math.round(v)} right`)}
        onLive={(v) => set("pan", v)} keyed={(strip.keys.pan?.length ?? 0) > 0} onKey={() => exec("mix.animate", { strip: spec, param: "pan" })} />
      {props.track && (
        <>
          <div className="chips">
            <button className={"chip" + (props.track.muted ? " on" : "")} onClick={() => exec("mix.set-strip", { strip: spec, muted: !props.track!.muted })}>Mute</button>
            <button className={"chip" + (props.track.solo ? " on" : "")} onClick={() => exec("mix.set-strip", { strip: spec, solo: !props.track!.solo })}>Solo</button>
          </div>
          <select value={props.track.output ?? 0} onChange={(e) => exec("mix.set-strip", { strip: spec, output: Number(e.target.value) })}>
            <option value={0}>Plays to: main output</option>
            {props.buses?.map((b) => <option key={b.id} value={b.id}>Plays to: {b.name}</option>)}
          </select>
          {props.track.sends.map((s) => (
            <div key={s.id} className="send">
              <Slider label={`Send to ${props.buses?.find((b) => b.id === s.bus)?.name ?? "?"}`} value={glide(strip.keys[`send.${s.id}`], now, s.level)} min={-60} max={12} step={0.5} unit=" dB" reset={-6}
                onLive={(v) => set(`send.${s.id}`, v)} />
              <button className="mini" title="Remove send" onClick={() => exec("mix.remove-send", { strip: spec, send: s.id })}><Icon name="x" size={13} /></button>
            </div>
          ))}
          {(props.buses?.length ?? 0) > 0 && (
            <select value="" onChange={(e) => e.target.value && exec("mix.add-send", { strip: spec, bus: Number(e.target.value) })}>
              <option value="">+ Add a send…</option>
              {props.buses!.map((b) => <option key={b.id} value={b.id}>{b.name}</option>)}
            </select>
          )}
        </>
      )}
      <Inserts spec={spec} effects={strip.effects} fx={props.fx} exec={exec} />
    </div>
  );
}

function Inserts(props: { spec: string; effects: Effect[]; fx: EffectDef[]; exec: Exec }) {
  const { spec, exec } = props;
  const groups = Array.from(new Set(props.fx.map((d) => d.group)));
  return (
    <div className="inserts">
      {props.effects.map((e) => {
        const def = props.fx.find((d) => d.kind === e.kind);
        return (
          <div key={e.id} className="insert">
            <div className="fxhead">
              <b style={{ flex: 1, opacity: e.enabled ? 1 : 0.45 }}>{def?.title ?? e.kind}</b>
              <button className={"mini" + (e.enabled ? " on" : "")} onClick={() => exec("mix.set-insert", { strip: spec, effect: e.id, enabled: !e.enabled })}><Icon name={e.enabled ? "eye" : "eyeoff"} size={14} /></button>
              <button className="mini" onClick={() => exec("mix.remove-insert", { strip: spec, effect: e.id })}><Icon name="x" size={13} /></button>
            </div>
            {def?.params.slice(0, 4).map((p) => (
              <Slider key={p.name} label={p.title} value={e.params[p.name] ?? p.default} min={p.min} max={p.max} step={p.max - p.min > 50 ? 1 : 0.1} reset={p.default}
                onLive={(v) => exec("mix.set-insert", { strip: spec, effect: e.id, param: p.name, value: v })} />
            ))}
          </div>
        );
      })}
      <select value="" onChange={(e) => e.target.value && exec("mix.add-insert", { strip: spec, kind: e.target.value })}>
        <option value="">+ Add an effect…</option>
        {groups.map((g) => (
          <optgroup key={g} label={g}>{props.fx.filter((d) => d.group === g).map((d) => <option key={d.kind} value={d.kind}>{d.title}</option>)}</optgroup>
        ))}
      </select>
    </div>
  );
}
