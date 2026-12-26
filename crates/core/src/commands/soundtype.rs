//! Sound types: say what a sound is (speech, music, effects, ambience) and get the settings that suit it.
//! The settings are turned into ordinary sound effects on the clip, marked as owned by this panel.

use super::keyframes::key_at;
use super::*;
use crate::effects as catalog;
use crate::model::Effect;
use std::collections::BTreeMap;

pub static SOUND_TYPES: &[Command] = &[
    cmd!("sound-role.set-type", "Say what this sound is", "Sound types", "", true, set_type, "Mark clips as dialogue, music, sfx or ambience and get the matching settings.", [
        CLIPS, req("type", "choice:dialogue|music|sfx|ambience", "What the sound is.")]),
    cmd!("sound-role.clear-type", "Clear the sound type", "Sound types", "", true, clear_type, "Remove the type and the effects it made.", [CLIPS]),
    cmd!("sound-role.set", "Change a sound setting", "Sound types", "", true, set_setting, "Change one sound-type setting.", [
        opt("clip", "clip", "Which clip."), req("key", "text", "Which setting, for example compress or reverb."), req("value", "number", "The value.")]),
    cmd!("sound-role.inspect", "Show sound settings", "Sound types", "", false, inspect, "The type, settings and ranges for a clip, and the ready-made presets.", [opt("clip", "clip", "Which clip.")]),
    cmd!("sound-role.apply-preset", "Use a sound preset", "Sound types", "", true, apply_preset, "Give clips the type and settings of a saved or built-in preset.", [CLIPS, req("preset", "text", "The preset's name.")]),
    cmd!("sound-role.save-preset", "Save sound settings as a preset", "Sound types", "", true, save_preset, "Keep a clip's sound type and settings under a name.", [opt("clip", "clip", "Which clip."), req("name", "text", "Name of the preset.")]),
    cmd!("sound-role.delete-preset", "Delete a sound preset", "Sound types", "", true, delete_preset, "Remove a preset you saved.", [req("name", "text", "Name of the preset.")]),
    cmd!("sound-role.auto-match", "Match loudness", "Sound types", "", true, auto_match, "Set each clip's loudness so it reads the target level. Lara listens to the sound first.", [
        CLIPS, opt("target", "number", "Target loudness in LUFS. Default is the clip's own target, usually -23."), opt("measured", "text", "Filled in by Lara after listening.")]),
    cmd!("sound-role.generate-ducking", "Lower music under speech", "Sound types", "", true, ducking, "Find where the speech is and lower the music there, with smooth fades.", [
        opt("clips", "clips", "The music clips. Leave out for every clip marked as music."), opt("amount", "number", "How far to lower it, dB. Default -12."),
        opt("fade", "seconds", "Length of each fade. Default 0.5."), opt("ranges", "text", "Filled in by Lara after listening to the dialogue.")]),
    cmd!("audio.loudness", "Measure loudness", "Sound types", "", false, loudness, "How loud a clip is (LUFS) and its highest peak. Lara listens to the sound first.", [opt("clip", "clip", "Which clip."), opt("measured", "text", "Filled in by Lara after listening.")]),
];

/// (key, label, min, max, default)
type Setting = (&'static str, &'static str, f64, f64, f64);

const LOUD: Setting = ("loudness", "Target loudness (LUFS)", -40.0, -6.0, -23.0);
const REVERB: Setting = ("reverb", "Room sound", 0.0, 100.0, 0.0);
const HIGHPASS: Setting = ("rumble", "Cut low rumble", 0.0, 100.0, 0.0);

