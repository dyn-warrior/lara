//! Change-overs between clips.

use super::*;
use crate::effects as catalog;
use crate::model::Transition;

pub static TRANSITION_CMDS: &[Command] = &[
    cmd!("transition.add", "Add transition", "Transitions", "", true, transition_add, "Change over from the clip before to the selected clip with a dissolve, wipe or other style.", [
        CLIPS,
        req("kind", "text", "Which transition, for example cross_dissolve. Search for it with Ctrl+K."),
        opt("duration", "seconds", "How long it lasts. Default 1 second."),
    ]),
    cmd!("transition.remove", "Remove transition", "Transitions", "", true, transition_remove, "Take the transition off the selected clips.", [CLIPS]),
    cmd!("transition.set", "Change transition", "Transitions", "", true, transition_set, "Change the length or a setting of a transition.", [
        opt("clip", "clip", "The clip the transition leads into."),
        opt("duration", "seconds", "New length."),
        opt("param", "text", "A setting to change."),
        opt("value", "number", "Its new value."),
    ]),
    cmd!("transition.set-default", "Choose the default transition", "Transitions", "", true, transition_set_default, "The transition that \"Add default transition\" uses.", [req("kind", "text", "Which transition.")]),
    cmd!("transition.add-default", "Add default transition", "Transitions", "Ctrl+Shift+D", true, transition_add_default, "Add the default transition to the selected clips, or to the cut at the playhead.", [CLIPS]),
    cmd!("transition.add-to-all-cuts", "Add transition to every cut", "Transitions", "", true, transition_all_cuts, "Put the same transition on every cut of a track.", [
        opt("track", "track", "Which track. Leave out for the main video track."),
        req("kind", "text", "Which transition."),
        opt("duration", "seconds", "How long each lasts."),
    ]),
    cmd!("transition.list", "Every transition", "Transitions", "", false, transition_list, "The full list of transitions with their settings.", []),
];

const DEFAULT_LEN: f64 = 1.0;

/// The clip that ends exactly where this one starts, on the same track.
fn before(tr: &Track, ci: usize) -> Option<&Clip> {
    ci.checked_sub(1).map(|i| &tr.clips[i]).filter(|a| a.end() == tr.clips[ci].start)
}

pub(super) fn put(s: &mut Session, cid: Id, kind: &str, secs_len: f64) -> Result<()> {
    let Some((def, audio)) = catalog::find_transition(kind) else { bail!("Lara has no transition called \"{kind}\". Search for it with Ctrl+K.") };
    let seq = &s.project.seq;
    let Some((ti, ci)) = seq.find(cid) else { bail!("That clip is no longer on the timeline.") };
    unlocked(seq, ti)?;
    let tr = &seq.tracks[ti];
    if (tr.kind == TrackKind::Audio) != audio {
        bail!("\"{}\" is a {} transition, but this is a {} track.", def.title, if audio { "sound" } else { "picture" }, if audio { "picture" } else { "sound" });
    }
    let fps = seq.fps;
    let limit = match before(tr, ci) {
        Some(a) => 2 * a.dur.min(tr.clips[ci].dur),
        None => tr.clips[ci].dur,
    };
    let dur = fps.snap(secs(secs_len).min(limit)).max(fps.frame());
    let params = def.params.iter().map(|p| (p.name.to_string(), p.default)).collect();
    s.project.seq.clip_mut(cid).unwrap().transition = Some(Transition { kind: kind.to_string(), dur, params });
    Ok(())
}

fn transition_add(s: &mut Session, p: &Value) -> Result<Value> {
    let kind = need(text(p, "kind"), "which transition")?.to_string();
    let len = num(p, "duration").unwrap_or(DEFAULT_LEN);
    let list = targets(s, p)?;
    for c in &list {
        put(s, *c, &kind, len)?;
    }
    Ok(json!({ "added": list.len() }))
}

fn transition_remove(s: &mut Session, p: &Value) -> Result<Value> {
    let list = targets(s, p)?;
    let mut n = 0;
    for c in list {
        let clip = s.project.seq.clip_mut(c).unwrap();
        if clip.transition.take().is_some() {
            n += 1;
        }
    }
    if n == 0 {
        bail!("None of the selected clips has a transition.");
    }
    Ok(json!({ "removed": n }))
}

