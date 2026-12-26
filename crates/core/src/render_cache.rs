//! Pre-rendered stretches of the timeline. A stretch with effects can be drawn once into a file and played from that file, until something it
//! was made from changes. Which stretches are still good is worked out by a fingerprint of everything that goes into them.

use crate::model::{Clip, Project, RenderEntry, TrackKind};
use crate::time::Tick;

/// FNV-1a: a steady fingerprint, the same on every run.
struct Hash(u64);

impl Hash {
    fn new() -> Hash {
        Hash(0xcbf29ce484222325)
    }
    fn bytes(&mut self, b: &[u8]) {
        for x in b {
            self.0 ^= *x as u64;
            self.0 = self.0.wrapping_mul(0x100000001b3);
        }
    }
    fn text(&mut self, s: &str) {
        self.bytes(s.as_bytes());
        self.bytes(&[0xff]);
    }
}

fn overlaps(c: &Clip, start: Tick, end: Tick) -> bool {
    // A transition into a clip reaches back before its start by half its length, and out of the clip before it by the same.
    let reach = c.transition.as_ref().map_or(0, |t| t.dur / 2 + 1);
    c.enabled && c.start - reach < end && c.end() + reach > start
}

/// The fingerprint of what the picture (or the sound) between `start` and `end` is made from.
pub fn signature(p: &Project, kind: &str, start: Tick, end: Tick) -> u64 {
    let mut h = Hash::new();
    let seq = &p.seq;
    h.text(kind);
    h.text(&format!("{}x{} {}/{} {}", seq.width, seq.height, seq.fps.num, seq.fps.den, p.working_space));
    h.text(&format!("{start} {end}"));
    let want = if kind == "audio" { TrackKind::Audio } else { TrackKind::Video };
    for tr in seq.tracks.iter().filter(|t| t.kind == want && !(want == TrackKind::Video && t.hidden)) {
        if want == TrackKind::Audio {
            // Level, pan, effects and sends of the track count too.
            h.text(&serde_json::to_string(&tr.strip).unwrap_or_default());
        }
        h.text(&tr.name);
        for c in tr.clips.iter().filter(|c| overlaps(c, start, end)) {
            h.text(&serde_json::to_string(c).unwrap_or_default());
            if let Some(m) = c.media.and_then(|m| p.media(m)) {
                h.text(&format!("{} {:?} {} {}", m.path, m.stamp, m.offline, m.color_space));
            }
        }
    }
    if want == TrackKind::Audio {
        h.text(&serde_json::to_string(&seq.master).unwrap_or_default());
        h.text(&serde_json::to_string(&seq.buses).unwrap_or_default());
    }
    h.0
}

pub fn sig_text(v: u64) -> String {
    format!("{v:016x}")
}

/// Whether a clip's picture has to be drawn the slow way (not as a plain picture moved about).
fn needs_render(c: &Clip) -> bool {
    c.effects.iter().any(|e| e.enabled)
        || c.grade.as_ref().map_or(false, |g| !g.is_plain())
        || !c.masks.is_empty()
        || c.transition.is_some()
        || c.field.is_some()
        || ((c.speed - 1.0).abs() > 1e-9 && !c.interp.is_empty())
        || c.multicam.is_some()
}

/// One stretch of the timeline and how ready it is to play.
#[derive(Clone, Debug, PartialEq)]
pub struct Segment {
    pub start: Tick,
    pub end: Tick,
    /// "empty" (no picture), "plain" (plays as it is), "needs" (has effects and should be rendered), "rendered" (a good rendered file exists).
    pub state: &'static str,
}

/// The timeline from `from` to `to` cut into stretches by where the picture clips begin and end, each with its state.
pub fn segments(p: &Project, from: Tick, to: Tick) -> Vec<Segment> {
    let seq = &p.seq;
    let mut cuts = vec![from, to];
    let tracks: Vec<_> = seq.tracks.iter().filter(|t| t.kind == TrackKind::Video && !t.hidden).collect();
    for tr in &tracks {
        for c in tr.clips.iter().filter(|c| c.enabled && c.start < to && c.end() > from) {
            for t in [c.start, c.end()] {
                if t > from && t < to {
                    cuts.push(t);
                }
            }
            if let Some(x) = &c.transition {
                for t in [c.start - x.dur / 2, c.start + x.dur / 2, c.start + x.dur] {
                    if t > from && t < to {
                        cuts.push(t);
                    }
                }
            }
        }
    }
    cuts.sort_unstable();
    cuts.dedup();
    let mut out: Vec<Segment> = vec![];
    for w in cuts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let mid = a + (b - a) / 2;
        let mut any = false;
        let mut heavy = false;
        for tr in &tracks {
            for c in tr.clips.iter().filter(|c| c.enabled && c.start <= mid && mid < c.end()) {
                any = true;
                heavy |= needs_render(c);
            }
            // The overlap of a transition counts as work too.
            for (i, c) in tr.clips.iter().enumerate() {
                if let (Some(x), true) = (&c.transition, c.enabled) {
                    let prev = i.checked_sub(1).map(|j| &tr.clips[j]).filter(|a| a.end() == c.start);
                    let (t0, t1) = if prev.is_some() { (c.start - x.dur / 2, c.start + x.dur / 2) } else { (c.start, c.start + x.dur) };
                    if t0 <= mid && mid < t1 {
                        any = true;
                        heavy = true;
                    }
                }
            }
        }
        let rendered = p.render_cache.iter().any(|e| e.valid && e.kind == "video" && e.start <= a && e.end >= b);
        let state = if !any { "empty" } else if rendered { "rendered" } else if heavy { "needs" } else { "plain" };
        match out.last_mut() {
            Some(last) if last.state == state && last.end == a => last.end = b,
            _ => out.push(Segment { start: a, end: b, state }),
        }
    }
    out
}