pub fn settings(kind: &str) -> Vec<Setting> {
    match kind {
        "dialogue" => vec![
            LOUD, HIGHPASS, ("hum", "Remove mains hum", 0.0, 100.0, 0.0), ("quiet_noise", "Quieten background noise", 0.0, 100.0, 0.0),
            ("deess", "Soften harsh S sounds", 0.0, 100.0, 0.0), ("compress", "Even out the volume", 0.0, 100.0, 0.0),
            ("warmth", "Warmth", -100.0, 100.0, 0.0), ("presence", "Clarity", -100.0, 100.0, 0.0), REVERB,
        ],
        "music" => vec![
            LOUD, ("duck_amount", "Lower under speech by (dB)", -30.0, 0.0, -12.0), ("duck_fade", "Fade length (s)", 0.1, 3.0, 0.5),
            ("bass", "Bass", -100.0, 100.0, 0.0), ("treble", "Treble", -100.0, 100.0, 0.0), ("width", "Stereo width", 0.0, 200.0, 100.0),
        ],
        "sfx" => vec![LOUD, HIGHPASS, REVERB, ("width", "Stereo width", 0.0, 200.0, 100.0)],
        "ambience" => vec![LOUD, HIGHPASS, REVERB, ("width", "Stereo width", 0.0, 200.0, 100.0)],
        _ => vec![],
    }
}

fn defaults(kind: &str) -> BTreeMap<String, f64> {
    settings(kind).into_iter().map(|(k, _, _, _, d)| (k.to_string(), d)).collect()
}

