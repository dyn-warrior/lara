//! Trimming at cuts: pick one or more edit points, then move them by frames, to the playhead, or by
//! playing (dynamic trim). One side of a cut moves the clips after it (ripple); both sides move the cut
//! itself without changing the total length (roll).

use super::more::{ripple_delete_head, timeline_roll};
use super::*;
use crate::{TrimPoint, TrimSide};

pub static TRIM: &[Command] = &[
    cmd!("trim.select-edit-point", "Select a cut to trim", "Trim", "", false, select_edit_point, "Choose the cut nearest the playhead (or one you name) on the targeted tracks, ready to trim.", [
        opt("at", "seconds", "Where the cut is. Leave out for the playhead."), opt("track", "track", "Only this track."),
        opt("side", "choice:in|out|both", "in: the start of the next clip. out: the end of the clip before. both: the cut itself."), opt("add", "bool", "Add to the cuts already chosen.")]),
    cmd!("trim.select-nearest", "Select the nearest cut", "Trim", "", false, select_nearest, "Choose the cut nearest the playhead on the targeted tracks.", []),
    cmd!("trim.clear", "Stop trimming", "Trim", "", false, clear, "Forget the chosen cuts.", []),
    cmd!("trim.toggle-type", "Switch between ripple and roll", "Trim", "Alt+T", false, toggle_type, "Cycle the chosen cuts through: end of the clip before, start of the next clip, and the cut itself.", []),
    cmd!("trim.previous", "Go to the previous cut", "Trim", "Alt+Up", false, previous, "Move the chosen cuts to the previous cut on their tracks.", []),
    cmd!("trim.next", "Go to the next cut", "Trim", "Alt+Down", false, next, "Move the chosen cuts to the next cut on their tracks.", []),
    cmd!("trim.edit", "Trim the chosen cuts", "Trim", "", true, trim_edit, "Move the chosen cuts earlier (negative) or later. One side moves what follows; both sides roll the cut.", [
        opt("by", "seconds", "How far."), opt("frames", "number", "Or a number of frames.")]),
    cmd!("trim.backward", "Trim back one frame", "Trim", "Ctrl+Left", true, backward, "Move the chosen cuts one frame earlier.", []),
    cmd!("trim.forward", "Trim forward one frame", "Trim", "Ctrl+Right", true, forward, "Move the chosen cuts one frame later.", []),
    cmd!("trim.backward-many", "Trim back several frames", "Trim", "Ctrl+Shift+Left", true, backward_many, "Move the chosen cuts five frames earlier.", [opt("frames", "number", "How many. Default 5.")]),
    cmd!("trim.forward-many", "Trim forward several frames", "Trim", "Ctrl+Shift+Right", true, forward_many, "Move the chosen cuts five frames later.", [opt("frames", "number", "How many. Default 5.")]),
    cmd!("trim.nudge", "Nudge the chosen cuts", "Trim", "", true, nudge, "Move the chosen cuts by a number of frames.", [req("frames", "number", "Frames. Negative is earlier.")]),
    cmd!("trim.extend-to-playhead", "Extend the cut to the playhead", "Trim", "E", true, extend_to_playhead, "Move the chosen cuts to where the playhead is.", []),
    cmd!("trim.extend-previous-edit", "Extend the previous cut to the playhead", "Trim", "", true, extend_previous, "Move the nearest cut before the playhead to the playhead, keeping the total length.", []),
    cmd!("trim.extend-next-edit", "Extend the next cut to the playhead", "Trim", "", true, extend_next, "Move the nearest cut after the playhead to the playhead, keeping the total length.", []),
    cmd!("trim.ripple-previous", "Cut away up to the playhead", "Trim", "Q", true, ripple_previous, "Remove the start of the clip under the playhead and close the gap.", [CLIPS]),
    cmd!("trim.ripple-next", "Cut away from the playhead on", "Trim", "W", true, ripple_next, "Remove the rest of the clip under the playhead and close the gap.", [CLIPS]),
    cmd!("trim.shuttle", "Trim by playing", "Trim", "", false, shuttle, "Start moving the playhead from the chosen cut at a speed; press stop to set the cut where the playhead ends.", [req("speed", "number", "1 is normal speed, -1 is backward, 2 is twice as fast.")]),
    cmd!("trim.tick", "Let time pass while trimming by playing", "Trim", "", false, tick, "Move the playhead as if some time had passed at the chosen speed.", [req("seconds", "seconds", "How much time.")]),
    cmd!("trim.shuttle-stop", "Stop and set the cut", "Trim", "", true, shuttle_stop, "Stop playing and move the chosen cuts to the playhead.", []),
    cmd!("trim.cancel-dynamic", "Cancel trim by playing", "Trim", "", false, cancel_dynamic, "Stop and put the playhead back where it started. Nothing changes.", []),
    cmd!("trim.play-around", "Play around the cut", "Trim", "", false, play_around, "Go to a little before the chosen cut so it can be played through.", [opt("before", "seconds", "Default 2."), opt("after", "seconds", "Default 2.")]),
    cmd!("trim.monitor", "Show both sides of the cut", "Trim", "", false, monitor, "Which moments of the clip before and the clip after to show side by side.", []),
];

