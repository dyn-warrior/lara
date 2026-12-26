//! Every action Lara can take, in one list.
//!
//! The search box, the menus, the keyboard shortcuts and the AI all read this list, so a command
//! added here is reachable everywhere at once and nothing in the engine can be hidden from the
//! person using it. Times are given in seconds and land on the nearest frame.

use crate::model::*;
use crate::ops::merge_ranges;
use crate::time::{secs, to_secs, Fps, Tick};
use crate::{bail, EditError, Result, Session};
use serde_json::{json, Value};
use std::collections::HashMap;

pub struct Param {
    pub name: &'static str,
    /// seconds, number, text, bool, clip, clips, track, media, marker, or choice:a|b|c
    pub kind: &'static str,
    pub required: bool,
    pub help: &'static str,
}

pub struct Command {
    pub id: &'static str,
    /// What the person sees, in plain words.
    pub title: &'static str,
    pub group: &'static str,
    pub help: &'static str,
    pub params: &'static [Param],
    pub keys: &'static str,
    /// Changes the project, so it can be undone.
    pub edits: bool,
    pub run: fn(&mut Session, &Value) -> Result<Value>,
}

const fn opt(name: &'static str, kind: &'static str, help: &'static str) -> Param {
    Param { name, kind, required: false, help }
}
const fn req(name: &'static str, kind: &'static str, help: &'static str) -> Param {
    Param { name, kind, required: true, help }
}

macro_rules! cmd {
    ($id:literal, $title:literal, $group:literal, $keys:literal, $edits:expr, $run:path, $help:literal, [$($p:expr),* $(,)?]) => {
        Command { id: $id, title: $title, group: $group, keys: $keys, edits: $edits, run: $run, help: $help, params: &[$($p),*] }
    };
}

const CLIPS: Param = opt("clips", "clips", "Which clips. Leave out to use the selected clips.");
const RIPPLE: Param = opt("ripple", "bool", "Close up or open out the timeline so no hole or overlap is left. Leave out to follow the \"Clips snap together\" setting.");

