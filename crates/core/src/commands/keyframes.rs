//! Effects on clips, and settings that change over time.

use super::*;
use crate::effects as catalog;
use crate::model::{Effect, Key};

pub static KEYS: &[Command] = &[
    cmd!("effect.add", "Add effect", "Effects", "", true, effect_add, "Put an effect on clips. See Effects in the list for every one there is.", [
        CLIPS,
        req("kind", "text", "Which effect, for example gaussian_blur."),
    ]),
    cmd!("effect.remove", "Remove effect", "Effects", "", true, effect_remove, "Take an effect off a clip.", [
        opt("clip", "clip", "Which clip."), req("effect", "number", "Which effect on the clip.")]),
    cmd!("effect.set", "Change effect setting", "Effects", "", true, effect_set, "Change one setting of an effect. If the setting changes over time, this sets a key at the playhead.", [
        opt("clip", "clip", "Which clip."), req("effect", "number", "Which effect on the clip."),
        req("param", "text", "Which setting."), req("value", "number", "The new value.")]),
    cmd!("effect.set-text", "Change effect words", "Effects", "", true, effect_set_text, "Set the words an effect shows, for example for the Text and Burn-in effects.", [
        opt("clip", "clip", "Which clip."), req("effect", "number", "Which effect on the clip."), req("text", "text", "The words.")]),
    cmd!("effect.analyze", "Analyse the clip for an effect", "Effects", "", true, effect_analyze, "Watch the footage so that Steady the shot and Follow the action know where things move. Lara does the watching; it can take a little while.", [
        opt("clip", "clip", "Which clip."), req("effect", "number", "Which effect on the clip."), opt("result", "text", "Filled in by Lara.")]),
    cmd!("effect.toggle", "Switch effect on or off", "Effects", "", true, effect_toggle, "Turn an effect off without removing it.", [
        opt("clip", "clip", "Which clip."), req("effect", "number", "Which effect on the clip."), opt("on", "bool", "Leave out to switch.")]),
    cmd!("effect.move", "Change effect order", "Effects", "", true, effect_move, "Effects work one after another; move one earlier or later in that order.", [
        opt("clip", "clip", "Which clip."), req("effect", "number", "Which effect on the clip."), req("by", "number", "Places. Negative is earlier.")]),
    cmd!("effect.reset", "Reset effect", "Effects", "", true, effect_reset, "Put every setting of an effect back to how it started and remove its keys.", [
        opt("clip", "clip", "Which clip."), req("effect", "number", "Which effect on the clip.")]),
    cmd!("effect.reset-param", "Reset one effect setting", "Effects", "", true, effect_reset_param, "Put one setting back to how it started.", [
        opt("clip", "clip", "Which clip."), req("effect", "number", "Which effect on the clip."), req("param", "text", "Which setting.")]),
    cmd!("effect.list", "Every effect", "Effects", "", false, effect_list, "The full list of effects, with their settings and ranges.", []),
    cmd!("key.set", "Set a key", "Keys", "", true, key_set, "Fix a setting's value at a moment. Between keys the value glides from one to the next. Settings: x, y, scale, rotation, opacity, volume, or fx.<effect number>.<setting>.", [
        opt("clip", "clip", "Which clip."), req("prop", "text", "Which setting."), req("value", "number", "The value."),
        opt("at", "seconds", "Timeline time. Leave out for the playhead."),
        opt("ease", "choice:linear|smooth|slow-start|slow-end|hold", "How the value moves on from this key.")]),
    cmd!("key.delete", "Delete a key", "Keys", "", true, key_delete, "Remove the key at a moment.", [
        opt("clip", "clip", "Which clip."), req("prop", "text", "Which setting."), opt("at", "seconds", "Timeline time. Leave out for the playhead.")]),
    cmd!("key.move", "Move a key", "Keys", "", true, key_move, "Move a key to another moment.", [
        opt("clip", "clip", "Which clip."), req("prop", "text", "Which setting."), req("from", "seconds", "Where the key is now."), req("to", "seconds", "Where it should go.")]),
    cmd!("key.shift", "Move all keys of a setting", "Keys", "", true, key_shift, "Slide every key of a setting earlier or later together.", [
        opt("clip", "clip", "Which clip."), req("prop", "text", "Which setting."), req("by", "seconds", "How far. Negative is earlier.")]),
    cmd!("key.ease", "Change how a key moves on", "Keys", "", true, key_ease, "Choose how the value leaves a key.", [
        opt("clip", "clip", "Which clip."), req("prop", "text", "Which setting."), opt("at", "seconds", "Timeline time. Leave out for the playhead."),
        req("ease", "choice:linear|smooth|slow-start|slow-end|hold", "The style.")]),
    cmd!("key.animate", "Start or stop animating a setting", "Keys", "", true, key_animate, "Turn on keys for a setting (a key is placed at the playhead), or turn them off and keep the current value.", [
        opt("clip", "clip", "Which clip."), req("prop", "text", "Which setting.")]),
    cmd!("key.clear", "Remove all keys of a setting", "Keys", "", true, key_clear, "Delete every key of a setting and keep its value at the playhead.", [
        opt("clip", "clip", "Which clip."), req("prop", "text", "Which setting.")]),
];