fn frames_time(s: &Session, frames: i64) -> f64 {
    to_secs(s.project.seq.fps.time_of(frames))
}

/// The clips that meet at an edit point: (clip ending there, clip starting there).
fn sides(seq: &Sequence, p: &TrimPoint) -> (Option<Id>, Option<Id>) {
    let Some(t) = seq.tracks.iter().find(|t| t.id == p.track) else { return (None, None) };
    (t.clips.iter().find(|c| c.end() == p.at).map(|c| c.id), t.clips.iter().find(|c| c.start == p.at).map(|c| c.id))
}

fn chosen(s: &Session) -> Result<Vec<TrimPoint>> {
    if s.trim_sel.is_empty() {
        bail!("Choose a cut first: put the playhead near it and use \"Select a cut to trim\".");
    }
    Ok(s.trim_sel.clone())
}

fn candidate_tracks(s: &Session, p: &Value) -> Result<Vec<usize>> {
    let seq = &s.project.seq;
    match id(p, "track") {
        Some(t) => Ok(vec![track_index(seq, t)?]),
        None => {
            let aimed: Vec<usize> = (0..seq.tracks.len()).filter(|i| seq.tracks[*i].target && !seq.tracks[*i].clips.is_empty()).collect();
            Ok(if aimed.is_empty() { (0..seq.tracks.len()).collect() } else { aimed })
        }
    }
}

fn pick(s: &mut Session, at: Tick, tracks: &[usize], side: TrimSide, add: bool) -> Result<Value> {
    let seq = &s.project.seq;
    let cuts = |ti: usize| -> Vec<Tick> { seq.tracks[ti].clips.iter().flat_map(|c| [c.start, c.end()]).collect() };
    let best = tracks.iter().flat_map(|ti| cuts(*ti)).min_by_key(|t| (t - at).abs());
    let Some(t) = best else { bail!("There are no clips to trim.") };
    let mut points = vec![];
    for ti in tracks {
        if cuts(*ti).contains(&t) {
            points.push(TrimPoint { track: seq.tracks[*ti].id, at: t, side });
        }
    }
    if add {
        for p in points {
            if !s.trim_sel.contains(&p) {
                s.trim_sel.push(p);
            }
        }
    } else {
        s.trim_sel = points;
    }
    Ok(json!({ "at": to_secs(t), "points": s.trim_sel.len() }))
}

fn side_of(p: &Value) -> Result<TrimSide> {
    match text(p, "side") {
        None | Some("both") => Ok(TrimSide::Both),
        Some("in") => Ok(TrimSide::In),
        Some("out") => Ok(TrimSide::Out),
        Some(o) => bail!("\"{o}\" is not a side. Use in, out or both."),
    }
}

fn select_edit_point(s: &mut Session, p: &Value) -> Result<Value> {
    let at = time(s, p, "at").unwrap_or(s.playhead);
    let tracks = candidate_tracks(s, p)?;
    pick(s, at, &tracks, side_of(p)?, flag(p, "add").unwrap_or(false))
}