/// Mark which stretches are still good: a rendered stretch is good while everything it was made from is as it was.
pub fn refresh(p: &mut Project) {
    if p.render_cache.is_empty() {
        return;
    }
    let sigs: Vec<bool> = p.render_cache.iter().map(|e| sig_text(signature(p, &e.kind, e.start, e.end)) == e.signature).collect();
    for (e, ok) in p.render_cache.iter_mut().zip(sigs) {
        e.valid = ok;
    }
}

/// What a command should render: stretches of the picture, merged where they touch.
pub fn plan_video(p: &Project, from: Tick, to: Tick, only_heavy: bool, within: Option<&[(Tick, Tick)]>) -> Vec<RenderEntry> {
    let mut parts: Vec<(Tick, Tick)> = vec![];
    for s in segments(p, from, to) {
        let wanted = match s.state {
            "needs" => true,
            "plain" => !only_heavy,
            _ => false,
        };
        if !wanted {
            continue;
        }
        // Only the parts inside the ranges asked for, when ranges were given.
        let pieces: Vec<(Tick, Tick)> = match within {
            Some(r) => r.iter().filter_map(|(a, b)| { let (x, y) = (s.start.max(*a), s.end.min(*b)); (y > x).then_some((x, y)) }).collect(),
            None => vec![(s.start, s.end)],
        };
        for (a, b) in pieces {
            match parts.last_mut() {
                Some(last) if last.1 == a => last.1 = b,
                _ => parts.push((a, b)),
            }
        }
    }
    parts.into_iter().map(|(a, b)| RenderEntry { id: 0, kind: "video".into(), start: a, end: b, signature: sig_text(signature(p, "video", a, b)), file: String::new(), width: 0, height: 0, valid: false }).collect()
}

/// Stretches of the picture that have a good rendered file for the whole of `t`.
pub fn video_at(p: &Project, t: Tick) -> Option<&RenderEntry> {
    p.render_cache.iter().find(|e| e.valid && e.kind == "video" && !e.file.is_empty() && e.start <= t && t < e.end)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Session;
    use crate::time::secs;
    use serde_json::json;

    fn session() -> (Session, u64) {
        let mut s = Session::new("rc");
        let m = s.run("media.add", &json!({"path": "a.mp4", "kind": "video", "duration": 10.0, "width": 1920, "height": 1080, "fps": 30, "hasVideo": true, "hasAudio": true})).unwrap()["media"].as_u64().unwrap();
        s.run("clip.add", &json!({"media": m})).unwrap();
        s.run("clip.add", &json!({"media": m})).unwrap();
        let c = s.project.seq.tracks.iter().find(|t| t.name == "Video").unwrap().clips[0].id;
        (s, c)
    }

    #[test]
    fn the_bar_says_which_stretches_need_rendering() {
        let (mut s, c) = session();
        let st: Vec<_> = segments(&s.project, 0, secs(20.0)).iter().map(|x| x.state).collect();
        assert_eq!(st, vec!["plain"]);
        s.run("effect.add", &json!({"clips": [c], "kind": "gaussian_blur"})).unwrap();
        let seg = segments(&s.project, 0, secs(25.0));
        assert_eq!(seg.iter().map(|x| x.state).collect::<Vec<_>>(), vec!["needs", "plain", "empty"]);
        assert_eq!((seg[0].start, seg[0].end), (0, secs(10.0)));
    }

    #[test]
    fn a_fingerprint_changes_only_when_what_is_in_the_stretch_changes() {
        let (mut s, c) = session();
        let a = signature(&s.project, "video", 0, secs(10.0));
        // A change in the second clip does not touch the first stretch.
        let second = s.project.seq.tracks.iter().find(|t| t.name == "Video").unwrap().clips[1].id;
        s.run("effect.add", &json!({"clips": [second], "kind": "gaussian_blur"})).unwrap();
        assert_eq!(signature(&s.project, "video", 0, secs(10.0)), a);
        assert_ne!(signature(&s.project, "video", secs(10.0), secs(20.0)), signature(&Session::new("x").project, "video", secs(10.0), secs(20.0)));
        s.run("effect.add", &json!({"clips": [c], "kind": "gaussian_blur"})).unwrap();
        assert_ne!(signature(&s.project, "video", 0, secs(10.0)), a);
    }

    #[test]
    fn a_rendered_stretch_turns_stale_when_it_is_edited_and_the_bar_shows_it() {
        let (mut s, c) = session();
        s.run("effect.add", &json!({"clips": [c], "kind": "gaussian_blur"})).unwrap();
        let planned = plan_video(&s.project, 0, secs(20.0), true, None);
        assert_eq!(planned.len(), 1);
        let mut e = planned[0].clone();
        e.id = 1;
        e.file = "x.mp4".into();
        e.valid = true;
        s.project.render_cache.push(e);
        assert_eq!(segments(&s.project, 0, secs(20.0))[0].state, "rendered");
        // Change the effect: the rendered file is no longer good.
        let eid = s.project.seq.clip(c).unwrap().effects[0].id;
        s.run("effect.set", &json!({"clip": c, "effect": eid, "param": "radius", "value": 30})).unwrap();
        assert!(!s.project.render_cache[0].valid);
        assert_eq!(segments(&s.project, 0, secs(20.0))[0].state, "needs");
        // Undo brings the old state back, and the file is good again.
        s.undo().unwrap();
        assert!(s.project.render_cache[0].valid);
    }
}