pub static COMMANDS: &[Command] = &[
    // Project
    cmd!("project.new", "New project", "Project", "Ctrl+N", false, project_new, "Start an empty project.", [
        opt("name", "text", "Name of the project."),
        opt("width", "number", "Picture width in pixels."),
        opt("height", "number", "Picture height in pixels."),
        opt("fps", "number", "Frames per second."),
    ]),
    cmd!("project.rename", "Rename project", "Project", "", true, project_rename, "Give the project a new name.", [req("name", "text", "The new name.")]),
    cmd!("project.settings", "Video size and frame rate", "Project", "", true, project_settings, "Change the picture size, frame rate or sound quality of the video.", [
        opt("width", "number", "Picture width in pixels."),
        opt("height", "number", "Picture height in pixels."),
        opt("fps", "number", "Frames per second, for example 30 or 29.97."),
        opt("sampleRate", "number", "Sound samples per second, 44100 or 48000."),
    ]),
    // Library
    cmd!("media.add", "Add file to library", "Library", "", true, media_add, "Put a video, sound or picture file in the library. The app reads the file's details first.", [
        req("path", "text", "Where the file is."),
        req("kind", "choice:video|audio|image", "What sort of file it is."),
        opt("name", "text", "Name to show."),
        opt("duration", "seconds", "How long it plays."),
        opt("width", "number", "Picture width."),
        opt("height", "number", "Picture height."),
        opt("fps", "number", "Frames per second."),
        opt("hasVideo", "bool", "It has a picture."),
        opt("hasAudio", "bool", "It has sound."),
    ]),
    cmd!("media.remove", "Remove file from library", "Library", "", true, media_remove, "Take a file out of the library. The file on disk is not touched.", [
        req("media", "media", "Which file."),
        opt("force", "bool", "Also remove the clips that use it."),
    ]),
    cmd!("media.rename", "Rename file in library", "Library", "", true, media_rename, "Change the name shown for a file.", [req("media", "media", "Which file."), req("name", "text", "The new name.")]),
    // Clips
    cmd!("clip.add", "Add to timeline", "Clips", "", true, clip_add, "Put a file from the library on the timeline.", [
        req("media", "media", "Which file."),
        opt("at", "seconds", "Where it starts. Leave out to add it at the end."),
        opt("mode", "choice:end|insert|overwrite", "end: after the last clip. insert: push later clips along. overwrite: replace what is there."),
        opt("track", "track", "Which track. Leave out for the main video or sound track."),
        opt("sourceIn", "seconds", "Start using the file from this point."),
        opt("sourceOut", "seconds", "Stop using the file at this point."),
        opt("duration", "seconds", "How long a picture stays on screen."),
    ]),
    cmd!("text.add", "Add text", "Clips", "T", true, text_add, "Put words on the picture.", [
        opt("text", "text", "The words."),
        opt("at", "seconds", "Where it starts. Leave out for the playhead."),
        opt("duration", "seconds", "How long it stays."),
        opt("size", "number", "Letter height as a share of the picture height, for example 0.08."),
        opt("color", "text", "Colour, for example #FFFFFF."),
        opt("track", "track", "Which track."),
    ]),
    cmd!("clip.move", "Move clip", "Clips", "", true, clip_move, "Move clips along the timeline or to another track. What they land on is replaced.", [
        CLIPS,
        opt("by", "seconds", "How far to move. Negative is earlier."),
        opt("to", "seconds", "New start time of the first clip."),
        opt("trackBy", "number", "Tracks to move up (negative) or down (positive)."),
    ]),
    cmd!("clip.trim", "Trim clip", "Clips", "", true, clip_trim, "Make a clip start later or end earlier, or bring back what was trimmed.", [
        opt("clip", "clip", "Which clip. Leave out for the selected clip."),
        req("edge", "choice:start|end", "Which end to trim."),
        opt("to", "seconds", "Timeline time the edge moves to."),
        opt("by", "seconds", "How far the edge moves. Negative is earlier."),
        opt("ripple", "bool", "Later clips follow, so no hole or overlap is left."),
    ]),
    cmd!("clip.split", "Split", "Clips", "S", true, clip_split, "Cut clips in two at the playhead.", [
        opt("at", "seconds", "Where to cut. Leave out for the playhead."),
        opt("clips", "clips", "Which clips. Leave out to cut the selected clips, or everything under the playhead."),
    ]),
    cmd!("clip.delete", "Delete", "Clips", "Delete", true, clip_delete, "Remove clips from the timeline.", [CLIPS, RIPPLE]),
    cmd!("clip.duplicate", "Duplicate", "Clips", "Ctrl+D", true, clip_duplicate, "Make a copy of the clips right after them.", [CLIPS]),
    cmd!("clip.set", "Change clip settings", "Clips", "", true, clip_set, "Change how clips look and sound.", [
        CLIPS,
        opt("name", "text", "Name on the clip."),
        opt("x", "number", "Sideways position. 0 is the middle, 0.5 is the right edge."),
        opt("y", "number", "Up and down position. 0 is the middle, 0.5 is the bottom edge."),
        opt("scale", "number", "Size. 1 fits the picture."),
        opt("rotation", "number", "Turn, in degrees."),
        opt("opacity", "number", "See-through amount, 0 (invisible) to 1 (solid)."),
        opt("volume", "number", "Loudness change in decibels. 0 is as recorded."),
        opt("pan", "number", "Left to right, -100 to 100."),
        opt("fadeIn", "seconds", "Fade in over this long."),
        opt("fadeOut", "seconds", "Fade out over this long."),
        opt("enabled", "bool", "Off hides the clip without deleting it."),
        opt("text", "text", "The words of a text clip."),
        opt("textSize", "number", "Letter height as a share of the picture height."),
        opt("textColor", "text", "Text colour."),
    ]),
    cmd!("clip.speed", "Change speed", "Clips", "Ctrl+R", true, clip_speed, "Make clips play faster or slower.", [
        CLIPS,
        req("speed", "number", "1 is normal, 2 is twice as fast, 0.5 is half speed."),
        RIPPLE,
    ]),
    cmd!("clip.slip", "Slip", "Clips", "", true, clip_slip, "Keep the clip where it is but show an earlier or later part of the file.", [
        CLIPS,
        req("by", "seconds", "How far to slide the content. Positive shows a later part."),
    ]),
    cmd!("clip.link", "Link clips", "Clips", "Ctrl+L", true, clip_link, "Make clips move and trim together.", [CLIPS]),
    cmd!("clip.unlink", "Unlink clips", "Clips", "Ctrl+Shift+L", true, clip_unlink, "Let linked clips move on their own, for example a video and its sound.", [CLIPS]),
    // Edit
    cmd!("edit.undo", "Undo", "Edit", "Ctrl+Z", false, edit_undo, "Take back the last change.", []),
    cmd!("edit.redo", "Redo", "Edit", "Ctrl+Shift+Z", false, edit_redo, "Put back the change you just undid.", []),
    cmd!("edit.copy", "Copy", "Edit", "Ctrl+C", false, edit_copy, "Copy the selected clips.", [CLIPS]),
    cmd!("edit.cut", "Cut", "Edit", "Ctrl+X", true, edit_cut, "Copy the selected clips and remove them.", [CLIPS, RIPPLE]),
    cmd!("edit.paste", "Paste", "Edit", "Ctrl+V", true, edit_paste, "Put the copied clips at the playhead.", [
        opt("at", "seconds", "Where to paste. Leave out for the playhead."),
        opt("mode", "choice:insert|overwrite", "insert pushes later clips along, overwrite replaces what is there."),
    ]),
    cmd!("edit.select", "Select clips", "Edit", "", false, edit_select, "Choose which clips the next action applies to.", [
        req("clips", "clips", "Which clips."),
        opt("add", "bool", "Add to what is already selected."),
        opt("toggle", "bool", "Selected clips become unselected and the other way round."),
    ]),
    cmd!("edit.select-all", "Select all", "Edit", "Ctrl+A", false, edit_select_all, "Select every clip.", []),
    cmd!("edit.deselect", "Select nothing", "Edit", "Escape", false, edit_deselect, "Clear the selection.", []),
    cmd!("edit.select-from-playhead", "Select everything after the playhead", "Edit", "", false, edit_select_forward, "Select every clip that starts at or after the playhead.", [
        opt("track", "track", "Only on this track."),
    ]),
    // Tracks
    cmd!("track.add", "Add track", "Tracks", "", true, track_add, "Add a new row to the timeline.", [
        req("kind", "choice:video|audio", "A picture track or a sound track."),
        opt("name", "text", "Name of the track."),
    ]),
    cmd!("track.delete", "Delete track", "Tracks", "", true, track_delete, "Remove a row from the timeline.", [
        req("track", "track", "Which track."),
        opt("force", "bool", "Delete it even if it has clips."),
    ]),
    cmd!("track.set", "Change track settings", "Tracks", "", true, track_set, "Rename, lock, mute, solo or hide a track.", [
        req("track", "track", "Which track."),
        opt("name", "text", "New name."),
        opt("locked", "bool", "Locked tracks cannot be changed."),
        opt("muted", "bool", "Muted tracks make no sound."),
        opt("solo", "bool", "Only solo tracks are heard."),
        opt("hidden", "bool", "Hidden tracks are not shown in the picture."),
    ]),
    cmd!("track.move", "Move track up or down", "Tracks", "", true, track_move, "Change the order of the tracks. Higher picture tracks cover lower ones.", [
        req("track", "track", "Which track."),
        req("by", "number", "Rows to move. Negative is up."),
    ]),
    // Timeline
    cmd!("timeline.close-gap", "Close gap", "Timeline", "", true, timeline_close_gap, "Close the empty space under the playhead.", [
        opt("at", "seconds", "A time inside the gap. Leave out for the playhead."),
        opt("track", "track", "The track with the gap. Leave out for the main video track."),
    ]),
    cmd!("timeline.close-all-gaps", "Close all gaps", "Timeline", "", true, timeline_close_all_gaps, "Close every empty space on a track.", [
        opt("track", "track", "Which track. Leave out for the main video track."),
    ]),
    cmd!("timeline.cut-out", "Cut out a part", "Timeline", "", true, timeline_cut_out, "Remove a stretch of time from the timeline.", [
        opt("from", "seconds", "Start of the part. Leave out to use the In point."),
        opt("to", "seconds", "End of the part. Leave out to use the Out point."),
        opt("tracks", "tracks", "Only these tracks. Leave out for every unlocked track."),
        RIPPLE,
    ]),
    cmd!("timeline.snapping", "Snapping", "Timeline", "N", false, timeline_snapping, "Edges stick to nearby cuts, markers and the playhead while you drag.", [opt("on", "bool", "Leave out to switch.")]),
    cmd!("timeline.snap-together", "Clips snap together", "Timeline", "", false, timeline_snap_together, "When on, removing a clip closes the hole it leaves.", [opt("on", "bool", "Leave out to switch.")]),
    // Playhead
    cmd!("playhead.set", "Go to time", "Playhead", "", false, playhead_set, "Move the playhead.", [req("to", "seconds", "Where to go.")]),
    cmd!("playhead.step", "Step frames", "Playhead", "Left / Right", false, playhead_step, "Move the playhead by frames.", [req("frames", "number", "How many frames. Negative goes back.")]),
    cmd!("playhead.start", "Go to start", "Playhead", "Home", false, playhead_start, "Move the playhead to the beginning.", []),
    cmd!("playhead.end", "Go to end", "Playhead", "End", false, playhead_end, "Move the playhead to the end of the last clip.", []),
    cmd!("playhead.next-cut", "Go to next cut", "Playhead", "Down", false, playhead_next_cut, "Move the playhead to the next place a clip starts or ends.", []),
    cmd!("playhead.prev-cut", "Go to previous cut", "Playhead", "Up", false, playhead_prev_cut, "Move the playhead to the previous place a clip starts or ends.", []),
    cmd!("playhead.next-marker", "Go to next marker", "Playhead", "Shift+M", false, playhead_next_marker, "Move the playhead to the next marker.", []),
    cmd!("playhead.prev-marker", "Go to previous marker", "Playhead", "Ctrl+Shift+M", false, playhead_prev_marker, "Move the playhead to the previous marker.", []),
    // In and Out
    cmd!("mark.in", "Set In point", "In and Out", "I", false, mark_in, "Mark where a part begins.", [opt("at", "seconds", "Leave out for the playhead.")]),
    cmd!("mark.out", "Set Out point", "In and Out", "O", false, mark_out, "Mark where a part ends.", [opt("at", "seconds", "Leave out for the playhead.")]),
    cmd!("mark.clip", "Mark the selected clips", "In and Out", "X", false, mark_clip, "Set In and Out around the selected clips, or the clip under the playhead.", []),
    cmd!("mark.clear", "Clear In and Out", "In and Out", "Ctrl+Shift+X", false, mark_clear, "Remove the In and Out points.", []),
    // Markers
    cmd!("marker.add", "Add marker", "Markers", "M", true, marker_add, "Leave a note on the timeline.", [
        opt("at", "seconds", "Leave out for the playhead."),
        opt("name", "text", "What the note says."),
        opt("color", "text", "Colour of the marker."),
    ]),
    cmd!("marker.edit", "Change marker", "Markers", "", true, marker_edit, "Rename, recolour or move a marker.", [
        req("marker", "marker", "Which marker."),
        opt("name", "text", "New text."),
        opt("color", "text", "New colour."),
        opt("at", "seconds", "New time."),
    ]),
    cmd!("marker.delete", "Delete marker", "Markers", "", true, marker_delete, "Remove a marker.", [
        opt("marker", "marker", "Which marker. Leave out for the one at the playhead."),
        opt("all", "bool", "Remove every marker."),
    ]),
    // Help
    cmd!("commands.list", "List every command", "Help", "", false, command_list, "Everything Lara can do.", []),
];

pub mod captions;
mod colour;
mod graphics;
pub mod masks;
pub mod multicam;
mod library;
mod diag;
pub mod exporting;
pub mod sequence;
pub mod footage;
pub mod clipmore;
pub mod rendering;
pub mod sequences;
pub mod manager;
pub mod aaf;
pub mod session;
pub mod freeform;
pub mod browser;
pub mod media;
pub mod prefs;
mod interchange;
mod soundtype;
mod source;
mod speech;
mod transcript;
mod keyframes;
mod mixer;
mod more;
mod transitions;
mod trim;