fn select_nearest(s: &mut Session, p: &Value) -> Result<Value> {
    let tracks = candidate_tracks(s, p)?;
    let at = s.playhead;
    pick(s, at, &tracks, TrimSide::Both, false)
}

fn clear(s: &mut Session, _: &Value) -> Result<Value> {
    s.trim_sel.clear();
    s.dynamic = None;
    Ok(json!({}))
}

fn toggle_type(s: &mut Session, _: &Value) -> Result<Value> {
    chosen(s)?;
    for p in &mut s.trim_sel {
        p.side = match p.side {
            TrimSide::Out => TrimSide::In,
            TrimSide::In => TrimSide::Both,
            TrimSide::Both => TrimSide::Out,
        };
    }
    Ok(json!({ "side": s.trim_sel[0].side.name() }))
}

fn step_points(s: &mut Session, forward: bool) -> Result<Value> {
    chosen(s)?;
    let mut moved = 0;
    for pt in s.trim_sel.clone() {
        let Some(t) = s.project.seq.tracks.iter().find(|t| t.id == pt.track) else { continue };
        let mut cuts: Vec<Tick> = t.clips.iter().flat_map(|c| [c.start, c.end()]).collect();
        cuts.sort_unstable();
        cuts.dedup();
        let to = if forward { cuts.into_iter().find(|c| *c > pt.at) } else { cuts.into_iter().rev().find(|c| *c < pt.at) };
        if let Some(to) = to {
            if let Some(q) = s.trim_sel.iter_mut().find(|q| q.track == pt.track && q.at == pt.at) {
                q.at = to;
                moved += 1;
            }
        }
    }
    if moved == 0 {
        bail!("There is no {} cut.", if forward { "next" } else { "previous" });
    }
    let at = s.trim_sel[0].at;
    s.playhead = at;
    Ok(json!({ "at": to_secs(at) }))
}

fn previous(s: &mut Session, _: &Value) -> Result<Value> {
    step_points(s, false)
}
fn next(s: &mut Session, _: &Value) -> Result<Value> {
    step_points(s, true)
}

/// Move the chosen cuts by `by` seconds. Returns how far they actually moved.
fn apply(s: &mut Session, by: f64) -> Result<f64> {
    let points = chosen(s)?;
    let mut done: Vec<Id> = vec![];
    let mut moved = None;
    let mut new_points = vec![];
    // Find the clips at every cut before anything moves, because trimming one cut can move others.
    let planned: Vec<(TrimPoint, Option<Id>, Option<Id>)> = points.into_iter().map(|p| { let (a, b) = sides(&s.project.seq, &p); (p, a, b) }).collect();
    for (pt, a, b) in planned {
        // A clip already moved as the linked partner of another cut is not moved twice.
        let seq = &s.project.seq;
        let skip = |c: Option<Id>| c.map_or(false, |c| done.contains(&c));
        let mut at = pt.at;
        let applied = match pt.side {
            TrimSide::Both => {
                let (Some(a), Some(b)) = (a, b) else { bail!("Both sides need a clip on each side of the cut. Choose \"in\" or \"out\" at the end of a track.") };
                // A roll moves the cut on its own track only, so each track's cut is rolled separately.
                let _ = (a, b);
                timeline_roll(s, &json!({ "clip": a, "by": by }))?["by"].as_f64().unwrap_or(0.0)
            }
            TrimSide::Out => {
                let Some(a) = a else { bail!("There is no clip ending at this cut.") };
                if skip(Some(a)) {
                    // Moved already, together with its linked clip: follow it.
                    new_points.push(TrimPoint { at: pt.at + secs(moved.unwrap_or(0.0)), ..pt });
                    continue;
                }
                done.extend(seq.with_links(&[a]));
                clip_trim(s, &json!({ "clip": a, "edge": "end", "by": by, "ripple": true }))?["by"].as_f64().unwrap_or(0.0)
            }
            TrimSide::In => {
                let Some(b) = b else { bail!("There is no clip starting at this cut.") };
                if skip(Some(b)) {
                    new_points.push(pt);
                    continue;
                }
                done.extend(seq.with_links(&[b]));
                clip_trim(s, &json!({ "clip": b, "edge": "start", "by": by, "ripple": true }))?["by"].as_f64().unwrap_or(0.0)
            }
        };
        if pt.side != TrimSide::In {
            at += secs(applied);
        }
        moved.get_or_insert(applied);
        new_points.push(TrimPoint { at, ..pt });
    }
    s.trim_sel = new_points;
    Ok(moved.unwrap_or(0.0))
}