const PROPS: &[&str] = &["x", "y", "scale", "rotation", "opacity", "volume", "pan"];

fn clip_of(s: &Session, p: &Value) -> Result<Id> {
    let c = id(p, "clip").or_else(|| s.selection.first().copied()).ok_or_else(|| EditError("Select a clip first.".into()))?;
    match s.project.seq.find(c) {
        Some((ti, _)) => unlocked(&s.project.seq, ti).map(|_| c),
        None => bail!("That clip is no longer on the timeline."),
    }
}

/// A setting a person can animate: which list of keys it lives in.
enum Target {
    Clip(&'static str),
    Effect(Id, String),
}

/// The description of an effect, picture or sound.
fn def_of(kind: &str) -> Option<&'static catalog::EffectDef> {
    catalog::find(kind).or_else(|| catalog::find_audio(kind))
}

fn parse(c: &Clip, prop: &str) -> Result<Target> {
    if let Some(p) = PROPS.iter().find(|p| **p == prop) {
        return Ok(Target::Clip(p));
    }
    if let Some(rest) = prop.strip_prefix("fx.") {
        if let Some((eid, name)) = rest.split_once('.') {
            if let Ok(eid) = eid.parse::<Id>() {
                let Some(e) = c.effects.iter().find(|e| e.id == eid) else { bail!("That effect is no longer on the clip.") };
                if !e.params.contains_key(name) {
                    bail!("The effect \"{}\" has no setting called \"{name}\".", def_of(&e.kind).map_or(e.kind.as_str(), |d| d.title));
                }
                if catalog::find_audio(&e.kind).is_some() {
                    bail!("The settings of sound effects cannot change over time yet.");
                }
                return Ok(Target::Effect(eid, name.to_string()));
            }
        }
    }
    bail!("\"{prop}\" is not a setting that can change over time. Use x, y, scale, rotation, opacity, volume or fx.<effect>.<setting>.")
}

fn keys_of<'a>(c: &'a mut Clip, t: &Target) -> &'a mut Vec<Key> {
    match t {
        Target::Clip(name) => c.keys.entry(name.to_string()).or_default(),
        Target::Effect(eid, name) => c.effects.iter_mut().find(|e| e.id == *eid).unwrap().keys.entry(name.clone()).or_default(),
    }
}

fn now_value(c: &Clip, t: &Target, at: Tick) -> f64 {
    match t {
        Target::Clip(name) => c.at(name, at),
        Target::Effect(eid, name) => c.effects.iter().find(|e| e.id == *eid).map_or(0.0, |e| e.value(name, c.src_time(at))),
    }
}

fn set_static(c: &mut Clip, t: &Target, v: f64) {
    match t {
        Target::Clip(name) => match *name {
            "x" => c.x = v,
            "y" => c.y = v,
            "scale" => c.scale = v,
            "rotation" => c.rotation = v,
            "opacity" => c.opacity = v,
            "pan" => c.pan = v,
            _ => c.volume = v,
        },
        Target::Effect(eid, name) => {
            c.effects.iter_mut().find(|e| e.id == *eid).unwrap().params.insert(name.clone(), v);
        }
    }
}

fn limits(c: &Clip, t: &Target) -> (f64, f64) {
    match t {
        Target::Clip(name) => match *name {
            "x" | "y" => (-10.0, 10.0),
            "scale" => (0.01, 100.0),
            "rotation" => (-36000.0, 36000.0),
            "opacity" => (0.0, 1.0),
            "pan" => (-100.0, 100.0),
            _ => (-96.0, 24.0),
        },
        Target::Effect(eid, name) => {
            let e = c.effects.iter().find(|e| e.id == *eid).unwrap();
            def_of(&e.kind).and_then(|d| d.params.iter().find(|p| p.name == name)).map_or((f64::MIN, f64::MAX), |p| (p.min, p.max))
        }
    }
}