/// Every command, in the order they are listed.
pub fn all() -> impl Iterator<Item = &'static Command> {
    COMMANDS.iter().chain(more::MORE.iter()).chain(keyframes::KEYS.iter()).chain(transitions::TRANSITION_CMDS.iter()).chain(mixer::MIXER.iter()).chain(soundtype::SOUND_TYPES.iter()).chain(trim::TRIM.iter()).chain(colour::COLOUR.iter()).chain(captions::CAPTIONS.iter()).chain(transcript::TRANSCRIPT.iter()).chain(speech::SPEECH.iter()).chain(source::SOURCE.iter()).chain(graphics::GRAPHICS.iter()).chain(masks::MASKS.iter()).chain(multicam::MULTICAM.iter()).chain(interchange::INTERCHANGE.iter()).chain(library::LIBRARY.iter()).chain(prefs::PREFS.iter()).chain(diag::DIAG.iter()).chain(media::MEDIA.iter()).chain(browser::BROWSER.iter()).chain(exporting::EXPORTING.iter()).chain(sequence::SEQUENCE.iter()).chain(footage::FOOTAGE.iter()).chain(clipmore::CLIPMORE.iter()).chain(rendering::RENDERING.iter()).chain(sequences::SEQUENCES.iter()).chain(manager::MANAGER.iter()).chain(aaf::AAF.iter()).chain(session::SESSION.iter()).chain(freeform::FREEFORM.iter())
}

/// The library files whose speech should be written down: the ones named, or the ones used on the timeline.
pub fn transcript_items(s: &Session, params: &Value) -> Vec<Id> {
    transcript::items_arg(s, params)
}

/// Ids of the speech recognition models Lara knows.
pub const MODEL_IDS: &[&str] = &["tiny.en", "base.en", "small.en", "tiny", "base", "small"];

pub fn find(id: &str) -> Option<&'static Command> {
    all().find(|c| c.id == id)
}

/// The whole list as data, for the search box, the menus and the AI.
pub fn list() -> Value {
    Value::Array(
        all()
            .map(|c| {
                json!({
                    "id": c.id, "title": c.title, "group": c.group, "help": c.help, "keys": c.keys, "edits": c.edits,
                    "params": c.params.iter().map(|p| json!({"name": p.name, "kind": p.kind, "required": p.required, "help": p.help})).collect::<Vec<_>>(),
                })
            })
            .collect(),
    )
}

// ---------------------------------------------------------------------------------------------
// Reading what was asked for

pub(crate) fn num(p: &Value, k: &str) -> Option<f64> {
    p.get(k).and_then(Value::as_f64)
}
pub(crate) fn text<'a>(p: &'a Value, k: &str) -> Option<&'a str> {
    p.get(k).and_then(Value::as_str)
}
pub(crate) fn flag(p: &Value, k: &str) -> Option<bool> {
    p.get(k).and_then(Value::as_bool)
}
pub(crate) fn id(p: &Value, k: &str) -> Option<Id> {
    p.get(k).and_then(Value::as_u64)
}
pub(crate) fn ids(p: &Value, k: &str) -> Option<Vec<Id>> {
    p.get(k)?.as_array().map(|a| a.iter().filter_map(Value::as_u64).collect())
}
pub(crate) fn whole(p: &Value, k: &str) -> Option<i64> {
    p.get(k).and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f.round() as i64)))
}
pub(crate) fn need<T>(v: Option<T>, what: &str) -> Result<T> {
    v.ok_or_else(|| EditError(format!("This needs {what}.")))
}
/// A time given in seconds, moved to the nearest frame.
pub(crate) fn time(s: &Session, p: &Value, k: &str) -> Option<Tick> {
    num(p, k).map(|x| s.project.seq.fps.snap(secs(x)))
}

/// The clips an action applies to: the ones named, or else the selection.
pub(crate) fn targets(s: &Session, p: &Value) -> Result<Vec<Id>> {
    let named = ids(p, "clips").or_else(|| id(p, "clip").map(|c| vec![c]));
    let list = named.unwrap_or_else(|| s.selection.clone());
    if list.is_empty() {
        bail!("Select a clip first.");
    }
    for c in &list {
        if s.project.seq.find(*c).is_none() {
            bail!("That clip is no longer on the timeline.");
        }
    }
    Ok(list)
}

pub(crate) fn track_index(seq: &Sequence, track: Id) -> Result<usize> {
    need(seq.tracks.iter().position(|t| t.id == track), "a track that exists")
}
/// Display positions of the tracks of one kind, top to bottom.
pub(crate) fn kind_tracks(seq: &Sequence, kind: TrackKind) -> Vec<usize> {
    (0..seq.tracks.len()).filter(|i| seq.tracks[*i].kind == kind).collect()
}
/// The main video track is the lowest one; the main sound track is the first one.
pub(crate) fn main_track(seq: &Sequence, kind: TrackKind) -> Result<usize> {
    let all = kind_tracks(seq, kind);
    let aimed: Vec<usize> = all.iter().copied().filter(|i| seq.tracks[*i].target && !seq.tracks[*i].locked).collect();
    let v = if aimed.is_empty() { all } else { aimed };
    let pick = if kind == TrackKind::Video { v.last() } else { v.first() };
    match (pick, kind) {
        (Some(i), _) => Ok(*i),
        (None, TrackKind::Video) => bail!("There is no video track. Add one first."),
        (None, TrackKind::Audio) => bail!("There is no sound track. Add one first."),
    }
}
pub(crate) fn unlocked(seq: &Sequence, ti: usize) -> Result<()> {
    if seq.tracks[ti].locked {
        bail!("The track \"{}\" is locked. Unlock it to change it.", seq.tracks[ti].name);
    }
    Ok(())
}
pub(crate) fn ripple_choice(s: &Session, p: &Value) -> bool {
    flag(p, "ripple").unwrap_or(s.project.snap_together)
}

pub fn fps_from(x: f64) -> Fps {
    for (n, d) in [(24000u32, 1001u32), (30000, 1001), (60000, 1001), (120000, 1001)] {
        if (x - n as f64 / d as f64).abs() < 0.01 {
            return Fps::new(n, d);
        }
    }
    if (x - x.round()).abs() < 1e-6 {
        Fps::new(x.round() as u32, 1)
    } else {
        Fps::new((x * 1000.0).round() as u32, 1000)
    }
}

/// Take clips off the timeline. With `ripple`, later clips move up to fill the holes.
/// Returns the names of tracks that could not follow.
pub(crate) fn remove_clips(seq: &mut Sequence, list: &[Id], ripple: bool) -> Result<Vec<String>> {
    let mut ranges = vec![];
    for c in list {
        let Some((ti, ci)) = seq.find(*c) else { continue };
        unlocked(seq, ti)?;
        let clip = seq.tracks[ti].clips.remove(ci);
        ranges.push((clip.start, clip.end()));
    }
    let mut stayed = vec![];
    if ripple {
        for (a, b) in merge_ranges(ranges).into_iter().rev() {
            stayed.extend(seq.close(a, b));
        }
    }
    stayed.sort();
    stayed.dedup();
    Ok(stayed)
}

/// Make room at `at` for something `len` long: clips there are cut and later clips move along.
pub(crate) fn make_room(seq: &mut Sequence, next_id: &mut Id, on: &[usize], at: Tick, len: Tick) {
    let crossing: Vec<Id> =
        on.iter().flat_map(|ti| seq.tracks[*ti].clips.iter()).filter(|c| c.start < at && at < c.end()).map(|c| c.id).collect();
    if !crossing.is_empty() {
        let all = seq.with_links(&crossing);
        seq.split_at(at, Some(&all), next_id);
    }
    seq.open(at, len);
}

pub(crate) fn fit_fades(c: &mut Clip) {
    c.fade_in = c.fade_in.clamp(0, c.dur);
    c.fade_out = c.fade_out.clamp(0, c.dur - c.fade_in);
}

// ---------------------------------------------------------------------------------------------
// Project and library

fn project_new(s: &mut Session, p: &Value) -> Result<Value> {
    let revision = s.revision;
    // The person's own settings outlive any project.
    let (settings, diag) = (std::mem::take(&mut s.prefs), std::mem::take(&mut s.diag));
    let (queue, queue_seq, queue_active) = (std::mem::take(&mut s.queue), s.queue_seq, s.queue_active);
    *s = Session::new(text(p, "name").unwrap_or("Untitled"));
    s.revision = revision;
    (s.prefs, s.diag) = (settings, diag);
    (s.queue, s.queue_seq, s.queue_active) = (queue, queue_seq, queue_active);
    prefs::apply(s, true);
    let seq = &mut s.project.seq;
    if let Some(w) = num(p, "width") {
        seq.width = (w as u32).clamp(16, 16384);
    }
    if let Some(h) = num(p, "height") {
        seq.height = (h as u32).clamp(16, 16384);
    }
    if let Some(f) = num(p, "fps") {
        seq.fps = fps_from(f.clamp(1.0, 240.0));
    }
    Ok(json!({}))
}

