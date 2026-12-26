//! The timeline as plain data, for Lara's MCP server and its tools.

use serde_json::{json, Value};

/// The timeline as plain data: times in seconds, every track and clip (with keyframes at timeline seconds,
/// effects, grade and transition). Lara's MCP server shows it as text, or as this JSON when asked.
pub fn timeline_of(s: &lara_core::Session) -> Value {
    use lara_core::time::to_secs;
    let seq = &s.project.seq;
    let r = |t: lara_core::time::Tick| (to_secs(t) * 1000.0).round() / 1000.0;
    // The main video track is the lowest video track (last in the list); the first sound track holds the clips'
    // own sound.
    let main = seq.tracks.iter().rev().find(|t| matches!(serde_json::to_value(&t.kind).ok().and_then(|v| v.as_str().map(str::to_string)).as_deref(), Some("video"))).map(|t| t.id);
    let first_sound = seq.tracks.iter().find(|t| matches!(serde_json::to_value(&t.kind).ok().and_then(|v| v.as_str().map(str::to_string)).as_deref(), Some("audio"))).map(|t| t.id);
    let tracks: Vec<Value> = seq
        .tracks
        .iter()
        .map(|t| {
            let kind = serde_json::to_value(&t.kind).unwrap_or_default();
            let role = if Some(t.id) == main { "main" } else if kind == "video" { "overlay" } else if Some(t.id) == first_sound { "sound" } else { "audio" };
            let clips: Vec<Value> = t
                .clips
                .iter()
                .map(|c| {
                    // Keys are kept in the clip's own source time; they are given at timeline seconds.
                    let at = |k: &lara_core::model::Key| ((to_secs(c.start) + (to_secs(k.t) - to_secs(c.src_in)) / c.speed.max(1e-6)) * 1000.0).round() / 1000.0;
                    let keys: serde_json::Map<String, Value> = c.keys.iter().filter(|(_, v)| !v.is_empty()).map(|(p, v)| (p.clone(), json!(v.iter().map(|k| json!({ "at": at(k), "v": k.v, "ease": k.ease })).collect::<Vec<_>>()))).collect();
                    let effects: Vec<Value> = c.effects.iter().map(|e| json!({ "id": e.id, "kind": e.kind, "enabled": e.enabled, "params": e.params, "keys": e.keys.iter().filter(|(_, v)| !v.is_empty()).map(|(p, v)| (p.clone(), json!(v.iter().map(|k| json!({ "at": at(k), "v": k.v })).collect::<Vec<_>>()))).collect::<serde_json::Map<String, Value>>() })).collect();
                    let tr = serde_json::to_value(&c.transition).unwrap_or(Value::Null);
                    json!({
                        "id": c.id, "name": c.name, "media": c.media, "start": r(c.start), "end": r(c.start + c.dur), "dur": r(c.dur), "in": r(c.src_in),
                        "speed": c.speed, "volume": c.volume, "enabled": c.enabled, "link": c.link, "x": c.x, "y": c.y, "scale": c.scale, "opacity": c.opacity,
                        "fadeIn": r(c.fade_in), "fadeOut": r(c.fade_out), "text": c.text.as_ref().map(|t| serde_json::to_value(t).unwrap_or_default()["content"].clone()),
                        "graphic": c.graphic.is_some(), "keys": keys, "effects": effects,
                        // The colour grade is not an effect: its changed controls, so it shows a clip is graded.
                        "grade": c.grade.as_ref().map(|g| json!(lara_core::grade::PARAMS.iter().filter(|p| g.on(p.section) && (g.value(p.key) - p.default).abs() > 1e-6).map(|p| (p.key.to_string(), json!(g.value(p.key)))).collect::<serde_json::Map<String, Value>>())), "transition": if tr.is_null() { Value::Null } else { json!({ "kind": tr["kind"], "dur": tr["dur"].as_i64().map(|d| r(d)) }) },
                    })
                })
                .collect();
            json!({ "id": t.id, "kind": kind, "role": role, "name": t.name, "locked": t.locked, "muted": t.muted, "hidden": t.hidden, "clips": clips })
        })
        .collect();
    let markers: Vec<Value> = seq.markers.iter().map(|m| json!({ "id": m.id, "at": r(m.at), "name": m.name, "color": m.color })).collect();
    json!({
        "width": seq.width, "height": seq.height, "fps": seq.fps.num as f64 / seq.fps.den.max(1) as f64, "duration": r(seq.duration()),
        "playhead": r(s.playhead), "selection": s.selection, "main": main, "tracks": tracks, "markers": markers,
    })
}