/// Put a key in a list, replacing one at the same moment.
pub(crate) fn upsert(keys: &mut Vec<Key>, t: Tick, v: f64, ease: Option<&str>) {
    match keys.iter_mut().find(|k| k.t == t) {
        Some(k) => {
            k.v = v;
            if let Some(e) = ease {
                k.ease = e.to_string();
            }
        }
        None => {
            keys.push(Key { t, v, ease: ease.unwrap_or("linear").to_string() });
            keys.sort_by_key(|k| k.t);
        }
    }
}

/// Put a key on a clip setting at timeline time `at` (used by tools that write whole curves).
pub(crate) fn key_at(c: &mut Clip, prop: &str, at: Tick, v: f64) {
    if let Ok(t) = parse(c, prop) {
        let src = c.src_time(at.clamp(c.start, c.end()));
        upsert(keys_of(c, &t), src, v, None);
    }
}

/// Change a setting from a slider: moves the key at the playhead if the setting is animated.
pub(crate) fn put(c: &mut Clip, prop: &str, v: f64, now: Tick) {
    let Ok(t) = parse(c, prop) else { return };
    let animated = !keys_of(c, &t).is_empty();
    if animated {
        let src = c.src_time(now.clamp(c.start, c.end()));
        upsert(keys_of(c, &t), src, v, None);
    } else {
        set_static(c, &t, v);
    }
    tidy_keys(c);
}

fn tidy_keys(c: &mut Clip) {
    c.keys.retain(|_, k| !k.is_empty());
    for e in &mut c.effects {
        e.keys.retain(|_, k| !k.is_empty());
    }
}

fn source_at(c: &Clip, t: Tick) -> Tick {
    c.src_time(t.clamp(c.start, c.end()))
}

fn when(s: &Session, p: &Value, k: &str) -> Tick {
    time(s, p, k).unwrap_or(s.playhead)
}

// ---- effects -------------------------------------------------------------------------------

fn effect_add(s: &mut Session, p: &Value) -> Result<Value> {
    let kind = need(text(p, "kind"), "which effect")?;
    let Some(def) = def_of(kind) else { bail!("Lara has no effect called \"{kind}\". Search for it with Ctrl+K.") };
    let sound = catalog::find_audio(kind).is_some();
    let mut list = targets(s, p)?;
    // A picture and its linked sound are selected together: a picture effect goes on the picture and a sound effect on the sound.
    let fits = |s: &Session, c: Id| s.project.seq.find(c).map_or(false, |(ti, _)| (s.project.seq.tracks[ti].kind == TrackKind::Audio) == sound);
    if list.iter().any(|c| fits(s, *c)) {
        list.retain(|c| fits(s, *c));
    }
    let mut added = vec![];
    for c in list {
        let (ti, _) = s.project.seq.find(c).unwrap();
        unlocked(&s.project.seq, ti)?;
        let on_audio = s.project.seq.tracks[ti].kind == TrackKind::Audio;
        if on_audio != sound {
            bail!("\"{}\" is a {} effect, but this clip is on a {} track.", def.title, if sound { "sound" } else { "picture" }, if on_audio { "sound" } else { "picture" });
        }
        let eid = s.project.new_id();
        let clip = s.project.seq.clip_mut(c).unwrap();
        if clip.text.is_none() && clip.media.is_none() && clip.graphic.is_none() {
            bail!("This clip cannot have effects.");
        }
        let params = def.params.iter().map(|p| (p.name.to_string(), p.default)).collect();
        clip.effects.push(Effect { id: eid, kind: def.kind.to_string(), enabled: true, params, keys: Default::default(), origin: None, text: String::new(), track: None });
        added.push(eid);
    }
    Ok(json!({ "effects": added }))
}

fn find_effect(c: &mut Clip, eid: Id) -> Result<&mut Effect> {
    c.effects.iter_mut().find(|e| e.id == eid).ok_or_else(|| EditError("That effect is no longer on the clip.".into()))
}

fn effect_remove(s: &mut Session, p: &Value) -> Result<Value> {
    let c = clip_of(s, p)?;
    let eid = need(id(p, "effect"), "which effect")?;
    let clip = s.project.seq.clip_mut(c).unwrap();
    find_effect(clip, eid)?;
    clip.effects.retain(|e| e.id != eid);
    Ok(json!({}))
}