fn project_rename(s: &mut Session, p: &Value) -> Result<Value> {
    s.project.name = need(text(p, "name"), "a name")?.trim().to_string();
    Ok(json!({}))
}

fn project_settings(s: &mut Session, p: &Value) -> Result<Value> {
    let seq = &mut s.project.seq;
    if let Some(w) = num(p, "width") {
        seq.width = (w as u32).clamp(16, 16384);
    }
    if let Some(h) = num(p, "height") {
        seq.height = (h as u32).clamp(16, 16384);
    }
    if let Some(f) = num(p, "fps") {
        seq.fps = fps_from(f.clamp(1.0, 240.0));
    }
    if let Some(r) = num(p, "sampleRate") {
        seq.sample_rate = (r as u32).clamp(8000, 192_000);
    }
    Ok(json!({}))
}

/// The folder named by "bin" in a request, when it names one that exists and can hold files.
pub(crate) fn id_of_bin(s: &Session, p: &Value) -> Option<Id> {
    id(p, "bin").filter(|b| s.project.bins.iter().any(|x| x.id == *b && x.search.is_none()))
}

pub(crate) fn media_add(s: &mut Session, p: &Value) -> Result<Value> {
    let path = need(text(p, "path"), "the file's location")?.to_string();
    if let Some(m) = s.project.media.iter().find(|m| m.path == path) {
        return Ok(json!({ "media": m.id, "already": true }));
    }
    let kind = match text(p, "kind") {
        Some("video") => MediaKind::Video,
        Some("audio") => MediaKind::Audio,
        Some("image") => MediaKind::Image,
        _ => bail!("Lara could not tell what sort of file this is."),
    };
    let file_name = path.rsplit(['/', '\\']).next().unwrap_or(&path).to_string();
    let id = s.project.new_id();
    let mut media = Media::new(id, &text(p, "name").map(str::to_string).unwrap_or(file_name), &path, kind);
    media.duration = num(p, "duration").map(secs).unwrap_or(0).max(0);
    media.width = num(p, "width").unwrap_or(0.0) as u32;
    media.height = num(p, "height").unwrap_or(0.0) as u32;
    media.fps = fps_from(num(p, "fps").unwrap_or(30.0).clamp(1.0, 240.0));
    media.has_video = flag(p, "hasVideo").unwrap_or(kind != MediaKind::Audio);
    media.has_audio = flag(p, "hasAudio").unwrap_or(kind == MediaKind::Audio);
    media.start = num(p, "timecode").filter(|t| *t >= 0.0);
    media.bin = id_of_bin(s, p);
    if let (Some(size), Some(when)) = (p.get("size").and_then(Value::as_u64), p.get("modified").and_then(Value::as_u64)) {
        media.stamp = Some((size, when));
    }
    s.project.media.push(media);
    Ok(json!({ "media": id }))
}

pub(crate) fn media_remove(s: &mut Session, p: &Value) -> Result<Value> {
    let mid = need(id(p, "media"), "a file from the library")?;
    let Some(pos) = s.project.media.iter().position(|m| m.id == mid) else { bail!("That file is not in the library.") };
    let used: Vec<Id> = s.project.seq.clips().filter(|c| c.media == Some(mid)).map(|c| c.id).collect();
    if !used.is_empty() {
        if !flag(p, "force").unwrap_or(false) {
            let n = used.len();
            bail!("This file is used by {n} clip{} on the timeline. Delete {} first.", if n == 1 { "" } else { "s" }, if n == 1 { "it" } else { "them" });
        }
        remove_clips(&mut s.project.seq, &used, false)?;
    }
    s.project.media.remove(pos);
    Ok(json!({}))
}

fn media_rename(s: &mut Session, p: &Value) -> Result<Value> {
    let mid = need(id(p, "media"), "a file from the library")?;
    let name = need(text(p, "name"), "a name")?.to_string();
    let Some(m) = s.project.media.iter_mut().find(|m| m.id == mid) else { bail!("That file is not in the library.") };
    m.name = name;
    Ok(json!({}))
}

// ---------------------------------------------------------------------------------------------
// Clips

pub(crate) fn clip_add(s: &mut Session, p: &Value) -> Result<Value> {
    let mid = need(id(p, "media"), "a file from the library")?;
    let Some(m) = s.project.media(mid).cloned() else { bail!("That file is not in the library.") };
    if let Some(inner) = m.seq {
        s.project.ensure_sequences();
        if s.project.would_loop(s.project.seq.id, inner) {
            bail!("A sequence cannot be put inside itself.");
        }
        s.project.sync_sequence_items();
        if s.project.seq.options.flatten_sequences {
            let at = time(s, p, "at").unwrap_or(s.playhead).max(0);
            return sequences::flatten_into(s, inner, at);
        }
    }
    let m = s.project.media(mid).cloned().unwrap_or(m);
    let fps = s.project.seq.fps;
    let still = m.kind == MediaKind::Image;
    let (from, to) = m.default_range();
    let src_in = if still { 0 } else { num(p, "sourceIn").map(secs).unwrap_or(from).clamp(0, m.duration) };
    let src_out = if still { 0 } else { num(p, "sourceOut").map(secs).unwrap_or(to).clamp(src_in, m.duration) };
    let dur = if still {
        time(s, p, "duration").unwrap_or(DEFAULT_STILL)
    } else {
        fps.time_of(fps.frame_of(src_out - src_in))
    };
    if dur < fps.frame() {
        bail!("\"{}\" is too short to put on the timeline.", m.name);
    }

    let given = match id(p, "track") {
        Some(t) => Some(track_index(&s.project.seq, t)?),
        None => None,
    };
    let pick = |seq: &Sequence, kind: TrackKind| -> Result<usize> {
        match given {
            Some(g) if seq.tracks[g].kind == kind => Ok(g),
            _ => main_track(seq, kind),
        }
    };
    let mut on: Vec<usize> = vec![];
    if m.has_video {
        on.push(pick(&s.project.seq, TrackKind::Video)?);
    }
    if m.has_audio {
        on.push(pick(&s.project.seq, TrackKind::Audio)?);
    }
    if on.is_empty() {
        bail!("\"{}\" has no picture and no sound.", m.name);
    }
    for ti in &on {
        unlocked(&s.project.seq, *ti)?;
    }

    let at_given = time(s, p, "at");
    let mode = text(p, "mode").unwrap_or(if at_given.is_some() { "insert" } else { "end" });
    let playhead = s.playhead;
    let Project { seq, next_id, .. } = &mut s.project;
    let at = match mode {
        "end" => on.iter().map(|ti| seq.tracks[*ti].end()).max().unwrap_or(0),
        "insert" => {
            let at = at_given.unwrap_or(playhead).max(0);
            make_room(seq, next_id, &on, at, dur);
            at
        }
        "overwrite" => {
            let at = at_given.unwrap_or(playhead).max(0);
            for ti in &on {
                seq.tracks[*ti].clear(at, at + dur, next_id);
            }
            at
        }
        other => bail!("\"{other}\" is not a way to add a clip. Use end, insert or overwrite."),
    };

    let link = if on.len() > 1 { Some(s.project.new_id()) } else { None };
    let mut made = vec![];
    for ti in on {
        let cid = s.project.new_id();
        let mut c = blank_clip(cid, &m.name, at, dur);
        c.media = Some(mid);
        c.src_in = src_in;
        c.link = link;
        s.project.seq.tracks[ti].insert(c);
        made.push(cid);
    }
    s.selection = made.clone();
    Ok(json!({ "clips": made, "at": to_secs(at), "duration": to_secs(dur) }))
}