pub fn builtin_presets() -> Vec<(&'static str, &'static str, Vec<(&'static str, f64)>)> {
    vec![
        ("Clean voice", "dialogue", vec![("rumble", 60.0), ("quiet_noise", 30.0), ("deess", 30.0), ("compress", 40.0), ("presence", 20.0)]),
        ("Podcast voice", "dialogue", vec![("rumble", 70.0), ("compress", 60.0), ("warmth", 30.0), ("presence", 30.0), ("deess", 40.0)]),
        ("Warm music", "music", vec![("bass", 20.0), ("treble", -10.0)]),
        ("Bright music", "music", vec![("treble", 25.0)]),
        ("Roomy effect", "sfx", vec![("reverb", 40.0)]),
        ("Wide ambience", "ambience", vec![("width", 140.0), ("reverb", 20.0)]),
    ]
}

/// Remove what the panel made before and make it again from the settings.
fn rebuild(p: &mut Project, cid: Id) {
    let Some(clip) = p.seq.clip(cid).cloned() else { return };
    let kind = clip.sound_type.clone().unwrap_or_default();
    let g = |k: &str| clip.sound_settings.get(k).copied().unwrap_or(0.0);
    let mut plan: Vec<(&str, Vec<(&str, f64)>)> = vec![];
    if kind == "dialogue" {
        if g("quiet_noise") > 0.0 {
            plan.push(("dynamics", vec![("gate_threshold", -80.0 + g("quiet_noise") * 0.45), ("gate_ratio", 2.0 + g("quiet_noise") / 20.0), ("comp_threshold", 0.0), ("comp_ratio", 1.0), ("makeup", 0.0)]));
        }
        if g("rumble") > 0.0 {
            plan.push(("highpass", vec![("freq", 50.0 + g("rumble") * 1.2), ("q", 0.707)]));
        }
        if g("hum") > 0.0 {
            plan.push(("hum_remover", vec![("freq", 50.0), ("harmonics", 3.0 + g("hum") / 25.0)]));
        }
        if g("deess") > 0.0 {
            plan.push(("de_esser", vec![("freq", 6500.0), ("threshold", -28.0), ("amount", g("deess"))]));
        }
        if g("compress") > 0.0 {
            plan.push(("compressor", vec![("threshold", -22.0), ("ratio", 1.0 + g("compress") / 100.0 * 5.0), ("attack", 8.0), ("release", 120.0), ("makeup", g("compress") * 0.06)]));
        }
        if g("warmth") != 0.0 {
            plan.push(("bass", vec![("freq", 180.0), ("boost", g("warmth") * 0.08)]));
        }
        if g("presence") != 0.0 {
            plan.push(("tone_band", vec![("freq", 3000.0), ("gain", g("presence") * 0.1), ("q", 1.0)]));
        }
    }
    if kind == "music" {
        if g("bass") != 0.0 {
            plan.push(("bass", vec![("freq", 150.0), ("boost", g("bass") * 0.12)]));
        }
        if g("treble") != 0.0 {
            plan.push(("treble", vec![("freq", 5000.0), ("boost", g("treble") * 0.12)]));
        }
    }
    if kind == "sfx" || kind == "ambience" {
        if g("rumble") > 0.0 {
            plan.push(("highpass", vec![("freq", 50.0 + g("rumble") * 1.2), ("q", 0.707)]));
        }
    }
    if g("reverb") > 0.0 && kind != "music" {
        plan.push(("room_reverb", vec![("size", 40.0), ("damping", 50.0), ("mix", g("reverb") * 0.5), ("pre_delay", 10.0), ("width", 100.0)]));
    }
    if ["music", "sfx", "ambience"].contains(&kind.as_str()) && (g("width") - 100.0).abs() > 0.5 && settings(&kind).iter().any(|s| s.0 == "width") {
        plan.push(("stereo_width", vec![("width", g("width"))]));
    }
    let mut made = vec![];
    for (name, params) in plan {
        let Some(def) = catalog::find_audio(name) else { continue };
        let mut map: BTreeMap<String, f64> = def.params.iter().map(|q| (q.name.to_string(), q.default)).collect();
        for (k, v) in params {
            map.insert(k.to_string(), v);
        }
        made.push(Effect { id: p.new_id(), kind: name.to_string(), enabled: true, params: map, keys: Default::default(), origin: Some("sound-type".into()), text: String::new(), track: None });
    }
    let c = p.seq.clip_mut(cid).unwrap();
    c.effects.retain(|e| e.origin.as_deref() != Some("sound-type"));
    c.effects.extend(made);
}

fn sound_targets(s: &Session, p: &Value) -> Result<Vec<Id>> {
    let list = targets(s, p)?;
    for c in &list {
        let (ti, _) = s.project.seq.find(*c).unwrap();
        if s.project.seq.tracks[ti].kind != TrackKind::Audio {
            bail!("Sound types are for clips on a sound track.");
        }
    }
    Ok(list)
}

fn set_type(s: &mut Session, p: &Value) -> Result<Value> {
    let kind = need(text(p, "type"), "dialogue, music, sfx or ambience")?.to_string();
    if settings(&kind).is_empty() {
        bail!("The type must be dialogue, music, sfx or ambience.");
    }
    for c in sound_targets(s, p)? {
        let clip = s.project.seq.clip_mut(c).unwrap();
        clip.sound_type = Some(kind.clone());
        clip.sound_settings = defaults(&kind);
        rebuild(&mut s.project, c);
    }
    Ok(json!({}))
}

fn clear_type(s: &mut Session, p: &Value) -> Result<Value> {
    for c in sound_targets(s, p)? {
        let clip = s.project.seq.clip_mut(c).unwrap();
        clip.sound_type = None;
        clip.sound_settings.clear();
        clip.effects.retain(|e| e.origin.as_deref() != Some("sound-type"));
    }
    Ok(json!({}))
}

fn set_setting(s: &mut Session, p: &Value) -> Result<Value> {
    let cid = id(p, "clip").or_else(|| s.selection.first().copied()).ok_or_else(|| EditError("Select a clip first.".into()))?;
    let key = need(text(p, "key"), "which setting")?;
    let v = need(num(p, "value"), "a value")?;
    let Some(clip) = s.project.seq.clip(cid) else { bail!("That clip is no longer on the timeline.") };
    let Some(kind) = clip.sound_type.clone() else { bail!("Say what the sound is first (dialogue, music, sfx or ambience).") };
    let Some((_, _, lo, hi, _)) = settings(&kind).into_iter().find(|x| x.0 == key) else { bail!("\"{key}\" is not a setting for {kind}.") };
    s.project.seq.clip_mut(cid).unwrap().sound_settings.insert(key.to_string(), v.clamp(lo, hi));
    rebuild(&mut s.project, cid);
    Ok(json!({}))
}

fn inspect(s: &mut Session, p: &Value) -> Result<Value> {
    let cid = id(p, "clip").or_else(|| s.selection.first().copied());
    let clip = cid.and_then(|c| s.project.seq.clip(c));
    let kind = clip.and_then(|c| c.sound_type.clone());
    let presets: Vec<Value> = builtin_presets().into_iter().map(|(n, t, _)| json!({"name": n, "type": t, "builtin": true}))
        .chain(s.project.sound_presets.iter().map(|(n, (t, _))| json!({"name": n, "type": t, "builtin": false}))).collect();
    Ok(json!({
        "type": kind,
        "values": clip.map(|c| c.sound_settings.clone()),
        "settings": kind.as_deref().map(|k| settings(k).into_iter().map(|(key, label, lo, hi, d)| json!({"key": key, "label": label, "min": lo, "max": hi, "default": d})).collect::<Vec<_>>()),
        "presets": presets,
    }))
}

fn apply_preset(s: &mut Session, p: &Value) -> Result<Value> {
    let name = need(text(p, "preset"), "a preset name")?;
    let (kind, values): (String, BTreeMap<String, f64>) = if let Some((t, v)) = s.project.sound_presets.get(name) {
        (t.clone(), v.clone())
    } else if let Some((_, t, v)) = builtin_presets().into_iter().find(|(n, ..)| *n == name) {
        (t.to_string(), v.into_iter().map(|(k, x)| (k.to_string(), x)).collect())
    } else {
        bail!("There is no sound preset called \"{name}\".");
    };
    for c in sound_targets(s, p)? {
        let clip = s.project.seq.clip_mut(c).unwrap();
        clip.sound_type = Some(kind.clone());
        let mut e = defaults(&kind);
        for (k, v) in &values {
            e.insert(k.clone(), *v);
        }
        clip.sound_settings = e;
        rebuild(&mut s.project, c);
    }
    Ok(json!({}))
}

fn save_preset(s: &mut Session, p: &Value) -> Result<Value> {
    let cid = id(p, "clip").or_else(|| s.selection.first().copied()).ok_or_else(|| EditError("Select a clip first.".into()))?;
    let name = need(text(p, "name"), "a name")?.trim().to_string();
    if name.is_empty() || builtin_presets().iter().any(|(n, ..)| *n == name) {
        bail!("Choose a name that is not empty and not one of the built-in presets.");
    }
    let Some(clip) = s.project.seq.clip(cid) else { bail!("That clip is no longer on the timeline.") };
    let Some(kind) = clip.sound_type.clone() else { bail!("Say what the sound is first.") };
    let values = clip.sound_settings.clone();
    s.project.sound_presets.insert(name, (kind, values));
    Ok(json!({}))
}

fn delete_preset(s: &mut Session, p: &Value) -> Result<Value> {
    let name = need(text(p, "name"), "a name")?;
    if s.project.sound_presets.remove(name).is_none() {
        bail!("You have no saved preset called \"{name}\".");
    }
    Ok(json!({}))
}

fn measured_of(p: &Value, cid: Id) -> Option<f64> {
    p.get("measured")?.get(cid.to_string())?.as_f64()
}

fn auto_match(s: &mut Session, p: &Value) -> Result<Value> {
    let list = sound_targets(s, p)?;
    if p.get("measured").is_none() {
        bail!("Lara has to listen to the sound first. Use this from the app or the command-line tool.");
    }
    let mut changed = vec![];
    for c in list {
        let Some(m) = measured_of(p, c) else { continue };
        let own = s.project.seq.clip(c).and_then(|c| c.sound_settings.get("loudness").copied()).unwrap_or(-23.0);
        let target = num(p, "target").unwrap_or(own);
        let vol = (target - m).clamp(-60.0, 24.0);
        s.project.seq.clip_mut(c).unwrap().volume = vol;
        changed.push(json!({"clip": c, "volume": vol}));
    }
    if changed.is_empty() {
        bail!("None of those clips has any sound to measure.");
    }
    Ok(json!({ "changed": changed }))
}

fn ducking(s: &mut Session, p: &Value) -> Result<Value> {
    let Some(ranges) = p.get("ranges").and_then(Value::as_array) else { bail!("Lara has to listen to the dialogue first. Use this from the app or the command-line tool.") };
    let ranges: Vec<(Tick, Tick)> = ranges.iter().filter_map(|r| Some((secs(r.get(0)?.as_f64()?), secs(r.get(1)?.as_f64()?)))).collect();
    if ranges.is_empty() {
        bail!("No speech was found, so there is nothing to lower the music for.");
    }
    let list = match ids(p, "clips") {
        Some(l) if !l.is_empty() => l,
        _ => s.project.seq.clips().filter(|c| c.sound_type.as_deref() == Some("music")).map(|c| c.id).collect(),
    };
    if list.is_empty() {
        bail!("Mark the music clips first: choose them and say they are music.");
    }
    let mut done = 0;
    for cid in list {
        let Some((ti, _)) = s.project.seq.find(cid) else { continue };
        unlocked(&s.project.seq, ti)?;
        let clip = s.project.seq.clip(cid).unwrap();
        let amount = num(p, "amount").unwrap_or_else(|| clip.sound_settings.get("duck_amount").copied().unwrap_or(-12.0)).min(0.0);
        let fade = secs(num(p, "fade").unwrap_or_else(|| clip.sound_settings.get("duck_fade").copied().unwrap_or(0.5)).max(0.05));
        let base = clip.volume;
        let (cs, ce) = (clip.start, clip.end());
        let clip = s.project.seq.clip_mut(cid).unwrap();
        clip.keys.remove("volume");
        let mut wrote = false;
        for (a, b) in &ranges {
            if *b <= cs || *a >= ce {
                continue;
            }
            let (a, b) = ((*a).max(cs), (*b).min(ce));
            key_at(clip, "volume", (a - fade).max(cs), base);
            key_at(clip, "volume", a, base + amount);
            key_at(clip, "volume", b, base + amount);
            key_at(clip, "volume", (b + fade).min(ce), base);
            wrote = true;
        }
        if wrote {
            done += 1;
        }
    }
    if done == 0 {
        bail!("The speech does not overlap any of those music clips.");
    }
    Ok(json!({ "clips": done }))
}

fn loudness(s: &mut Session, p: &Value) -> Result<Value> {
    let cid = id(p, "clip").or_else(|| s.selection.first().copied()).ok_or_else(|| EditError("Select a clip first.".into()))?;
    if s.project.seq.clip(cid).is_none() {
        bail!("That clip is no longer on the timeline.");
    }
    match p.get("measured").and_then(|m| m.get(cid.to_string())) {
        Some(m) => Ok(m.clone()),
        // Lara listened, but this clip gave it nothing: it is a picture clip, or its sound is on a linked clip.
        None if p.get("measured").is_some() => {
            let c = s.project.seq.clip(cid).unwrap();
            let on_sound_track = s.project.seq.find(cid).map_or(false, |(ti, _)| s.project.seq.tracks[ti].kind == TrackKind::Audio);
            match c.link {
                _ if on_sound_track => bail!("Lara could not read the sound of clip {cid} yet (it may still be loading). Try again in a moment."),
                Some(l) => bail!("Clip {cid} is a picture clip: its sound is clip {l}. Measure that one."),
                None => bail!("Clip {cid} has no sound to measure."),
            }
        }
        None => bail!("Lara has to listen to the sound first. Use this from the app or the command-line tool."),
    }
}