fn effect_set(s: &mut Session, p: &Value) -> Result<Value> {
    let c = clip_of(s, p)?;
    let eid = need(id(p, "effect"), "which effect")?;
    let param = need(text(p, "param"), "which setting")?;
    let v = need(num(p, "value"), "a value")?;
    let now = s.playhead;
    let clip = s.project.seq.clip_mut(c).unwrap();
    let e = find_effect(clip, eid)?;
    if let Some(def) = catalog::find_audio(&e.kind) {
        let Some(d) = def.params.iter().find(|q| q.name == param) else { bail!("\"{}\" has no setting called \"{param}\".", def.title) };
        e.params.insert(param.to_string(), v.clamp(d.min, d.max));
        return Ok(json!({}));
    }
    let prop = format!("fx.{eid}.{param}");
    let t = parse(clip, &prop)?;
    let (lo, hi) = limits(clip, &t);
    put(clip, &prop, v.clamp(lo, hi), now);
    Ok(json!({}))
}

fn effect_set_text(s: &mut Session, p: &Value) -> Result<Value> {
    let c = clip_of(s, p)?;
    let eid = need(id(p, "effect"), "which effect")?;
    let words = text(p, "text").unwrap_or("").to_string();
    let e = find_effect(s.project.seq.clip_mut(c).unwrap(), eid)?;
    e.text = words;
    Ok(json!({}))
}

fn effect_analyze(s: &mut Session, p: &Value) -> Result<Value> {
    let c = clip_of(s, p)?;
    let eid = need(id(p, "effect"), "which effect")?;
    let Some(r) = p.get("result").filter(|r| r.is_object()) else { bail!("Lara has to watch the footage for this; it was not done.") };
    let values: Vec<f32> = r.get("values").and_then(Value::as_array).map(|a| a.iter().filter_map(|v| v.as_f64()).map(|v| v as f32).collect()).unwrap_or_default();
    if values.len() < 4 {
        bail!("There is not enough movement information in that clip to use.");
    }
    let track = crate::model::MotionTrack { start: r.get("start").and_then(Value::as_f64).unwrap_or(0.0), rate: r.get("rate").and_then(Value::as_f64).unwrap_or(30.0).max(0.1), values };
    let clip = s.project.seq.clip_mut(c).unwrap();
    let e = find_effect(clip, eid)?;
    if !matches!(e.kind.as_str(), "steady_shot" | "follow_action") {
        bail!("That effect does not need analysing.");
    }
    let n = track.values.len() / 2;
    e.track = Some(track);
    Ok(json!({ "samples": n }))
}

fn effect_toggle(s: &mut Session, p: &Value) -> Result<Value> {
    let c = clip_of(s, p)?;
    let eid = need(id(p, "effect"), "which effect")?;
    let e = find_effect(s.project.seq.clip_mut(c).unwrap(), eid)?;
    e.enabled = switch(e.enabled, p);
    Ok(json!({ "on": e.enabled }))
}

fn effect_move(s: &mut Session, p: &Value) -> Result<Value> {
    let c = clip_of(s, p)?;
    let eid = need(id(p, "effect"), "which effect")?;
    let by = need(whole(p, "by"), "how many places")?;
    let clip = s.project.seq.clip_mut(c).unwrap();
    let from = clip.effects.iter().position(|e| e.id == eid).ok_or_else(|| EditError("That effect is no longer on the clip.".into()))?;
    let to = (from as i64 + by).clamp(0, clip.effects.len() as i64 - 1) as usize;
    let e = clip.effects.remove(from);
    clip.effects.insert(to, e);
    Ok(json!({}))
}

fn effect_reset(s: &mut Session, p: &Value) -> Result<Value> {
    let c = clip_of(s, p)?;
    let eid = need(id(p, "effect"), "which effect")?;
    let e = find_effect(s.project.seq.clip_mut(c).unwrap(), eid)?;
    if let Some(def) = def_of(&e.kind) {
        e.params = def.params.iter().map(|p| (p.name.to_string(), p.default)).collect();
    }
    e.keys.clear();
    Ok(json!({}))
}

fn effect_reset_param(s: &mut Session, p: &Value) -> Result<Value> {
    let c = clip_of(s, p)?;
    let eid = need(id(p, "effect"), "which effect")?;
    let name = need(text(p, "param"), "which setting")?;
    let e = find_effect(s.project.seq.clip_mut(c).unwrap(), eid)?;
    let Some(d) = def_of(&e.kind).and_then(|d| d.params.iter().find(|q| q.name == name)) else { bail!("This effect has no setting called \"{name}\".") };
    e.params.insert(name.to_string(), d.default);
    e.keys.remove(name);
    Ok(json!({}))
}

fn effect_list(_: &mut Session, _: &Value) -> Result<Value> {
    let mut all = catalog::catalog();
    if let (Value::Array(a), Value::Array(b)) = (&mut all, catalog::audio_catalog()) {
        a.extend(b);
    }
    Ok(all)
}

// ---- keys ----------------------------------------------------------------------------------