fn text_add(s: &mut Session, p: &Value) -> Result<Value> {
    let fps = s.project.seq.fps;
    let at = time(s, p, "at").unwrap_or(s.playhead).max(0);
    let dur = time(s, p, "duration").unwrap_or(DEFAULT_TEXT).max(fps.frame());
    let given = match id(p, "track") {
        Some(t) => Some(track_index(&s.project.seq, t)?),
        None => None,
    };
    let seq = &s.project.seq;
    let free = |ti: &usize| !seq.tracks[*ti].locked && seq.tracks[*ti].is_free(at, at + dur);
    let ti = match given {
        Some(g) if seq.tracks[g].kind == TrackKind::Video => {
            unlocked(seq, g)?;
            g
        }
        Some(_) => bail!("Text goes on a video track."),
        None => match kind_tracks(seq, TrackKind::Video).into_iter().find(free) {
            Some(ti) => ti,
            None => {
                let tid = s.project.new_id();
                s.project.seq.tracks.insert(0, new_track(tid, TrackKind::Video, "Text"));
                0
            }
        },
    };
    let words = text(p, "text").unwrap_or("Your text").to_string();
    let cid = s.project.new_id();
    let mut c = blank_clip(cid, &words, at, dur);
    c.text = Some(TextBody {
        content: words,
        size: num(p, "size").unwrap_or(0.09).clamp(0.005, 1.0),
        color: text(p, "color").unwrap_or("#FFFFFF").to_string(),
    });
    let Project { seq, next_id, .. } = &mut s.project;
    seq.tracks[ti].clear(at, at + dur, next_id);
    seq.tracks[ti].insert(c);
    s.selection = vec![cid];
    Ok(json!({ "clips": [cid] }))
}

fn clip_move(s: &mut Session, p: &Value) -> Result<Value> {
    let given = targets(s, p)?;
    let Project { seq, next_id, .. } = &mut s.project;
    let all = seq.with_links(&given);
    let fps = seq.fps;
    let first = seq.clip(given[0]).unwrap().start;
    let earliest = all.iter().filter_map(|c| seq.clip(*c)).map(|c| c.start).min().unwrap_or(0);
    let by = match (num(p, "to"), num(p, "by")) {
        (Some(to), _) => fps.snap(secs(to)) - first,
        (None, Some(by)) => fps.snap(secs(by)),
        _ => 0,
    }
    .max(-earliest);

    // Only clips of the same sort as the one being dragged change track.
    let kind = seq.tracks[seq.find(given[0]).unwrap().0].kind;
    let rows = kind_tracks(seq, kind);
    let row_of = |ti: usize| rows.iter().position(|r| *r == ti);
    let mut rows_by = whole(p, "trackBy").unwrap_or(0);
    for c in &all {
        if let Some(r) = row_of(seq.find(*c).unwrap().0) {
            rows_by = rows_by.clamp(-(r as i64), rows.len() as i64 - 1 - r as i64);
        }
    }

    let mut moving = vec![];
    for c in &all {
        let (ti, ci) = seq.find(*c).unwrap();
        unlocked(seq, ti)?;
        moving.push((ti, seq.tracks[ti].clips.remove(ci)));
    }
    for (ti, mut c) in moving {
        let dest = match row_of(ti) {
            Some(r) => rows[(r as i64 + rows_by) as usize],
            None => ti,
        };
        unlocked(seq, dest)?;
        c.start += by;
        seq.tracks[dest].clear(c.start, c.end(), next_id);
        seq.tracks[dest].insert(c);
    }
    Ok(json!({ "by": to_secs(by), "trackBy": rows_by }))
}

fn clip_trim(s: &mut Session, p: &Value) -> Result<Value> {
    let cid = match id(p, "clip").or_else(|| s.selection.first().copied()) {
        Some(c) => c,
        None => bail!("Select a clip first."),
    };
    let at_start = match text(p, "edge") {
        Some("start") => true,
        Some("end") => false,
        _ => bail!("Say which end to trim: start or end."),
    };
    let ripple = flag(p, "ripple").unwrap_or(false);
    let Project { seq, media, .. } = &mut s.project;
    let fps = seq.fps;
    let frame = fps.frame();
    let Some(c0) = seq.clip(cid).cloned() else { bail!("That clip is no longer on the timeline.") };
    let edge = if at_start { c0.start } else { c0.end() };
    let want = match (num(p, "to"), num(p, "by")) {
        (Some(to), _) => fps.snap(secs(to)) - edge,
        (None, Some(by)) => fps.snap(secs(by)),
        _ => bail!("Say where to trim to."),
    };

    // Linked clips that share this edge are trimmed with it.
    let group: Vec<Id> = seq
        .with_links(&[cid])
        .into_iter()
        .filter(|c| seq.clip(*c).map_or(false, |c| if at_start { c.start == edge } else { c.end() == edge }))
        .collect();

    // How far the edge may go: not past the file, not through a neighbour, never shorter than a frame.
    let (mut lo, mut hi) = (Tick::MIN / 4, Tick::MAX / 4);
    for c in &group {
        let (ti, ci) = seq.find(*c).unwrap();
        unlocked(seq, ti)?;
        let tr = &seq.tracks[ti];
        let c = &tr.clips[ci];
        let file = c.media.and_then(|m| media.iter().find(|x| x.id == m)).filter(|m| m.kind != MediaKind::Image);
        if at_start {
            hi = hi.min(c.dur - frame);
            if let Some(m) = file {
                lo = lo.max(-(((c.src_in - m.limit_range().0).max(0) as f64 / c.speed).floor() as Tick));
            }
            if !ripple {
                lo = lo.max(-c.start);
                if ci > 0 {
                    lo = lo.max(tr.clips[ci - 1].end() - c.start);
                }
            }
        } else {
            lo = lo.max(frame - c.dur);
            if let Some(m) = file {
                hi = hi.min(((m.limit_range().1 - c.src_in) as f64 / c.speed).floor() as Tick - c.dur);
            }
            if !ripple {
                if let Some(n) = tr.clips.get(ci + 1) {
                    hi = hi.min(n.start - c.end());
                }
            }
        }
    }
    let mut d = want.min(hi).max(lo);
    if d != want {
        // The limit may fall between frames; step back to the frame inside it.
        let target = edge + d;
        let mut g = fps.time_of(fps.frame_of(target));
        if d < 0 && g < target {
            g = fps.time_of(fps.frame_of(target) + 1);
        }
        d = g - edge;
    }
    if d == 0 {
        return Ok(json!({ "by": 0.0 }));
    }

    let pivot = c0.end();
    if at_start {
        if ripple && d < 0 {
            seq.open(pivot, -d);
        }
        for c in &group {
            let c = seq.clip_mut(*c).unwrap();
            c.src_in = (c.src_in + c.src_len(d)).max(0);
            c.dur -= d;
            if !ripple {
                c.start += d;
            }
            fit_fades(c);
        }
        if ripple && d > 0 {
            seq.close(pivot - d, pivot);
        }
    } else {
        if ripple && d > 0 {
            seq.open(pivot, d);
        }
        for c in &group {
            let c = seq.clip_mut(*c).unwrap();
            c.dur += d;
            fit_fades(c);
        }
        if ripple && d < 0 {
            seq.close(pivot + d, pivot);
        }
    }
    Ok(json!({ "by": to_secs(d) }))
}

fn clip_split(s: &mut Session, p: &Value) -> Result<Value> {
    let at = time(s, p, "at").unwrap_or(s.playhead);
    let under = |list: &[Id], seq: &Sequence| -> Vec<Id> {
        list.iter().copied().filter(|c| seq.clip(*c).map_or(false, |c| c.start < at && at < c.end())).collect()
    };
    let seq = &s.project.seq;
    let named = ids(p, "clips").map(|l| under(&l, seq));
    let selected = under(&s.selection, seq);
    let only = match named {
        Some(l) => Some(seq.with_links(&l)),
        None if !selected.is_empty() => Some(seq.with_links(&selected)),
        None if seq.tracks.iter().any(|t| !t.target) => Some(
            seq.tracks.iter().filter(|t| t.target).flat_map(|t| t.clips.iter()).filter(|c| c.start < at && at < c.end()).map(|c| c.id).collect::<Vec<Id>>(),
        ),
        None => None,
    };
    let Project { seq, next_id, .. } = &mut s.project;
    let made = seq.split_at(at, only.as_deref(), next_id);
    if made.is_empty() {
        if p.get("at").is_some() {
            bail!("There is nothing to split at {}s: no clip crosses that time (a cut may already be there), or the clips named are not there. Look at the clip times in the project state.", to_secs(at));
        }
        bail!("There is no clip under the playhead to split.");
    }
    Ok(json!({ "clips": made }))
}