fn trim_edit(s: &mut Session, p: &Value) -> Result<Value> {
    let by = match (num(p, "by"), whole(p, "frames")) {
        (Some(b), _) => b,
        (None, Some(f)) => frames_time(s, f),
        _ => bail!("Say how far, in seconds or frames."),
    };
    Ok(json!({ "by": apply(s, by)? }))
}

fn by_frames(s: &mut Session, frames: i64) -> Result<Value> {
    let by = frames_time(s, frames);
    Ok(json!({ "by": apply(s, by)? }))
}

fn backward(s: &mut Session, _: &Value) -> Result<Value> {
    by_frames(s, -1)
}
fn forward(s: &mut Session, _: &Value) -> Result<Value> {
    by_frames(s, 1)
}
fn backward_many(s: &mut Session, p: &Value) -> Result<Value> {
    by_frames(s, -whole(p, "frames").unwrap_or(5).abs())
}
fn forward_many(s: &mut Session, p: &Value) -> Result<Value> {
    by_frames(s, whole(p, "frames").unwrap_or(5).abs())
}
fn nudge(s: &mut Session, p: &Value) -> Result<Value> {
    by_frames(s, need(whole(p, "frames"), "a number of frames")?)
}

fn extend_to_playhead(s: &mut Session, _: &Value) -> Result<Value> {
    let pts = chosen(s)?;
    let by = to_secs(s.playhead - pts[0].at);
    if by == 0.0 {
        bail!("The playhead is already at the cut.");
    }
    Ok(json!({ "by": apply(s, by)? }))
}

/// Roll the nearest cut before (or after) the playhead on the targeted tracks to the playhead.
fn extend_nearest(s: &mut Session, forward: bool) -> Result<Value> {
    let tracks = candidate_tracks(s, &json!({}))?;
    let at = s.playhead;
    let seq = &s.project.seq;
    let cut = tracks
        .iter()
        .flat_map(|ti| seq.tracks[*ti].clips.iter().flat_map(|c| [c.start, c.end()]))
        .filter(|t| if forward { *t > at } else { *t < at })
        .min_by_key(|t| (t - at).abs());
    let Some(cut) = cut else { bail!("There is no cut {} the playhead.", if forward { "after" } else { "before" }) };
    let saved = std::mem::take(&mut s.trim_sel);
    let result = (|| {
        pick(s, cut, &tracks, TrimSide::Both, false)?;
        // Where a cut has no clip on one side, move only the side that exists.
        let fixed: Vec<TrimPoint> = s
            .trim_sel
            .iter()
            .map(|p| {
                let (a, b) = sides(&s.project.seq, p);
                let side = match (a, b) {
                    (Some(_), Some(_)) => TrimSide::Both,
                    (Some(_), None) => TrimSide::Out,
                    _ => TrimSide::In,
                };
                TrimPoint { side, ..*p }
            })
            .collect();
        s.trim_sel = fixed;
        apply(s, to_secs(at - cut))
    })();
    s.trim_sel = saved;
    Ok(json!({ "by": result? }))
}

fn extend_previous(s: &mut Session, _: &Value) -> Result<Value> {
    extend_nearest(s, false)
}
fn extend_next(s: &mut Session, _: &Value) -> Result<Value> {
    extend_nearest(s, true)
}

fn ripple_previous(s: &mut Session, p: &Value) -> Result<Value> {
    ripple_delete_head(s, p)
}