fn transition_set(s: &mut Session, p: &Value) -> Result<Value> {
    let cid = id(p, "clip").or_else(|| s.selection.first().copied()).ok_or_else(|| EditError("Select a clip first.".into()))?;
    let fps = s.project.seq.fps;
    let Some((ti, ci)) = s.project.seq.find(cid) else { bail!("That clip is no longer on the timeline.") };
    let tr = &s.project.seq.tracks[ti];
    let limit = match before(tr, ci) {
        Some(a) => 2 * a.dur.min(tr.clips[ci].dur),
        None => tr.clips[ci].dur,
    };
    let clip = s.project.seq.clip_mut(cid).unwrap();
    let Some(t) = &mut clip.transition else { bail!("This clip has no transition.") };
    if let Some(d) = num(p, "duration") {
        t.dur = fps.snap(secs(d).min(limit)).max(fps.frame());
    }
    if let (Some(name), Some(v)) = (text(p, "param"), num(p, "value")) {
        let Some((def, _)) = catalog::find_transition(&t.kind) else { bail!("Unknown transition.") };
        let Some(d) = def.params.iter().find(|q| q.name == name) else { bail!("\"{}\" has no setting called \"{name}\".", def.title) };
        t.params.insert(name.to_string(), v.clamp(d.min, d.max));
    }
    Ok(json!({}))
}

fn transition_set_default(s: &mut Session, p: &Value) -> Result<Value> {
    let kind = need(text(p, "kind"), "which transition")?;
    if catalog::find_transition(kind).is_none() {
        bail!("Lara has no transition called \"{kind}\".");
    }
    s.project.default_transition = Some(kind.to_string());
    Ok(json!({}))
}

fn transition_add_default(s: &mut Session, p: &Value) -> Result<Value> {
    let list = match ids(p, "clips") {
        Some(l) if !l.is_empty() => l,
        _ if !s.selection.is_empty() => s.selection.clone(),
        _ => {
            // The cut nearest the playhead, on the main video track.
            let ti = main_track(&s.project.seq, TrackKind::Video)?;
            let at = s.playhead;
            let near = s.project.seq.tracks[ti].clips.iter().min_by_key(|c| (c.start - at).abs()).map(|c| c.id);
            near.into_iter().collect()
        }
    };
    if list.is_empty() {
        bail!("Select a clip, or put the playhead near a cut.");
    }
    let video = s.project.default_transition.clone().filter(|k| catalog::find_transition(k).map_or(false, |(_, a)| !a)).unwrap_or_else(|| "cross_dissolve".into());
    let mut n = 0;
    for c in list {
        let Some((ti, _)) = s.project.seq.find(c) else { continue };
        let kind = if s.project.seq.tracks[ti].kind == TrackKind::Audio { "smooth_crossfade".to_string() } else { video.clone() };
        put(s, c, &kind, DEFAULT_LEN)?;
        n += 1;
    }
    Ok(json!({ "added": n }))
}

fn transition_all_cuts(s: &mut Session, p: &Value) -> Result<Value> {
    let kind = need(text(p, "kind"), "which transition")?.to_string();
    let len = num(p, "duration").unwrap_or(DEFAULT_LEN);
    let ti = match id(p, "track") {
        Some(t) => track_index(&s.project.seq, t)?,
        None => main_track(&s.project.seq, TrackKind::Video)?,
    };
    let cuts: Vec<Id> = (1..s.project.seq.tracks[ti].clips.len()).filter(|i| before(&s.project.seq.tracks[ti], *i).is_some()).map(|i| s.project.seq.tracks[ti].clips[i].id).collect();
    if cuts.is_empty() {
        bail!("There are no cuts between touching clips on this track.");
    }
    for c in &cuts {
        put(s, *c, &kind, len)?;
    }
    Ok(json!({ "added": cuts.len() }))
}

fn transition_list(_: &mut Session, _: &Value) -> Result<Value> {
    Ok(catalog::transition_catalog())
}