fn clip_delete(s: &mut Session, p: &Value) -> Result<Value> {
    let list = targets(s, p)?;
    let ripple = ripple_choice(s, p);
    let all = s.project.seq.with_links(&list);
    let stayed = remove_clips(&mut s.project.seq, &all, ripple)?;
    Ok(json!({ "removed": all.len(), "stayed": stayed }))
}

fn clip_duplicate(s: &mut Session, p: &Value) -> Result<Value> {
    let list = targets(s, p)?;
    let Project { seq, next_id, .. } = &mut s.project;
    let all = seq.with_links(&list);
    let mut copies = vec![];
    for c in &all {
        let (ti, ci) = seq.find(*c).unwrap();
        unlocked(seq, ti)?;
        copies.push((ti, seq.tracks[ti].clips[ci].clone()));
    }
    let a = copies.iter().map(|(_, c)| c.start).min().unwrap_or(0);
    let b = copies.iter().map(|(_, c)| c.end()).max().unwrap_or(0);
    seq.open(b, b - a);
    let mut links: HashMap<Id, Id> = HashMap::new();
    let mut made = vec![];
    for (ti, mut c) in copies {
        c.id = *next_id;
        *next_id += 1;
        if let Some(l) = c.link {
            let fresh = *links.entry(l).or_insert_with(|| {
                *next_id += 1;
                *next_id - 1
            });
            c.link = Some(fresh);
        }
        c.start += b - a;
        seq.tracks[ti].clear(c.start, c.end(), next_id);
        made.push(c.id);
        seq.tracks[ti].insert(c);
    }
    s.selection = made.clone();
    Ok(json!({ "clips": made }))
}

fn clip_set(s: &mut Session, p: &Value) -> Result<Value> {
    let list = targets(s, p)?;
    let fps = s.project.seq.fps;
    let known = ["name", "x", "y", "scale", "rotation", "opacity", "volume", "pan", "fadeIn", "fadeOut", "enabled", "text", "textSize", "textColor"];
    if !known.iter().any(|k| p.get(*k).is_some()) {
        bail!("Say what to change, for example the size, position or loudness.");
    }
    let now = s.playhead;
    for c in list {
        let c = s.project.seq.clip_mut(c).unwrap();
        if let Some(v) = text(p, "name") {
            c.name = v.to_string();
        }
        if let Some(v) = num(p, "x") {
            keyframes::put(c, "x", v.clamp(-10.0, 10.0), now);
        }
        if let Some(v) = num(p, "y") {
            keyframes::put(c, "y", v.clamp(-10.0, 10.0), now);
        }
        if let Some(v) = num(p, "scale") {
            keyframes::put(c, "scale", v.clamp(0.01, 100.0), now);
        }
        if let Some(v) = num(p, "rotation") {
            keyframes::put(c, "rotation", v, now);
        }
        if let Some(v) = num(p, "opacity") {
            keyframes::put(c, "opacity", v.clamp(0.0, 1.0), now);
        }
        if let Some(v) = num(p, "volume") {
            keyframes::put(c, "volume", v.clamp(-96.0, 24.0), now);
        }
        if let Some(v) = num(p, "pan") {
            keyframes::put(c, "pan", v.clamp(-100.0, 100.0), now);
        }
        if let Some(v) = num(p, "fadeIn") {
            c.fade_in = fps.snap(secs(v));
        }
        if let Some(v) = num(p, "fadeOut") {
            c.fade_out = fps.snap(secs(v));
        }
        if let Some(v) = flag(p, "enabled") {
            c.enabled = v;
        }
        if let Some(body) = &mut c.text {
            if let Some(v) = text(p, "text") {
                body.content = v.to_string();
                c.name = v.to_string();
            }
            if let Some(v) = num(p, "textSize") {
                body.size = v.clamp(0.005, 1.0);
            }
            if let Some(v) = text(p, "textColor") {
                body.color = v.to_string();
            }
        }
        fit_fades(c);
    }
    Ok(json!({}))
}

fn clip_speed(s: &mut Session, p: &Value) -> Result<Value> {
    let list = targets(s, p)?;
    let speed = need(num(p, "speed"), "a speed")?;
    if !(0.05..=100.0).contains(&speed) {
        bail!("Speed can go from 0.05 (very slow) to 100 (very fast).");
    }
    let ripple = ripple_choice(s, p);
    let seq = &mut s.project.seq;
    let fps = seq.fps;
    let all = seq.with_links(&list);
    // Clips that share a start and end (a video and its sound) change as one.
    let mut spans: Vec<(Tick, Tick)> = all.iter().filter_map(|c| seq.clip(*c)).map(|c| (c.start, c.end())).collect();
    spans.sort_unstable();
    spans.dedup();
    for (a, b) in spans.into_iter().rev() {
        let group: Vec<Id> = all.iter().copied().filter(|c| seq.clip(*c).map_or(false, |c| c.start == a && c.end() == b)).collect();
        let old = seq.clip(group[0]).unwrap().clone();
        let mut dur = fps.snap(((b - a) as f64 * old.speed / speed).round() as Tick).max(fps.frame());
        if dur > b - a {
            if ripple {
                seq.open(b, dur - (b - a));
            } else {
                for c in &group {
                    let (ti, ci) = seq.find(*c).unwrap();
                    if let Some(n) = seq.tracks[ti].clips.get(ci + 1) {
                        dur = dur.min(n.start - a);
                    }
                }
            }
        }
        for c in &group {
            let (ti, _) = seq.find(*c).unwrap();
            unlocked(seq, ti)?;
            let c = seq.clip_mut(*c).unwrap();
            c.speed = speed;
            c.dur = dur;
            fit_fades(c);
        }
        if ripple && dur < b - a {
            seq.close(a + dur, b);
        }
    }
    Ok(json!({}))
}

fn clip_slip(s: &mut Session, p: &Value) -> Result<Value> {
    let list = targets(s, p)?;
    let by = secs(need(num(p, "by"), "how far to slip")?);
    let Project { seq, media, .. } = &mut s.project;
    let all = seq.with_links(&list);
    // The same amount for every clip, limited by the one with the least spare material.
    let (mut lo, mut hi) = (Tick::MIN / 4, Tick::MAX / 4);
    for c in &all {
        let c = seq.clip(*c).unwrap();
        let Some(m) = c.media.and_then(|m| media.iter().find(|x| x.id == m)) else { continue };
        if m.kind == MediaKind::Image {
            continue;
        }
        lo = lo.max(-(c.src_in - m.limit_range().0));
        hi = hi.min(m.limit_range().1 - c.src_len(c.dur) - c.src_in);
    }
    let d = by.min(hi).max(lo);
    for c in &all {
        let (ti, _) = seq.find(*c).unwrap();
        unlocked(seq, ti)?;
        let c = seq.clip_mut(*c).unwrap();
        if c.media.is_some() {
            c.src_in = (c.src_in + d).max(0);
        }
    }
    Ok(json!({ "by": to_secs(d) }))
}

fn clip_link(s: &mut Session, p: &Value) -> Result<Value> {
    let list = targets(s, p)?;
    if list.len() < 2 {
        bail!("Select two or more clips to link.");
    }
    let link = s.project.new_id();
    for c in list {
        s.project.seq.clip_mut(c).unwrap().link = Some(link);
    }
    Ok(json!({}))
}

fn clip_unlink(s: &mut Session, p: &Value) -> Result<Value> {
    let list = targets(s, p)?;
    let all = s.project.seq.with_links(&list);
    for c in all {
        s.project.seq.clip_mut(c).unwrap().link = None;
    }
    Ok(json!({}))
}

// ---------------------------------------------------------------------------------------------
// Edit

fn edit_undo(s: &mut Session, _: &Value) -> Result<Value> {
    Ok(json!({ "undid": s.undo()? }))
}

fn edit_redo(s: &mut Session, _: &Value) -> Result<Value> {
    Ok(json!({ "redid": s.redo()? }))
}

