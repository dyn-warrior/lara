//! The mixer: a strip for every sound track, submixes, sends, effects on strips and automation.

use super::keyframes::upsert;
use super::*;
use crate::effects as catalog;
use crate::model::{Bus, Effect, Key, Send, Strip};

pub static MIXER: &[Command] = &[
    cmd!("mix.add-submix", "Add submix", "Mixer", "", true, add_submix, "A submix plays several tracks through one strip.", [opt("name", "text", "Name of the submix.")]),
    cmd!("mix.delete-submix", "Delete submix", "Mixer", "", true, delete_submix, "Remove a submix. Tracks that played through it go straight to the main output.", [req("bus", "number", "Which submix.")]),
    cmd!("mix.inspect", "Show the mixer", "Mixer", "", false, inspect, "Every strip with its loudness, pan, effects, sends and where it plays to.", []),
    cmd!("mix.set-strip", "Change a strip", "Mixer", "", true, set_strip, "Rename a strip, mute or solo it, or choose where it plays to.", [
        req("strip", "text", "master, track:<id> or bus:<id>."), opt("name", "text", "New name."), opt("volume", "number", "Loudness, dB."), opt("pan", "number", "Left to right, -100 to 100."),
        opt("muted", "bool", "Silence the strip."), opt("solo", "bool", "Hear only solo strips."), opt("output", "number", "Submix id to play through, or 0 for the main output.")]),
    cmd!("mix.set-value", "Move a fader or pan", "Mixer", "", true, set_value, "Set loudness, pan or a send level. If it changes over time, this writes a key at the playhead.", [
        req("strip", "text", "master, track:<id> or bus:<id>."), req("param", "text", "volume, pan or send.<send id>."), req("value", "number", "The value.")]),
    cmd!("mix.set-mode", "Set automation mode", "Mixer", "", true, set_mode, "off, read, write, touch or latch: how moving a control affects its automation.", [
        req("strip", "text", "master, track:<id> or bus:<id>."), req("param", "text", "volume, pan or send.<send id>."), req("mode", "choice:off|read|write|touch|latch", "The mode.")]),
    cmd!("mix.touch", "Touch a control", "Mixer", "", false, touch, "Hold a control so that changes are recorded (touch and latch modes).", [req("strip", "text", "Which strip."), req("param", "text", "Which control.")]),
    cmd!("mix.release", "Release a control", "Mixer", "", false, release, "Let go of a control.", [req("strip", "text", "Which strip."), req("param", "text", "Which control.")]),
    cmd!("mix.record-start", "Start recording automation", "Mixer", "", false, record_start, "Moves made while playing are written as automation.", []),
    cmd!("mix.record-stop", "Stop recording automation", "Mixer", "", false, record_stop, "Stop writing automation.", []),
    cmd!("mix.add-insert", "Add effect to a strip", "Mixer", "", true, add_insert, "Put a sound effect on a whole strip.", [req("strip", "text", "Which strip."), req("kind", "text", "Which sound effect, for example room_reverb.")]),
    cmd!("mix.remove-insert", "Remove effect from a strip", "Mixer", "", true, remove_insert, "Take a sound effect off a strip.", [req("strip", "text", "Which strip."), req("effect", "number", "Which effect.")]),
    cmd!("mix.set-insert", "Change a strip effect", "Mixer", "", true, set_insert, "Change a setting of an effect on a strip.", [
        req("strip", "text", "Which strip."), req("effect", "number", "Which effect."), req("param", "text", "Which setting."), req("value", "number", "The value."), opt("enabled", "bool", "Switch it on or off.")]),
    cmd!("mix.add-send", "Add a send", "Mixer", "", true, add_send, "Feed some of a track into a submix, for example a shared reverb.", [
        req("strip", "text", "The track, as track:<id>."), req("bus", "number", "Which submix."), opt("level", "number", "Level, dB. Default -6.")]),
    cmd!("mix.set-send", "Change a send", "Mixer", "", true, set_send, "Change how much a track feeds a submix.", [req("strip", "text", "The track."), req("send", "number", "Which send."), opt("level", "number", "Level, dB."), opt("bus", "number", "Feed another submix.")]),
    cmd!("mix.remove-send", "Remove a send", "Mixer", "", true, remove_send, "Stop feeding a submix.", [req("strip", "text", "The track."), req("send", "number", "Which send.")]),
    cmd!("mix.set-keyframe", "Set a mixer key", "Mixer", "", true, set_key, "Fix a control's value at a moment.", [
        req("strip", "text", "Which strip."), req("param", "text", "Which control."), req("value", "number", "The value."), opt("at", "seconds", "Leave out for the playhead."),
        opt("ease", "choice:linear|smooth|slow-start|slow-end|hold", "How it moves on.")]),
    cmd!("mix.delete-keyframe", "Delete a mixer key", "Mixer", "", true, delete_key, "Remove a key.", [req("strip", "text", "Which strip."), req("param", "text", "Which control."), opt("at", "seconds", "Leave out for the playhead.")]),
    cmd!("mix.move-keyframe", "Move a mixer key", "Mixer", "", true, move_key, "Move a key to another moment.", [
        req("strip", "text", "Which strip."), req("param", "text", "Which control."), req("from", "seconds", "Where it is."), req("to", "seconds", "Where it goes."), opt("value", "number", "A new value too.")]),
    cmd!("mix.clear-lane", "Clear automation", "Mixer", "", true, clear_lane, "Remove all keys of a control and keep its value at the playhead.", [req("strip", "text", "Which strip."), req("param", "text", "Which control.")]),
    cmd!("mix.write-automation", "Write a level over a stretch", "Mixer", "", true, write_automation, "Set a control to one value from one moment to another.", [
        req("strip", "text", "Which strip."), req("param", "text", "Which control."), req("from", "seconds", "Start."), req("to", "seconds", "End."), req("value", "number", "The value.")]),
    cmd!("mix.animate", "Start or stop automating a control", "Mixer", "", true, animate, "Turn on automation (a key at the playhead) or turn it off and keep the value.", [req("strip", "text", "Which strip."), req("param", "text", "Which control.")]),
    cmd!("clip-mix.set", "Move a clip fader or pan", "Mixer", "", true, clip_set, "Set a clip's loudness or pan, following its automation mode.", [
        opt("clip", "clip", "Which clip."), req("param", "choice:volume|pan", "Which control."), req("value", "number", "The value.")]),
    cmd!("clip-mix.set-mode", "Set clip automation mode", "Mixer", "", true, clip_mode, "off, read, write, touch or latch for the clip's loudness and pan.", [opt("clip", "clip", "Which clip."), req("mode", "choice:off|read|write|touch|latch", "The mode.")]),
    cmd!("clip-mix.touch", "Touch a clip control", "Mixer", "", false, clip_touch, "Hold a clip's control so changes are recorded.", [opt("clip", "clip", "Which clip."), req("param", "choice:volume|pan", "Which control.")]),
    cmd!("clip-mix.release", "Release a clip control", "Mixer", "", false, clip_release, "Let go of a clip's control.", [opt("clip", "clip", "Which clip."), req("param", "choice:volume|pan", "Which control.")]),
];