fn key_set(s: &mut Session, p: &Value) -> Result<Value> {
    let c = clip_of(s, p)?;
    let prop = need(text(p, "prop"), "which setting")?;
    let v = need(num(p, "value"), "a value")?;
    let at = when(s, p, "at");
    let clip = s.project.seq.clip_mut(c).unwrap();
    let t = parse(clip, prop)?;
    let (lo, hi) = limits(clip, &t);
    let src = source_at(clip, at);
    upsert(keys_of(clip, &t), src, v.clamp(lo, hi), text(p, "ease"));
    Ok(json!({}))
}

fn key_delete(s: &mut Session, p: &Value) -> Result<Value> {
    let c = clip_of(s, p)?;
    let prop = need(text(p, "prop"), "which setting")?;
    let at = when(s, p, "at");
    let slack = (s.project.seq.fps.frame() / 2).max(1);
    let clip = s.project.seq.clip_mut(c).unwrap();
    let t = parse(clip, prop)?;
    let src = source_at(clip, at);
    let keys = keys_of(clip, &t);
    let Some(i) = keys.iter().position(|k| (k.t - src).abs() <= slack) else { bail!("There is no key at that moment.") };
    keys.remove(i);
    tidy_keys(clip);
    Ok(json!({}))
}

fn key_move(s: &mut Session, p: &Value) -> Result<Value> {
    let c = clip_of(s, p)?;
    let prop = need(text(p, "prop"), "which setting")?;
    let (Some(from), Some(to)) = (time(s, p, "from"), time(s, p, "to")) else { bail!("Say where the key is and where it should go.") };
    let slack = (s.project.seq.fps.frame() / 2).max(1);
    let clip = s.project.seq.clip_mut(c).unwrap();
    let t = parse(clip, prop)?;
    let (a, b) = (source_at(clip, from), source_at(clip, to));
    let keys = keys_of(clip, &t);
    let Some(i) = keys.iter().position(|k| (k.t - a).abs() <= slack) else { bail!("There is no key at that moment.") };
    let mut k = keys.remove(i);
    k.t = b;
    keys.retain(|o| o.t != b);
    keys.push(k);
    keys.sort_by_key(|k| k.t);
    Ok(json!({}))
}

fn key_shift(s: &mut Session, p: &Value) -> Result<Value> {
    let c = clip_of(s, p)?;
    let prop = need(text(p, "prop"), "which setting")?;
    let by = need(num(p, "by"), "how far to move the keys")?;
    let clip = s.project.seq.clip_mut(c).unwrap();
    let t = parse(clip, prop)?;
    let d = (secs(by) as f64 * clip.speed).round() as Tick;
    for k in keys_of(clip, &t) {
        k.t += d;
    }
    Ok(json!({}))
}

fn key_ease(s: &mut Session, p: &Value) -> Result<Value> {
    let c = clip_of(s, p)?;
    let prop = need(text(p, "prop"), "which setting")?;
    let ease = need(text(p, "ease"), "a style")?.to_string();
    let at = when(s, p, "at");
    let slack = (s.project.seq.fps.frame() / 2).max(1);
    let clip = s.project.seq.clip_mut(c).unwrap();
    let t = parse(clip, prop)?;
    let src = source_at(clip, at);
    let Some(k) = keys_of(clip, &t).iter_mut().find(|k| (k.t - src).abs() <= slack) else { bail!("There is no key at that moment.") };
    k.ease = ease;
    Ok(json!({}))
}

fn key_animate(s: &mut Session, p: &Value) -> Result<Value> {
    let c = clip_of(s, p)?;
    let prop = need(text(p, "prop"), "which setting")?;
    let at = s.playhead;
    let clip = s.project.seq.clip_mut(c).unwrap();
    let t = parse(clip, prop)?;
    let v = now_value(clip, &t, at);
    if keys_of(clip, &t).is_empty() {
        let src = source_at(clip, at);
        upsert(keys_of(clip, &t), src, v, None);
    } else {
        keys_of(clip, &t).clear();
        set_static(clip, &t, v);
    }
    tidy_keys(clip);
    Ok(json!({}))
}

fn key_clear(s: &mut Session, p: &Value) -> Result<Value> {
    let c = clip_of(s, p)?;
    let prop = need(text(p, "prop"), "which setting")?;
    let at = s.playhead;
    let clip = s.project.seq.clip_mut(c).unwrap();
    let t = parse(clip, prop)?;
    let v = now_value(clip, &t, at);
    keys_of(clip, &t).clear();
    set_static(clip, &t, v);
    tidy_keys(clip);
    Ok(json!({}))
}