fn edit_copy(s: &mut Session, p: &Value) -> Result<Value> {
    let list = targets(s, p)?;
    let seq = &s.project.seq;
    let all = seq.with_links(&list);
    let mut board = vec![];
    for c in &all {
        let (ti, ci) = seq.find(*c).unwrap();
        let kind = seq.tracks[ti].kind;
        let row = kind_tracks(seq, kind).iter().position(|r| *r == ti).unwrap_or(0);
        board.push((kind, row, seq.tracks[ti].clips[ci].clone()));
    }
    // Markers under the copied clips can come along.
    let from = board.iter().map(|(_, _, c)| c.start).min().unwrap_or(0);
    let to = board.iter().map(|(_, _, c)| c.end()).max().unwrap_or(0);
    let markers: Vec<(Tick, Marker)> = if seq.options.markers_travel_with_clips {
        seq.markers.iter().filter(|m| m.at >= from && m.at < to).map(|m| (m.at - from, m.clone())).collect()
    } else {
        vec![]
    };
    s.clipboard = board;
    s.clipboard_markers = markers;
    Ok(json!({ "copied": all.len() }))
}

fn edit_cut(s: &mut Session, p: &Value) -> Result<Value> {
    edit_copy(s, p)?;
    clip_delete(s, p)
}

fn edit_paste(s: &mut Session, p: &Value) -> Result<Value> {
    if s.clipboard.is_empty() {
        bail!("There is nothing to paste. Copy a clip first.");
    }
    let at = time(s, p, "at").unwrap_or(s.playhead).max(0);
    let insert = match text(p, "mode") {
        Some("insert") => true,
        Some("overwrite") => false,
        _ => s.project.snap_together,
    };
    let board = s.clipboard.clone();
    let base = board.iter().map(|(_, _, c)| c.start).min().unwrap_or(0);
    let len = board.iter().map(|(_, _, c)| c.end()).max().unwrap_or(0) - base;
    let Project { seq, next_id, .. } = &mut s.project;
    let mut dest = vec![];
    for (kind, row, _) in &board {
        let rows = kind_tracks(seq, *kind);
        let Some(ti) = rows.get(*row).or(rows.last()).copied() else { bail!("There is no track of the right sort to paste onto.") };
        unlocked(seq, ti)?;
        dest.push(ti);
    }
    if insert {
        make_room(seq, next_id, &dest, at, len);
    }
    let mut links: HashMap<Id, Id> = HashMap::new();
    let mut made = vec![];
    for ((_, _, mut c), ti) in board.into_iter().zip(dest) {
        c.id = *next_id;
        *next_id += 1;
        if let Some(l) = c.link {
            let fresh = *links.entry(l).or_insert_with(|| {
                *next_id += 1;
                *next_id - 1
            });
            c.link = Some(fresh);
        }
        c.start = at + (c.start - base);
        seq.tracks[ti].clear(c.start, c.end(), next_id);
        made.push(c.id);
        seq.tracks[ti].insert(c);
    }
    let travelling = std::mem::take(&mut s.clipboard_markers);
    for (off, m) in &travelling {
        let mid = s.project.new_id();
        s.project.seq.markers.push(Marker { id: mid, at: at + off, ..m.clone() });
    }
    s.project.seq.markers.sort_by_key(|m| m.at);
    s.clipboard_markers = travelling;
    s.selection = made.clone();
    s.playhead = at + len;
    Ok(json!({ "clips": made }))
}

fn edit_select(s: &mut Session, p: &Value) -> Result<Value> {
    s.gap_sel = None;
    let list: Vec<Id> = need(ids(p, "clips"), "the clips to select")?.into_iter().filter(|c| s.project.seq.find(*c).is_some()).collect();
    if flag(p, "toggle").unwrap_or(false) {
        for c in list {
            match s.selection.iter().position(|x| *x == c) {
                Some(i) => {
                    s.selection.remove(i);
                }
                None => s.selection.push(c),
            }
        }
    } else if flag(p, "add").unwrap_or(false) {
        for c in list {
            if !s.selection.contains(&c) {
                s.selection.push(c);
            }
        }
    } else {
        s.selection = list;
    }
    Ok(json!({ "selection": s.selection }))
}

fn edit_select_all(s: &mut Session, _: &Value) -> Result<Value> {
    s.selection = s.project.seq.clips().map(|c| c.id).collect();
    Ok(json!({ "selection": s.selection }))
}

fn edit_deselect(s: &mut Session, _: &Value) -> Result<Value> {
    s.selection.clear();
    Ok(json!({}))
}

fn edit_select_forward(s: &mut Session, p: &Value) -> Result<Value> {
    let only = match id(p, "track") {
        Some(t) => Some(track_index(&s.project.seq, t)?),
        None => None,
    };
    let at = s.playhead;
    s.selection = s
        .project
        .seq
        .tracks
        .iter()
        .enumerate()
        .filter(|(i, _)| only.map_or(true, |o| o == *i))
        .flat_map(|(_, t)| t.clips.iter())
        .filter(|c| c.start >= at)
        .map(|c| c.id)
        .collect();
    Ok(json!({ "selection": s.selection }))
}

// ---------------------------------------------------------------------------------------------
// Tracks

fn track_add(s: &mut Session, p: &Value) -> Result<Value> {
    let kind = match text(p, "kind") {
        Some("video") => TrackKind::Video,
        Some("audio") => TrackKind::Audio,
        _ => bail!("Say whether it is a video track or a sound track."),
    };
    let n = kind_tracks(&s.project.seq, kind).len() + 1;
    let fallback = if kind == TrackKind::Video { format!("Video {n}") } else { format!("Sound {n}") };
    let tid = s.project.new_id();
    let track = new_track(tid, kind, text(p, "name").unwrap_or(&fallback));
    // New picture tracks go on top, new sound tracks at the bottom.
    match kind {
        TrackKind::Video => s.project.seq.tracks.insert(0, track),
        TrackKind::Audio => s.project.seq.tracks.push(track),
    }
    Ok(json!({ "track": tid }))
}

fn track_delete(s: &mut Session, p: &Value) -> Result<Value> {
    let ti = track_index(&s.project.seq, need(id(p, "track"), "a track")?)?;
    let tr = &s.project.seq.tracks[ti];
    if !tr.clips.is_empty() && !flag(p, "force").unwrap_or(false) {
        bail!("The track \"{}\" still has clips on it.", tr.name);
    }
    s.project.seq.tracks.remove(ti);
    Ok(json!({}))
}

fn track_set(s: &mut Session, p: &Value) -> Result<Value> {
    let ti = track_index(&s.project.seq, need(id(p, "track"), "a track")?)?;
    let tr = &mut s.project.seq.tracks[ti];
    if let Some(v) = text(p, "name") {
        tr.name = v.to_string();
    }
    if let Some(v) = flag(p, "locked") {
        tr.locked = v;
    }
    if let Some(v) = flag(p, "muted") {
        tr.muted = v;
    }
    if let Some(v) = flag(p, "solo") {
        tr.solo = v;
    }
    if let Some(v) = flag(p, "hidden") {
        tr.hidden = v;
    }
    Ok(json!({}))
}

fn track_move(s: &mut Session, p: &Value) -> Result<Value> {
    let tracks = &mut s.project.seq.tracks;
    let tid = need(id(p, "track"), "a track")?;
    let from = need(tracks.iter().position(|t| t.id == tid), "a track that exists")?;
    let by = need(whole(p, "by"), "how many rows to move")?;
    let to = (from as i64 + by).clamp(0, tracks.len() as i64 - 1) as usize;
    let tr = tracks.remove(from);
    tracks.insert(to, tr);
    Ok(json!({}))
}

// ---------------------------------------------------------------------------------------------
// Timeline

pub(crate) fn gaps(tr: &Track) -> Vec<(Tick, Tick)> {
    let mut out = vec![];
    let mut end = 0;
    for c in &tr.clips {
        if c.start > end {
            out.push((end, c.start));
        }
        end = end.max(c.end());
    }
    out
}

pub(crate) fn gap_track(s: &Session, p: &Value) -> Result<usize> {
    match id(p, "track") {
        Some(t) => track_index(&s.project.seq, t),
        None => main_track(&s.project.seq, TrackKind::Video),
    }
}

fn timeline_close_gap(s: &mut Session, p: &Value) -> Result<Value> {
    // With nothing said, the gap that was picked is the one to close.
    let picked = match (p.get("at"), p.get("track"), s.gap_sel) {
        (None, None, Some((t, a, _))) => Some((t, a)),
        _ => None,
    };
    let (at, ti) = match picked {
        Some((t, a)) => (a, track_index(&s.project.seq, t)?),
        None => (time(s, p, "at").unwrap_or(s.playhead), gap_track(s, p)?),
    };
    s.gap_sel = None;
    let seq = &mut s.project.seq;
    let Some((a, b)) = gaps(&seq.tracks[ti]).into_iter().find(|(a, b)| *a <= at && at < *b) else {
        bail!("There is no gap here to close.");
    };
    let stayed = seq.close(a, b);
    Ok(json!({ "closed": to_secs(b - a), "stayed": stayed }))
}