const MODES: &[&str] = &["off", "read", "write", "touch", "latch"];

fn spec_of(p: &Value) -> Result<String> {
    Ok(need(text(p, "strip"), "which strip (master, track:<id> or bus:<id>)")?.trim().to_string())
}

fn split(spec: &str) -> Result<(&str, Id)> {
    if spec == "master" {
        return Ok(("master", 0));
    }
    let (kind, rest) = match spec.split_once(':') {
        Some(x) => x,
        None => ("track", spec),
    };
    match (kind, rest.parse::<Id>()) {
        ("track", Ok(n)) => Ok(("track", n)),
        ("bus", Ok(n)) => Ok(("bus", n)),
        _ => bail!("\"{spec}\" is not a strip. Use master, track:<id> or bus:<id>."),
    }
}

fn strip<'a>(seq: &'a mut Sequence, spec: &str) -> Result<&'a mut Strip> {
    match split(spec)? {
        ("master", _) => Ok(&mut seq.master),
        ("bus", n) => seq.buses.iter_mut().find(|b| b.id == n).map(|b| &mut b.strip).ok_or_else(|| EditError("That submix is no longer there.".into())),
        (_, n) => {
            let Some(t) = seq.tracks.iter_mut().find(|t| t.id == n) else { bail!("That track is no longer there.") };
            if t.kind != TrackKind::Audio {
                bail!("Only sound tracks have a mixer strip.");
            }
            Ok(&mut t.strip)
        }
    }
}