fn ripple_next(s: &mut Session, p: &Value) -> Result<Value> {
    let at = s.playhead;
    let list = match ids(p, "clips") {
        Some(l) => l,
        None if !s.selection.is_empty() => s.selection.clone(),
        None => s.project.seq.clips().filter(|c| c.start < at && at < c.end()).map(|c| c.id).collect(),
    };
    let seq = &s.project.seq;
    let all = seq.with_links(&list.into_iter().filter(|c| seq.clip(*c).map_or(false, |c| c.start < at && at < c.end())).collect::<Vec<_>>());
    if all.is_empty() {
        bail!("Put the playhead inside a clip first.");
    }
    let Project { seq, next_id, .. } = &mut s.project;
    let end = all.iter().filter_map(|c| seq.clip(*c)).map(|c| c.end()).max().unwrap();
    for c in &all {
        let (ti, _) = seq.find(*c).unwrap();
        unlocked(seq, ti)?;
        let to = seq.clip(*c).unwrap().end();
        seq.tracks[ti].clear(at, to, next_id);
    }
    seq.close(at, end);
    Ok(json!({}))
}

fn shuttle(s: &mut Session, p: &Value) -> Result<Value> {
    let pts = chosen(s)?;
    let speed = need(num(p, "speed"), "a speed")?;
    if speed == 0.0 || speed.abs() > 16.0 {
        bail!("Speed can be from -16 to 16, but not 0. Use stop to finish.");
    }
    let from = s.dynamic.as_ref().map_or(pts[0].at, |d| d.from);
    if s.dynamic.is_none() {
        s.playhead = pts[0].at;
    }
    s.dynamic = Some(crate::Dynamic { speed, from });
    Ok(json!({ "speed": speed }))
}

fn tick(s: &mut Session, p: &Value) -> Result<Value> {
    let Some(d) = &s.dynamic else { bail!("Start trimming by playing first.") };
    let dt = need(num(p, "seconds"), "how much time")?;
    let to = s.playhead + secs(dt * d.speed);
    s.playhead = s.project.seq.fps.snap(to.max(0));
    Ok(json!({ "playhead": to_secs(s.playhead) }))
}

fn shuttle_stop(s: &mut Session, _: &Value) -> Result<Value> {
    let Some(_) = s.dynamic.take() else { bail!("Start trimming by playing first.") };
    let pts = chosen(s)?;
    let by = to_secs(s.playhead - pts[0].at);
    if by == 0.0 {
        return Ok(json!({ "by": 0.0 }));
    }
    Ok(json!({ "by": apply(s, by)? }))
}

fn cancel_dynamic(s: &mut Session, _: &Value) -> Result<Value> {
    let Some(d) = s.dynamic.take() else { bail!("Nothing is being trimmed by playing.") };
    s.playhead = d.from;
    Ok(json!({}))
}

fn play_around(s: &mut Session, p: &Value) -> Result<Value> {
    let pts = chosen(s)?;
    let (before, after) = (num(p, "before").unwrap_or(2.0).max(0.0), num(p, "after").unwrap_or(2.0).max(0.0));
    let at = to_secs(pts[0].at);
    s.playhead = s.project.seq.fps.snap(secs((at - before).max(0.0)));
    Ok(json!({ "from": (at - before).max(0.0), "to": at + after, "cut": at }))
}

fn monitor(s: &mut Session, _: &Value) -> Result<Value> {
    let pts = chosen(s)?;
    let frame = s.project.seq.fps.frame();
    let list: Vec<Value> = pts
        .iter()
        .map(|p| {
            let (a, b) = sides(&s.project.seq, p);
            json!({
                "track": p.track, "at": to_secs(p.at), "side": p.side.name(),
                "outgoing": a.and_then(|c| s.project.seq.clip(c)).map(|c| to_secs(c.end() - frame)),
                "incoming": b.and_then(|c| s.project.seq.clip(c)).map(|c| to_secs(c.start)),
            })
        })
        .collect();
    Ok(json!({ "points": list }))
}