fn timeline_close_all_gaps(s: &mut Session, p: &Value) -> Result<Value> {
    let ti = gap_track(s, p)?;
    let seq = &mut s.project.seq;
    let list = gaps(&seq.tracks[ti]);
    if list.is_empty() {
        bail!("There are no gaps on \"{}\".", seq.tracks[ti].name);
    }
    let mut stayed = vec![];
    for (a, b) in list.iter().rev() {
        stayed.extend(seq.close(*a, *b));
    }
    stayed.sort();
    stayed.dedup();
    Ok(json!({ "closed": list.len(), "stayed": stayed }))
}

pub(crate) fn timeline_cut_out(s: &mut Session, p: &Value) -> Result<Value> {
    let a = time(s, p, "from").or(s.project.seq.mark_in);
    let b = time(s, p, "to").or(s.project.seq.mark_out);
    let (Some(a), Some(b)) = (a, b) else { bail!("Say which part to cut out, or set an In and Out point first.") };
    if b <= a {
        bail!("The end of the part has to come after its start.");
    }
    let ripple = ripple_choice(s, p);
    let only = ids(p, "tracks");
    let Project { seq, next_id, .. } = &mut s.project;
    for tr in seq.tracks.iter_mut().filter(|t| !t.locked) {
        if only.as_ref().map_or(true, |o| o.contains(&tr.id)) {
            tr.clear(a, b, next_id);
        }
    }
    let stayed = if ripple { seq.close(a, b) } else { vec![] };
    if ripple {
        seq.mark_in = None;
        seq.mark_out = None;
        s.playhead = a;
    }
    Ok(json!({ "removed": to_secs(b - a), "stayed": stayed }))
}

pub(crate) fn switch(current: bool, p: &Value) -> bool {
    flag(p, "on").unwrap_or(!current)
}

fn timeline_snapping(s: &mut Session, p: &Value) -> Result<Value> {
    s.snapping = switch(s.snapping, p);
    Ok(json!({ "on": s.snapping }))
}

fn timeline_snap_together(s: &mut Session, p: &Value) -> Result<Value> {
    s.project.snap_together = switch(s.project.snap_together, p);
    s.dirty = true;
    Ok(json!({ "on": s.project.snap_together }))
}

// ---------------------------------------------------------------------------------------------
// Playhead, In and Out, markers

pub(crate) fn go(s: &mut Session, t: Tick) -> Result<Value> {
    s.playhead = s.project.seq.fps.snap(t.max(0));
    Ok(json!({ "playhead": to_secs(s.playhead) }))
}

fn playhead_set(s: &mut Session, p: &Value) -> Result<Value> {
    let t = secs(need(num(p, "to"), "a time")?);
    go(s, t)
}

fn playhead_step(s: &mut Session, p: &Value) -> Result<Value> {
    let fps = s.project.seq.fps;
    let n = need(whole(p, "frames"), "a number of frames")?;
    go(s, fps.time_of(fps.frame_of(s.playhead) + n))
}

fn playhead_start(s: &mut Session, _: &Value) -> Result<Value> {
    go(s, 0)
}

fn playhead_end(s: &mut Session, _: &Value) -> Result<Value> {
    let t = s.project.seq.duration();
    go(s, t)
}

fn playhead_next_cut(s: &mut Session, _: &Value) -> Result<Value> {
    let t = s.project.seq.cuts().into_iter().find(|t| *t > s.playhead).unwrap_or(s.playhead);
    go(s, t)
}

fn playhead_prev_cut(s: &mut Session, _: &Value) -> Result<Value> {
    let t = s.project.seq.cuts().into_iter().rev().find(|t| *t < s.playhead).unwrap_or(0);
    go(s, t)
}

pub(crate) fn marker_times(s: &Session) -> Vec<Tick> {
    let mut v: Vec<Tick> = s.project.seq.markers.iter().filter(|m| !sequence::marker_hidden(s, m)).map(|m| m.at).collect();
    v.sort_unstable();
    v
}

fn playhead_next_marker(s: &mut Session, _: &Value) -> Result<Value> {
    match marker_times(s).into_iter().find(|t| *t > s.playhead) {
        Some(t) => go(s, t),
        None => bail!("There is no marker after the playhead."),
    }
}

fn playhead_prev_marker(s: &mut Session, _: &Value) -> Result<Value> {
    match marker_times(s).into_iter().rev().find(|t| *t < s.playhead) {
        Some(t) => go(s, t),
        None => bail!("There is no marker before the playhead."),
    }
}

fn mark_in(s: &mut Session, p: &Value) -> Result<Value> {
    let t = time(s, p, "at").unwrap_or(s.playhead);
    let seq = &mut s.project.seq;
    seq.mark_in = Some(t);
    if seq.mark_out.map_or(false, |o| o <= t) {
        seq.mark_out = None;
    }
    s.dirty = true;
    Ok(json!({}))
}

fn mark_out(s: &mut Session, p: &Value) -> Result<Value> {
    let t = time(s, p, "at").unwrap_or(s.playhead);
    let seq = &mut s.project.seq;
    seq.mark_out = Some(t);
    if seq.mark_in.map_or(false, |i| i >= t) {
        seq.mark_in = None;
    }
    s.dirty = true;
    Ok(json!({}))
}

fn mark_clip(s: &mut Session, _: &Value) -> Result<Value> {
    let at = s.playhead;
    let seq = &mut s.project.seq;
    let mut list: Vec<&Clip> = s.selection.iter().filter_map(|c| seq.clip(*c)).collect();
    if list.is_empty() {
        list = seq.clips().filter(|c| c.start <= at && at < c.end()).collect();
    }
    let (Some(a), Some(b)) = (list.iter().map(|c| c.start).min(), list.iter().map(|c| c.end()).max()) else {
        bail!("Select a clip, or put the playhead on one.");
    };
    seq.mark_in = Some(a);
    seq.mark_out = Some(b);
    s.dirty = true;
    Ok(json!({}))
}

fn mark_clear(s: &mut Session, _: &Value) -> Result<Value> {
    s.project.seq.mark_in = None;
    s.project.seq.mark_out = None;
    s.dirty = true;
    Ok(json!({}))
}

fn marker_add(s: &mut Session, p: &Value) -> Result<Value> {
    let at = time(s, p, "at").unwrap_or(s.playhead).max(0);
    let mid = s.project.new_id();
    let markers = &mut s.project.seq.markers;
    markers.push(Marker {
        id: mid,
        at,
        name: text(p, "name").unwrap_or("").to_string(),
        color: text(p, "color").unwrap_or("#FFC83D").to_string(),
        dur: 0,
        kind: "comment".into(),
    });
    markers.sort_by_key(|m| m.at);
    Ok(json!({ "marker": mid }))
}

fn marker_edit(s: &mut Session, p: &Value) -> Result<Value> {
    let mid = need(id(p, "marker"), "a marker")?;
    let at = time(s, p, "at");
    let markers = &mut s.project.seq.markers;
    let Some(m) = markers.iter_mut().find(|m| m.id == mid) else { bail!("That marker is no longer there.") };
    if let Some(v) = text(p, "name") {
        m.name = v.to_string();
    }
    if let Some(v) = text(p, "color") {
        m.color = v.to_string();
    }
    if let Some(v) = at {
        m.at = v.max(0);
    }
    markers.sort_by_key(|m| m.at);
    Ok(json!({}))
}

fn marker_delete(s: &mut Session, p: &Value) -> Result<Value> {
    let at = s.playhead;
    let markers = &mut s.project.seq.markers;
    if flag(p, "all").unwrap_or(false) {
        markers.clear();
        return Ok(json!({}));
    }
    let pos = match id(p, "marker") {
        Some(mid) => markers.iter().position(|m| m.id == mid),
        None => markers.iter().position(|m| m.at == at),
    };
    let Some(pos) = pos else { bail!("There is no marker here to delete.") };
    markers.remove(pos);
    Ok(json!({}))
}

fn command_list(_: &mut Session, _: &Value) -> Result<Value> {
    Ok(list())
}