fn track_of<'a>(seq: &'a mut Sequence, spec: &str) -> Result<&'a mut Track> {
    match split(spec)? {
        ("track", n) => {
            let Some(t) = seq.tracks.iter_mut().find(|t| t.id == n && t.kind == TrackKind::Audio) else { bail!("That sound track is no longer there.") };
            Ok(t)
        }
        _ => bail!("This needs a sound track, written as track:<id>."),
    }
}

fn check_param(spec: &str, param: &str) -> Result<()> {
    let is_track = split(spec)?.0 == "track";
    match param {
        "volume" | "pan" => Ok(()),
        p if p.starts_with("send.") && is_track && p[5..].parse::<Id>().is_ok() => Ok(()),
        _ => bail!("\"{param}\" is not a control. Use volume, pan or (on tracks) send.<id>."),
    }
}

fn current(seq: &mut Sequence, spec: &str, param: &str, t: Tick) -> Result<f64> {
    if let Some(sid) = param.strip_prefix("send.").and_then(|x| x.parse::<Id>().ok()) {
        let tr = track_of(seq, spec)?;
        let level = tr.sends.iter().find(|s| s.id == sid).map(|s| s.level).ok_or_else(|| EditError("That send is no longer there.".into()))?;
        return Ok(tr.strip.at(param, t, level));
    }
    Ok(strip(seq, spec)?.at(param, t, 0.0))
}

fn put_static(seq: &mut Sequence, spec: &str, param: &str, v: f64) -> Result<()> {
    if let Some(sid) = param.strip_prefix("send.").and_then(|x| x.parse::<Id>().ok()) {
        let tr = track_of(seq, spec)?;
        match tr.sends.iter_mut().find(|s| s.id == sid) {
            Some(s) => s.level = v,
            None => bail!("That send is no longer there."),
        }
        return Ok(());
    }
    let st = strip(seq, spec)?;
    match param {
        "volume" => st.volume = v,
        _ => st.pan = v,
    }
    Ok(())
}

fn limits(param: &str) -> (f64, f64) {
    if param == "pan" { (-100.0, 100.0) } else { (-96.0, 24.0) }
}

fn lane<'a>(seq: &'a mut Sequence, spec: &str, param: &str) -> Result<&'a mut Vec<Key>> {
    // Send automation lives on the track's strip too.
    if param.starts_with("send.") {
        track_of(seq, spec)?;
    }
    Ok(strip(seq, spec)?.keys.entry(param.to_string()).or_default())
}

fn tidy(seq: &mut Sequence, spec: &str) {
    if let Ok(st) = strip(seq, spec) {
        st.keys.retain(|_, k| !k.is_empty());
    }
}

fn touch_id(spec: &str, param: &str) -> String {
    format!("{spec}|{param}")
}

fn mode_of(seq: &mut Sequence, spec: &str, param: &str) -> Result<String> {
    Ok(strip(seq, spec)?.modes.get(param).cloned().unwrap_or_else(|| "read".into()))
}

// ---- submixes and strips -------------------------------------------------------------------

fn add_submix(s: &mut Session, p: &Value) -> Result<Value> {
    let id = s.project.new_id();
    let n = s.project.seq.buses.len() + 1;
    let name = text(p, "name").map(str::to_string).unwrap_or(format!("Submix {n}"));
    s.project.seq.buses.push(Bus { id, name, strip: Strip::default() });
    Ok(json!({ "bus": id }))
}

fn delete_submix(s: &mut Session, p: &Value) -> Result<Value> {
    let bus = need(id(p, "bus"), "which submix")?;
    let seq = &mut s.project.seq;
    let Some(i) = seq.buses.iter().position(|b| b.id == bus) else { bail!("That submix is no longer there.") };
    seq.buses.remove(i);
    for t in &mut seq.tracks {
        if t.output == Some(bus) {
            t.output = None;
        }
        let gone: Vec<String> = t.sends.iter().filter(|x| x.bus == bus).map(|x| format!("send.{}", x.id)).collect();
        t.sends.retain(|x| x.bus != bus);
        for g in gone {
            t.strip.keys.remove(&g);
            t.strip.modes.remove(&g);
        }
    }
    Ok(json!({}))
}

fn strip_json(st: &Strip) -> Value {
    json!({ "volume": st.volume, "pan": st.pan, "automated": st.keys.keys().collect::<Vec<_>>(),
        "inserts": st.effects.iter().map(|e| json!({"id": e.id, "kind": e.kind, "enabled": e.enabled})).collect::<Vec<_>>() })
}

fn inspect(s: &mut Session, _: &Value) -> Result<Value> {
    let seq = &s.project.seq;
    Ok(json!({
        "tracks": seq.tracks.iter().filter(|t| t.kind == TrackKind::Audio).map(|t| json!({
            "id": t.id, "name": t.name, "muted": t.muted, "solo": t.solo, "output": t.output, "strip": strip_json(&t.strip),
            "sends": t.sends.iter().map(|x| json!({"id": x.id, "bus": x.bus, "level": x.level})).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "buses": seq.buses.iter().map(|b| json!({"id": b.id, "name": b.name, "strip": strip_json(&b.strip)})).collect::<Vec<_>>(),
        "master": strip_json(&seq.master),
    }))
}

fn set_strip(s: &mut Session, p: &Value) -> Result<Value> {
    let spec = spec_of(p)?;
    let seq = &mut s.project.seq;
    let (kind, n) = split(&spec)?;
    if let Some(name) = text(p, "name") {
        match kind {
            "track" => track_of(seq, &spec)?.name = name.to_string(),
            "bus" => match seq.buses.iter_mut().find(|b| b.id == n) {
                Some(b) => b.name = name.to_string(),
                None => bail!("That submix is no longer there."),
            },
            _ => bail!("The main output cannot be renamed."),
        }
    }
    if let Some(v) = num(p, "volume") {
        strip(seq, &spec)?.volume = v.clamp(-96.0, 24.0);
    }
    if let Some(v) = num(p, "pan") {
        strip(seq, &spec)?.pan = v.clamp(-100.0, 100.0);
    }
    if let Some(v) = flag(p, "muted") {
        track_of(seq, &spec)?.muted = v;
    }
    if let Some(v) = flag(p, "solo") {
        track_of(seq, &spec)?.solo = v;
    }
    if let Some(out) = whole(p, "output") {
        if out != 0 && !seq.buses.iter().any(|b| b.id == out as Id) {
            bail!("There is no submix with that id.");
        }
        track_of(seq, &spec)?.output = if out == 0 { None } else { Some(out as Id) };
    }
    Ok(json!({}))
}

// ---- controls and automation ---------------------------------------------------------------

fn write_key(s: &mut Session, spec: &str, param: &str, v: f64, at: Tick, ease: Option<&str>) -> Result<()> {
    lane_upsert(&mut s.project.seq, spec, param, at, v, ease)
}

fn lane_upsert(seq: &mut Sequence, spec: &str, param: &str, at: Tick, v: f64, ease: Option<&str>) -> Result<()> {
    upsert(lane(seq, spec, param)?, at, v, ease);
    Ok(())
}

fn set_value(s: &mut Session, p: &Value) -> Result<Value> {
    let spec = spec_of(p)?;
    let param = need(text(p, "param"), "which control")?.to_string();
    check_param(&spec, &param)?;
    let (lo, hi) = limits(&param);
    let v = need(num(p, "value"), "a value")?.clamp(lo, hi);
    let at = s.playhead;
    let mode = mode_of(&mut s.project.seq, &spec, &param)?;
    let has_lane = strip(&mut s.project.seq, &spec)?.keys.get(&param).map_or(false, |k| !k.is_empty());
    let touching = s.touching.contains(&touch_id(&spec, &param));
    // While recording automation, every move is written (except on controls switched off).
    let recording = s.recording && mode != "off";
    let write = recording || match mode.as_str() {
        "off" => false,
        "write" => true,
        "touch" | "latch" => {
            if touching {
                true
            } else if has_lane {
                bail!("This control is in {mode} mode. Touch it first, or change its mode.");
            } else {
                false
            }
        }
        _ => has_lane,
    };
    if write {
        write_key(s, &spec, &param, v, at, None)?;
    } else {
        put_static(&mut s.project.seq, &spec, &param, v)?;
    }
    Ok(json!({ "written": write }))
}

fn set_mode(s: &mut Session, p: &Value) -> Result<Value> {
    let spec = spec_of(p)?;
    let param = need(text(p, "param"), "which control")?.to_string();
    check_param(&spec, &param)?;
    let mode = need(text(p, "mode"), "a mode")?;
    if !MODES.contains(&mode) {
        bail!("The mode must be one of: {}.", MODES.join(", "));
    }
    strip(&mut s.project.seq, &spec)?.modes.insert(param, mode.to_string());
    Ok(json!({}))
}

fn touch(s: &mut Session, p: &Value) -> Result<Value> {
    let spec = spec_of(p)?;
    let param = need(text(p, "param"), "which control")?;
    check_param(&spec, param)?;
    strip(&mut s.project.seq, &spec)?;
    s.touching.insert(touch_id(&spec, param));
    Ok(json!({}))
}

fn release(s: &mut Session, p: &Value) -> Result<Value> {
    let spec = spec_of(p)?;
    let param = need(text(p, "param"), "which control")?;
    s.touching.remove(&touch_id(&spec, param));
    Ok(json!({}))
}

fn record_start(s: &mut Session, _: &Value) -> Result<Value> {
    s.recording = true;
    Ok(json!({}))
}

fn record_stop(s: &mut Session, _: &Value) -> Result<Value> {
    s.recording = false;
    s.touching.clear();
    Ok(json!({}))
}

// ---- inserts -------------------------------------------------------------------------------

fn add_insert(s: &mut Session, p: &Value) -> Result<Value> {
    let spec = spec_of(p)?;
    let kind = need(text(p, "kind"), "which sound effect")?;
    let Some(def) = catalog::find_audio(kind) else { bail!("\"{kind}\" is not a sound effect. Search for it with Ctrl+K.") };
    let eid = s.project.new_id();
    let params = def.params.iter().map(|q| (q.name.to_string(), q.default)).collect();
    strip(&mut s.project.seq, &spec)?.effects.push(Effect { id: eid, kind: kind.to_string(), enabled: true, params, keys: Default::default(), origin: None, text: String::new(), track: None });
    Ok(json!({ "effect": eid }))
}

fn remove_insert(s: &mut Session, p: &Value) -> Result<Value> {
    let spec = spec_of(p)?;
    let eid = need(id(p, "effect"), "which effect")?;
    let st = strip(&mut s.project.seq, &spec)?;
    let before = st.effects.len();
    st.effects.retain(|e| e.id != eid);
    if st.effects.len() == before {
        bail!("That effect is no longer on the strip.");
    }
    Ok(json!({}))
}

fn set_insert(s: &mut Session, p: &Value) -> Result<Value> {
    let spec = spec_of(p)?;
    let eid = need(id(p, "effect"), "which effect")?;
    let st = strip(&mut s.project.seq, &spec)?;
    let Some(e) = st.effects.iter_mut().find(|e| e.id == eid) else { bail!("That effect is no longer on the strip.") };
    if let Some(on) = flag(p, "enabled") {
        e.enabled = on;
    }
    if let (Some(param), Some(v)) = (text(p, "param"), num(p, "value")) {
        let Some(d) = catalog::find_audio(&e.kind).and_then(|d| d.params.iter().find(|q| q.name == param)) else { bail!("This effect has no setting called \"{param}\".") };
        e.params.insert(param.to_string(), v.clamp(d.min, d.max));
    }
    Ok(json!({}))
}

// ---- sends ---------------------------------------------------------------------------------

fn add_send(s: &mut Session, p: &Value) -> Result<Value> {
    let spec = spec_of(p)?;
    let bus = need(id(p, "bus"), "which submix")?;
    if !s.project.seq.buses.iter().any(|b| b.id == bus) {
        bail!("There is no submix with that id.");
    }
    let sid = s.project.new_id();
    track_of(&mut s.project.seq, &spec)?.sends.push(Send { id: sid, bus, level: num(p, "level").unwrap_or(-6.0).clamp(-96.0, 24.0) });
    Ok(json!({ "send": sid }))
}

fn set_send(s: &mut Session, p: &Value) -> Result<Value> {
    let spec = spec_of(p)?;
    let sid = need(id(p, "send"), "which send")?;
    if let Some(bus) = id(p, "bus") {
        if !s.project.seq.buses.iter().any(|b| b.id == bus) {
            bail!("There is no submix with that id.");
        }
    }
    let tr = track_of(&mut s.project.seq, &spec)?;
    let Some(x) = tr.sends.iter_mut().find(|x| x.id == sid) else { bail!("That send is no longer there.") };
    if let Some(l) = num(p, "level") {
        x.level = l.clamp(-96.0, 24.0);
    }
    if let Some(b) = id(p, "bus") {
        x.bus = b;
    }
    Ok(json!({}))
}

fn remove_send(s: &mut Session, p: &Value) -> Result<Value> {
    let spec = spec_of(p)?;
    let sid = need(id(p, "send"), "which send")?;
    let tr = track_of(&mut s.project.seq, &spec)?;
    let before = tr.sends.len();
    tr.sends.retain(|x| x.id != sid);
    if tr.sends.len() == before {
        bail!("That send is no longer there.");
    }
    tr.strip.keys.remove(&format!("send.{sid}"));
    tr.strip.modes.remove(&format!("send.{sid}"));
    Ok(json!({}))
}

// ---- keys ----------------------------------------------------------------------------------

fn param_of<'a>(p: &'a Value, spec: &str) -> Result<&'a str> {
    let param = need(text(p, "param"), "which control")?;
    check_param(spec, param)?;
    Ok(param)
}

fn set_key(s: &mut Session, p: &Value) -> Result<Value> {
    let spec = spec_of(p)?;
    let param = param_of(p, &spec)?.to_string();
    let (lo, hi) = limits(&param);
    let v = need(num(p, "value"), "a value")?.clamp(lo, hi);
    let at = time(s, p, "at").unwrap_or(s.playhead).max(0);
    write_key(s, &spec, &param, v, at, text(p, "ease"))?;
    Ok(json!({}))
}

fn delete_key(s: &mut Session, p: &Value) -> Result<Value> {
    let spec = spec_of(p)?;
    let param = param_of(p, &spec)?.to_string();
    let at = time(s, p, "at").unwrap_or(s.playhead);
    let slack = (s.project.seq.fps.frame() / 2).max(1);
    let keys = lane(&mut s.project.seq, &spec, &param)?;
    let Some(i) = keys.iter().position(|k| (k.t - at).abs() <= slack) else {
        tidy(&mut s.project.seq, &spec);
        bail!("There is no key at that moment.");
    };
    keys.remove(i);
    tidy(&mut s.project.seq, &spec);
    Ok(json!({}))
}

fn move_key(s: &mut Session, p: &Value) -> Result<Value> {
    let spec = spec_of(p)?;
    let param = param_of(p, &spec)?.to_string();
    let (Some(from), Some(to)) = (time(s, p, "from"), time(s, p, "to")) else { bail!("Say where the key is and where it should go.") };
    let slack = (s.project.seq.fps.frame() / 2).max(1);
    let new_v = num(p, "value");
    let keys = lane(&mut s.project.seq, &spec, &param)?;
    let Some(i) = keys.iter().position(|k| (k.t - from).abs() <= slack) else {
        tidy(&mut s.project.seq, &spec);
        bail!("There is no key at that moment.");
    };
    let mut k = keys.remove(i);
    k.t = to.max(0);
    if let Some(v) = new_v {
        k.v = v;
    }
    keys.retain(|o| o.t != k.t);
    keys.push(k);
    keys.sort_by_key(|k| k.t);
    Ok(json!({}))
}

fn clear_lane(s: &mut Session, p: &Value) -> Result<Value> {
    let spec = spec_of(p)?;
    let param = param_of(p, &spec)?.to_string();
    let at = s.playhead;
    let v = current(&mut s.project.seq, &spec, &param, at)?;
    lane(&mut s.project.seq, &spec, &param)?.clear();
    put_static(&mut s.project.seq, &spec, &param, v)?;
    tidy(&mut s.project.seq, &spec);
    Ok(json!({}))
}

fn write_automation(s: &mut Session, p: &Value) -> Result<Value> {
    let spec = spec_of(p)?;
    let param = param_of(p, &spec)?.to_string();
    let (lo, hi) = limits(&param);
    let v = need(num(p, "value"), "a value")?.clamp(lo, hi);
    let (Some(a), Some(b)) = (time(s, p, "from"), time(s, p, "to")) else { bail!("Say where the stretch starts and ends.") };
    if b <= a {
        bail!("The end has to come after the start.");
    }
    let before = current(&mut s.project.seq, &spec, &param, a)?;
    let after = current(&mut s.project.seq, &spec, &param, b)?;
    let frame = s.project.seq.fps.frame();
    let seq = &mut s.project.seq;
    // Keep the old curve up to the stretch, hold the new value across it, then return to the old curve.
    let keys = lane(seq, &spec, &param)?;
    keys.retain(|k| k.t < a || k.t > b);
    upsert(keys, (a - frame).max(0), before, Some("linear"));
    upsert(keys, a, v, Some("hold"));
    upsert(keys, b, v, Some("linear"));
    upsert(keys, b + frame, after, Some("linear"));
    Ok(json!({}))
}

fn animate(s: &mut Session, p: &Value) -> Result<Value> {
    let spec = spec_of(p)?;
    let param = param_of(p, &spec)?.to_string();
    let at = s.playhead;
    let v = current(&mut s.project.seq, &spec, &param, at)?;
    let has = !lane(&mut s.project.seq, &spec, &param)?.is_empty();
    if has {
        lane(&mut s.project.seq, &spec, &param)?.clear();
        put_static(&mut s.project.seq, &spec, &param, v)?;
    } else {
        write_key(s, &spec, &param, v, at, None)?;
    }
    tidy(&mut s.project.seq, &spec);
    Ok(json!({}))
}

// ---- clip faders ---------------------------------------------------------------------------

fn clip_id(s: &Session, p: &Value) -> Result<Id> {
    let c = id(p, "clip").or_else(|| s.selection.first().copied()).ok_or_else(|| EditError("Select a clip first.".into()))?;
    match s.project.seq.find(c) {
        Some((ti, _)) if s.project.seq.tracks[ti].kind == TrackKind::Audio => {
            unlocked(&s.project.seq, ti)?;
            Ok(c)
        }
        Some(_) => bail!("That is a picture clip; it has no loudness or pan."),
        None => bail!("That clip is no longer on the timeline."),
    }
}

fn clip_param(p: &Value) -> Result<&str> {
    match text(p, "param") {
        Some(x @ ("volume" | "pan")) => Ok(x),
        _ => bail!("Choose volume or pan."),
    }
}

fn clip_set(s: &mut Session, p: &Value) -> Result<Value> {
    let c = clip_id(s, p)?;
    let param = clip_param(p)?.to_string();
    let (lo, hi) = limits(&param);
    let v = need(num(p, "value"), "a value")?.clamp(lo, hi);
    let now = s.playhead;
    let touching = s.touching.contains(&format!("clip:{c}|{param}"));
    let recording = s.recording;
    let clip = s.project.seq.clip_mut(c).unwrap();
    let has_lane = clip.keys.get(&param).map_or(false, |k| !k.is_empty());
    let write = (recording && clip.mix_mode != "off") || match clip.mix_mode.as_str() {
        "off" => false,
        "write" => true,
        "touch" | "latch" => {
            if touching {
                true
            } else if has_lane {
                bail!("This clip is in {} mode. Touch the control first, or change the mode.", clip.mix_mode);
            } else {
                false
            }
        }
        _ => has_lane,
    };
    if write {
        super::keyframes::key_at(clip, &param, now, v);
    } else {
        match param.as_str() {
            "volume" => clip.volume = v,
            _ => clip.pan = v,
        }
    }
    Ok(json!({ "written": write }))
}

fn clip_mode(s: &mut Session, p: &Value) -> Result<Value> {
    let c = clip_id(s, p)?;
    let mode = need(text(p, "mode"), "a mode")?;
    if !MODES.contains(&mode) {
        bail!("The mode must be one of: {}.", MODES.join(", "));
    }
    s.project.seq.clip_mut(c).unwrap().mix_mode = mode.to_string();
    Ok(json!({}))
}

fn clip_touch(s: &mut Session, p: &Value) -> Result<Value> {
    let c = clip_id(s, p)?;
    s.touching.insert(format!("clip:{c}|{}", clip_param(p)?));
    Ok(json!({}))
}

fn clip_release(s: &mut Session, p: &Value) -> Result<Value> {
    let c = clip_id(s, p)?;
    s.touching.remove(&format!("clip:{c}|{}", clip_param(p)?));
    Ok(json!({}))
}
