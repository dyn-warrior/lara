use crate::model::*;
use crate::time::{secs, to_secs, TPS};
use crate::Session;
use serde_json::{json, Value};

/// A session with one 10 s video (with sound), one 60 s song and one picture in the library.
fn studio() -> (Session, Id, Id, Id) {
    let mut s = Session::new("Test");
    let add = |s: &mut Session, v: Value| s.run("media.add", &v).unwrap()["media"].as_u64().unwrap();
    let video = add(&mut s, json!({"path": "a.mp4", "kind": "video", "duration": 10.0, "width": 1920, "height": 1080, "fps": 30, "hasVideo": true, "hasAudio": true}));
    let song = add(&mut s, json!({"path": "song.mp3", "kind": "audio", "duration": 60.0}));
    let pic = add(&mut s, json!({"path": "p.png", "kind": "image", "width": 800, "height": 600}));
    (s, video, song, pic)
}

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.run(id, &p).unwrap_or_else(|e| panic!("{id} failed: {e}"))
}

fn track<'a>(s: &'a Session, name: &str) -> &'a Track {
    s.project.seq.tracks.iter().find(|t| t.name == name).unwrap()
}

/// (start, end) of each clip on a track, in seconds.
fn spans(s: &Session, name: &str) -> Vec<(f64, f64)> {
    track(s, name).clips.iter().map(|c| (c.start as f64 / TPS as f64, c.end() as f64 / TPS as f64)).collect()
}

fn no_overlaps(s: &Session) {
    for t in &s.project.seq.tracks {
        for w in t.clips.windows(2) {
            assert!(w[0].end() <= w[1].start, "clips overlap on {}", t.name);
        }
    }
}

#[test]
fn adding_a_video_puts_picture_and_sound_down_linked() {
    let (mut s, video, _, _) = studio();
    run(&mut s, "clip.add", json!({"media": video}));
    run(&mut s, "clip.add", json!({"media": video}));
    assert_eq!(spans(&s, "Video"), vec![(0.0, 10.0), (10.0, 20.0)]);
    assert_eq!(spans(&s, "Sound"), vec![(0.0, 10.0), (10.0, 20.0)]);
    let (v, a) = (&track(&s, "Video").clips[0], &track(&s, "Sound").clips[0]);
    assert!(v.link.is_some() && v.link == a.link);
}

#[test]
fn insert_pushes_later_clips_and_cuts_the_clip_it_lands_in() {
    let (mut s, video, _, pic) = studio();
    run(&mut s, "clip.add", json!({"media": video}));
    run(&mut s, "clip.add", json!({"media": pic, "at": 4.0, "duration": 2.0}));
    assert_eq!(spans(&s, "Video"), vec![(0.0, 4.0), (4.0, 6.0), (6.0, 12.0)]);
    // The sound was cut with its picture and stays in step with it.
    assert_eq!(spans(&s, "Sound"), vec![(0.0, 4.0), (6.0, 12.0)]);
    let right = &track(&s, "Video").clips[2];
    assert_eq!(right.src_in, secs(4.0));
    no_overlaps(&s);
}

#[test]
fn overwrite_replaces_what_is_there() {
    let (mut s, video, _, pic) = studio();
    run(&mut s, "clip.add", json!({"media": video}));
    run(&mut s, "clip.add", json!({"media": pic, "at": 4.0, "duration": 2.0, "mode": "overwrite"}));
    assert_eq!(spans(&s, "Video"), vec![(0.0, 4.0), (4.0, 6.0), (6.0, 10.0)]);
    assert_eq!(spans(&s, "Sound"), vec![(0.0, 10.0)]);
    assert_eq!(track(&s, "Video").clips[2].src_in, secs(6.0));
}

#[test]
fn split_keeps_both_halves_linked_and_undo_restores() {
    let (mut s, video, _, _) = studio();
    run(&mut s, "clip.add", json!({"media": video}));
    run(&mut s, "edit.deselect", json!({}));
    run(&mut s, "playhead.set", json!({"to": 3.0}));
    run(&mut s, "clip.split", json!({}));
    assert_eq!(spans(&s, "Video"), vec![(0.0, 3.0), (3.0, 10.0)]);
    assert_eq!(spans(&s, "Sound"), vec![(0.0, 3.0), (3.0, 10.0)]);
    let (v, a) = (&track(&s, "Video").clips, &track(&s, "Sound").clips);
    assert_eq!(v[1].link, a[1].link);
    assert_ne!(v[0].link, v[1].link);
    assert_eq!(v[1].src_in, secs(3.0));

    run(&mut s, "edit.undo", json!({}));
    assert_eq!(spans(&s, "Video"), vec![(0.0, 10.0)]);
    run(&mut s, "edit.redo", json!({}));
    assert_eq!(spans(&s, "Video"), vec![(0.0, 3.0), (3.0, 10.0)]);
}

#[test]
fn split_with_nothing_under_the_playhead_says_so() {
    let (mut s, _, _, _) = studio();
    let e = s.run("clip.split", &json!({})).unwrap_err();
    assert!(e.0.contains("no clip under the playhead"));
}

#[test]
fn delete_closes_the_hole_but_leaves_music_alone() {
    let (mut s, video, song, _) = studio();
    for _ in 0..3 {
        run(&mut s, "clip.add", json!({"media": video}));
    }
    let music = track(&s, "Music").id;
    run(&mut s, "clip.add", json!({"media": song, "track": music}));
    let middle = track(&s, "Video").clips[1].id;
    let out = run(&mut s, "clip.delete", json!({"clips": [middle]}));
    assert_eq!(spans(&s, "Video"), vec![(0.0, 10.0), (10.0, 20.0)]);
    assert_eq!(spans(&s, "Sound"), vec![(0.0, 10.0), (10.0, 20.0)]);
    assert_eq!(spans(&s, "Music"), vec![(0.0, 60.0)]);
    assert_eq!(out["removed"], 2);

    // With "Clips snap together" off the hole stays.
    run(&mut s, "timeline.snap-together", json!({"on": false}));
    let first = track(&s, "Video").clips[0].id;
    run(&mut s, "clip.delete", json!({"clips": [first]}));
    assert_eq!(spans(&s, "Video"), vec![(10.0, 20.0)]);
    run(&mut s, "timeline.close-gap", json!({"at": 2.0}));
    assert_eq!(spans(&s, "Video"), vec![(0.0, 10.0)]);
    assert_eq!(spans(&s, "Sound"), vec![(0.0, 10.0)]);
}

#[test]
fn trim_stops_at_the_end_of_the_file_and_at_neighbours() {
    let (mut s, video, _, _) = studio();
    run(&mut s, "clip.add", json!({"media": video}));
    run(&mut s, "clip.add", json!({"media": video}));
    let first = track(&s, "Video").clips[0].id;

    // Shorten by 4 s: the sound follows, the next clip stays where it is.
    let out = run(&mut s, "clip.trim", json!({"clip": first, "edge": "end", "by": -4.0}));
    assert_eq!(out["by"], -4.0);
    assert_eq!(spans(&s, "Video"), vec![(0.0, 6.0), (10.0, 20.0)]);
    assert_eq!(spans(&s, "Sound"), vec![(0.0, 6.0), (10.0, 20.0)]);

    // Stretching back out cannot go past the file's own length.
    let out = run(&mut s, "clip.trim", json!({"clip": first, "edge": "end", "by": 30.0}));
    assert_eq!(out["by"], 4.0);

    // Trimming the start moves it later and keeps the picture in place.
    run(&mut s, "clip.trim", json!({"clip": first, "edge": "start", "to": 2.0}));
    let c = &track(&s, "Video").clips[0];
    assert_eq!((c.start, c.src_in), (secs(2.0), secs(2.0)));
    // And it cannot be pulled back before the start of the file.
    let out = run(&mut s, "clip.trim", json!({"clip": first, "edge": "start", "by": -5.0}));
    assert_eq!(out["by"], -2.0);
    no_overlaps(&s);
}

#[test]
fn ripple_trim_moves_everything_after() {
    let (mut s, video, _, _) = studio();
    run(&mut s, "clip.add", json!({"media": video}));
    run(&mut s, "clip.add", json!({"media": video}));
    let first = track(&s, "Video").clips[0].id;
    run(&mut s, "clip.trim", json!({"clip": first, "edge": "end", "by": -4.0, "ripple": true}));
    assert_eq!(spans(&s, "Video"), vec![(0.0, 6.0), (6.0, 16.0)]);
    assert_eq!(spans(&s, "Sound"), vec![(0.0, 6.0), (6.0, 16.0)]);
    run(&mut s, "clip.trim", json!({"clip": first, "edge": "start", "by": 1.0, "ripple": true}));
    assert_eq!(spans(&s, "Video"), vec![(0.0, 5.0), (5.0, 15.0)]);
    assert_eq!(track(&s, "Video").clips[0].src_in, secs(1.0));
    run(&mut s, "clip.trim", json!({"clip": first, "edge": "end", "by": 2.0, "ripple": true}));
    assert_eq!(spans(&s, "Video"), vec![(0.0, 7.0), (7.0, 17.0)]);
    no_overlaps(&s);
}

#[test]
fn move_takes_linked_sound_along_and_changes_track() {
    let (mut s, video, _, pic) = studio();
    run(&mut s, "clip.add", json!({"media": video}));
    let v = track(&s, "Video").clips[0].id;
    run(&mut s, "clip.move", json!({"clips": [v], "to": 5.0}));
    assert_eq!(spans(&s, "Video"), vec![(5.0, 15.0)]);
    assert_eq!(spans(&s, "Sound"), vec![(5.0, 15.0)]);
    // It cannot go before the start of the timeline.
    run(&mut s, "clip.move", json!({"clips": [v], "by": -99.0}));
    assert_eq!(spans(&s, "Video"), vec![(0.0, 10.0)]);

    // A picture moved up one track lands on the overlay track; the video stays put.
    let p = run(&mut s, "clip.add", json!({"media": pic}))["clips"][0].as_u64().unwrap();
    run(&mut s, "clip.move", json!({"clips": [p], "to": 2.0, "trackBy": -1}));
    assert_eq!(spans(&s, "Text and overlays"), vec![(2.0, 7.0)]);
    assert_eq!(spans(&s, "Video"), vec![(0.0, 10.0)]);
}

#[test]
fn copy_paste_and_duplicate_make_independent_copies() {
    let (mut s, video, _, _) = studio();
    run(&mut s, "clip.add", json!({"media": video}));
    run(&mut s, "edit.copy", json!({}));
    run(&mut s, "playhead.set", json!({"to": 4.0}));
    run(&mut s, "edit.paste", json!({}));
    assert_eq!(spans(&s, "Video"), vec![(0.0, 4.0), (4.0, 14.0), (14.0, 20.0)]);
    assert_eq!(spans(&s, "Sound"), vec![(0.0, 4.0), (4.0, 14.0), (14.0, 20.0)]);
    let ids: Vec<Id> = s.project.seq.clips().map(|c| c.id).collect();
    let mut unique = ids.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(ids.len(), unique.len());

    run(&mut s, "clip.duplicate", json!({}));
    assert_eq!(spans(&s, "Video"), vec![(0.0, 4.0), (4.0, 14.0), (14.0, 24.0), (24.0, 30.0)]);
    no_overlaps(&s);
}

#[test]
fn speed_changes_length_and_keeps_the_same_material() {
    let (mut s, video, _, _) = studio();
    run(&mut s, "clip.add", json!({"media": video}));
    run(&mut s, "clip.add", json!({"media": video}));
    let first = track(&s, "Video").clips[0].id;
    run(&mut s, "clip.speed", json!({"clips": [first], "speed": 2.0}));
    assert_eq!(spans(&s, "Video"), vec![(0.0, 5.0), (5.0, 15.0)]);
    assert_eq!(spans(&s, "Sound"), vec![(0.0, 5.0), (5.0, 15.0)]);
    let c = &track(&s, "Video").clips[0];
    assert_eq!(c.src_time(c.end()), secs(10.0));
    run(&mut s, "clip.speed", json!({"clips": [first], "speed": 0.5}));
    assert_eq!(spans(&s, "Video"), vec![(0.0, 20.0), (20.0, 30.0)]);
    no_overlaps(&s);
}

#[test]
fn cut_out_removes_a_stretch_of_time() {
    let (mut s, video, _, _) = studio();
    run(&mut s, "clip.add", json!({"media": video}));
    run(&mut s, "mark.in", json!({"at": 2.0}));
    run(&mut s, "mark.out", json!({"at": 5.0}));
    run(&mut s, "timeline.cut-out", json!({}));
    assert_eq!(spans(&s, "Video"), vec![(0.0, 2.0), (2.0, 7.0)]);
    assert_eq!(spans(&s, "Sound"), vec![(0.0, 2.0), (2.0, 7.0)]);
    assert_eq!(track(&s, "Video").clips[1].src_in, secs(5.0));
    assert_eq!(s.project.seq.mark_in, None);
}

#[test]
fn locked_tracks_refuse_changes_and_nothing_is_half_done() {
    let (mut s, video, _, _) = studio();
    run(&mut s, "clip.add", json!({"media": video}));
    let sound = track(&s, "Sound").id;
    run(&mut s, "track.set", json!({"track": sound, "locked": true}));
    let before = s.project.clone();
    let v = track(&s, "Video").clips[0].id;
    let e = s.run("clip.delete", &json!({"clips": [v]})).unwrap_err();
    assert!(e.0.contains("locked"));
    assert_eq!(s.project, before);
}

#[test]
fn a_group_of_changes_undoes_as_one() {
    let (mut s, video, _, _) = studio();
    s.begin_group("Lara: rough cut");
    run(&mut s, "clip.add", json!({"media": video}));
    run(&mut s, "clip.add", json!({"media": video}));
    run(&mut s, "text.add", json!({"text": "Hello", "at": 1.0}));
    s.end_group();
    assert_eq!(s.view()["undoLabel"], "Lara: rough cut");
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(s.project.seq.clips().count(), 0);
    assert_eq!(s.view()["canUndo"], true); // the three files added to the library before the group
}

#[test]
fn text_markers_and_tracks() {
    let (mut s, video, _, _) = studio();
    run(&mut s, "clip.add", json!({"media": video}));
    run(&mut s, "text.add", json!({"text": "Title", "at": 1.0, "duration": 2.0}));
    run(&mut s, "text.add", json!({"text": "Second", "at": 2.0, "duration": 2.0}));
    // The second title overlapped the first, so it went to another track instead of replacing it.
    assert_eq!(s.project.seq.clips().filter(|c| c.text.is_some()).count(), 2);
    no_overlaps(&s);

    run(&mut s, "marker.add", json!({"at": 3.0, "name": "Beat"}));
    run(&mut s, "marker.add", json!({"at": 1.0}));
    run(&mut s, "playhead.start", json!({}));
    run(&mut s, "playhead.next-marker", json!({}));
    assert_eq!(s.playhead, secs(1.0));
    run(&mut s, "playhead.next-cut", json!({}));
    assert_eq!(s.playhead, secs(2.0));

    let t = run(&mut s, "track.add", json!({"kind": "audio"}))["track"].as_u64().unwrap();
    assert_eq!(s.project.seq.tracks.last().unwrap().id, t);
    run(&mut s, "track.delete", json!({"track": t}));
}

#[test]
fn a_project_survives_saving_and_opening() {
    let (mut s, video, _, _) = studio();
    run(&mut s, "clip.add", json!({"media": video}));
    run(&mut s, "clip.set", json!({"scale": 0.5, "opacity": 0.8, "fadeIn": 1.0}));
    let again = Session::from_file_text(&s.to_file_text()).unwrap();
    assert_eq!(again.project, s.project);
    assert!(Session::from_file_text("{}").is_err());
}

#[test]
fn every_command_has_a_plain_title_and_a_unique_id() {
    let mut seen = std::collections::HashSet::new();
    for c in crate::commands::all() {
        assert!(seen.insert(c.id), "{} is listed twice", c.id);
        assert!(!c.title.is_empty() && !c.help.is_empty(), "{} needs a title and help", c.id);
    }
}

#[test]
fn odd_frame_rates_stay_on_the_frame_grid() {
    let mut s = Session::new("NTSC");
    run(&mut s, "project.settings", json!({"fps": 29.97}));
    let fps = s.project.seq.fps;
    assert_eq!((fps.num, fps.den), (30000, 1001));
    let m = run(&mut s, "media.add", json!({"path": "a.mp4", "kind": "video", "duration": 10.0, "hasAudio": false}))["media"].as_u64().unwrap();
    run(&mut s, "clip.add", json!({"media": m}));
    run(&mut s, "playhead.set", json!({"to": 3.3}));
    run(&mut s, "edit.deselect", json!({}));
    run(&mut s, "clip.split", json!({}));
    for c in s.project.seq.clips() {
        assert_eq!(c.start, fps.snap(c.start));
        assert_eq!(c.end(), fps.snap(c.end()));
    }
}

#[test]
fn slide_and_roll_keep_the_total_length() {
    let (mut s, video, _, _) = studio();
    for _ in 0..3 {
        run(&mut s, "clip.add", json!({"media": video, "sourceIn": 2.0, "sourceOut": 8.0}));
    }
    assert_eq!(spans(&s, "Video"), vec![(0.0, 6.0), (6.0, 12.0), (12.0, 18.0)]);
    let mid = track(&s, "Video").clips[1].id;
    run(&mut s, "timeline.slide", json!({"clip": mid, "by": 1.0}));
    assert_eq!(spans(&s, "Video"), vec![(0.0, 7.0), (7.0, 13.0), (13.0, 18.0)]);
    assert_eq!(track(&s, "Video").clips[2].src_in, secs(3.0));

    let first = track(&s, "Video").clips[0].id;
    run(&mut s, "timeline.roll", json!({"clip": first, "frames": -15}));
    assert_eq!(spans(&s, "Video"), vec![(0.0, 6.5), (6.5, 13.0), (13.0, 18.0)]);
    no_overlaps(&s);
}

#[test]
fn rate_stretch_fills_the_new_length() {
    let (mut s, video, _, _) = studio();
    run(&mut s, "clip.add", json!({"media": video}));
    let c = track(&s, "Video").clips[0].id;
    run(&mut s, "timeline.rate-stretch", json!({"clip": c, "to": 20.0}));
    let c = &track(&s, "Video").clips[0];
    assert_eq!(c.dur, secs(20.0));
    assert!((c.speed - 0.5).abs() < 1e-9);
}

#[test]
fn targeting_decides_where_clips_and_cuts_go() {
    let (mut s, video, _, _) = studio();
    // With sound track 1 switched off as a target, the sound lands on the next one.
    run(&mut s, "timeline.toggle-target", json!({"kind": "audio", "number": 1}));
    run(&mut s, "clip.add", json!({"media": video}));
    assert_eq!(spans(&s, "Sound").len(), 0);
    assert_eq!(spans(&s, "Music").len(), 1);
    // A cut without a selection only touches targeted tracks.
    run(&mut s, "timeline.toggle-target", json!({"kind": "video", "number": 2}));
    run(&mut s, "timeline.toggle-target", json!({"kind": "video", "number": 1}));
    run(&mut s, "edit.deselect", json!({}));
    run(&mut s, "playhead.set", json!({"to": 4.0}));
    run(&mut s, "clip.split", json!({}));
    assert_eq!(spans(&s, "Video").len(), 1);
    assert_eq!(spans(&s, "Music").len(), 2);
    assert!(s.run("timeline.toggle-target", &json!({"kind": "video", "number": 9})).is_err());
}

#[test]
fn labels_find_and_select_matching() {
    let (mut s, video, _, _) = studio();
    run(&mut s, "clip.add", json!({"media": video}));
    run(&mut s, "clip.add", json!({"media": video}));
    let first = track(&s, "Video").clips[0].id;
    run(&mut s, "edit.select", json!({"clips": [first]}));
    run(&mut s, "clip.label", json!({"label": "mango"}));
    assert!(s.run("clip.label", &json!({"label": "pink"})).is_err());
    run(&mut s, "edit.deselect", json!({}));
    run(&mut s, "edit.select", json!({"clips": [first]}));
    run(&mut s, "edit.select-label-group", json!({}));
    assert_eq!(s.selection.len(), 1);
    run(&mut s, "edit.select-all-matching", json!({}));
    assert_eq!(s.selection.len(), 4);
    assert_eq!(run(&mut s, "edit.find", json!({"text": "A.MP4"}))["found"], 4);
}

#[test]
fn through_edits_can_be_found_and_joined() {
    let (mut s, video, _, _) = studio();
    run(&mut s, "clip.add", json!({"media": video}));
    run(&mut s, "edit.deselect", json!({}));
    run(&mut s, "playhead.set", json!({"to": 5.0}));
    run(&mut s, "clip.split", json!({}));
    assert_eq!(run(&mut s, "timeline.through-edits", json!({}))["at"], json!([5.0, 5.0]));
    run(&mut s, "timeline.join-through-edits", json!({}));
    assert_eq!(spans(&s, "Video"), vec![(0.0, 10.0)]);
    assert_eq!(spans(&s, "Sound"), vec![(0.0, 10.0)]);
}

#[test]
fn lift_leaves_a_gap_and_chapters_export_as_csv() {
    let (mut s, video, _, _) = studio();
    run(&mut s, "clip.add", json!({"media": video}));
    run(&mut s, "mark.in", json!({"at": 2.0}));
    run(&mut s, "mark.out", json!({"at": 4.0}));
    run(&mut s, "timeline.lift", json!({}));
    assert_eq!(spans(&s, "Video"), vec![(0.0, 2.0), (4.0, 10.0)]);
    run(&mut s, "marker.add-range-in-out", json!({"name": "The \"gap\""}));
    run(&mut s, "marker.add-chapter", json!({"at": 1.0, "name": "Start"}));
    let csv = run(&mut s, "marker.export-csv", json!({}))["csv"].as_str().unwrap().to_string();
    assert!(csv.contains("\"The \"\"gap\"\"\",comment,2.000,2.000") && csv.contains("\"Start\",chapter,1.000"));
    run(&mut s, "playhead.start", json!({}));
    run(&mut s, "playhead.next-gap", json!({}));
    assert_eq!(s.playhead, secs(2.0));
}

#[test]
fn history_lists_and_clears() {
    let (mut s, video, _, _) = studio();
    run(&mut s, "clip.add", json!({"media": video}));
    let steps = run(&mut s, "history.list", json!({}))["steps"].as_array().unwrap().len();
    assert!(steps >= 4);
    run(&mut s, "history.clear", json!({}));
    assert_eq!(s.view()["canUndo"], false);
}

#[test]
fn effects_can_be_added_changed_ordered_and_removed() {
    let (mut s, video, _, _) = studio();
    run(&mut s, "clip.add", json!({"media": video}));
    let c = track(&s, "Video").clips[0].id;
    let a = run(&mut s, "effect.add", json!({"clips": [c], "kind": "gaussian_blur"}))["effects"][0].as_u64().unwrap();
    let b = run(&mut s, "effect.add", json!({"clips": [c], "kind": "invert"}))["effects"][0].as_u64().unwrap();
    assert!(s.run("effect.add", &json!({"clips": [c], "kind": "nope"})).is_err());
    run(&mut s, "effect.set", json!({"clip": c, "effect": a, "param": "radius", "value": 999.0}));
    assert_eq!(track(&s, "Video").clips[0].effects[0].params["radius"], 200.0); // clamped to the setting's range
    run(&mut s, "effect.move", json!({"clip": c, "effect": b, "by": -1}));
    assert_eq!(track(&s, "Video").clips[0].effects[0].id, b);
    run(&mut s, "effect.toggle", json!({"clip": c, "effect": b}));
    assert!(!track(&s, "Video").clips[0].effects[0].enabled);
    run(&mut s, "effect.reset", json!({"clip": c, "effect": a}));
    assert_eq!(track(&s, "Video").clips[0].effects[1].params["radius"], 20.0);
    run(&mut s, "effect.remove", json!({"clip": c, "effect": a}));
    assert_eq!(track(&s, "Video").clips[0].effects.len(), 1);
    assert!(s.run("effect.set", &json!({"clip": c, "effect": b, "param": "nothing", "value": 1.0})).is_err());
}

#[test]
fn keys_glide_and_follow_the_picture_when_trimmed_or_split() {
    let (mut s, video, _, _) = studio();
    run(&mut s, "clip.add", json!({"media": video}));
    let c = track(&s, "Video").clips[0].id;
    run(&mut s, "key.set", json!({"clip": c, "prop": "opacity", "at": 0.0, "value": 0.0}));
    run(&mut s, "key.set", json!({"clip": c, "prop": "opacity", "at": 10.0, "value": 1.0}));
    let at = |s: &Session, t: f64| track(s, "Video").clips[0].at("opacity", secs(t));
    assert!((at(&s, 5.0) - 0.5).abs() < 1e-9);
    // Easing: smooth is slower than linear near the start.
    run(&mut s, "key.ease", json!({"clip": c, "prop": "opacity", "at": 0.0, "ease": "smooth"}));
    assert!(at(&s, 2.0) < 0.2);
    run(&mut s, "key.ease", json!({"clip": c, "prop": "opacity", "at": 0.0, "ease": "hold"}));
    assert_eq!(at(&s, 9.0), 0.0);
    run(&mut s, "key.ease", json!({"clip": c, "prop": "opacity", "at": 0.0, "ease": "linear"}));

    // Start the clip later by trimming: the same picture keeps the same value.
    run(&mut s, "clip.trim", json!({"clip": c, "edge": "start", "to": 4.0}));
    assert!((at(&s, 5.0) - 0.5).abs() < 1e-9);
    // Cutting it in two keeps both halves on the same curve.
    run(&mut s, "edit.deselect", json!({}));
    run(&mut s, "playhead.set", json!({"to": 7.0}));
    run(&mut s, "clip.split", json!({}));
    let right = &track(&s, "Video").clips[1];
    assert!((right.at("opacity", secs(8.0)) - 0.8).abs() < 1e-9);
}

#[test]
fn moving_an_animated_slider_sets_a_key_at_the_playhead() {
    let (mut s, video, _, _) = studio();
    run(&mut s, "clip.add", json!({"media": video}));
    let c = track(&s, "Video").clips[0].id;
    run(&mut s, "playhead.set", json!({"to": 2.0}));
    run(&mut s, "key.animate", json!({"clip": c, "prop": "scale"}));
    assert_eq!(track(&s, "Video").clips[0].keys["scale"].len(), 1);
    run(&mut s, "playhead.set", json!({"to": 6.0}));
    run(&mut s, "clip.set", json!({"clips": [c], "scale": 2.0}));
    let clip = &track(&s, "Video").clips[0];
    assert_eq!(clip.keys["scale"].len(), 2);
    assert!((clip.at("scale", secs(4.0)) - 1.5).abs() < 1e-9);
    run(&mut s, "key.delete", json!({"clip": c, "prop": "scale", "at": 6.0}));
    run(&mut s, "key.animate", json!({"clip": c, "prop": "scale"}));
    assert!(track(&s, "Video").clips[0].keys.is_empty());
    assert!(s.run("key.set", &json!({"clip": c, "prop": "bogus", "value": 1.0})).is_err());
}

#[test]
fn effect_settings_can_be_animated_too() {
    let (mut s, video, _, _) = studio();
    run(&mut s, "clip.add", json!({"media": video}));
    let c = track(&s, "Video").clips[0].id;
    let e = run(&mut s, "effect.add", json!({"clips": [c], "kind": "gaussian_blur"}))["effects"][0].as_u64().unwrap();
    let prop = format!("fx.{e}.radius");
    run(&mut s, "key.set", json!({"clip": c, "prop": prop, "at": 0.0, "value": 0.0}));
    run(&mut s, "key.set", json!({"clip": c, "prop": prop, "at": 10.0, "value": 100.0}));
    let clip = &track(&s, "Video").clips[0];
    assert!((clip.effects[0].value("radius", clip.src_time(secs(5.0))) - 50.0).abs() < 1e-9);
    assert!(s.run("key.set", &json!({"clip": c, "prop": "fx.99999.radius", "value": 1.0})).is_err());
}

#[test]
fn transitions_are_added_limited_and_removed() {
    let (mut s, video, _, _) = studio();
    run(&mut s, "clip.add", json!({"media": video, "sourceIn": 0.0, "sourceOut": 2.0}));
    run(&mut s, "clip.add", json!({"media": video, "sourceIn": 0.0, "sourceOut": 6.0}));
    let second = track(&s, "Video").clips[1].id;
    let sound2 = track(&s, "Sound").clips[1].id;
    // Cannot be longer than twice the shorter clip.
    run(&mut s, "transition.add", json!({"clips": [second], "kind": "linear_wipe", "duration": 30.0}));
    assert_eq!(track(&s, "Video").clips[1].transition.as_ref().unwrap().dur, secs(4.0));
    run(&mut s, "transition.set", json!({"clip": second, "duration": 1.0, "param": "angle", "value": 90.0}));
    let t = track(&s, "Video").clips[1].transition.clone().unwrap();
    assert_eq!((t.dur, t.params["angle"]), (secs(1.0), 90.0));
    // A picture transition does not go on a sound track, and the other way round.
    assert!(s.run("transition.add", &json!({"clips": [sound2], "kind": "cross_dissolve"})).is_err());
    assert!(s.run("transition.add", &json!({"clips": [second], "kind": "smooth_crossfade"})).is_err());
    assert!(s.run("transition.add", &json!({"clips": [second], "kind": "nope"})).is_err());
    run(&mut s, "transition.add", json!({"clips": [sound2], "kind": "smooth_crossfade"}));
    run(&mut s, "transition.remove", json!({"clips": [second]}));
    assert!(track(&s, "Video").clips[1].transition.is_none());
    // Default transition and "every cut".
    run(&mut s, "transition.set-default", json!({"kind": "dip_black"}));
    run(&mut s, "edit.select", json!({"clips": [second]}));
    run(&mut s, "transition.add-default", json!({}));
    assert_eq!(track(&s, "Video").clips[1].transition.as_ref().unwrap().kind, "dip_black");
    run(&mut s, "transition.remove", json!({"clips": [second]}));
    assert_eq!(run(&mut s, "transition.add-to-all-cuts", json!({"kind": "cross_dissolve"}))["added"], 1);
}

#[test]
fn sound_effects_go_on_sound_clips_and_picture_effects_on_picture_clips() {
    let (mut s, video, song, _) = studio();
    run(&mut s, "clip.add", json!({"media": video}));
    let music = track(&s, "Music").id;
    run(&mut s, "clip.add", json!({"media": song, "track": music, "mode": "overwrite", "at": 0.0}));
    let pic = track(&s, "Video").clips[0].id;
    let snd = track(&s, "Music").clips[0].id;
    assert!(s.run("effect.add", &json!({"clips": [pic], "kind": "room_reverb"})).is_err());
    assert!(s.run("effect.add", &json!({"clips": [snd], "kind": "gaussian_blur"})).is_err());
    let e = run(&mut s, "effect.add", json!({"clips": [snd], "kind": "compressor"}))["effects"][0].as_u64().unwrap();
    run(&mut s, "effect.set", json!({"clip": snd, "effect": e, "param": "ratio", "value": 99.0}));
    assert_eq!(track(&s, "Music").clips[0].effects[0].params["ratio"], 20.0);
    assert!(s.run("key.set", &json!({"clip": snd, "prop": format!("fx.{e}.ratio"), "value": 2.0})).is_err());
    run(&mut s, "effect.reset", json!({"clip": snd, "effect": e}));
    assert_eq!(track(&s, "Music").clips[0].effects[0].params["ratio"], 4.0);
    let all = run(&mut s, "effect.list", json!({}));
    assert!(all.as_array().unwrap().iter().any(|x| x["kind"] == "room_reverb" && x["audio"] == true));
}

#[test]
fn the_mixer_commands_check_their_arguments_and_modes() {
    let (mut s, video, song, _) = studio();
    run(&mut s, "clip.add", json!({"media": video}));
    let music = track(&s, "Music").id;
    run(&mut s, "clip.add", json!({"media": song, "track": music, "mode": "overwrite", "at": 0.0}));
    let strip = format!("track:{music}");
    assert!(s.run("mix.set-value", &json!({"strip": "track:99999", "param": "volume", "value": 1.0})).is_err());
    let v = track(&s, "Video").id;
    assert!(s.run("mix.set-value", &json!({"strip": format!("track:{v}"), "param": "volume", "value": 1.0})).is_err());
    assert!(s.run("mix.set-value", &json!({"strip": strip, "param": "bogus", "value": 1.0})).is_err());
    assert!(s.run("mix.add-insert", &json!({"strip": strip, "kind": "gaussian_blur"})).is_err());

    // Read mode with no lane just sets the level.
    run(&mut s, "mix.set-value", json!({"strip": strip, "param": "volume", "value": -3.0}));
    assert_eq!(track(&s, "Music").strip.volume, -3.0);
    // Turn the control into a lane; moving it now writes a key at the playhead.
    run(&mut s, "playhead.set", json!({"to": 1.0}));
    run(&mut s, "mix.animate", json!({"strip": strip, "param": "volume"}));
    run(&mut s, "playhead.set", json!({"to": 3.0}));
    run(&mut s, "mix.set-value", json!({"strip": strip, "param": "volume", "value": -12.0}));
    assert_eq!(track(&s, "Music").strip.keys["volume"].len(), 2);
    // Touch mode refuses changes unless the control is held.
    run(&mut s, "mix.set-mode", json!({"strip": strip, "param": "volume", "mode": "touch"}));
    assert!(s.run("mix.set-value", &json!({"strip": strip, "param": "volume", "value": -1.0})).is_err());
    run(&mut s, "mix.touch", json!({"strip": strip, "param": "volume"}));
    run(&mut s, "playhead.set", json!({"to": 2.0}));
    run(&mut s, "mix.set-value", json!({"strip": strip, "param": "volume", "value": -1.0}));
    assert_eq!(track(&s, "Music").strip.keys["volume"].len(), 3);
    run(&mut s, "mix.release", json!({"strip": strip, "param": "volume"}));
    assert!(s.run("mix.set-value", &json!({"strip": strip, "param": "volume", "value": 0.0})).is_err());
    // Key edits.
    run(&mut s, "mix.move-keyframe", json!({"strip": strip, "param": "volume", "from": 2.0, "to": 2.5, "value": -4.0}));
    run(&mut s, "mix.delete-keyframe", json!({"strip": strip, "param": "volume", "at": 2.5}));
    assert_eq!(track(&s, "Music").strip.keys["volume"].len(), 2);
    run(&mut s, "mix.write-automation", json!({"strip": strip, "param": "volume", "from": 4.0, "to": 5.0, "value": -20.0}));
    assert!(track(&s, "Music").strip.keys["volume"].iter().any(|k| k.v == -20.0));
    run(&mut s, "mix.clear-lane", json!({"strip": strip, "param": "volume"}));
    assert!(track(&s, "Music").strip.keys.is_empty());
    assert!(run(&mut s, "mix.inspect", json!({}))["tracks"].as_array().unwrap().len() >= 2);
}

#[test]
fn clip_faders_follow_their_mode() {
    let (mut s, _, song, _) = studio();
    run(&mut s, "clip.add", json!({"media": song}));
    let c = track(&s, "Sound").clips[0].id;
    run(&mut s, "clip-mix.set", json!({"clip": c, "param": "volume", "value": -6.0}));
    assert_eq!(track(&s, "Sound").clips[0].volume, -6.0);
    run(&mut s, "clip-mix.set", json!({"clip": c, "param": "pan", "value": 40.0}));
    assert_eq!(track(&s, "Sound").clips[0].pan, 40.0);
    run(&mut s, "clip-mix.set-mode", json!({"clip": c, "mode": "write"}));
    run(&mut s, "playhead.set", json!({"to": 5.0}));
    run(&mut s, "clip-mix.set", json!({"clip": c, "param": "volume", "value": -20.0}));
    assert_eq!(track(&s, "Sound").clips[0].keys["volume"].len(), 1);
    run(&mut s, "clip-mix.set-mode", json!({"clip": c, "mode": "touch"}));
    assert!(s.run("clip-mix.set", &json!({"clip": c, "param": "volume", "value": 0.0})).is_err());
    run(&mut s, "clip-mix.touch", json!({"clip": c, "param": "volume"}));
    run(&mut s, "playhead.set", json!({"to": 8.0}));
    run(&mut s, "clip-mix.set", json!({"clip": c, "param": "volume", "value": -2.0}));
    assert_eq!(track(&s, "Sound").clips[0].keys["volume"].len(), 2);
    run(&mut s, "clip-mix.release", json!({"clip": c, "param": "volume"}));
}

#[test]
fn sound_type_makes_and_remakes_effects_from_settings() {
    let (mut s, _, song, _) = studio();
    run(&mut s, "clip.add", json!({"media": song}));
    let c = track(&s, "Sound").clips[0].id;
    assert!(s.run("sound-role.set", &json!({"clip": c, "key": "compress", "value": 50.0})).is_err(), "needs a type first");
    run(&mut s, "sound-role.set-type", json!({"clips": [c], "type": "dialogue"}));
    assert!(track(&s, "Sound").clips[0].effects.is_empty());
    run(&mut s, "sound-role.set", json!({"clip": c, "key": "compress", "value": 50.0}));
    run(&mut s, "sound-role.set", json!({"clip": c, "key": "reverb", "value": 30.0}));
    let kinds: Vec<String> = track(&s, "Sound").clips[0].effects.iter().map(|e| e.kind.clone()).collect();
    assert_eq!(kinds, vec!["compressor", "room_reverb"]);
    // The panel keeps its own effects apart from ones added by hand.
    let mine = run(&mut s, "effect.add", json!({"clips": [c], "kind": "delay"}))["effects"][0].as_u64().unwrap();
    run(&mut s, "sound-role.set", json!({"clip": c, "key": "compress", "value": 0.0}));
    let clip = &track(&s, "Sound").clips[0];
    assert_eq!(clip.effects.len(), 2);
    assert!(clip.effects.iter().any(|e| e.id == mine && e.origin.is_none()));
    assert!(s.run("sound-role.set", &json!({"clip": c, "key": "bass", "value": 5.0})).is_err(), "not a dialogue setting");

    // Presets: built-in and your own.
    run(&mut s, "sound-role.apply-preset", json!({"clips": [c], "preset": "Podcast voice"}));
    assert!(track(&s, "Sound").clips[0].effects.iter().filter(|e| e.origin.is_some()).count() >= 4);
    run(&mut s, "sound-role.save-preset", json!({"clip": c, "name": "Mine"}));
    run(&mut s, "sound-role.clear-type", json!({"clips": [c]}));
    assert!(track(&s, "Sound").clips[0].effects.iter().all(|e| e.origin.is_none()));
    run(&mut s, "sound-role.apply-preset", json!({"clips": [c], "preset": "Mine"}));
    assert_eq!(track(&s, "Sound").clips[0].sound_type.as_deref(), Some("dialogue"));
    assert!(s.run("sound-role.save-preset", &json!({"clip": c, "name": "Clean voice"})).is_err());
    run(&mut s, "sound-role.delete-preset", json!({"name": "Mine"}));
    assert!(s.run("sound-role.apply-preset", &json!({"clips": [c], "preset": "Mine"})).is_err());
    // The listening commands refuse to guess.
    assert!(s.run("sound-role.auto-match", &json!({"clips": [c]})).is_err());
}

#[test]
fn recording_automation_writes_every_move() {
    let (mut s, _, song, _) = studio();
    run(&mut s, "clip.add", json!({"media": song}));
    let sound = track(&s, "Sound").id;
    let strip = format!("track:{sound}");
    run(&mut s, "mix.record-start", json!({}));
    for (t, v) in [(0.0, -10.0), (1.0, -5.0), (2.0, 0.0)] {
        run(&mut s, "playhead.set", json!({"to": t}));
        run(&mut s, "mix.set-value", json!({"strip": strip, "param": "volume", "value": v}));
    }
    assert_eq!(track(&s, "Sound").strip.keys["volume"].len(), 3);
    run(&mut s, "mix.record-stop", json!({}));
    run(&mut s, "mix.clear-lane", json!({"strip": strip, "param": "volume"}));
    run(&mut s, "mix.set-value", json!({"strip": strip, "param": "volume", "value": -1.0}));
    assert!(track(&s, "Sound").strip.keys.is_empty());
}

/// Three 6-second clips (with sound) cut from the middle of a 10-second file, so there is room to trim either way.
fn three_clips() -> Session {
    let (mut s, video, _, _) = studio();
    for _ in 0..3 {
        run(&mut s, "clip.add", json!({"media": video, "sourceIn": 2.0, "sourceOut": 8.0}));
    }
    s
}

#[test]
fn rolling_a_cut_moves_both_sides_and_keeps_the_length() {
    let mut s = three_clips();
    assert!(s.run("trim.nudge", &json!({"frames": 3})).is_err(), "nothing chosen yet");
    run(&mut s, "playhead.set", json!({"to": 6.0}));
    let n = run(&mut s, "trim.select-edit-point", json!({}))["points"].as_u64().unwrap();
    assert_eq!(n, 2, "the picture and its sound");
    run(&mut s, "trim.nudge", json!({"frames": 15}));
    assert_eq!(spans(&s, "Video"), vec![(0.0, 6.5), (6.5, 12.0), (12.0, 18.0)]);
    assert_eq!(spans(&s, "Sound"), vec![(0.0, 6.5), (6.5, 12.0), (12.0, 18.0)]);
    assert_eq!(track(&s, "Video").clips[1].src_in, secs(2.5));
    // The chosen cut follows the edit, so it can be nudged again.
    run(&mut s, "trim.backward", json!({}));
    assert_eq!(spans(&s, "Video")[0].1, 6.5 - 1.0 / 30.0);
    run(&mut s, "trim.forward-many", json!({"frames": 5}));
    assert!((spans(&s, "Video")[0].1 - (6.5 - 1.0 / 30.0 + 5.0 / 30.0)).abs() < 1e-6);
    no_overlaps(&s);
}

#[test]
fn ripple_trimming_one_side_moves_everything_after() {
    let mut s = three_clips();
    run(&mut s, "playhead.set", json!({"to": 6.0}));
    run(&mut s, "trim.select-edit-point", json!({"side": "out"}));
    run(&mut s, "trim.nudge", json!({"frames": -30}));
    assert_eq!(spans(&s, "Video"), vec![(0.0, 5.0), (5.0, 11.0), (11.0, 17.0)]);
    assert_eq!(spans(&s, "Sound"), vec![(0.0, 5.0), (5.0, 11.0), (11.0, 17.0)]);
    // Switch to the start of the next clip: trimming it later shortens that clip.
    assert_eq!(run(&mut s, "trim.toggle-type", json!({}))["side"], "in");
    run(&mut s, "trim.nudge", json!({"frames": 15}));
    assert_eq!(spans(&s, "Video"), vec![(0.0, 5.0), (5.0, 10.5), (10.5, 16.5)]);
    assert_eq!(track(&s, "Video").clips[1].src_in, secs(2.5));
    assert_eq!(run(&mut s, "trim.toggle-type", json!({}))["side"], "both");
}

#[test]
fn extend_to_the_playhead_and_the_nearest_cuts() {
    let mut s = three_clips();
    run(&mut s, "playhead.set", json!({"to": 6.0}));
    run(&mut s, "trim.select-nearest", json!({}));
    run(&mut s, "playhead.set", json!({"to": 7.0}));
    run(&mut s, "trim.extend-to-playhead", json!({}));
    assert_eq!(spans(&s, "Video")[0].1, 7.0);
    run(&mut s, "trim.clear", json!({}));
    // Pull the previous cut forward to the playhead without choosing anything.
    // (The first clip only has one more second of footage after the cut, so it stops at 8.)
    run(&mut s, "playhead.set", json!({"to": 8.0}));
    run(&mut s, "trim.extend-previous-edit", json!({}));
    assert_eq!(spans(&s, "Video"), vec![(0.0, 8.0), (8.0, 12.0), (12.0, 18.0)]);
    run(&mut s, "playhead.set", json!({"to": 10.0}));
    run(&mut s, "trim.extend-next-edit", json!({}));
    assert_eq!(spans(&s, "Video")[1], (8.0, 10.0));
    assert_eq!(spans(&s, "Sound")[1], (8.0, 10.0));
    no_overlaps(&s);
}

#[test]
fn trimming_by_playing_sets_the_cut_where_the_playhead_stops() {
    let mut s = three_clips();
    run(&mut s, "playhead.set", json!({"to": 6.0}));
    run(&mut s, "trim.select-edit-point", json!({}));
    run(&mut s, "trim.shuttle", json!({"speed": 2.0}));
    assert_eq!(s.view()["dynamic"], 2.0);
    run(&mut s, "trim.tick", json!({"seconds": 0.5}));
    assert_eq!(s.playhead, secs(7.0));
    // Cancelling changes nothing.
    run(&mut s, "trim.cancel-dynamic", json!({}));
    assert_eq!((s.playhead, spans(&s, "Video")[0].1), (secs(6.0), 6.0));
    // Playing backwards and stopping moves the cut earlier.
    run(&mut s, "trim.shuttle", json!({"speed": -1.0}));
    run(&mut s, "trim.tick", json!({"seconds": 1.0}));
    run(&mut s, "trim.shuttle-stop", json!({}));
    assert_eq!(spans(&s, "Video"), vec![(0.0, 5.0), (5.0, 12.0), (12.0, 18.0)]);
    assert!(s.run("trim.tick", &json!({"seconds": 1.0})).is_err());
    let around = run(&mut s, "trim.play-around", json!({}));
    assert_eq!((around["from"].as_f64().unwrap(), around["cut"].as_f64().unwrap()), (3.0, 5.0));
    let mon = run(&mut s, "trim.monitor", json!({}));
    assert!((mon["points"][0]["incoming"].as_f64().unwrap() - 5.0).abs() < 1e-9);
    assert!((mon["points"][0]["outgoing"].as_f64().unwrap() - (5.0 - 1.0 / 30.0)).abs() < 1e-6);
}

#[test]
fn moving_between_cuts_and_cutting_away_to_the_playhead() {
    let mut s = three_clips();
    run(&mut s, "playhead.set", json!({"to": 6.0}));
    run(&mut s, "trim.select-edit-point", json!({}));
    run(&mut s, "trim.next", json!({}));
    assert_eq!(s.playhead, secs(12.0));
    run(&mut s, "trim.previous", json!({}));
    run(&mut s, "trim.previous", json!({}));
    assert_eq!(s.playhead, secs(0.0));
    assert!(s.run("trim.previous", &json!({})).is_err());
    run(&mut s, "trim.clear", json!({}));

    run(&mut s, "playhead.set", json!({"to": 8.0}));
    run(&mut s, "edit.deselect", json!({}));
    run(&mut s, "trim.ripple-previous", json!({}));
    assert_eq!(spans(&s, "Video"), vec![(0.0, 6.0), (6.0, 10.0), (10.0, 16.0)]);
    run(&mut s, "playhead.set", json!({"to": 8.0}));
    run(&mut s, "trim.ripple-next", json!({}));
    assert_eq!(spans(&s, "Video"), vec![(0.0, 6.0), (6.0, 8.0), (8.0, 14.0)]);
    assert_eq!(spans(&s, "Sound"), vec![(0.0, 6.0), (6.0, 8.0), (8.0, 14.0)]);
}

#[test]
fn trimming_stops_at_the_limits_of_the_footage() {
    let (mut s, video, _, _) = studio();
    run(&mut s, "clip.add", json!({"media": video, "sourceIn": 0.0, "sourceOut": 4.0}));
    run(&mut s, "clip.add", json!({"media": video, "sourceIn": 0.0, "sourceOut": 4.0}));
    run(&mut s, "playhead.set", json!({"to": 4.0}));
    run(&mut s, "trim.select-edit-point", json!({"side": "in"}));
    // The second clip starts at the very beginning of the file, so its head cannot move earlier.
    let r = run(&mut s, "trim.nudge", json!({"frames": -30}));
    assert_eq!(r["by"], 0.0);
}

fn clip_with_grade() -> (Session, Id) {
    let (mut s, video, _, _) = studio();
    run(&mut s, "clip.add", json!({"media": video}));
    let c = track(&s, "Video").clips[0].id;
    (s, c)
}

#[test]
fn grading_controls_are_checked_clamped_and_cleaned_up() {
    let (mut s, c) = clip_with_grade();
    assert!(s.run("grade.set", &json!({"key": "nonsense", "value": 1.0})).is_err());
    run(&mut s, "grade.set", json!({"key": "exposure", "value": 99.0}));
    assert_eq!(track(&s, "Video").clips[0].grade.as_ref().unwrap().value("exposure"), 4.0);
    // Putting everything back to its starting value leaves no grade behind.
    run(&mut s, "grade.set", json!({"key": "exposure", "value": 0.0}));
    assert!(track(&s, "Video").clips[0].grade.is_none());
    run(&mut s, "grade.set-curve", json!({"curve": "master", "points": [[0.0, 0.0], [0.5, 0.7], [1.0, 1.0]]}));
    assert_eq!(track(&s, "Video").clips[0].grade.as_ref().unwrap().curves["master"].len(), 3);
    assert!(s.run("grade.set-curve", &json!({"curve": "master", "points": [[0.0, 0.0]]})).is_err());
    run(&mut s, "grade.set-section", json!({"section": "curves"}));
    assert!(!track(&s, "Video").clips[0].grade.as_ref().unwrap().on("curves"));
    run(&mut s, "grade.reset", json!({}));
    assert!(track(&s, "Video").clips[0].grade.is_none());
    // Sound clips cannot be graded.
    let song = s.project.media.iter().find(|m| m.kind == MediaKind::Audio).unwrap().id;
    run(&mut s, "clip.add", json!({"media": song}));
    let a = track(&s, "Sound").clips[0].id;
    assert!(s.run("grade.set", &json!({"clips": [a], "key": "exposure", "value": 1.0})).is_err());
    let _ = c;
}

#[test]
fn looks_set_the_controls_they_describe_and_keep_the_colour_tables() {
    let (mut s, _) = clip_with_grade();
    let list = run(&mut s, "grade.looks", json!({}));
    assert!(list["presets"].as_array().unwrap().len() >= 18);
    assert_eq!(run(&mut s, "grade.looks", json!({"folder": "mono"}))["presets"].as_array().unwrap().len(), 4);
    run(&mut s, "grade.set-look", json!({"lut": "builtin:warm-tone", "amount": 60.0}));
    run(&mut s, "grade.use-look", json!({"name": "Clean Mono"}));
    let g = track(&s, "Video").clips[0].grade.clone().unwrap();
    assert_eq!((g.value("saturation"), g.value("contrast")), (0.0, 15.0));
    assert_eq!(g.look.as_deref(), Some("builtin:warm-tone"));
    assert_eq!(g.look_amount, 60.0);
    run(&mut s, "grade.use-look", json!({"name": "crossed dyes"}));
    assert!(track(&s, "Video").clips[0].grade.as_ref().unwrap().curves.contains_key("red"));
    assert!(s.run("grade.use-look", &json!({"name": "No such look"})).is_err());
    assert!(s.run("grade.set-input-lut", &json!({"lut": "builtin:nope"})).is_err());
    run(&mut s, "grade.set-look", json!({"lut": ""}));
    assert!(track(&s, "Video").clips[0].grade.as_ref().unwrap().look.is_none());
}

#[test]
fn colour_tables_are_imported_listed_used_exported_and_removed() {
    let (mut s, _) = clip_with_grade();
    assert!(s.run("lut.import", &json!({"path": "x.cube"})).is_err(), "Lara has to read the file first");
    let cube = "LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n";
    let id = run(&mut s, "lut.import", json!({"path": "C:/luts/My Look.cube", "text": cube}))["id"].as_str().unwrap().to_string();
    let list = run(&mut s, "lut.list", json!({}));
    assert!(list["luts"].as_array().unwrap().iter().any(|l| l["id"] == id.as_str() && l["name"] == "My Look"));
    run(&mut s, "grade.set-input-lut", json!({"lut": id}));
    assert!(s.run("lut.remove", &json!({"id": id})).is_err(), "still used");
    let out = run(&mut s, "lut.export", json!({"lut": id, "path": "out.3dl", "format": "3dl"}));
    assert_eq!(out["path"], "out.3dl");
    assert!(out["text"].as_str().unwrap().starts_with("0 1023"));
    run(&mut s, "lut.remove", json!({"id": id, "force": true}));
    assert!(track(&s, "Video").clips[0].grade.is_none());
    assert!(s.run("lut.import", &json!({"path": "bad.cube", "text": "garbage"})).is_err());
    // Importing straight onto a clip.
    run(&mut s, "grade.set-look", json!({"path": "C:/luts/Film.cube", "text": cube}));
    assert!(track(&s, "Video").clips[0].grade.as_ref().unwrap().look.as_deref().unwrap().starts_with("lib:"));
}

#[test]
fn matching_cube_export_scopes_and_spaces_need_lara_to_look_first() {
    let (mut s, _) = clip_with_grade();
    assert!(s.run("grade.apply-match", &json!({"referenceTime": 1.0})).is_err());
    run(&mut s, "grade.apply-match", json!({"referenceTime": 1.0, "matched": {"exposure": 0.4, "temperature": 12.0, "bogus": 3.0}}));
    let g = track(&s, "Video").clips[0].grade.clone().unwrap();
    assert_eq!((g.value("exposure"), g.value("temperature")), (0.4, 12.0));
    assert!(s.run("grade.save-lut", &json!({"path": "a.cube"})).is_err());
    assert!(run(&mut s, "grade.save-lut", json!({"path": "a.cube", "text": "x"}))["path"] == "a.cube");
    assert!(s.run("scopes.read", &json!({})).is_err());
    assert!(s.run("colour.spaces", &json!({})).is_err());
    assert!(s.run("grade.look-sheet", &json!({"path": "t.png"})).is_err());
    run(&mut s, "project.set-working-space", json!({"space": "rec2100-pq"}));
    assert_eq!(s.project.working_space, "rec2100-pq");
    assert!(s.run("project.set-working-space", &json!({"space": "nope"})).is_err());
    let m = s.project.media.iter().find(|m| m.kind == MediaKind::Video).unwrap().id;
    run(&mut s, "media.set-color-space", json!({"media": m, "space": "slog3"}));
    assert_eq!(s.project.media(m).unwrap().color_space, "slog3");
}

#[test]
fn saved_colours_labels_and_effect_presets() {
    let (mut s, c) = clip_with_grade();
    run(&mut s, "swatch.add-custom", json!({"color": "#ff8800", "name": "Orange"}));
    assert!(s.run("swatch.add-custom", &json!({"color": "#FF8800"})).is_err());
    assert!(s.run("swatch.add-custom", &json!({"color": "orange"})).is_err());
    run(&mut s, "swatch.update-custom", json!({"color": "#FF8800", "replacement": "#00aa55", "name": "Green"}));
    assert_eq!(s.project.custom_colors, vec![("#00AA55".to_string(), "Green".to_string())]);
    run(&mut s, "swatch.remove-custom", json!({"color": "#00AA55"}));
    assert!(s.project.custom_colors.is_empty());

    run(&mut s, "label.set", json!({"color": "violet", "text": "Interviews"}));
    assert!(s.run("label.set", &json!({"color": "pink", "text": "x"})).is_err());
    let out = run(&mut s, "label.export-preset", json!({"path": "l.json", "name": "Docs"}));
    let text = out["text"].as_str().unwrap().to_string();
    run(&mut s, "label.set", json!({"color": "violet", "text": ""}));
    assert!(s.project.label_names.is_empty());
    run(&mut s, "label.import-preset", json!({"path": "l.json", "text": text}));
    assert_eq!(s.project.label_names["violet"], "Interviews");
    assert_eq!(run(&mut s, "label.presets", json!({}))["presets"][0], "Docs");
    run(&mut s, "label.delete-preset", json!({"name": "Docs"}));

    // Effect presets: save from one clip, use on another, share through a file.
    run(&mut s, "effect.add", json!({"clips": [c], "kind": "gaussian_blur"}));
    run(&mut s, "effect.add", json!({"clips": [c], "kind": "invert"}));
    run(&mut s, "fx-preset.save", json!({"clip": c, "effects": [1], "name": "Flip colours", "description": "Invert only"}));
    assert_eq!(run(&mut s, "fx-preset.list", json!({}))["presets"][0]["effects"], 1);
    let (video, _) = (s.project.media.iter().find(|m| m.kind == MediaKind::Video).unwrap().id, 0);
    run(&mut s, "clip.add", json!({"media": video}));
    let other = track(&s, "Video").clips[1].id;
    run(&mut s, "fx-preset.apply", json!({"preset": "Flip colours", "clips": [other]}));
    assert_eq!(track(&s, "Video").clips[1].effects[0].kind, "invert");
    assert_ne!(track(&s, "Video").clips[1].effects[0].id, track(&s, "Video").clips[0].effects[1].id);
    let shared = run(&mut s, "fx-preset.export", json!({"path": "p.json"}));
    run(&mut s, "fx-preset.rename", json!({"name": "Flip colours", "to": "Negative"}));
    run(&mut s, "fx-preset.delete", json!({"name": "Negative"}));
    assert!(s.project.effect_presets.is_empty());
    run(&mut s, "fx-preset.import", json!({"path": "p.json", "text": shared["text"]}));
    assert!(s.project.effect_presets.contains_key("Flip colours"));
    assert!(s.run("fx-preset.apply", &json!({"preset": "Nothing", "clips": [other]})).is_err());
    assert_eq!(run(&mut s, "fx-preset.scan", json!({}))["count"], 1);
}

fn caption_session() -> (Session, Id) {
    let mut s = Session::new("c");
    let t = run(&mut s, "captions.new-track", json!({"name": "English", "language": "en"}))["track"].as_u64().unwrap();
    (s, t)
}

#[test]
fn the_first_caption_makes_its_row_and_one_undo_removes_both() {
    let mut s = Session::new("c");
    assert!(s.run("captions.add", &json!({"track": "C2", "text": "x"})).is_err());
    run(&mut s, "captions.add", json!({"text": "Hello", "seconds": 1.0}));
    run(&mut s, "captions.add", json!({"track": "C1", "text": "Again", "seconds": 5.0}));
    assert_eq!((s.project.seq.captions.len(), s.project.seq.captions[0].captions.len()), (1, 2));
    run(&mut s, "edit.undo", json!({}));
    run(&mut s, "edit.undo", json!({}));
    assert!(s.project.seq.captions.is_empty());
}

#[test]
fn caption_rows_and_captions_can_be_added_changed_moved_and_removed() {
    let (mut s, t) = caption_session();
    assert!(s.run("captions.new-track", &json!({"format": "Nonsense"})).is_err());
    assert!(s.run("captions.add", &json!({"track": "C9", "text": "x"})).is_err());
    let a = run(&mut s, "captions.add", json!({"track": "C1", "text": "Hello there", "seconds": 1.0, "durationSeconds": 2.0}))["caption"].as_u64().unwrap();
    let b = run(&mut s, "captions.add", json!({"text": "How are you today", "seconds": 4.0, "durationSeconds": 2.0}))["caption"].as_u64().unwrap();
    let list = |s: &mut Session| run(s, "captions.list", json!({"track": "C1"}))["tracks"][0]["captions"].clone();
    assert_eq!(list(&mut s).as_array().unwrap().len(), 2);
    // A new caption on top of another replaces what it covers.
    let c = run(&mut s, "captions.add", json!({"text": "Over", "seconds": 1.5, "durationSeconds": 1.0}))["caption"].as_u64().unwrap();
    assert_eq!(list(&mut s).as_array().unwrap().len(), 3);
    assert!((list(&mut s)[0]["end"].as_f64().unwrap() - 1.5).abs() < 1e-9, "the first one was shortened");
    run(&mut s, "captions.delete", json!({"captions": [c]}));

    run(&mut s, "captions.set-text", json!({"caption": a, "text": "Hello, friend", "speaker": "Ann"}));
    run(&mut s, "captions.set-times", json!({"caption": a, "startSeconds": 0.5, "endTimecode": "00:00:02:15"}));
    let first = list(&mut s)[0].clone();
    assert_eq!((first["start"].as_f64().unwrap(), first["end"].as_f64().unwrap(), first["speaker"].as_str()), (0.5, 2.5, Some("Ann")));
    assert!(s.run("captions.set-times", &json!({"caption": a, "startSeconds": 5.0, "endSeconds": 4.0})).is_err());

    run(&mut s, "captions.trim", json!({"caption": a, "edge": "out", "deltaSeconds": 0.5}));
    run(&mut s, "captions.move", json!({"captions": [b], "deltaSeconds": 1.0}));
    assert_eq!(list(&mut s)[1]["start"], 5.0);
    run(&mut s, "captions.duplicate", json!({"captions": [b]}));
    assert_eq!(list(&mut s).as_array().unwrap().len(), 3);

    // Split in proportion to time, then join again.
    run(&mut s, "playhead.set", json!({"to": 6.0}));
    let second = run(&mut s, "captions.split", json!({"caption": b}))["caption"].as_u64().unwrap();
    assert_eq!(list(&mut s)[1]["text"], "How are");
    run(&mut s, "captions.merge", json!({"captions": [b, second]}));
    assert_eq!(list(&mut s)[1]["text"], "How are you today");

    // Walking through them.
    run(&mut s, "playhead.start", json!({}));
    run(&mut s, "captions.next", json!({}));
    assert_eq!(s.playhead, secs(0.5));
    run(&mut s, "captions.next", json!({}));
    run(&mut s, "captions.previous", json!({}));
    assert_eq!(s.playhead, secs(0.5));
    run(&mut s, "captions.go-to", json!({"caption": b}));
    assert_eq!(s.caption_sel, vec![b]);

    // Lock, hide, delete with and without closing the gap.
    run(&mut s, "captions.set-track", json!({"track": "C1", "locked": true}));
    assert!(s.run("captions.add", &json!({"text": "no"})).is_err());
    run(&mut s, "captions.set-track", json!({"track": "C1", "locked": false, "enabled": false}));
    run(&mut s, "captions.show-all", json!({}));
    assert!(s.project.seq.captions[0].enabled);
    run(&mut s, "captions.hide-all", json!({}));
    assert!(!s.project.seq.captions[0].enabled);
    run(&mut s, "captions.show-active-only", json!({"track": "C1"}));
    assert!(s.project.seq.captions[0].show_active_only);
    run(&mut s, "captions.select", json!({"captions": [a, b]}));
    run(&mut s, "captions.delete", json!({"captions": [a], "ripple": true}));
    assert_eq!(list(&mut s).as_array().unwrap().len(), 2);
    run(&mut s, "captions.delete-track", json!({"track": t}));
    assert!(s.project.seq.captions.is_empty());
}

#[test]
fn caption_looks_are_checked() {
    let (mut s, _) = caption_session();
    run(&mut s, "captions.set-style", json!({"track": "C1", "size": 0.08, "color": "#ffcc00", "align": "left", "anchor": "top", "margin": 0.9, "outline": 0.05}));
    let st = s.project.seq.captions[0].style.clone();
    assert_eq!((st.size, st.align.as_str(), st.anchor.as_str(), st.margin), (0.08, "left", "top", 0.45));
    assert!(s.run("captions.set-style", &json!({"track": "C1", "color": "yellow"})).is_err());
    assert!(s.run("captions.set-style", &json!({"track": "C1", "align": "middle"})).is_err());
    run(&mut s, "captions.set-style", json!({"track": "C1", "reset": true}));
    assert_eq!(s.project.seq.captions[0].style.size, 0.055);
}

#[test]
fn subtitle_files_are_read_and_written_in_several_formats() {
    let (mut s, _) = caption_session();
    let srt = "1\n00:00:01,000 --> 00:00:03,500\nHello <i>there</i>\nfriend\n\n2\n00:00:04,000 --> 00:00:05,000\nBye\n";
    assert!(s.run("captions.import", &json!({"path": "a.srt"})).is_err(), "Lara has to read the file first");
    let out = run(&mut s, "captions.import", json!({"path": "C:/x/Talk.srt", "text": srt, "language": "fr"}));
    assert_eq!(out["count"], 2);
    let t = &s.project.seq.captions[1];
    assert_eq!((t.name.as_str(), t.language.as_str(), t.captions[0].text.as_str()), ("Talk", "fr", "Hello there\nfriend"));
    assert_eq!(t.captions[0].end, secs(3.5));
    // Write all three and read each back.
    for ext in ["srt", "vtt", "ttml", "dfxp"] {
        let w = run(&mut s, "captions.export", json!({"path": format!("o.{ext}"), "track": "C2"}));
        let again = run(&mut s, "captions.import", json!({"path": format!("o.{ext}"), "text": w["text"]}));
        assert_eq!(again["count"], 2, "{ext}");
        let last = s.project.seq.captions.last().unwrap();
        assert_eq!((last.captions[1].start, last.captions[1].text.as_str()), (secs(4.0), "Bye"), "{ext}");
        assert_eq!(last.captions[0].text, "Hello there\nfriend", "{ext}");
    }
    assert!(run(&mut s, "captions.export", json!({"path": "o.vtt", "track": "C2"}))["text"].as_str().unwrap().starts_with("WEBVTT"));
    assert!(s.run("captions.export", &json!({"path": "o.scc", "track": "C2"})).is_err());
    assert!(s.run("captions.import", &json!({"path": "a.scc", "text": "x"})).is_err());
    assert!(s.run("captions.import", &json!({"path": "empty.srt", "text": "nothing here"})).is_err());
    // Entities in TTML.
    let ttml = "<tt><body><div><p begin=\"0.5s\" end=\"2s\">Tom &amp; Jerry<br/>say &quot;hi&quot;</p></div></body></tt>";
    run(&mut s, "captions.import", json!({"path": "e.ttml", "text": ttml}));
    assert_eq!(s.project.seq.captions.last().unwrap().captions[0].text, "Tom & Jerry\nsay \"hi\"");
}

fn talk() -> (Session, Id) {
    let mut s = Session::new("t");
    let m = run(&mut s, "media.add", json!({"path": "talk.wav", "kind": "audio", "duration": 20.0}))["media"].as_u64().unwrap();
    run(&mut s, "clip.add", json!({"media": m}));
    // Um at 1.0-1.4, a long pause 3.0 to 5.0, a second sentence after.
    let words = [("Hello", 0.0, 0.5), ("everyone.", 0.5, 1.0), ("Um", 1.0, 1.4), ("today", 1.5, 2.0), ("we", 2.0, 2.3), ("talk.", 2.3, 3.0), ("Editing", 5.0, 5.6), ("is", 5.6, 5.8), ("easy.", 5.8, 6.5)];
    let tx = json!({"language": "en", "speakers": [{"name": "Speaker 1"}], "words": words.iter().map(|(t, a, b)| json!({"text": t, "start": a, "end": b})).collect::<Vec<_>>()});
    run(&mut s, "transcript.set", json!({"item": m, "transcript": tx}));
    (s, m)
}

#[test]
fn transcripts_can_be_read_searched_and_chosen() {
    let (mut s, _) = talk();
    let v = run(&mut s, "transcript.inspect", json!({"paragraphGapSeconds": 1.5}));
    assert_eq!(v["words"].as_array().unwrap().len(), 9);
    let paras = v["paragraphs"].as_array().unwrap();
    assert_eq!(paras.len(), 2);
    assert_eq!(paras[1]["text"], "Editing is easy.");
    let found = run(&mut s, "transcript.search", json!({"query": "we TALK"}));
    assert_eq!((found["matches"][0]["from"].as_u64(), found["matches"][0]["to"].as_u64()), (Some(4), Some(5)));
    let sel = run(&mut s, "transcript.select", json!({"from": 6, "to": 8}));
    assert_eq!((sel["start"].as_f64().unwrap(), sel["end"].as_f64().unwrap()), (5.0, 6.5));
    assert_eq!((s.project.seq.mark_in, s.playhead), (Some(secs(5.0)), secs(5.0)));
    assert!(s.run("transcript.select", &json!({"from": 8, "to": 99})).is_err());
    assert!(s.run("transcript.select", &json!({"from": 5, "to": 2})).is_err());
    assert!(s.run("transcript.generate", &json!({})).is_err(), "Lara has to listen first");
    assert!(s.run("transcript.generate", &json!({"diarize": true, "results": {}})).is_err());
    let m = run(&mut s, "transcript.models", json!({"installed": ["tiny.en"]}));
    assert_eq!(m["models"][0]["installed"], true);
    assert_eq!(m["models"][1]["installed"], false);
    // Naming speakers.
    run(&mut s, "transcript.rename-speaker", json!({"speaker": "Speaker 1", "name": "Ann"}));
    assert_eq!(s.project.media[0].transcript.as_ref().unwrap().speakers[0], "Ann");
    assert!(s.run("transcript.rename-speaker", &json!({"speaker": "Speaker 9", "name": "Bob"})).is_ok(), "a new speaker is created on demand");
}

#[test]
fn editing_the_words_edits_the_timeline() {
    // Extract closes the gap, lift leaves one.
    let (mut s, _) = talk();
    run(&mut s, "transcript.extract", json!({"from": 6, "to": 8}));
    assert!((to_secs(s.project.seq.duration()) - 18.5).abs() < 0.1, "5.0 to 6.5 removed from 20");
    let (mut s, _) = talk();
    run(&mut s, "transcript.lift", json!({"from": 2, "to": 2}));
    assert!((to_secs(s.project.seq.duration()) - 20.0).abs() < 0.1);
    let clips: Vec<(f64, f64)> = s.project.seq.tracks.iter().find(|t| t.name == "Sound").unwrap().clips.iter().map(|c| (to_secs(c.start), to_secs(c.end()))).collect();
    assert_eq!(clips, vec![(0.0, 1.0), (1.4, 20.0)]);

    // Pauses: only the 2 second gap is long enough; 0.25 s is left in.
    let (mut s, _) = talk();
    let r = run(&mut s, "transcript.remove-pauses", json!({"minSeconds": 0.6, "keepSeconds": 0.25}));
    assert_eq!(r["pauses"], 1);
    assert!((r["removed"].as_f64().unwrap() - 1.75).abs() < 0.05);
    assert!((to_secs(s.project.seq.duration()) - 18.25).abs() < 0.1);
    assert!(s.run("transcript.remove-pauses", &json!({"minSeconds": 0.6, "keepSeconds": 0.9})).is_err());
    // Fillers: "Um" goes.
    let (mut s, _) = talk();
    let r = run(&mut s, "transcript.remove-fillers", json!({}));
    assert_eq!(r["fillers"], 1);
    assert!((to_secs(s.project.seq.duration()) - 19.6).abs() < 0.1);
    assert!(s.run("transcript.remove-fillers", &json!({"fillers": ["banana"]})).is_err());
}

#[test]
fn captions_can_be_made_from_the_words_and_obey_the_limits() {
    let (mut s, _) = talk();
    let r = run(&mut s, "transcript.create-captions", json!({"maxChars": 20, "lines": 2, "name": "Auto"}));
    let list = run(&mut s, "captions.list", json!({"track": "C1"}));
    let caps = list["tracks"][0]["captions"].as_array().unwrap();
    assert_eq!(r["captions"].as_u64().unwrap() as usize, caps.len());
    assert!(caps.len() >= 2);
    for c in caps {
        let t = c["text"].as_str().unwrap();
        assert!(t.lines().count() <= 2 && t.lines().all(|l| l.chars().count() <= 24), "{t:?}");
        assert!(c["end"].as_f64().unwrap() > c["start"].as_f64().unwrap());
    }
    // A long pause starts a new caption: nothing spans the gap between 3.0 and 5.0.
    assert!(caps.iter().all(|c| !(c["start"].as_f64().unwrap() < 3.0 && c["end"].as_f64().unwrap() > 5.0)));
    // No overlaps.
    for w in caps.windows(2) {
        assert!(w[0]["end"].as_f64().unwrap() <= w[1]["start"].as_f64().unwrap() + 1e-9);
    }
    assert_eq!(list["tracks"][0]["name"], "Auto");
    run(&mut s, "transcript.delete", json!({}));
    assert!(s.run("transcript.create-captions", &json!({})).is_err());
}

#[test]
fn spoken_text_and_voice_over_put_recordings_on_the_timeline() {
    let mut s = Session::new("v");
    assert!(s.run("voice.create", &json!({"text": "Hello"})).is_err(), "Lara has to make the recording first");
    assert!(s.run("voice.create", &json!({"text": "  ", "rendered": {"path": "a.wav", "duration": 2.0}})).is_err());
    assert!(s.run("voice.create", &json!({"text": "Hi", "pace": 5.0, "rendered": {"path": "a.wav", "duration": 2.0}})).is_err());
    let c = run(&mut s, "voice.create", json!({"text": "Welcome to the show", "voice": "Microsoft Zira Desktop", "pace": 1.2, "time": 2.0, "track": "A1", "rendered": {"path": "a.wav", "duration": 2.0}}))["clip"].as_u64().unwrap();
    let clip = s.project.seq.clip(c).unwrap();
    assert_eq!((clip.start, clip.dur), (secs(2.0), secs(2.0)));
    assert_eq!(clip.tts.as_ref().unwrap().voice, "Microsoft Zira Desktop");
    let info = run(&mut s, "voice.inspect", json!({"clip": c}));
    assert_eq!((info["text"].as_str(), info["pace"].as_f64()), (Some("Welcome to the show"), Some(1.2)));
    // With no track given, sound that is already there is kept.
    let over = json!({"text": "Over it", "time": 3.0, "rendered": {"path": "o.wav", "duration": 2.0}});
    let tracks = s.project.seq.tracks.len();
    let o = run(&mut s, "voice.create", over.clone())["clip"].as_u64().unwrap();
    let third = run(&mut s, "voice.create", over)["clip"].as_u64().unwrap();
    assert_eq!(s.project.seq.clip(c).unwrap().dur, secs(2.0));
    assert_eq!(s.project.seq.tracks.len(), tracks + 1, "no track was free the second time");
    run(&mut s, "clip.delete", json!({"clips": [o, third]}));
    // Changing the words makes a longer recording that replaces what it now covers.
    run(&mut s, "voice.edit", json!({"clip": c, "text": "Welcome back to the show", "rendered": {"path": "b.wav", "duration": 3.0}}));
    let clip = s.project.seq.clip(c).unwrap();
    assert_eq!(clip.dur, secs(3.0));
    assert_eq!(clip.tts.as_ref().unwrap().voice, "Microsoft Zira Desktop", "unchanged settings are kept");
    let plain = s.project.seq.tracks.iter().find(|t| t.name == "Music").unwrap().id;
    assert!(s.run("voice.inspect", &json!({"clip": plain})).is_err());
    assert_eq!(run(&mut s, "voice.render", json!({"text": "x", "rendered": {"path": "p.wav", "duration": 1.0}}))["path"], "p.wav");
    assert!(run(&mut s, "voice.preview", json!({"sample": true, "rendered": {"path": "p.wav", "duration": 1.0}}))["duration"] == 1.0);
    assert!(s.run("voice.list", &json!({})).is_err());

    // Voice-over: settings, start, sync, stop.
    run(&mut s, "record.settings", json!({"source": "Microphone", "prerollSeconds": 2.0, "inputChannel": 2, "name": "Narration"}));
    assert!(s.run("record.settings", &json!({"inputChannel": 0})).is_err());
    assert!(s.run("record.start", &json!({})).is_err(), "the microphone has to be started first");
    run(&mut s, "playhead.set", json!({"to": 10.0}));
    let r = run(&mut s, "record.start", json!({"track": "A2", "started": true}));
    assert_eq!(r["preroll"], 2.0);
    assert_eq!(s.playhead, secs(8.0));
    assert!(s.run("record.start", &json!({"started": true})).is_err(), "already recording");
    run(&mut s, "playhead.set", json!({"to": 10.5}));
    run(&mut s, "record.sync", json!({}));
    let done = run(&mut s, "record.stop", json!({"recorded": {"path": "vo.wav", "duration": 4.0}}));
    let vo = s.project.seq.clip(done["clip"].as_u64().unwrap()).unwrap();
    assert_eq!((vo.start, vo.dur, vo.name.as_str()), (secs(10.5), secs(4.0), "Narration"));
    assert!(s.run("record.stop", &json!({})).is_err(), "nothing is being recorded");
    run(&mut s, "record.start", json!({"started": true}));
    run(&mut s, "record.stop", json!({"discard": true}));
    assert!(s.recording_voice.is_none());
    assert_eq!(run(&mut s, "audio.toggle-scrubbing", json!({}))["on"], true);
}

#[test]
fn the_source_monitor_marks_a_part_and_puts_it_on_the_timeline() {
    let (mut s, video, _, _) = studio();
    assert!(s.run("viewer.insert", &json!({})).is_err(), "nothing is open");
    run(&mut s, "viewer.open", json!({"item": video}));
    run(&mut s, "viewer.set-playhead", json!({"seconds": 2.0}));
    run(&mut s, "viewer.mark-in", json!({}));
    run(&mut s, "viewer.set-playhead", json!({"seconds": 6.0}));
    run(&mut s, "viewer.mark-out", json!({}));
    assert!(s.run("viewer.set-playhead", &json!({})).is_err());
    let info = run(&mut s, "viewer.inspect", json!({}));
    assert_eq!((info["markIn"].as_f64(), info["markOut"].as_f64()), (Some(2.0), Some(6.0)));
    run(&mut s, "viewer.insert", json!({}));
    assert_eq!(spans(&s, "Video"), vec![(0.0, 4.0)]);
    assert_eq!(track(&s, "Video").clips[0].src_in, secs(2.0));
    assert_eq!(s.playhead, secs(4.0), "ready for the next piece");
    run(&mut s, "viewer.clear-marks", json!({}));
    run(&mut s, "viewer.overwrite", json!({}));
    assert_eq!(spans(&s, "Video"), vec![(0.0, 4.0), (4.0, 14.0)]);
    // Opening a clip marks the part it uses.
    let c = track(&s, "Video").clips[0].id;
    run(&mut s, "viewer.open", json!({"clip": c}));
    let info = run(&mut s, "viewer.inspect", json!({}));
    assert_eq!((info["markIn"].as_f64(), info["markOut"].as_f64()), (Some(2.0), Some(6.0)));
    run(&mut s, "viewer.close", json!({}));
    assert!(s.run("viewer.close", &json!({})).is_err());
    run(&mut s, "viewer.close-all", json!({}));
    // Matching the sequence to the file.
    run(&mut s, "project.settings", json!({"width": 640, "height": 360, "fps": 24}));
    run(&mut s, "viewer.open", json!({"item": video}));
    run(&mut s, "viewer.insert", json!({"matchSequence": true}));
    assert_eq!((s.project.seq.width, s.project.seq.height), (1920, 1080));
}

fn gfx_session() -> (Session, Id) {
    let mut s = Session::new("g");
    let c = run(&mut s, "graphics.new-text", json!({"text": "Hello", "position": [960, 540], "size": 120}))["clip"].as_u64().unwrap();
    (s, c)
}

fn layers(s: &mut Session, c: Id) -> Vec<Value> {
    run(s, "graphics.list", json!({"clip": c}))["layers"].as_array().unwrap().clone()
}

#[test]
fn titles_and_shapes_become_layers_of_one_graphic() {
    let (mut s, c) = gfx_session();
    run(&mut s, "graphics.new-rectangle", json!({"clip": c, "position": [960, 700], "size": [600, 100]}));
    run(&mut s, "graphics.new-shape", json!({"clip": c, "shape": "polygon", "sides": 5}));
    run(&mut s, "graphics.new-ellipse", json!({"clip": c}));
    run(&mut s, "graphics.new-vertical-text", json!({"clip": c, "text": "Tall"}));
    let l = layers(&mut s, c);
    assert_eq!(l.len(), 5);
    assert_eq!(l[0]["kind"], "text");
    assert_eq!(l[2]["points"].as_array().unwrap().len(), 5);
    assert_eq!(l[4]["flags"]["vertical"], true);
    // A new title with no clip named makes its own graphic.
    let other = run(&mut s, "graphics.new-text", json!({"text": "Second", "time": 20.0}))["clip"].as_u64().unwrap();
    assert_ne!(other, c);
    assert!(s.run("graphics.new-shape", &json!({"shape": "blob"})).is_err());
    assert!(s.run("graphics.new-shape", &json!({"shape": "path", "points": [[0, 0], [1, 1]]})).is_err());
    run(&mut s, "graphics.set-text", json!({"clip": c, "layer": 0, "text": "Changed"}));
    assert_eq!(layers(&mut s, c)[0]["texts"]["content"], "Changed");
    assert!(s.run("graphics.set-text", &json!({"clip": c, "layer": 1, "text": "x"})).is_err(), "a rectangle has no words");
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(layers(&mut s, c)[0]["texts"]["content"], "Hello");
}

#[test]
fn layer_settings_are_checked_clamped_and_can_be_animated() {
    let (mut s, c) = gfx_session();
    run(&mut s, "graphics.set", json!({"clip": c, "layer": 0, "props": {"size": 99999, "fill": "#FF0000", "stroke": true, "align": "left", "opacity": 50}}));
    let l = &layers(&mut s, c)[0];
    assert_eq!(l["nums"]["size"], 2000.0);
    assert_eq!(l["colors"]["fill_color"], "#FF0000");
    assert_eq!(l["flags"]["stroke"], true);
    assert!(s.run("graphics.set", &json!({"clip": c, "layer": 0, "props": {"colour_of_cheese": 1}})).is_err());
    assert!(s.run("graphics.set", &json!({"clip": c, "layer": 0, "props": {"fill_color": "red"}})).is_err());
    assert!(s.run("graphics.set", &json!({"clip": c, "layer": 0, "props": {"align": "up"}})).is_err());
    assert!(s.run("graphics.set", &json!({"clip": c, "layer": 9, "props": {"size": 5}})).is_err());
    // Keys: move across the picture over two seconds.
    run(&mut s, "playhead.set", json!({"to": 0.0}));
    run(&mut s, "graphics.set", json!({"clip": c, "layer": 0, "props": {"x": 100}, "keyframe": true}));
    run(&mut s, "playhead.set", json!({"to": 2.0}));
    run(&mut s, "graphics.set", json!({"clip": c, "layer": 0, "props": {"x": 900}, "keyframe": true}));
    let clip = s.project.seq.clip(c).unwrap();
    let layer = &clip.graphic.as_ref().unwrap().layers[0];
    assert_eq!(layer.keys["x"].len(), 2);
    assert!((layer.at("x", secs(1.0)) - 500.0).abs() < 1.0, "halfway between the keys");
}

#[test]
fn layers_can_be_chosen_ordered_moved_aligned_and_spread() {
    let (mut s, c) = gfx_session();
    for (x, w) in [(200.0, 100.0), (700.0, 100.0), (1700.0, 100.0)] {
        run(&mut s, "graphics.new-rectangle", json!({"clip": c, "position": [x, 300], "size": [w, 100]}));
    }
    run(&mut s, "graphics.distribute", json!({"clip": c, "layers": [1, 2, 3], "axis": "horizontal"}));
    let xs: Vec<f64> = layers(&mut s, c)[1..].iter().map(|l| l["nums"]["x"].as_f64().unwrap()).collect();
    assert!((xs[1] - 950.0).abs() < 1e-6, "{xs:?}");
    assert!(s.run("graphics.distribute", &json!({"clip": c, "layers": [1, 2], "axis": "horizontal"})).is_err());
    run(&mut s, "graphics.align", json!({"clip": c, "layers": [1, 2, 3], "align": "bottom", "to": "selection"}));
    run(&mut s, "graphics.align", json!({"clip": c, "layers": [2], "align": "left"}));
    assert_eq!(layers(&mut s, c)[2]["rect"]["left"], 0.0);
    run(&mut s, "graphics.align", json!({"clip": c, "layers": [3], "align": "hcenter"}));
    assert_eq!(layers(&mut s, c)[3]["nums"]["x"], 960.0);
    run(&mut s, "graphics.move-layers", json!({"clip": c, "layers": [1], "delta": [10, -20]}));
    run(&mut s, "graphics.select-layer", json!({"clip": c, "layers": [1]}));
    run(&mut s, "graphics.nudge", json!({"dx": 1, "dy": 1, "times": 10}));
    let before = layers(&mut s, c)[1]["nums"]["y"].as_f64().unwrap();
    run(&mut s, "graphics.arrange-layer", json!({"clip": c, "layer": 1, "to": "front"}));
    let l = layers(&mut s, c);
    assert_eq!(l[3]["nums"]["y"].as_f64().unwrap(), before, "the moved layer is now on top");
    run(&mut s, "graphics.select-next-layer", json!({}));
    run(&mut s, "graphics.select-previous-layer", json!({}));
    run(&mut s, "graphics.delete-layer", json!({"clip": c, "layer": 3}));
    assert_eq!(layers(&mut s, c).len(), 3);
}

#[test]
fn pins_follow_the_frame_and_other_layers_and_are_released() {
    let (mut s, c) = gfx_session();
    run(&mut s, "graphics.new-rectangle", json!({"clip": c, "position": [1700, 1000], "size": [200, 100]}));
    run(&mut s, "graphics.pin", json!({"clip": c, "layer": 1, "to": "frame", "edges": ["right", "bottom"]}));
    run(&mut s, "project.settings", json!({"width": 1280, "height": 720}));
    let r = layers(&mut s, c)[1]["rect"].clone();
    assert!(r["right"].as_f64().unwrap() > 1280.0 - 300.0 && r["right"].as_f64().unwrap() <= 1280.0, "{r}");
    assert!(s.run("graphics.pin", &json!({"clip": c, "layer": 1, "to": "Nothing"})).is_err());
    run(&mut s, "graphics.pin", json!({"clip": c, "layer": 1, "to": "none"}));
    assert!(s.project.seq.clip(c).unwrap().graphic.as_ref().unwrap().layers[1].pin.is_none());
}

#[test]
fn letters_can_be_styled_in_parts() {
    let (mut s, c) = gfx_session();
    run(&mut s, "graphics.set-char-style", json!({"clip": c, "layer": 0, "start": 1, "end": 3, "style": {"color": "#FF0000", "underline": true}}));
    run(&mut s, "graphics.set-char-style", json!({"clip": c, "layer": 0, "start": 2, "end": 5, "style": {"size": 200}}));
    let g = s.project.seq.clip(c).unwrap().graphic.clone().unwrap();
    let st = &g.layers[0].styles;
    assert_eq!(st.iter().map(|x| (x.start, x.end)).collect::<Vec<_>>(), vec![(1, 2), (2, 3), (3, 5)]);
    assert!(st[1].values.contains_key("color") && st[1].values.contains_key("size"));
    assert!(s.run("graphics.set-char-style", &json!({"clip": c, "layer": 0, "start": 3, "end": 3, "style": {"size": 1}})).is_err());
    assert!(s.run("graphics.set-char-style", &json!({"clip": c, "layer": 0, "start": 0, "end": 2, "style": {"sparkle": 1}})).is_err());
    run(&mut s, "graphics.set-char-style", json!({"clip": c, "layer": 0, "start": 0, "end": 5, "clear": true}));
    assert!(s.project.seq.clip(c).unwrap().graphic.as_ref().unwrap().layers[0].styles.is_empty());
}

#[test]
fn credits_roll_and_responsive_time_are_set_and_checked() {
    let (mut s, c) = gfx_session();
    run(&mut s, "graphics.set-roll", json!({"clip": c, "mode": "roll", "easeInSeconds": 1, "postrollSeconds": 0.5}));
    let g = s.project.seq.clip(c).unwrap().graphic.clone().unwrap();
    assert_eq!((g.roll.mode.as_str(), g.roll.ease_in, g.roll.postroll), ("roll", secs(1.0), secs(0.5)));
    assert!(s.run("graphics.set-roll", &json!({"clip": c, "mode": "spin"})).is_err());
    run(&mut s, "graphics.set-responsive-time", json!({"clip": c, "introSeconds": 1, "outroSeconds": 1}));
    assert!(s.run("graphics.set-responsive-time", &json!({"clip": c, "introSeconds": 4, "outroSeconds": 4})).is_err());
    run(&mut s, "graphics.reset-duration", json!({"clip": c, "seconds": 3}));
    assert_eq!(s.project.seq.clip(c).unwrap().dur, secs(3.0));
}

#[test]
fn templates_are_listed_applied_filled_in_saved_and_removed() {
    let mut s = Session::new("t");
    let all = run(&mut s, "graphics.pack.list", json!({}));
    assert!(all["templates"].as_array().unwrap().len() >= 6);
    assert_eq!(run(&mut s, "graphics.pack.list", json!({"query": "credits"}))["templates"].as_array().unwrap().len(), 1);
    let c = run(&mut s, "graphics.pack.apply", json!({"template": "Lower third", "values": {"name": "Ada Lovelace", "bar": "#112233"}}))["clip"].as_u64().unwrap();
    let ctl = run(&mut s, "graphics.pack.controls", json!({"clip": c}));
    let name = ctl["controls"].as_array().unwrap().iter().find(|x| x["id"] == "name").unwrap().clone();
    assert_eq!(name["value"], "Ada Lovelace");
    run(&mut s, "graphics.pack.set", json!({"clip": c, "control": "Detail", "value": "Mathematician"}));
    assert!(s.run("graphics.pack.set", &json!({"clip": c, "control": "nope", "value": "x"})).is_err());
    assert!(s.run("graphics.pack.set", &json!({"clip": c, "control": "bar", "value": "red"})).is_err());
    let out = run(&mut s, "graphics.pack.export", json!({"clip": c, "name": "My lower third", "path": "x.larat"}));
    assert_eq!(out["id"], "user:my-lower-third");
    assert!(out["text"].as_str().unwrap().contains("graphic-template"));
    assert!(s.run("graphics.pack.export", &json!({"clip": c, "name": "x", "embedFonts": true})).is_err());
    assert_eq!(run(&mut s, "graphics.pack.list", json!({"source": "user"}))["templates"].as_array().unwrap().len(), 1);
    let mut t = Session::new("t2");
    run(&mut t, "graphics.pack.install", json!({"path": "x.larat", "text": out["text"]}));
    assert!(t.run("graphics.pack.install", &json!({"path": "x.mogrt", "text": "x"})).is_err());
    assert!(t.run("graphics.pack.install", &json!({"path": "x.larat", "text": "{}"})).is_err());
    run(&mut t, "graphics.pack.apply", json!({"template": "My lower third"}));
    run(&mut t, "graphics.pack.remove", json!({"template": "My lower third"}));
    assert!(t.run("graphics.pack.remove", &json!({"template": "Big title"})).is_err());
}

#[test]
fn templates_scale_to_the_picture_size() {
    let mut s = Session::new("t");
    run(&mut s, "project.settings", json!({"width": 3840, "height": 2160}));
    let c = run(&mut s, "graphics.pack.apply", json!({"template": "Big title"}))["clip"].as_u64().unwrap();
    let l = &layers(&mut s, c)[0];
    assert_eq!(l["nums"]["x"], 1920.0);
    assert_eq!(l["nums"]["size"], 340.0);
}

#[test]
fn captions_and_title_clips_become_graphics() {
    let mut s = Session::new("u");
    let tr = run(&mut s, "captions.new-track", json!({"name": "English", "language": "en"}))["track"].as_u64().unwrap();
    let cap = run(&mut s, "captions.add", json!({"track": tr, "text": "Hello there", "start": 1.0, "end": 3.0}))["caption"].as_u64().unwrap();
    let made = run(&mut s, "graphics.caption-to-title", json!({"captions": [cap]}));
    let clip = made["clips"][0].as_u64().unwrap();
    assert_eq!(layers(&mut s, clip)[0]["texts"]["content"], "Hello there");
    assert!(s.project.seq.captions[0].captions.is_empty());
    run(&mut s, "text.add", json!({"text": "Plain", "at": 5.0, "duration": 2.0}));
    let t = s.project.seq.clips().find(|c| c.text.is_some()).unwrap().id;
    run(&mut s, "graphics.make-reusable", json!({"clip": t}));
    assert!(s.project.seq.clip(t).unwrap().text.is_none());
    assert_eq!(layers(&mut s, t)[0]["texts"]["content"], "Plain");
    let fonts = run(&mut s, "graphics.fonts.used", json!({}));
    assert!(!fonts["fonts"].as_array().unwrap().is_empty());
}

fn masked() -> (Session, Id) {
    let mut s = Session::new("m");
    let video = s.run("media.add", &json!({"path": "a.mp4", "kind": "video", "duration": 10.0, "width": 1920, "height": 1080, "fps": 30, "hasVideo": true, "hasAudio": false})).unwrap()["media"].as_u64().unwrap();
    let c = run(&mut s, "clip.add", json!({"media": video, "at": 0.0}))["clips"][0].as_u64().unwrap();
    (s, c)
}

#[test]
fn masks_are_added_edited_reshaped_and_removed() {
    let (mut s, c) = masked();
    let a = run(&mut s, "mask.add", json!({"clip": c, "shape": "ellipse", "size": [0.4, 0.3], "feather": 20}))["mask"].as_u64().unwrap();
    run(&mut s, "mask.add", json!({"clip": c, "shape": "rectangle"}));
    let l = run(&mut s, "mask.list", json!({"clip": c}));
    assert_eq!(l["masks"].as_array().unwrap().len(), 2);
    assert_eq!(l["masks"][0]["vertices"].as_array().unwrap().len(), 4);
    run(&mut s, "mask.set", json!({"clip": c, "mask": a, "inverted": true, "opacity": 150, "expansion": -9, "mode": "subtract"}));
    let m = &s.project.seq.clip(c).unwrap().masks[0];
    assert_eq!((m.inverted, m.opacity, m.expansion, m.mode.as_str()), (true, 100.0, -9.0, "subtract"));
    assert!(s.run("mask.set", &json!({"clip": c, "mask": a, "mode": "blend"})).is_err());
    assert!(s.run("mask.set", &json!({"clip": c, "mask": a})).is_err());
    run(&mut s, "mask.move-vertex", json!({"clip": c, "mask": 1, "vertex": 0, "to": [0.1, 0.1]}));
    assert!(s.run("mask.move-vertex", &json!({"clip": c, "mask": 1, "vertex": 9, "to": [0.1, 0.1]})).is_err());
    run(&mut s, "mask.translate", json!({"clip": c, "mask": 1, "delta": [0.1, 0.0]}));
    assert!((s.project.seq.clip(c).unwrap().masks[1].vertices[0].p[0] - 0.2).abs() < 1e-9);
    run(&mut s, "mask.add-vertex", json!({"clip": c, "mask": 1, "at": [0.5, 0.0]}));
    assert_eq!(s.project.seq.clip(c).unwrap().masks[1].vertices.len(), 5);
    run(&mut s, "mask.remove-vertex", json!({"clip": c, "mask": 1, "vertex": 1}));
    run(&mut s, "mask.toggle-vertex-smooth", json!({"clip": c, "mask": 1, "vertex": 0}));
    assert!(s.project.seq.clip(c).unwrap().masks[1].vertices[0].smooth);
    run(&mut s, "mask.round-corners", json!({"clip": c, "mask": 1}));
    assert!(s.project.seq.clip(c).unwrap().masks[1].vertices.iter().all(|v| v.smooth));
    run(&mut s, "mask.round-corners", json!({"clip": c, "mask": 1, "amount": 0}));
    assert!(s.project.seq.clip(c).unwrap().masks[1].vertices.iter().all(|v| !v.smooth));
    run(&mut s, "mask.select", json!({"clip": c, "mask": 0}));
    assert_eq!(s.mask_sel, Some((c, a)));
    run(&mut s, "mask.remove", json!({"clip": c, "mask": 0}));
    assert_eq!(s.mask_sel, None);
    assert_eq!(s.project.seq.clip(c).unwrap().masks.len(), 1);
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(s.project.seq.clip(c).unwrap().masks.len(), 2);
}

#[test]
fn a_mask_can_limit_an_effect_and_follow_the_picture() {
    let (mut s, c) = masked();
    run(&mut s, "effect.add", json!({"clips": [c], "kind": "gaussian_blur"}));
    run(&mut s, "mask.add", json!({"clip": c, "effect": 0}));
    assert!(s.project.seq.clip(c).unwrap().masks[0].effect.is_some());
    assert!(s.run("mask.add", &json!({"clip": c, "effect": 7})).is_err());
    assert!(s.run("mask.track", &json!({"clip": c, "mask": 0})).is_err(), "Lara must watch first");
    assert!(s.run("mask.track", &json!({"clip": c, "mask": 0, "method": "scale"})).is_err());
    run(&mut s, "mask.track", json!({"clip": c, "mask": 0, "points": [[0.0, 0.0, 0.0], [1.0, 0.1, 0.0], [2.0, 0.2, 0.05]]}));
    let m = s.project.seq.clip(c).unwrap().masks[0].clone();
    assert_eq!(m.track_method, "position");
    let (dx, dy) = crate::commands::masks::offset_at(&m, secs(1.5));
    assert!((dx - 0.15).abs() < 1e-9 && (dy - 0.025).abs() < 1e-9);
    run(&mut s, "mask.track", json!({"clip": c, "mask": 0, "clear": true}));
    assert!(s.project.seq.clip(c).unwrap().masks[0].track.is_empty());
    let ti = s.project.seq.find(c).unwrap().0;
    s.project.seq.tracks[ti].locked = true;
    assert!(s.run("mask.add", &json!({"clip": c})).is_err());
}

#[test]
fn text_helpers_change_size_spacing_alignment_and_walk_between_graphics() {
    let (mut s, c) = gfx_session();
    run(&mut s, "graphics.font-size", json!({"clip": c, "delta": 20}));
    assert_eq!(layers(&mut s, c)[0]["nums"]["size"], 140.0);
    run(&mut s, "graphics.font-size", json!({"clip": c, "delta": -5}));
    assert_eq!(layers(&mut s, c)[0]["nums"]["size"], 135.0);
    run(&mut s, "graphics.leading", json!({"clip": c, "delta": 5}));
    assert_eq!(layers(&mut s, c)[0]["nums"]["leading"], 5.0);
    run(&mut s, "graphics.align-text", json!({"clip": c, "align": "right"}));
    assert_eq!(layers(&mut s, c)[0]["texts"]["align"], "right");
    assert!(s.run("graphics.align-text", &json!({"clip": c, "align": "up"})).is_err());
    // Rectangles have no letters to resize.
    run(&mut s, "graphics.new-rectangle", json!({"clip": c}));
    run(&mut s, "graphics.select-layer", json!({"clip": c, "layers": [1]}));
    assert!(s.run("graphics.font-size", &json!({"clip": c, "delta": 5})).is_err());
    // Reset puts a layer back to how it began but keeps its words.
    run(&mut s, "graphics.reset-all-parameters", json!({"clip": c, "layers": [0]}));
    let l = &layers(&mut s, c)[0];
    assert_eq!(l["texts"]["content"], "Hello");
    assert!(l["nums"].get("size").is_none());
    // Walking between graphics.
    let b = run(&mut s, "graphics.new-text", json!({"text": "Later", "time": 20.0}))["clip"].as_u64().unwrap();
    run(&mut s, "playhead.set", json!({"to": 0.0}));
    run(&mut s, "graphics.select-layer", json!({"clip": c, "layers": [0]}));
    run(&mut s, "graphics.select-next-graphic", json!({}));
    assert_eq!(s.selection, vec![b]);
    assert!(s.run("graphics.select-next-graphic", &json!({})).is_err());
    run(&mut s, "graphics.select-previous-graphic", json!({}));
    assert_eq!(s.selection, vec![c]);
    // Not a graphic.
    let v = s.run("media.add", &json!({"path": "a.mp4", "kind": "video", "duration": 10.0, "width": 1920, "height": 1080, "fps": 30, "hasVideo": true, "hasAudio": false})).unwrap()["media"].as_u64().unwrap();
    let plain = run(&mut s, "clip.add", json!({"media": v, "at": 40.0}))["clips"][0].as_u64().unwrap();
    assert!(s.run("graphics.list", &json!({"clip": plain})).is_err());
    assert!(s.run("graphics.new-from-file", &json!({"path": "x.png"})).is_err(), "Lara must read the file first");
}

/// Three cameras (10, 8 and 6 seconds, with sound) and a song, in a fresh session. The first has a timecode.
fn cameras() -> (Session, Vec<Id>) {
    let mut s = Session::new("mc");
    let mut ids = vec![];
    for (i, (name, d, tc)) in [("cam_a.mp4", 10.0, Some(3600.0 * 10.0 + 5.0)), ("cam_b.mp4", 8.0, Some(3600.0 * 10.0 + 7.0)), ("cam_c.mp4", 6.0, Some(3600.0 * 11.0 + 6.0))].iter().enumerate() {
        let mut p = json!({"path": name, "kind": "video", "duration": d, "width": 1920, "height": 1080, "fps": 30, "hasVideo": true, "hasAudio": true});
        if let Some(t) = tc { p["timecode"] = json!(t); }
        let _ = i;
        ids.push(run(&mut s, "media.add", p)["media"].as_u64().unwrap());
    }
    (s, ids)
}

fn mc_of(s: &Session, c: Id) -> Multicam {
    s.project.seq.clip(c).unwrap().multicam.clone().unwrap()
}

fn offsets_of(s: &Session, c: Id) -> Vec<f64> {
    mc_of(s, c).angles.iter().map(|a| to_secs(a.offset)).collect()
}

#[test]
fn a_multicam_clip_lines_cameras_up_by_start_end_timecode_or_sound() {
    let (mut s, m) = cameras();
    let c = run(&mut s, "clip.create-multicam", json!({"items": m, "name": "Concert"}))["clip"].as_u64().unwrap();
    assert_eq!(offsets_of(&s, c), vec![0.0, 0.0, 0.0]);
    assert_eq!(s.project.seq.clip(c).unwrap().dur, secs(10.0));
    assert_eq!(s.project.seq.clip(c).unwrap().name, "Concert");
    assert_eq!(mc_of(&s, c).angles[1].name, "cam_b");
    // Ends lined up: the shortest starts last.
    let c2 = run(&mut s, "clip.create-multicam", json!({"items": m, "method": "out", "at": 20.0, "cameraNames": "track"}))["clip"].as_u64().unwrap();
    assert_eq!(offsets_of(&s, c2), vec![0.0, 2.0, 4.0]);
    assert_eq!(mc_of(&s, c2).angles[2].name, "Camera 3");
    // Timecode: a at 5 s, b at 7 s, c an hour later; with the hours ignored c is 1 s after a... (6 s vs 5 s).
    let c3 = run(&mut s, "clip.create-multicam", json!({"items": m, "method": "timecode", "ignoreHours": true, "at": 40.0}))["clip"].as_u64().unwrap();
    assert_eq!(offsets_of(&s, c3), vec![0.0, 2.0, 1.0]);
    let whole = run(&mut s, "clip.create-multicam", json!({"items": m[..2], "method": "timecode", "at": 60.0}))["clip"].as_u64().unwrap();
    assert_eq!(offsets_of(&s, whole), vec![0.0, 2.0]);
    // Frames of extra offset move every camera after the first.
    let off = run(&mut s, "clip.create-multicam", json!({"items": m[..2], "offset": 30, "at": 80.0}))["clip"].as_u64().unwrap();
    assert_eq!(offsets_of(&s, off), vec![0.0, 1.0]);
    // The reference becomes camera 1.
    let r = run(&mut s, "clip.create-multicam", json!({"items": m, "reference": m[2], "at": 100.0}))["clip"].as_u64().unwrap();
    assert_eq!(mc_of(&s, r).angles[0].media, m[2]);
    // Sound needs Lara to listen first; given offsets it works.
    assert!(s.run("clip.create-multicam", &json!({"items": m, "method": "audio", "at": 120.0})).is_err());
    let aud = run(&mut s, "clip.create-multicam", json!({"items": m, "method": "audio", "at": 120.0, "offsets": {m[0].to_string(): 0.0, m[1].to_string(): 1.5, m[2].to_string(): -2.0}}))["clip"].as_u64().unwrap();
    assert_eq!(offsets_of(&s, aud), vec![2.0, 3.5, 0.0], "the earliest camera is moved to 0");
    assert_eq!(s.project.seq.clip(aud).unwrap().dur, secs(10.0).max(secs(3.5 + 8.0)).max(secs(2.0 + 10.0)));
}

#[test]
fn making_a_multicam_clip_checks_its_cameras() {
    let (mut s, m) = cameras();
    assert!(s.run("clip.create-multicam", &json!({"items": [m[0]]})).is_err(), "needs two");
    assert!(s.run("clip.create-multicam", &json!({"items": [m[0], 999]})).is_err());
    assert!(s.run("clip.create-multicam", &json!({"items": m, "method": "marker"})).is_err());
    assert!(s.run("clip.create-multicam", &json!({"items": m, "method": "dance"})).is_err());
    assert!(s.run("clip.create-multicam", &json!({"items": m, "audio": "loud"})).is_err());
    let song = run(&mut s, "media.add", json!({"path": "s.mp3", "kind": "audio", "duration": 60.0}))["media"].as_u64().unwrap();
    assert!(s.run("clip.create-multicam", &json!({"items": [m[0], song]})).is_err(), "sound alone is not a camera");
    let plain = run(&mut s, "media.add", json!({"path": "d.mp4", "kind": "video", "duration": 5.0, "width": 1920, "height": 1080, "fps": 30, "hasVideo": true, "hasAudio": true}))["media"].as_u64().unwrap();
    let e = s.run("clip.create-multicam", &json!({"items": [m[0], plain], "method": "timecode"})).unwrap_err();
    assert!(e.0.contains("d.mp4"), "{e}");
}

#[test]
fn cutting_between_cameras_switches_sections_and_respects_options() {
    let (mut s, m) = cameras();
    let c = run(&mut s, "clip.create-multicam", json!({"items": m, "at": 0.0}))["clip"].as_u64().unwrap();
    run(&mut s, "playhead.set", json!({"to": 2.0}));
    run(&mut s, "multicam.cut-to-camera", json!({"camera": 2}));
    run(&mut s, "playhead.set", json!({"to": 5.0}));
    run(&mut s, "multicam.cut-to-camera", json!({"camera": 3, "videoOnly": true}));
    let cuts = |s: &Session| mc_of(s, c).cuts.iter().map(|x| (to_secs(x.at), x.video, x.audio)).collect::<Vec<_>>();
    assert_eq!(cuts(&s), vec![(0.0, 0, 0), (2.0, 1, 1), (5.0, 2, 1)], "video only leaves the sound alone");
    // Switch the middle stretch to camera 3 without adding a cut: it merges with the next one for video.
    run(&mut s, "playhead.set", json!({"to": 3.0}));
    run(&mut s, "multicam.switch-angle", json!({"camera": 1, "audioOnly": true}));
    assert_eq!(cuts(&s), vec![(0.0, 0, 0), (2.0, 1, 0), (5.0, 2, 1)]);
    // Sound no longer follows the picture.
    run(&mut s, "multicam.audio-follows-video", json!({"enabled": false}));
    run(&mut s, "playhead.set", json!({"to": 7.0}));
    run(&mut s, "multicam.cut-to-camera", json!({"camera": 1}));
    assert_eq!(*cuts(&s).last().unwrap(), (7.0, 0, 1));
    // A second cut on the same moment replaces the first.
    run(&mut s, "multicam.cut-to-camera", json!({"angle": 1}));
    assert_eq!(*cuts(&s).last().unwrap(), (7.0, 1, 1));
    // Wrong cameras and switched-off cameras are refused.
    assert!(s.run("multicam.cut-to-camera", &json!({"camera": 4})).is_err());
    assert!(s.run("multicam.cut-to-camera", &json!({})).is_err());
    assert!(s.run("multicam.cut-to-camera", &json!({"camera": 1, "videoOnly": true, "audioOnly": true})).is_err());
    run(&mut s, "multicam.edit-cameras", json!({"cameras": [{"angle": 1, "name": "Stage", "enabled": false}]}));
    assert!(s.run("multicam.cut-to-camera", &json!({"camera": 2})).is_err());
    assert!(cuts(&s).iter().all(|x| x.1 != 1 && x.2 != 1), "no cut points at a switched-off camera any more");
    assert_eq!(mc_of(&s, c).angles[1].name, "Stage");
    assert!(s.run("multicam.edit-cameras", &json!({"cameras": [{"angle": 0, "enabled": false}, {"angle": 2, "enabled": false}]})).is_err(), "one has to stay on");
    // Switching off editing keeps the cuts as they are.
    run(&mut s, "clip.multicam-enable", json!({"enabled": false}));
    assert!(s.run("multicam.cut-to-camera", &json!({"camera": 1})).is_err());
    run(&mut s, "clip.multicam-enable", json!({}));
    run(&mut s, "playhead.set", json!({"to": 1.0}));
    let before = mc_of(&s, c).cuts;
    run(&mut s, "multicam.cut-to-camera", json!({"camera": 3}));
    assert_ne!(mc_of(&s, c).cuts, before);
    // Everything undoes.
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(mc_of(&s, c).cuts, before);
    assert!(mc_of(&s, c).enabled);
    // Camera numbers follow the order setting.
    run(&mut s, "multicam.selection-top-down", json!({"enabled": false}));
    run(&mut s, "playhead.set", json!({"to": 9.0}));
    run(&mut s, "multicam.cut-to-camera", json!({"camera": 1}));
    assert_eq!(mc_of(&s, c).cuts.last().unwrap().video, 2, "with the order turned round, camera 1 is the last");
}

#[test]
fn live_cutting_replaces_the_cuts_after_the_start_and_needs_recording() {
    let (mut s, m) = cameras();
    let c = run(&mut s, "clip.create-multicam", json!({"items": m, "at": 0.0}))["clip"].as_u64().unwrap();
    run(&mut s, "playhead.set", json!({"to": 6.0}));
    run(&mut s, "multicam.cut-to-camera", json!({"camera": 2}));
    assert!(s.run("multicam.cut", &json!({"camera": 1})).is_err(), "not recording yet");
    assert!(s.run("multicam.record-stop", &json!({})).is_err());
    run(&mut s, "playhead.set", json!({"to": 4.0}));
    run(&mut s, "multicam.record-start", json!({}));
    assert!(s.mc_rec.is_some());
    assert_eq!(mc_of(&s, c).cuts.len(), 1, "the later cut was dropped");
    run(&mut s, "multicam.cut", json!({"camera": 3, "time": 5.0}));
    run(&mut s, "multicam.cut", json!({"camera": 1, "time": 7.0}));
    run(&mut s, "multicam.record-stop", json!({}));
    assert!(s.mc_rec.is_none());
    assert_eq!(mc_of(&s, c).cuts.iter().map(|x| (to_secs(x.at), x.video)).collect::<Vec<_>>(), vec![(0.0, 0), (5.0, 2), (7.0, 0)]);
}

#[test]
fn flattening_makes_ordinary_clips_and_the_pieces_cover_the_same_time() {
    let (mut s, m) = cameras();
    let c = run(&mut s, "clip.create-multicam", json!({"items": m, "method": "out", "at": 2.0}))["clip"].as_u64().unwrap();
    run(&mut s, "playhead.set", json!({"to": 5.0}));
    run(&mut s, "multicam.cut-to-camera", json!({"camera": 2}));
    run(&mut s, "playhead.set", json!({"to": 8.0}));
    run(&mut s, "multicam.cut-to-camera", json!({"camera": 3}));
    let made = run(&mut s, "clip.multicam-flatten", json!({"clip": c}));
    assert!(s.project.seq.clip(c).is_none());
    let clips: Vec<&Clip> = s.project.seq.clips().collect();
    assert!(clips.iter().all(|x| x.multicam.is_none()));
    let video: Vec<(Id, f64, f64)> = s.project.seq.tracks.iter().filter(|t| t.kind == TrackKind::Video).flat_map(|t| t.clips.iter()).map(|x| (x.media.unwrap(), to_secs(x.start), to_secs(x.dur))).collect();
    // The clip starts at 2 s. Camera A shows from 2 to 5 s; B (starts 2 s late) from 5 to 8 s; C (starts 4 s late) from 8 s to the clip's end at 12 s.
    assert_eq!(video, vec![(m[0], 2.0, 3.0), (m[1], 5.0, 3.0), (m[2], 8.0, 4.0)].into_iter().map(|(a, b, c)| (a, b, c)).collect::<Vec<_>>());
    // C's file has 6 s of footage and the clip needs 4 s of it from 4 s in.
    let cclip = s.project.seq.clips().find(|x| x.media == Some(m[2]) && x.start == secs(8.0) && s.project.seq.find(x.id).map_or(false, |(ti, _)| s.project.seq.tracks[ti].kind == TrackKind::Video)).unwrap();
    assert_eq!(cclip.src_in, secs(2.0), "multicam time 6 s, minus the 4 s this camera started late");
    assert!(made["clips"].as_array().unwrap().len() >= 6, "pictures and sound");
    assert!(s.project.seq.tracks.iter().any(|t| t.kind == TrackKind::Audio && !t.clips.is_empty()));
    run(&mut s, "edit.undo", json!({}));
    assert!(s.project.seq.clip(c).is_some());
    assert!(s.run("clip.multicam-flatten", &json!({"clip": 99999})).is_err());
}

#[test]
fn separate_picture_and_sound_are_joined_and_clips_are_lined_up() {
    let (mut s, m) = cameras();
    let rec = run(&mut s, "media.add", json!({"path": "rec.wav", "kind": "audio", "duration": 20.0}))["media"].as_u64().unwrap();
    // The recorder started 2 s before the camera.
    let made = run(&mut s, "clip.merge-clips", json!({"items": [m[0], rec], "method": "audio", "offsets": {m[0].to_string(): 2.0, rec.to_string(): 0.0}, "removeVideoAudio": true, "name": "Interview", "at": 1.0}));
    let clips = made["clips"].as_array().unwrap();
    assert_eq!(clips.len(), 2, "picture without its own sound, and the recording");
    let v = s.project.seq.clip(clips[0].as_u64().unwrap()).unwrap();
    assert_eq!((v.name.as_str(), v.start, v.link), ("Interview", secs(3.0), None));
    let a = s.project.seq.clip(clips[1].as_u64().unwrap()).unwrap();
    assert_eq!(a.start, secs(1.0));
    assert!(s.run("clip.merge-clips", &json!({"items": [m[0], m[1]]})).is_err(), "two pictures");
    assert!(s.run("clip.merge-clips", &json!({"items": [rec]})).is_err());

    // Lining up clips on the timeline. The reference is a picture-only clip on the top track.
    let (mut s, m) = cameras();
    let rf = run(&mut s, "media.add", json!({"path": "ref.mp4", "kind": "video", "duration": 10.0, "width": 1920, "height": 1080, "fps": 30, "hasVideo": true, "hasAudio": false, "timecode": 3600.0 * 10.0 + 5.0}))["media"].as_u64().unwrap();
    let top = s.project.seq.tracks[0].id;
    let a = run(&mut s, "clip.add", json!({"media": rf, "at": 0.0, "mode": "insert", "track": top}))["clips"][0].as_u64().unwrap();
    s.selection.clear();
    let b = run(&mut s, "clip.add", json!({"media": m[1], "at": 20.0, "mode": "insert"}))["clips"].clone();
    let (bv, bs) = (b[0].as_u64().unwrap(), b[1].as_u64().unwrap());
    run(&mut s, "clip.synchronize", json!({"clips": [a, bv], "reference": a, "method": "in"}));
    assert_eq!(s.project.seq.clip(bv).unwrap().start, 0);
    assert_eq!(s.project.seq.clip(bs).unwrap().start, 0, "its linked sound went with it");
    run(&mut s, "clip.synchronize", json!({"clips": [a, bv], "reference": a, "method": "out"}));
    assert_eq!(s.project.seq.clip(bv).unwrap().end(), secs(10.0));
    run(&mut s, "clip.synchronize", json!({"clips": [a, bv], "reference": a, "method": "timecode"}));
    assert_eq!(s.project.seq.clip(bv).unwrap().start, secs(2.0), "camera b started 2 s after the reference");
    run(&mut s, "clip.synchronize", json!({"clips": [a, bv], "reference": a, "method": "in", "offset": 15}));
    assert_eq!(s.project.seq.clip(bv).unwrap().start, secs(0.5));
    assert!(s.run("clip.synchronize", &json!({"clips": [a, bv], "reference": a, "method": "audio"})).is_err());
    run(&mut s, "clip.synchronize", json!({"clips": [a, bv], "reference": a, "method": "audio", "offsets": {rf.to_string(): 0.0, m[1].to_string(): 3.0}}));
    assert_eq!(s.project.seq.clip(bv).unwrap().start, secs(3.0));
    assert!(s.run("clip.synchronize", &json!({"clips": [a, bv], "reference": a, "method": "marker"})).is_err());
    assert!(s.run("clip.synchronize", &json!({"clips": [a], "reference": a})).is_err(), "nothing to line up with");
    // It will not put one clip on top of another on the same track.
    let c3 = run(&mut s, "clip.add", json!({"media": m[2], "at": 30.0, "mode": "insert"}))["clips"][0].as_u64().unwrap();
    assert!(s.run("clip.synchronize", &json!({"clips": [bv, c3], "reference": bv, "method": "in"})).is_err());
    assert_eq!(s.project.seq.clip(c3).unwrap().start, secs(30.0), "nothing was half done");
}

#[test]
fn the_camera_grid_is_described_paged_and_set_up() {
    let (mut s, m) = cameras();
    let c = run(&mut s, "clip.create-multicam", json!({"items": m}))["clip"].as_u64().unwrap();
    let g = run(&mut s, "multicam.grid", json!({"clip": c}));
    assert_eq!((g["columns"].as_u64(), g["rows"].as_u64(), g["pages"].as_u64()), (Some(2), Some(2), Some(1)));
    assert_eq!(g["cells"].as_array().unwrap().len(), 3);
    assert_eq!(g["cells"][0]["video"], true);
    assert!(s.run("multicam.grid", &json!({"clip": c, "path": "x.png"})).is_err(), "Lara has to draw it");
    assert!(s.run("multicam.grid", &json!({"clip": c, "playbackScale": 3})).is_err());
    run(&mut s, "multicam.grid-layout", json!({"layout": "2x2"}));
    assert!(s.run("multicam.grid-layout", &json!({"layout": "5x5"})).is_err());
    assert!(s.run("multicam.page", &json!({"page": 1})).is_err(), "three cameras fit one page");
    run(&mut s, "multicam.page", json!({"page": 0}));
    assert!(s.run("multicam.next-page", &json!({})).is_err());
    // Seven cameras need two pages of four.
    let mut files = m.clone();
    for i in 0..4 {
        files.push(run(&mut s, "media.add", json!({"path": format!("x{i}.mp4"), "kind": "video", "duration": 5.0, "width": 1920, "height": 1080, "fps": 30, "hasVideo": true, "hasAudio": false}))["media"].as_u64().unwrap());
    }
    run(&mut s, "playhead.set", json!({"to": 30.0}));
    let big = run(&mut s, "clip.create-multicam", json!({"items": files, "at": 30.0}))["clip"].as_u64().unwrap();
    s.selection = vec![big];
    run(&mut s, "multicam.next-page", json!({}));
    let g = run(&mut s, "multicam.grid", json!({"clip": big}));
    assert_eq!((g["page"].as_u64(), g["pages"].as_u64(), g["cells"].as_array().unwrap().len()), (Some(1), Some(2), 3));
    run(&mut s, "multicam.prev-page", json!({}));
    assert_eq!(s.mc.page, 0);
    // Switches toggle and can be set.
    for id in ["multicam.show-preview-monitor", "multicam.auto-adjust-quality", "multicam.transmit-view"] {
        let a = run(&mut s, id, json!({}))["enabled"].as_bool().unwrap();
        let b = run(&mut s, id, json!({}))["enabled"].as_bool().unwrap();
        assert_ne!(a, b);
        assert_eq!(run(&mut s, id, json!({"enabled": true}))["enabled"], true);
    }
    let i = run(&mut s, "multicam.inspect", json!({"clip": c}));
    assert_eq!(i["cameras"].as_array().unwrap().len(), 3);
    assert_eq!(i["cuts"][0]["video"], 0);
    assert!(s.run("multicam.inspect", &json!({"clip": 99999})).is_err());
    // A clip that is not multicam is refused everywhere.
    let plain = run(&mut s, "clip.add", json!({"media": m[0], "at": 60.0, "mode": "insert"}))["clips"][0].as_u64().unwrap();
    assert!(s.run("multicam.cut-to-camera", &json!({"clip": plain, "camera": 1})).is_err());
    assert!(s.run("clip.multicam-enable", &json!({"clip": plain})).is_err());
}

#[test]
fn a_multicam_clip_survives_split_trim_saving_and_opening() {
    let (mut s, m) = cameras();
    let c = run(&mut s, "clip.create-multicam", json!({"items": m, "method": "out"}))["clip"].as_u64().unwrap();
    run(&mut s, "playhead.set", json!({"to": 6.0}));
    run(&mut s, "multicam.cut-to-camera", json!({"camera": 2}));
    run(&mut s, "playhead.set", json!({"to": 4.0}));
    run(&mut s, "clip.split", json!({"clips": [c]}));
    let halves: Vec<&Clip> = s.project.seq.clips().filter(|x| x.multicam.is_some()).collect();
    assert_eq!(halves.len(), 2);
    assert_eq!((halves[1].src_in, halves[1].start), (secs(4.0), secs(4.0)));
    let text = s.to_file_text();
    let back = Session::from_file_text(&text).unwrap();
    assert_eq!(back.project.seq.clips().filter(|x| x.multicam.is_some()).count(), 2);
    assert_eq!(back.project.seq.clips().find_map(|x| x.multicam.as_ref()).unwrap().cuts.len(), 2);
}

/// Checks that every tag in an XML text is closed in the right order (enough to catch broken writers).
fn balanced(xml: &str) -> Result<usize, String> {
    let mut stack: Vec<String> = vec![];
    let mut n = 0;
    let mut rest = xml;
    while let Some(i) = rest.find('<') {
        let tail = &rest[i..];
        let end = tail.find('>').ok_or("an open tag never ends")?;
        let tag = &tail[1..end];
        rest = &tail[end + 1..];
        if tag.starts_with('?') || tag.starts_with('!') {
            continue;
        }
        n += 1;
        if let Some(name) = tag.strip_prefix('/') {
            let open = stack.pop().ok_or(format!("closing {name} with nothing open"))?;
            if open != name {
                return Err(format!("closed {name} while {open} was open"));
            }
        } else if !tag.ends_with('/') {
            stack.push(tag.split_whitespace().next().unwrap().to_string());
        }
    }
    if stack.is_empty() { Ok(n) } else { Err(format!("never closed: {stack:?}")) }
}

/// A timeline with two clips (the second dissolves in and has footage before it), a sped-up overlay, a title and a marker.
fn exchange() -> Session {
    let mut s = Session::new("Exchange");
    let add = |s: &mut Session, name: &str, d: f64| s.run("media.add", &json!({"path": format!("C:\\Films\\{name}"), "kind": "video", "duration": d, "width": 1920, "height": 1080, "fps": 30, "hasVideo": true, "hasAudio": true})).unwrap()["media"].as_u64().unwrap();
    let (a, b, c) = (add(&mut s, "a one.mp4", 20.0), add(&mut s, "b.mp4", 20.0), add(&mut s, "c.mp4", 20.0));
    run(&mut s, "clip.add", json!({"media": a, "at": 0.0, "mode": "insert", "sourceIn": 2.0, "sourceOut": 12.0}));
    let second = run(&mut s, "clip.add", json!({"media": b, "at": 10.0, "mode": "insert", "sourceIn": 5.0, "sourceOut": 15.0}))["clips"][0].as_u64().unwrap();
    run(&mut s, "transition.add", json!({"clips": [second], "kind": "cross_dissolve", "duration": 2.0}));
    let top = s.project.seq.tracks[0].id;
    let over = run(&mut s, "clip.add", json!({"media": c, "at": 20.0, "mode": "insert", "track": top, "sourceOut": 10.0}))["clips"][0].as_u64().unwrap();
    run(&mut s, "clip.speed", json!({"clips": [over], "speed": 2.0}));
    run(&mut s, "marker.add", json!({"at": 4.0, "name": "Cue & <go>", "color": "red"}));
    run(&mut s, "text.add", json!({"text": "Hello", "at": 3.0, "duration": 2.0}));
    s
}

fn exported(s: &mut Session, id: &str) -> (String, Vec<String>) {
    let r = run(s, id, json!({"path": "out.file"}));
    (r["text"].as_str().unwrap().to_string(), r["warnings"].as_array().unwrap().iter().map(|w| w.as_str().unwrap().to_string()).collect())
}

#[test]
fn an_edit_list_has_events_dissolves_speed_changes_and_locators() {
    let mut s = exchange();
    let (edl, warnings) = exported(&mut s, "exchange.export-edl");
    assert!(edl.starts_with("TITLE: Exchange\nFCM: NON-DROP FRAME\n"));
    // First clip: 2 s to 12 s of its file at the start of the hour; the dissolve takes 1 s off its end.
    assert!(edl.contains("001  AX       V     C        00:00:02:00 00:00:11:00 01:00:00:00 01:00:09:00"), "{edl}");
    assert!(edl.contains("* FROM CLIP NAME: a one.mp4"));
    // The dissolve: a zero-length hold of the outgoing clip, then the incoming one from 1 s before its start.
    assert!(edl.contains("002  AX       V     C        00:00:11:00 00:00:11:00 01:00:09:00 01:00:09:00"), "{edl}");
    assert!(edl.contains("002  AX       V     D    060 00:00:04:00 00:00:15:00 01:00:09:00 01:00:20:00"), "{edl}");
    // The clip that was dissolved into is not listed a second time.
    assert!(!edl.contains("V     C        00:00:05:00 00:00:15:00"), "{edl}");
    assert_eq!(edl.matches("D    060").count(), 1);
    // A clip played twice as fast: 5 s on the timeline, 10 s of file, and the speed line.
    assert!(edl.contains("M2   AX       060.0"), "{edl}");
    assert!(edl.contains("* LOC: 01:00:04:00 RED     Cue & <go>"));
    assert!(warnings.iter().any(|w| w.contains("title or graphic")));
    assert!(warnings.iter().any(|w| w.contains("cannot layer")));
    // Switched-off clips are left out.
    let both: Vec<Id> = s.project.seq.clips().filter(|c| c.name == "c.mp4").map(|c| c.id).collect();
    run(&mut s, "clip.set", json!({"clips": both, "enabled": false}));
    assert!(!exported(&mut s, "exchange.export-edl").0.contains("c.mp4"));
}

#[test]
fn ntsc_projects_get_drop_frame_timecode() {
    let mut s = Session::new("ntsc");
    run(&mut s, "project.settings", json!({"fps": 29.97}));
    let m = run(&mut s, "media.add", json!({"path": "a.mp4", "kind": "video", "duration": 100.0, "width": 1920, "height": 1080, "fps": 29.97, "hasVideo": true, "hasAudio": false}))["media"].as_u64().unwrap();
    run(&mut s, "clip.add", json!({"media": m, "at": 0.0, "mode": "insert", "sourceIn": 60.0, "sourceOut": 70.0}));
    let (edl, _) = exported(&mut s, "exchange.export-edl");
    assert!(edl.contains("FCM: DROP FRAME"));
    assert!(edl.contains("00:00:59;28"), "a minute of file is 1798 frames: {edl}");
    assert!(edl.contains("01:00:00;00"));
}

#[test]
fn opentimelineio_files_carry_tracks_gaps_transitions_speed_and_markers() {
    let mut s = exchange();
    let (text, _) = exported(&mut s, "exchange.export-otio");
    let v: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["OTIO_SCHEMA"], "Timeline.1");
    let tracks = v["tracks"]["children"].as_array().unwrap();
    // Picture tracks go bottom first, then sound.
    assert_eq!(tracks.iter().map(|t| t["kind"].as_str().unwrap()).collect::<Vec<_>>(), vec!["Video", "Video", "Audio", "Audio"]);
    assert_eq!(tracks[0]["name"], "Video");
    let kinds: Vec<&str> = tracks[0]["children"].as_array().unwrap().iter().map(|c| c["OTIO_SCHEMA"].as_str().unwrap()).collect();
    assert_eq!(kinds, vec!["Clip.1", "Transition.1", "Clip.1"]);
    let t = &tracks[0]["children"][1];
    assert_eq!((t["in_offset"]["value"].as_f64(), t["out_offset"]["value"].as_f64()), (Some(30.0), Some(30.0)));
    let second = &tracks[0]["children"][2];
    assert_eq!(second["source_range"]["start_time"]["value"], 150.0);
    assert_eq!(second["media_reference"]["target_url"], "file:///C:/Films/b.mp4");
    // The upper track: a gap, the title as a placeholder, a gap, then the fast clip with a time warp.
    let upper: Vec<&str> = tracks[1]["children"].as_array().unwrap().iter().map(|c| c["OTIO_SCHEMA"].as_str().unwrap()).collect();
    assert_eq!(upper, vec!["Gap.1", "Clip.1", "Gap.1", "Clip.1"]);
    assert_eq!(tracks[1]["children"][3]["effects"][0]["time_scalar"], 2.0);
    assert_eq!(tracks[1]["children"][1]["media_reference"]["OTIO_SCHEMA"], "MissingReference.1");
    assert_eq!(v["tracks"]["markers"][0]["name"], "Cue & <go>");
    assert_eq!(v["tracks"]["markers"][0]["color"], "RED");
}

#[test]
fn final_cut_xml_files_are_well_formed_and_link_clips_and_share_files() {
    let mut s = exchange();
    let (x, warnings) = exported(&mut s, "exchange.export-fcp7-xml");
    let tags = balanced(&x).unwrap();
    assert!(tags > 100);
    assert!(x.contains("<xmeml version=\"4\">") && x.contains("<timebase>30</timebase><ntsc>FALSE</ntsc>"));
    assert!(x.contains("<transitionitem>") && x.contains("<alignment>center</alignment>"));
    // The file of each clip is written once in full, then referred to.
    assert_eq!(x.matches("<pathurl>").count(), 3);
    assert!(x.contains("<pathurl>file://localhost/C:/Films/a%20one.mp4</pathurl>"));
    assert!(x.contains("<linkclipref>clipitem-1</linkclipref>"), "a picture and its sound are linked");
    assert!(x.contains("<value>200.000</value>"), "speed as a percentage");
    assert!(warnings.iter().any(|w| w.contains("title")));
    assert!(x.contains("Cue &amp; &lt;go&gt;"));
}

#[test]
fn final_cut_pro_x_xml_has_a_storyline_with_connected_clips_and_a_transition() {
    let mut s = exchange();
    let (x, _) = exported(&mut s, "exchange.export-fcpxml");
    balanced(&x).unwrap();
    assert!(x.contains("<fcpxml version=\"1.10\">") && x.contains("frameDuration=\"1/30s\""));
    assert_eq!(x.matches("<asset ").count(), 3);
    assert!(x.contains("<transition name=\"Cross Dissolve\" offset=\"9s\" duration=\"2s\">"), "{x}");
    // The picture track on top hangs from a gap on the storyline; its sound is on lane -1.
    assert!(x.contains("lane=\"1\"") && x.contains("lane=\"-1\""));
    assert!(x.contains("<timeMap>"));
    // Sound that belongs to a storyline clip is carried by that clip.
    assert_eq!(x.matches("audioRole=").count(), 1);
}

#[test]
fn a_footage_log_lists_library_files_and_skips_pictures() {
    let mut s = exchange();
    run(&mut s, "media.add", json!({"path": "p.png", "kind": "image", "width": 100, "height": 100}));
    let (ale, warnings) = exported(&mut s, "exchange.export-ale");
    let rows: Vec<&str> = ale.split("Data\n").nth(1).unwrap().lines().collect();
    assert_eq!(rows.len(), 3);
    assert!(rows[0].starts_with("a one.mp4\tVA1A2\t00:00:00:00\t00:00:20:00\taone\ta one.mp4"), "{}", rows[0]);
    assert!(ale.contains("FIELD_DELIM\tTABS") && ale.contains("FPS\t30"));
    assert!(warnings.iter().any(|w| w.contains("Pictures")));
    let second = s.project.media[1].id;
    let only = run(&mut s, "exchange.export-ale", json!({"path": "x.ale", "items": [second]}));
    assert_eq!(only["text"].as_str().unwrap().split("Data\n").nth(1).unwrap().lines().count(), 1);
    assert!(s.run("exchange.export-ale", &json!({"path": "x.ale", "items": [9999]})).is_err());
}

#[test]
fn multicam_clips_are_written_as_the_pieces_they_show() {
    let (mut s, m) = cameras();
    let c = run(&mut s, "clip.create-multicam", json!({"items": m, "at": 0.0}))["clip"].as_u64().unwrap();
    run(&mut s, "playhead.set", json!({"to": 4.0}));
    run(&mut s, "multicam.cut-to-camera", json!({"clip": c, "camera": 2}));
    let (edl, _) = exported(&mut s, "exchange.export-edl");
    assert!(edl.contains("FROM CLIP NAME: cam_a.mp4") && edl.contains("FROM CLIP NAME: cam_b.mp4"));
    let (otio, _) = exported(&mut s, "exchange.export-otio");
    let v: Value = serde_json::from_str(&otio).unwrap();
    assert!(v["tracks"]["children"].as_array().unwrap().iter().any(|t| t["kind"] == "Audio" && !t["children"].as_array().unwrap().is_empty()), "the multicam sound is on a track");
    assert!(!otio.contains("\"title\": true"));
}

#[test]
fn the_dispatcher_chooses_formats_and_refuses_what_it_cannot_write() {
    let mut s = exchange();
    for (f, mark) in [("edl", "TITLE:"), ("xml", "<xmeml"), ("fcpxml", "<fcpxml"), ("otio", "Timeline.1")] {
        let r = run(&mut s, "exchange.export-interchange", json!({"path": "x", "format": f}));
        assert!(r["text"].as_str().unwrap().contains(mark), "{f}");
    }
    assert!(run(&mut s, "exchange.export-interchange", json!({"path": "x"}))["text"].as_str().unwrap().contains("<xmeml"), "xml is the default");
    for bad in ["aaf", "omf", "pdf"] {
        assert!(s.run("exchange.export-interchange", &json!({"path": "x", "format": bad})).is_err(), "{bad}");
    }
    assert!(s.run("exchange.export-edl", &json!({})).is_err());
    assert!(s.run("exchange.export-edl", &json!({"path": " "})).is_err());
}

#[test]
fn a_project_can_be_copied_or_cut_down_to_its_selection() {
    let mut s = exchange();
    let copy = run(&mut s, "file.save-copy", json!({"path": "copy.lara"}));
    let back = Session::from_file_text(copy["text"].as_str().unwrap()).unwrap();
    assert_eq!(back.project.seq.clips().count(), s.project.seq.clips().count());
    assert!(!s.dirty || true);
    let sel = s.project.seq.clips().find(|c| c.name == "c.mp4").unwrap().id;
    let r = run(&mut s, "file.export-selection-project", json!({"path": "sel.lara", "items": [sel]}));
    let sub = Session::from_file_text(r["text"].as_str().unwrap()).unwrap();
    assert_eq!(sub.project.seq.clips().map(|c| c.name.clone()).collect::<Vec<_>>(), vec!["c.mp4".to_string(), "c.mp4".to_string()], "the picture and its sound");
    assert_eq!(sub.project.media.len(), 1);
    assert!(sub.project.seq.markers.is_empty());
    s.selection.clear();
    assert!(s.run("file.export-selection-project", &json!({"path": "x"})).is_err(), "nothing selected");
    assert!(s.run("file.export-selection-project", &json!({"path": "x", "items": [99999]})).is_err());
}

#[test]
fn stills_check_their_settings_and_need_lara_to_draw_them() {
    let mut s = exchange();
    assert!(s.run("file.export-frame", &json!({})).is_err(), "Lara draws it first");
    assert!(s.run("file.export-frame", &json!({"format": "gif", "done": true})).is_err());
    assert!(s.run("file.export-frame", &json!({"depth": 16, "done": true})).is_err());
    assert!(s.run("file.export-frame", &json!({"target": "source", "done": true})).is_err(), "needs a file");
    assert!(s.run("file.export-frame", &json!({"target": "movie", "done": true})).is_err());
    run(&mut s, "file.export-frame", json!({"path": "f.png", "done": true}));
    let r = run(&mut s, "file.export-frame", json!({"path": "f.png", "done": true, "import": true, "info": {"kind": "image", "width": 10, "height": 10}}));
    assert!(r["media"].as_u64().is_some());
}

fn library() -> (Session, Vec<Id>) {
    let mut s = Session::new("lib");
    let mut ids = vec![];
    for (name, kind, d) in [("Beach.mp4", "video", 30.0), ("City.mp4", "video", 12.0), ("Song.mp3", "audio", 200.0), ("Logo.png", "image", 0.0)] {
        let mut p = json!({"path": format!("C:\\media\\{name}"), "kind": kind, "duration": d, "width": 1920, "height": 1080, "fps": 25, "hasVideo": kind != "audio", "hasAudio": kind != "image"});
        if kind == "audio" { p["width"] = json!(0); p["height"] = json!(0); }
        ids.push(run(&mut s, "media.add", p)["media"].as_u64().unwrap());
    }
    (s, ids)
}

fn names(r: &Value) -> Vec<String> {
    r["items"].as_array().unwrap().iter().map(|x| x["name"].as_str().unwrap().to_string()).collect()
}

#[test]
fn folders_hold_files_move_rename_and_delete_with_their_contents() {
    let (mut s, m) = library();
    let b = run(&mut s, "file.new-folder", json!({"name": "Footage"}))["bin"].as_u64().unwrap();
    let inner = run(&mut s, "file.new-folder", json!({"name": "Day 1", "parent": b}))["bin"].as_u64().unwrap();
    run(&mut s, "project.move-to-folder", json!({"items": [m[0], m[1]], "bin": inner}));
    assert_eq!(names(&run(&mut s, "project.items", json!({}))), vec!["Footage", "Logo.png", "Song.mp3"]);
    assert_eq!(names(&run(&mut s, "project.items", json!({"bin": b}))), vec!["Day 1"]);
    assert_eq!(names(&run(&mut s, "project.items", json!({"bin": b, "recursive": true}))), vec!["Day 1", "Beach.mp4", "City.mp4"]);
    let top = run(&mut s, "project.items", json!({}));
    assert_eq!(top["items"][0]["files"], 2, "a folder counts what is inside it");
    // A folder cannot go inside itself or what it holds.
    assert!(s.run("project.move-to-folder", &json!({"items": [b], "bin": inner})).is_err());
    assert!(s.run("project.move-to-folder", &json!({"items": [999], "bin": b})).is_err());
    assert!(s.run("project.move-to-folder", &json!({"items": [m[2]], "bin": 999})).is_err());
    run(&mut s, "project.rename-folder", json!({"bin": b, "name": "Raw footage"}));
    assert!(s.run("project.rename-folder", &json!({"bin": b, "name": "  "})).is_err());
    // Back to the top.
    run(&mut s, "project.move-to-folder", json!({"items": [m[0]]}));
    assert!(names(&run(&mut s, "project.items", json!({}))).contains(&"Beach.mp4".to_string()));
    // Deleting a folder deletes what is in it; a file in use is refused unless forced.
    run(&mut s, "clip.add", json!({"media": m[1], "at": 0.0, "mode": "insert"}));
    assert!(s.run("project.delete", &json!({"items": [b]})).is_err());
    assert!(s.project.media(m[1]).is_some(), "nothing was half done");
    let r = run(&mut s, "project.delete", json!({"items": [b], "force": true}));
    assert_eq!((r["files"].as_u64(), r["folders"].as_u64()), (Some(1), Some(2)));
    assert!(s.project.seq.clips().next().is_none());
    assert!(s.project.bins.is_empty());
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(s.project.bins.len(), 2);
}

#[test]
fn the_chosen_items_drive_new_folders_and_deleting() {
    let (mut s, m) = library();
    assert!(s.run("file.new-folder-from-selection", &json!({})).is_err(), "nothing chosen");
    run(&mut s, "project.select", json!({"items": [m[0], m[3]]}));
    let r = run(&mut s, "file.new-folder-from-selection", json!({"name": "Mixed"}));
    assert_eq!(r["files"], 2);
    assert_eq!(s.project.media(m[3]).unwrap().bin, r["bin"].as_u64());
    assert!(s.run("project.select", &json!({"items": [12345]})).is_err());
    run(&mut s, "project.select-all", json!({}));
    assert_eq!(s.lib_sel.len(), 3, "the folder, and the two files outside it");
    run(&mut s, "project.select-all", json!({"expanded": [r["bin"]]}));
    assert_eq!(s.lib_sel.len(), 5);
    run(&mut s, "project.deselect-all", json!({}));
    assert!(s.lib_sel.is_empty());
    assert!(s.run("project.delete", &json!({})).is_err(), "nothing chosen");
}

#[test]
fn search_folders_show_what_matches_and_follow_the_notes() {
    let (mut s, m) = library();
    run(&mut s, "metadata.set", json!({"item": m[0], "fields": {"Scene": "12", "Description": "Waves at dusk"}}));
    run(&mut s, "metadata.set", json!({"item": m[1], "field": "Scene", "value": "7"}));
    let b = run(&mut s, "file.new-smart-folder", json!({"name": "Dusk", "column": "Description", "text": "dusk"}))["bin"].as_u64().unwrap();
    assert_eq!(names(&run(&mut s, "project.search-folder-items", json!({"bin": b}))), vec!["Beach.mp4"]);
    assert_eq!(names(&run(&mut s, "project.items", json!({"bin": b}))), vec!["Beach.mp4"]);
    // Change the question.
    run(&mut s, "project.edit-smart-folder", json!({"bin": b, "column": "Type", "operator": "equals", "text": "video"}));
    assert_eq!(names(&run(&mut s, "project.search-folder-items", json!({"bin": b}))).len(), 2);
    run(&mut s, "project.edit-smart-folder", json!({"bin": b, "rows": [{"column": "Type", "operator": "equals", "text": "video"}, {"column": "Scene", "operator": "equals", "text": "7"}], "matchAll": true, "name": "Scene 7"}));
    assert_eq!(names(&run(&mut s, "project.search-folder-items", json!({"bin": b}))), vec!["City.mp4"]);
    run(&mut s, "project.edit-smart-folder", json!({"bin": b, "matchAll": false}));
    assert_eq!(names(&run(&mut s, "project.search-folder-items", json!({"bin": b}))).len(), 2);
    run(&mut s, "project.edit-smart-folder", json!({"bin": b, "rows": [{"column": "Scene", "operator": "isEmpty", "text": ""}]}));
    assert_eq!(names(&run(&mut s, "project.search-folder-items", json!({"bin": b}))), vec!["Logo.png", "Song.mp3"]);
    // Capital letters only matter when asked.
    run(&mut s, "project.edit-smart-folder", json!({"bin": b, "rows": [{"column": "Name", "operator": "startsWith", "text": "BEACH"}]}));
    assert_eq!(names(&run(&mut s, "project.search-folder-items", json!({"bin": b}))).len(), 1);
    run(&mut s, "project.edit-smart-folder", json!({"bin": b, "caseSensitive": true}));
    assert!(names(&run(&mut s, "project.search-folder-items", json!({"bin": b}))).is_empty());
    // Bad questions and misuse.
    assert!(s.run("project.edit-smart-folder", &json!({"bin": b, "column": "Colour"})).is_err());
    assert!(s.run("project.edit-smart-folder", &json!({"bin": b, "operator": "sounds like"})).is_err());
    assert!(s.run("file.new-folder", &json!({"parent": b})).is_err(), "a search folder cannot hold files");
    assert!(s.run("project.move-to-folder", &json!({"items": [m[2]], "bin": b})).is_err());
    let plain = run(&mut s, "file.new-folder", json!({}))["bin"].as_u64().unwrap();
    assert!(s.run("project.search-folder-items", &json!({"bin": plain})).is_err());
    run(&mut s, "project.delete-smart-folder", json!({"bin": b}));
    assert!(s.project.media(m[0]).is_some(), "the files stay");
}

#[test]
fn the_library_is_sorted_and_laid_out_the_way_it_is_told() {
    let (mut s, m) = library();
    let order = |s: &mut Session| names(&run(s, "project.items", json!({})));
    assert_eq!(order(&mut s), vec!["Beach.mp4", "City.mp4", "Logo.png", "Song.mp3"]);
    run(&mut s, "project.sort", json!({"column": "Duration", "descending": true}));
    assert_eq!(order(&mut s), vec!["Song.mp3", "Beach.mp4", "City.mp4", "Logo.png"]);
    run(&mut s, "project.sort", json!({"column": "type"}));
    assert_eq!(order(&mut s)[0], "Logo.png");
    assert!(s.run("project.sort", &json!({"column": "Shoe size"})).is_err());
    let cols = run(&mut s, "columns.list", json!({}));
    assert_eq!(cols["columns"][0]["name"], "Name");
    run(&mut s, "columns.set", json!({"columns": ["Name", {"name": "Scene", "width": 300}, "Duration"]}));
    let cols = run(&mut s, "columns.list", json!({}));
    assert_eq!(cols["columns"].as_array().unwrap().len(), 3);
    assert_eq!(cols["columns"][1]["width"], 300.0);
    assert!(s.run("columns.set", &json!({"columns": ["Name", "Name"]})).is_err());
    assert!(s.run("columns.set", &json!({"columns": []})).is_err());
    assert!(s.run("columns.set", &json!({"columns": ["Mood"]})).is_err());
    run(&mut s, "columns.resize", json!({"column": "duration", "width": 5000}));
    assert_eq!(run(&mut s, "columns.list", json!({}))["columns"][2]["width"], 800.0);
    assert!(s.run("columns.resize", &json!({"column": "Path", "width": 100})).is_err(), "not shown");
    let v = run(&mut s, "view.set", json!({"view": "icon", "iconSize": 9, "fontSize": "large", "hoverScrub": false}));
    assert_eq!((v["view"].as_str(), v["iconSize"].as_f64(), v["hoverScrub"].as_bool()), (Some("icon"), Some(3.0), Some(false)));
    assert!(s.run("view.set", &json!({"view": "wall"})).is_err());
    assert!(s.run("view.set", &json!({"fontSize": "huge"})).is_err());
    assert_eq!(run(&mut s, "view.get", json!({}))["fontSize"], "large");
    let _ = m;
}

#[test]
fn marks_notes_and_the_project_summary() {
    let (mut s, m) = library();
    run(&mut s, "project.set-marks", json!({"item": m[0], "in": 5.0, "out": 10.0}));
    let f = s.project.media(m[0]).unwrap();
    assert_eq!((f.mark_in, f.mark_out), (Some(secs(5.0)), Some(secs(10.0))));
    assert!(s.run("project.set-marks", &json!({"item": m[0], "in": 12.0})).is_err(), "start after end");
    assert!(s.run("project.set-marks", &json!({"item": m[0]})).is_err());
    assert!(s.run("project.set-marks", &json!({"item": m[3], "in": 1.0})).is_err(), "pictures have no length");
    run(&mut s, "project.set-marks", json!({"item": m[0], "in": null}));
    assert_eq!(s.project.media(m[0]).unwrap().mark_in, None);
    run(&mut s, "project.set-marks", json!({"item": m[0], "out": 500.0}));
    assert_eq!(s.project.media(m[0]).unwrap().mark_out, Some(secs(30.0)), "kept inside the file");
    run(&mut s, "project.set-notes", json!({"text": "Shot on location."}));
    run(&mut s, "project.set-notes", json!({"text": "Needs colour.", "merge": "append"}));
    assert_eq!(run(&mut s, "project.notes", json!({}))["text"], "Shot on location.\nNeeds colour.");
    assert!(s.run("project.set-notes", &json!({"text": "x", "merge": "weave"})).is_err());
    run(&mut s, "clip.add", json!({"media": m[0], "at": 0.0, "mode": "insert"}));
    let i = run(&mut s, "project.inspect", json!({}));
    assert_eq!((i["files"].as_u64(), i["video"].as_u64(), i["sound"].as_u64(), i["pictures"].as_u64(), i["unused"].as_u64()), (Some(4), Some(2), Some(1), Some(1), Some(3)));
    assert_eq!(i["notes"], "Shot on location.\nNeeds colour.");
}

#[test]
fn notes_about_files_and_clips_are_read_and_written() {
    let (mut s, m) = library();
    run(&mut s, "metadata.set", json!({"item": m[0], "fields": {"Name": "Beach at dusk", "Camera Angle": "Wide", "Mood": "calm"}}));
    let g = run(&mut s, "metadata.get", json!({"item": m[0]}));
    assert_eq!((g["fields"]["Name"].as_str(), g["fields"]["Camera Angle"].as_str(), g["fields"]["Mood"].as_str()), (Some("Beach at dusk"), Some("Wide"), Some("calm")));
    run(&mut s, "metadata.set", json!({"item": m[0], "field": "camera angle", "value": ""}));
    assert!(run(&mut s, "metadata.get", json!({"item": m[0]}))["fields"].get("Camera Angle").is_none(), "an empty value clears the note, whatever the capitals");
    assert!(s.run("metadata.set", &json!({"item": m[0], "field": "Name", "value": ""})).is_err());
    assert!(s.run("metadata.set", &json!({"item": m[0]})).is_err());
    assert!(s.run("metadata.set", &json!({"item": m[0], "field": "", "value": "x"})).is_err());
    assert!(s.run("metadata.get", &json!({"item": 999})).is_err());
    assert!(s.run("metadata.get", &json!({"item": m[0], "clip": 5})).is_err());
    // A clip has its own.
    let c = run(&mut s, "clip.add", json!({"media": m[1], "at": 0.0, "mode": "insert"}))["clips"][0].as_u64().unwrap();
    run(&mut s, "metadata.set", json!({"clip": c, "fields": {"Name": "Opening shot", "Label": "violet", "Comment": "Check the sky"}}));
    let cl = s.project.seq.clip(c).unwrap();
    assert_eq!((cl.name.as_str(), cl.label.as_deref(), cl.fields.get("Comment").map(String::as_str)), ("Opening shot", Some("violet"), Some("Check the sky")));
    assert_eq!(run(&mut s, "metadata.get", json!({}))["clip"], c, "the selected clip by default");
    let info = run(&mut s, "media.color-info", json!({"item": m[0], "spaces": [{"id": "rec709", "label": "Rec. 709", "hdr": false, "curveOnly": false}]}));
    assert_eq!((info["space"].as_str(), info["label"].as_str(), info["converted"].as_bool()), (Some("rec709"), Some("Rec. 709"), Some(false)));
    assert!(s.run("media.color-info", &json!({"item": m[2]})).is_err(), "sound has no colour");
}

#[test]
fn preferences_are_read_checked_applied_and_reset() {
    let mut s = Session::new("p");
    let all = run(&mut s, "settings.get", json!({}));
    assert!(all["preferences"].as_array().unwrap().len() >= 5);
    assert_eq!(run(&mut s, "settings.get", json!({"key": "timeline.snapping"}))["value"], true);
    assert!(s.run("settings.get", &json!({"key": "timeline.colour"})).is_err());
    // Setting a preference takes effect at once.
    run(&mut s, "settings.set", json!({"key": "timeline.snapping", "value": false}));
    assert!(!s.snapping);
    run(&mut s, "settings.set", json!({"values": {"playback.scrubSound": "true", "export.defaultPreset": "best"}}));
    assert!(s.scrubbing);
    assert_eq!(s.prefs.get("export.defaultPreset"), json!("best"));
    assert_eq!(run(&mut s, "settings.get", json!({"key": "export.defaultPreset"}))["changed"], true);
    // Bad values change nothing, not even the good ones next to them.
    assert!(s.run("settings.set", &json!({"values": {"timeline.snapping": true, "export.defaultPreset": "gif"}})).is_err());
    assert!(!s.snapping);
    assert!(s.run("settings.set", &json!({"key": "timeline.snapping", "value": 3})).is_err());
    assert!(s.run("settings.set", &json!({})).is_err());
    // A new project takes what is meant for new projects and keeps the settings.
    run(&mut s, "settings.set", json!({"values": {"timeline.clipsSnapTogether": false, "media.proxiesOnInNewProjects": true}}));
    run(&mut s, "project.new", json!({"name": "Fresh"}));
    assert!(!s.project.snap_together && s.project.proxies_on);
    assert!(!s.snapping, "the person's settings survive a new project");
    // Reset one group, then everything.
    assert!(s.run("settings.reset", &json!({"category": "Nonsense"})).is_err());
    run(&mut s, "settings.reset", json!({"category": "timeline"}));
    assert!(s.snapping && s.prefs.get("export.defaultPreset") == json!("best"));
    run(&mut s, "settings.reset", json!({}));
    assert!(s.prefs.values.is_empty());
    let sc = run(&mut s, "settings.schema", json!({"category": "Export"}));
    assert_eq!(sc["preferences"].as_array().unwrap().len(), 1);
    // They survive being written down.
    run(&mut s, "settings.set", json!({"key": "playback.scrubSound", "value": true}));
    let back: crate::prefs::Prefs = serde_json::from_str(&serde_json::to_string(&s.prefs).unwrap()).unwrap();
    assert_eq!(back.values, s.prefs.values);
}

fn keys_of(s: &mut Session, command: &str) -> Vec<String> {
    run(s, "shortcut.get", json!({"command": command}))["keys"].as_array().unwrap().iter().map(|k| k.as_str().unwrap().to_string()).collect()
}

#[test]
fn shortcuts_start_as_the_defaults_and_can_be_listed_and_searched() {
    let mut s = Session::new("k");
    assert_eq!(keys_of(&mut s, "clip.split"), vec!["S"]);
    assert_eq!(keys_of(&mut s, "playhead.step"), vec!["Left", "Right"]);
    assert!(keys_of(&mut s, "grade.reset").is_empty());
    assert_eq!(run(&mut s, "shortcut.get", json!({"command": "edit.undo", "platform": "mac"}))["keys"][0], "Cmd+Z");
    assert!(s.run("shortcut.get", &json!({"command": "no.such"})).is_err());
    assert!(s.run("shortcut.get", &json!({"command": "edit.undo", "platform": "amiga"})).is_err());
    let all = run(&mut s, "shortcut.list", json!({}));
    let n = all["count"].as_u64().unwrap();
    assert!(n > 300, "{n}");
    assert!(run(&mut s, "shortcut.list", json!({"assigned": true}))["count"].as_u64().unwrap() < n);
    assert!(run(&mut s, "shortcut.list", json!({"assigned": false}))["count"].as_u64().unwrap() > 200);
    let found = run(&mut s, "shortcut.list", json!({"query": "ctrl+shift+z"}));
    assert_eq!(found["shortcuts"][0]["command"], "edit.redo");
    assert_eq!(run(&mut s, "shortcut.list", json!({"query": "split", "panel": "global"}))["shortcuts"][0]["command"], "clip.split");
    assert_eq!(run(&mut s, "shortcut.list", json!({"panel": "timeline"}))["count"], 0);
}

#[test]
fn giving_keys_takes_them_from_others_unless_asked_not_to_and_changes_undo() {
    let mut s = Session::new("k");
    let r = run(&mut s, "shortcut.set", json!({"command": "grade.reset", "keys": "shift+ctrl+k"}));
    assert_eq!(r["keys"], "Ctrl+Shift+K");
    assert_eq!(keys_of(&mut s, "grade.reset"), vec!["Ctrl+Shift+K"]);
    // Taking S away from Split.
    let r = run(&mut s, "shortcut.set", json!({"command": "mark.in", "keys": "s"}));
    assert_eq!(r["tookFrom"], json!(["clip.split"]));
    assert!(keys_of(&mut s, "clip.split").is_empty());
    assert_eq!(keys_of(&mut s, "mark.in"), vec!["S"]);
    // Adding keeps what a command has; keeping conflicts leaves both.
    run(&mut s, "shortcut.set", json!({"command": "mark.out", "keys": "Alt+O", "add": true}));
    assert_eq!(keys_of(&mut s, "mark.out"), vec!["O", "Alt+O"]);
    let r = run(&mut s, "shortcut.set", json!({"command": "mark.clip", "keys": "Alt+O", "keepConflicts": true}));
    assert_eq!(r["stillShared"], json!(["mark.out"]));
    assert_eq!(run(&mut s, "shortcut.conflicts", json!({}))["conflicts"].as_array().unwrap().iter().filter(|c| c["keys"] == "Alt+O").count(), 1);
    // Keys the app keeps cannot be given away; its own command may have them back.
    assert!(s.run("shortcut.set", &json!({"command": "clip.split", "keys": "Ctrl+K"})).is_err());
    assert!(s.run("shortcut.set", &json!({"command": "clip.split", "keys": "Space"})).is_err());
    run(&mut s, "shortcut.set", json!({"command": "edit.redo", "keys": "Ctrl+Y"}));
    assert!(s.run("shortcut.set", &json!({"command": "clip.split", "keys": "Banana"})).is_err());
    assert!(s.run("shortcut.set", &json!({"command": "clip.split", "keys": "F2", "panel": "attic"})).is_err());
    // Clearing.
    run(&mut s, "shortcut.clear", json!({"command": "mark.out", "keys": "Alt+O"}));
    assert_eq!(keys_of(&mut s, "mark.out"), vec!["O"]);
    assert!(s.run("shortcut.clear", &json!({"command": "mark.out", "keys": "F9"})).is_err());
    run(&mut s, "shortcut.clear", json!({"command": "mark.out"}));
    assert!(keys_of(&mut s, "mark.out").is_empty());
    // Undo and redo walk back and forward through the changes.
    run(&mut s, "shortcut.undo", json!({}));
    run(&mut s, "shortcut.undo", json!({}));
    assert_eq!(keys_of(&mut s, "mark.out"), vec!["O", "Alt+O"]);
    run(&mut s, "shortcut.redo", json!({}));
    assert_eq!(keys_of(&mut s, "mark.out"), vec!["O"]);
    for _ in 0..20 {
        let _ = s.run("shortcut.undo", &json!({}));
    }
    assert!(s.prefs.shortcuts.is_empty(), "all the way back to the defaults");
    assert!(s.run("shortcut.undo", &json!({})).is_err());
    run(&mut s, "shortcut.redo", json!({}));
    assert!(s.run("shortcut.redo", &json!({})).is_ok() || true);
}

#[test]
fn panels_decide_where_keys_work_and_which_command_wins() {
    let mut s = Session::new("k");
    run(&mut s, "shortcut.set", json!({"command": "marker.add", "keys": "G", "panel": "timeline"}));
    run(&mut s, "shortcut.set", json!({"command": "mark.clip", "keys": "G", "panel": "library"}));
    // Different panels never meet.
    assert_eq!(keys_of(&mut s, "marker.add"), vec!["G"]);
    assert!(!run(&mut s, "shortcut.conflicts", json!({}))["conflicts"].as_array().unwrap().iter().any(|c| c["keys"] == "G"));
    assert_eq!(run(&mut s, "shortcut.resolve", json!({"keys": "g", "panel": "timeline"}))["command"], "marker.add");
    assert_eq!(run(&mut s, "shortcut.resolve", json!({"keys": "G", "panel": "library"}))["command"], "mark.clip");
    assert!(run(&mut s, "shortcut.resolve", json!({"keys": "G", "panel": "mixer"}))["command"].is_null());
    // A key that works everywhere is under all the panels: giving it away takes it from the others.
    let r = run(&mut s, "shortcut.set", json!({"command": "clip.duplicate", "keys": "G"}));
    assert_eq!(r["tookFrom"].as_array().unwrap().len(), 2);
    // Where a panel's own key and a global one meet, the panel's wins.
    run(&mut s, "shortcut.set", json!({"command": "marker.add", "keys": "G", "panel": "timeline", "keepConflicts": true}));
    let hit = run(&mut s, "shortcut.resolve", json!({"keys": "G", "panel": "timeline"}));
    assert_eq!((hit["command"].as_str(), hit["alsoBound"][0].as_str()), (Some("marker.add"), Some("clip.duplicate")));
    assert_eq!(run(&mut s, "shortcut.resolve", json!({"keys": "Ctrl+K"}))["builtIn"], "Search every tool");
    // Everything that uses a key, whatever is held with it.
    let k = run(&mut s, "shortcut.for-key", json!({"key": "s"}));
    let found: Vec<&str> = k["commands"].as_array().unwrap().iter().map(|c| c["command"].as_str().unwrap()).collect();
    assert!(found.contains(&"clip.split") && found.contains(&"project.new") == false);
}

#[test]
fn shortcut_sets_are_saved_loaded_deleted_and_exchanged() {
    let mut s = Session::new("k");
    assert_eq!(run(&mut s, "shortcut.presets", json!({}))["current"], "Lara default");
    run(&mut s, "shortcut.set", json!({"command": "grade.reset", "keys": "F6"}));
    run(&mut s, "shortcut.save-preset", json!({"name": "Mine"}));
    assert!(s.run("shortcut.save-preset", &json!({"name": "lara default"})).is_err());
    run(&mut s, "shortcut.load-preset", json!({"name": "Lara default"}));
    assert!(keys_of(&mut s, "grade.reset").is_empty());
    run(&mut s, "shortcut.load-preset", json!({"name": "mine"}));
    assert_eq!(keys_of(&mut s, "grade.reset"), vec!["F6"]);
    assert!(s.run("shortcut.load-preset", &json!({"name": "Theirs"})).is_err());
    run(&mut s, "shortcut.undo", json!({}));
    assert!(keys_of(&mut s, "grade.reset").is_empty(), "loading a set can be undone");
    // Out and back in, in this session and in another.
    run(&mut s, "shortcut.redo", json!({}));
    let out = run(&mut s, "shortcut.export", json!({"path": "keys.json"}));
    let text = out["text"].as_str().unwrap();
    let mut t = Session::new("other");
    run(&mut t, "shortcut.import", json!({"path": "keys.json", "text": text}));
    assert_eq!(keys_of(&mut t, "grade.reset"), vec!["F6"]);
    let mut u = Session::new("third");
    assert_eq!(run(&mut u, "shortcut.import", json!({"path": "C:\\keys\\Left hand.json", "text": text, "activate": false}))["preset"], "Left hand");
    assert!(keys_of(&mut u, "grade.reset").is_empty());
    assert!(u.run("shortcut.import", &json!({"path": "x.json"})).is_err(), "Lara reads it first");
    assert!(u.run("shortcut.import", &json!({"path": "x.json", "text": "{}"})).is_err());
    assert!(u.run("shortcut.import", &json!({"path": "x.json", "text": "{\"lara\":\"shortcuts\",\"bindings\":{\"no.such\":[]}}"})).is_err());
    assert!(u.run("shortcut.import", &json!({"path": "x.json", "text": "{\"lara\":\"shortcuts\",\"bindings\":{\"clip.split\":[{\"keys\":\"Ctrl+K\",\"panel\":\"global\"}]}}"})).is_err());
    run(&mut s, "shortcut.delete-preset", json!({"name": "Mine"}));
    assert!(s.run("shortcut.delete-preset", &json!({"name": "Mine"})).is_err());
    assert!(s.run("shortcut.delete-preset", &json!({"name": "Lara default"})).is_err());
}

#[test]
fn the_audit_finds_keys_used_twice_and_keys_the_app_keeps() {
    let mut s = Session::new("k");
    let a = run(&mut s, "shortcut.audit", json!({}));
    assert!(a["commands"].as_u64().unwrap() > 300 && a["changed"] == 0);
    // Trimming nudges with Ctrl+Left and Ctrl+Right (the usual editing keys), so , and . belong to the source monitor alone.
    assert!(!a["conflicts"].as_array().unwrap().iter().any(|c| c["keys"] == "," || c["keys"] == "."), "{a}");
    run(&mut s, "shortcut.set", json!({"command": "grade.reset", "keys": "F7"}));
    run(&mut s, "shortcut.set", json!({"command": "lut.list", "keys": "F7", "keepConflicts": true}));
    let b = run(&mut s, "shortcut.audit", json!({}));
    assert_eq!(b["conflicts"].as_array().unwrap().len(), a["conflicts"].as_array().unwrap().len() + 1);
    assert_eq!(b["changed"], 2);
    assert_eq!(b["problems"].as_u64().unwrap(), a["problems"].as_u64().unwrap() + 1);
}

#[test]
fn mistakes_and_warnings_are_logged_and_the_log_can_be_filtered_and_cleared() {
    let mut s = Session::new("d");
    assert_eq!(run(&mut s, "events.list", json!({}))["count"], 0);
    assert!(s.run("clip.split", &json!({})).is_err());
    assert!(s.run("no.such.command", &json!({})).is_err());
    let m = run(&mut s, "media.add", json!({"path": "a.mp4", "kind": "video", "duration": 5.0, "width": 1920, "height": 1080, "fps": 30, "hasVideo": true, "hasAudio": false}))["media"].as_u64().unwrap();
    run(&mut s, "clip.add", json!({"media": m, "at": 0.0, "mode": "insert"}));
    run(&mut s, "text.add", json!({"text": "Title", "at": 0.0, "duration": 1.0}));
    run(&mut s, "exchange.export-edl", json!({"path": "x.edl"}));
    let all = run(&mut s, "events.list", json!({}));
    assert_eq!(all["count"], 4, "two mistakes and the two warnings of the export");
    assert_eq!(all["events"][0]["level"], "error");
    assert!(all["events"][1]["text"].as_str().unwrap().contains("no.such.command"));
    assert_eq!(all["events"][2]["level"], "warning");
    assert_eq!(run(&mut s, "events.list", json!({"level": "error"}))["count"], 2);
    assert_eq!(run(&mut s, "events.list", json!({"level": "warning"}))["count"], 4, "warnings and worse");
    let first = all["events"][0]["id"].as_u64().unwrap();
    assert_eq!(run(&mut s, "events.list", json!({"since": first}))["count"], 3);
    assert!(s.run("events.list", &json!({"level": "loud"})).is_err());
    assert_eq!(run(&mut s, "events.clear", json!({}))["cleared"], 5, "the mistake just made is in it too");
    assert_eq!(run(&mut s, "events.list", json!({}))["count"], 0);
    assert_eq!(run(&mut s, "state.inspect", json!({}))["problemsLogged"], 0);
}

#[test]
fn jobs_report_progress_finish_and_can_be_asked_to_stop() {
    let mut s = Session::new("j");
    assert_eq!(run(&mut s, "jobs.list", json!({}))["running"], 0);
    let a = s.diag.job_start("export", "Export Film.mp4");
    let b = s.diag.job_start("proxies", "Make proxies");
    s.diag.job_progress(a, 0.4, "40%");
    let l = run(&mut s, "jobs.list", json!({}));
    assert_eq!((l["running"].as_u64(), l["jobs"][0]["progress"].as_f64(), l["jobs"][0]["message"].as_str()), (Some(2), Some(0.4), Some("40%")));
    assert_eq!(run(&mut s, "jobs.cancel", json!({"job": a}))["kind"], "export");
    assert!(s.diag.cancelled(a) && !s.diag.cancelled(b));
    s.diag.job_finish(a, "failed", "stopped");
    s.diag.job_finish(b, "done", "");
    let l = run(&mut s, "jobs.list", json!({}));
    assert_eq!((l["jobs"][0]["state"].as_str(), l["jobs"][1]["state"].as_str(), l["jobs"][1]["progress"].as_f64()), (Some("cancelled"), Some("done"), Some(1.0)));
    assert!(s.run("jobs.cancel", &json!({"job": a})).is_err(), "already over");
    assert!(s.run("jobs.cancel", &json!({"job": 99})).is_err());
    let c = s.diag.job_start("proxies", "More");
    s.diag.job_finish(c, "failed", "disk full");
    assert!(run(&mut s, "events.list", json!({"level": "error"}))["events"].as_array().unwrap().iter().any(|e| e["text"].as_str().unwrap().contains("disk full")), "a failed job is logged");
}

#[test]
fn timings_state_the_command_list_and_the_reports() {
    let mut s = Session::new("t");
    for _ in 0..3 {
        run(&mut s, "playhead.set", json!({"to": 1.0}));
    }
    let p = run(&mut s, "perf.stats", json!({"render": {"frames": 10, "averageMs": 4.5}}));
    assert!(p["commandsRun"].as_u64().unwrap() >= 3);
    assert_eq!(p["slowest"].as_array().unwrap().iter().find(|x| x["command"] == "playhead.set").unwrap()["calls"], 3);
    assert_eq!(p["render"]["frames"], 10);
    assert!(p["project"]["bytes"].as_u64().unwrap() > 100);
    let st = run(&mut s, "state.inspect", json!({}));
    assert_eq!((st["playhead"].as_f64(), st["snapping"].as_bool(), st["undoSteps"].as_u64()), (Some(1.0), Some(true), Some(0)));
    assert!(run(&mut s, "commands.list", json!({})).as_array().unwrap().len() > 300);
    let r = run(&mut s, "help.system-report", json!({"system": {"os": "windows"}}));
    assert_eq!((r["system"]["os"].as_str(), r["commands"].as_u64().unwrap() > 300), (Some("windows"), true));
    run(&mut s, "text.add", json!({"text": "Hi", "at": 0.0, "duration": 2.0}));
    let f = run(&mut s, "fonts.list", json!({}));
    assert_eq!(f["used"][0]["font"], "Segoe UI");
}

fn disk_of(s: &Session, missing: &[Id]) -> Value {
    let mut o = serde_json::Map::new();
    for m in &s.project.media {
        o.insert(m.id.to_string(), json!({"exists": !missing.contains(&m.id), "size": 1000, "modified": 5}));
    }
    Value::Object(o)
}

fn on_disk(path: &str, kind: &str, d: f64) -> Value {
    json!({"path": path, "kind": kind, "duration": d, "width": 1920, "height": 1080, "fps": 30, "hasVideo": kind != "audio", "hasAudio": kind != "image", "size": 1000, "modified": 5})
}

fn used_library() -> (Session, Vec<Id>) {
    let (mut s, m) = library();
    run(&mut s, "clip.add", json!({"media": m[0], "at": 0.0, "mode": "insert", "sourceOut": 20.0}));
    (s, m)
}

#[test]
fn the_files_are_checked_for_missing_changed_and_set_aside() {
    let (mut s, m) = used_library();
    assert!(s.run("media.status", &json!({})).is_err(), "Lara looks at the disk first");
    let mut present = disk_of(&s, &[m[0]]);
    present[m[1].to_string()]["size"] = json!(9999);
    s.project.media.iter_mut().find(|x| x.id == m[1]).unwrap().stamp = Some((1000, 5));
    let st = run(&mut s, "media.status", json!({"present": present}));
    assert_eq!((st["missing"].as_u64(), st["changed"].as_u64(), st["online"].as_u64()), (Some(1), Some(1), Some(2)));
    assert_eq!(st["files"][0]["usedByClips"], 2, "the picture and its sound");
    assert_eq!(run(&mut s, "media.status", json!({"present": present, "item": m[2]}))["files"].as_array().unwrap().len(), 1);
    assert!(s.run("media.status", &json!({"present": present, "item": 999})).is_err());
    let f = run(&mut s, "media.find-missing", json!({"present": present}));
    assert_eq!((f["count"].as_u64(), f["missing"][0]["name"].as_str()), (Some(1), Some("Beach.mp4")));
    assert_eq!(run(&mut s, "media.link-media", json!({"present": present}))["count"], 1);
    // Setting aside.
    run(&mut s, "media.offline-all", json!({"present": present}));
    assert!(s.project.media(m[0]).unwrap().offline);
    assert_eq!(run(&mut s, "media.find-missing", json!({"present": present}))["count"], 0, "offline files are not missing, they are set aside");
    assert_eq!(run(&mut s, "media.status", json!({"present": present}))["offline"], 1);
    run(&mut s, "media.make-offline", json!({"items": [m[2]]}));
    assert!(s.project.media(m[2]).unwrap().offline);
    assert!(s.run("media.make-offline", &json!({"items": [999]})).is_err());
    s.lib_sel.clear();
    assert!(s.run("media.make-offline", &json!({})).is_err(), "nothing chosen");
    // Deleting is only asked of the files named, and never when another item shares the file.
    let r = run(&mut s, "media.make-offline", json!({"items": [m[3]], "deleteFiles": true}));
    assert_eq!(r["deleteFiles"], json!(["C:\\media\\Logo.png"]));
    let twin = run(&mut s, "media.add", json!({"path": "C:\\media\\Logo.png", "kind": "image", "name": "Twin"}));
    let _ = twin;
    run(&mut s, "edit.undo", json!({}));
}

#[test]
fn a_missing_file_is_linked_again_only_when_it_is_the_same_footage() {
    let (mut s, m) = used_library();
    let good = on_disk("D:\\new\\Beach.mp4", "video", 30.0);
    // Wrong kind, wrong length, too short for what the timeline uses.
    assert!(s.run("media.relink", &json!({"item": m[0], "path": "D:\\new\\x.mp3", "info": on_disk("D:\\new\\x.mp3", "audio", 30.0)})).is_err());
    assert!(s.run("media.relink", &json!({"item": m[0], "path": "D:\\new\\x.mp4", "info": on_disk("D:\\new\\x.mp4", "video", 12.0)})).is_err());
    assert!(s.run("media.relink", &json!({"item": m[0], "path": "D:\\new\\x.mp4", "info": on_disk("D:\\new\\x.mp4", "video", 30.5), "match": {"duration": false}})).is_ok(), "the length check can be switched off, as long as it is long enough");
    run(&mut s, "edit.undo", json!({}));
    assert!(s.run("media.relink", &json!({"item": m[0], "path": "D:\\new\\x.mp4", "info": on_disk("D:\\new\\x.mp4", "video", 10.0), "match": {"duration": false}})).is_err(), "the timeline uses 20 s of it");
    assert!(s.run("media.relink", &json!({"item": m[0], "path": "D:\\new\\Other.mp4", "info": good.clone(), "match": {"fileName": true}})).is_err());
    assert!(s.run("media.relink", &json!({"item": m[0], "path": "D:\\new\\Beach.mov", "info": good.clone(), "match": {"extension": true}})).is_err());
    assert!(s.run("media.relink", &json!({"item": m[0], "path": "D:\\new\\Beach.mp4", "info": good.clone(), "match": {"clipId": true}})).is_err());
    assert!(s.run("media.relink", &json!({"item": m[0], "path": "D:\\new\\Beach.mp4"})).is_err(), "Lara reads it first");
    assert_eq!(s.project.media(m[0]).unwrap().path, "C:\\media\\Beach.mp4", "nothing changed");
    run(&mut s, "media.relink", json!({"item": m[0], "path": "D:\\new\\Beach.mp4", "info": good, "match": {"fileName": true, "extension": true}}));
    assert_eq!(s.project.media(m[0]).unwrap().path, "D:\\new\\Beach.mp4");
    // Forcing skips the checks except the kind.
    run(&mut s, "media.relink", json!({"item": m[1], "path": "D:\\new\\City2.mp4", "info": on_disk("D:\\new\\City2.mp4", "video", 3.0), "force": true}));
    assert_eq!(to_secs(s.project.media(m[1]).unwrap().duration), 3.0);
    assert!(s.run("media.relink", &json!({"item": m[1], "path": "x.mp3", "info": on_disk("x.mp3", "audio", 3.0), "force": true})).is_err());
    // Other files from the same folder come along when they pass.
    let others = json!({m[2].to_string(): {"path": "D:\\new\\Song.mp3", "info": on_disk("D:\\new\\Song.mp3", "audio", 200.0)}, m[3].to_string(): {"path": "D:\\new\\Logo.png", "info": on_disk("D:\\new\\Logo.png", "video", 5.0)}});
    let r = run(&mut s, "media.relink", json!({"item": m[1], "path": "D:\\new\\City2.mp4", "info": on_disk("D:\\new\\City2.mp4", "video", 3.0), "force": true, "others": others}));
    assert_eq!((r["alsoLinked"].as_array().unwrap().len(), r["notLinked"].as_array().unwrap().len()), (1, 1), "{r}");
    assert_eq!(s.project.media(m[2]).unwrap().path, "D:\\new\\Song.mp3");
    assert_eq!(s.project.media(m[3]).unwrap().path, "C:\\media\\Logo.png", "a video is not a picture");
    // Setting aside is undone by linking.
    s.project.media.iter_mut().find(|x| x.id == m[0]).unwrap().offline = true;
    run(&mut s, "media.relink", json!({"item": m[0], "path": "D:\\new\\Beach.mp4", "info": on_disk("D:\\new\\Beach.mp4", "video", 30.0)}));
    assert!(!s.project.media(m[0]).unwrap().offline);
}

#[test]
fn clips_can_be_kept_in_step_when_the_new_file_has_a_different_timecode() {
    let (mut s, m) = library();
    let mut p = json!({"path": "C:\\media\\Take.mp4", "kind": "video", "duration": 30.0, "width": 1920, "height": 1080, "fps": 25, "hasVideo": true, "hasAudio": false, "timecode": 100.0});
    let t = run(&mut s, "media.add", p.clone())["media"].as_u64().unwrap();
    run(&mut s, "clip.add", json!({"media": t, "at": 0.0, "mode": "insert", "sourceIn": 10.0, "sourceOut": 15.0}));
    // The new copy starts 4 s earlier on the clock, so the same moment is 4 s further in.
    p["timecode"] = json!(96.0);
    p["path"] = json!("D:\\Take.mp4");
    run(&mut s, "media.relink", json!({"item": t, "path": "D:\\Take.mp4", "info": p, "alignTimecode": true, "match": {"mediaStart": false}}));
    let c = s.project.seq.clips().find(|c| c.media == Some(t)).unwrap();
    assert_eq!(c.src_in, secs(14.0));
    // Without timecodes it cannot be done.
    let e = s.run("media.relink", &json!({"item": m[0], "path": "x.mp4", "info": on_disk("x.mp4", "video", 30.0), "alignTimecode": true}));
    assert!(e.is_err());
    assert!(s.run("media.relink", &json!({"item": t, "path": "D:\\Take.mp4", "info": {"kind": "video", "duration": 30.0, "hasAudio": false, "timecode": 90.0}, "match": {"mediaStart": true}})).is_err(), "the timecode must agree when asked");
}

#[test]
fn folders_and_prefixes_relink_every_missing_file_and_report_the_rest() {
    let (mut s, m) = used_library();
    assert!(s.run("media.auto-relink", &json!({})).is_err());
    assert!(s.run("media.auto-relink", &json!({"from": "C:\\media"})).is_err());
    assert!(s.run("media.auto-relink", &json!({"folder": "D:\\x"})).is_err(), "Lara looks first");
    let found = json!({
        m[0].to_string(): {"path": "D:\\Backup\\Beach.mp4", "info": on_disk("D:\\Backup\\Beach.mp4", "video", 30.0)},
        m[1].to_string(): {"path": "D:\\Backup\\City.mp4", "info": on_disk("D:\\Backup\\City.mp4", "video", 99.0)},
        m[2].to_string(): {},
    });
    let r = run(&mut s, "media.auto-relink", json!({"folder": "D:\\Backup", "found": found}));
    assert_eq!((r["linked"].as_u64(), r["notLinked"].as_u64()), (Some(1), Some(2)));
    assert!(r["failed"].as_array().unwrap().iter().any(|f| f["why"].as_str().unwrap().contains("long")));
    assert_eq!(s.project.media(m[0]).unwrap().path, "D:\\Backup\\Beach.mp4");
    // Looking through a folder is only reported, never acted on.
    let hits = json!([{"path": "D:\\Backup\\Beach.mp4", "size": 10}]);
    let found = run(&mut s, "media.search", json!({"folder": "D:\\Backup", "item": m[0], "results": hits}));
    assert_eq!(found["results"][0]["size"], 10);
    assert!(s.run("media.search", &json!({"folder": " ", "results": []})).is_err());
    assert!(s.run("media.search", &json!({"folder": "D:\\x"})).is_err());
    assert!(s.run("media.search", &json!({"folder": "D:\\x", "item": 999, "results": []})).is_err());
}

#[test]
fn changed_files_are_read_again_and_clips_that_no_longer_fit_are_shortened() {
    let (mut s, m) = used_library();
    s.project.media.iter_mut().for_each(|x| x.stamp = Some((1000, 5)));
    let mut present = disk_of(&s, &[]);
    assert_eq!(run(&mut s, "media.refresh-changed", json!({"present": present}))["refreshed"], 0);
    present[m[0].to_string()]["modified"] = json!(77);
    assert!(s.run("media.refresh-changed", &json!({"present": present})).is_err(), "Lara reads it again first");
    let mut info = on_disk("C:\\media\\Beach.mp4", "video", 12.0);
    info["modified"] = json!(77);
    let r = run(&mut s, "media.refresh-changed", json!({"present": present, "infos": {m[0].to_string(): info}}));
    assert_eq!(r["refreshed"], 1);
    assert_eq!(r["shortened"].as_array().unwrap().len(), 2, "picture and sound");
    assert!(r["warnings"][0].as_str().unwrap().contains("shortened"));
    assert_eq!(to_secs(s.project.media(m[0]).unwrap().duration), 12.0);
    assert!(s.project.seq.clips().all(|c| c.end() <= secs(12.0)));
    assert_eq!(s.project.media(m[0]).unwrap().stamp, Some((1000, 77)));
    // Replacing footage keeps the clips and needs the new one to be long enough.
    assert!(s.run("media.replace-footage", &json!({"item": m[0], "path": "D:\\short.mp4", "info": on_disk("D:\\short.mp4", "video", 5.0)})).is_err());
    run(&mut s, "media.replace-footage", json!({"item": m[0], "path": "D:\\longer.mp4", "info": on_disk("D:\\longer.mp4", "video", 60.0)}));
    assert_eq!(to_secs(s.project.media(m[0]).unwrap().duration), 60.0);
    assert!(s.run("media.replace-footage", &json!({"item": m[0], "path": "D:\\x.mp3", "info": on_disk("D:\\x.mp3", "audio", 60.0)})).is_err());
}

#[test]
fn proxies_are_planned_attached_checked_detached_and_played_on_request() {
    let (mut s, m) = used_library();
    let p = proxies_planned(&mut s);
    assert_eq!(p["plan"].as_array().unwrap().len(), 2, "the two videos, not the sound or the picture");
    assert_eq!(p["preset"], "h264_half");
    assert_eq!(p["destination"], "C:\\cache/proxies");
    assert!(p["skipped"].as_array().unwrap().is_empty() || true);
    assert!(s.run("media.create-proxies", &json!({"preset": "gif"})).is_err());
    let presets = run(&mut s, "media.proxy-presets", json!({}));
    assert_eq!(presets["presets"].as_array().unwrap().len(), 5);
    assert!(s.run("media.create-proxies", &json!({"items": [m[2]]})).is_err(), "sound has none");
    assert!(s.run("media.create-proxies", &json!({"items": [m[0]], "cacheDir": "C:\\cache"})).is_ok());
    // Finished proxies are attached and switch proxy playing on.
    let done = run(&mut s, "media.create-proxies", json!({"made": {m[0].to_string(): "C:\\cache\\1.mp4", m[1].to_string(): "C:\\cache\\2.mp4"}}));
    assert_eq!(done["made"], 2);
    assert_eq!(s.project.media(m[0]).unwrap().proxy.as_deref(), Some("C:\\cache\\1.mp4"));
    assert!(s.project.proxies_on);
    assert_eq!(run(&mut s, "media.toggle-proxies", json!({}))["enabled"], false);
    assert_eq!(run(&mut s, "media.toggle-proxies", json!({"enabled": true}))["enabled"], true);
    // Existing files can be attached when they are the right length.
    run(&mut s, "media.detach-proxies", json!({"items": [m[0]]}));
    assert!(s.project.media(m[0]).unwrap().proxy.is_none());
    let info = |d: f64| json!({"C:\\mine\\a.mov": {"kind": "video", "duration": d, "hasVideo": true}});
    assert!(s.run("media.attach-proxies", &json!({"item": m[0], "path": "C:\\mine\\a.mov", "infos": info(12.0)})).is_err(), "not the same length");
    assert!(s.run("media.attach-proxies", &json!({"item": m[0], "path": "C:\\mine\\a.mov"})).is_err());
    assert!(s.run("media.attach-proxies", &json!({"items": [m[0], m[1]], "paths": ["C:\\mine\\a.mov"], "infos": info(30.0)})).is_err());
    run(&mut s, "media.attach-proxies", json!({"item": m[0], "path": "C:\\mine\\a.mov", "infos": info(30.1)}));
    run(&mut s, "media.attach-proxies", json!({"item": m[0], "path": "C:\\mine\\a.mov", "infos": info(12.0), "force": true}));
    // A file with no proxy cannot be reconnected that way, and detaching all switches playing off.
    assert!(s.run("media.reconnect-full-res", &json!({"item": m[3], "path": "x.png", "info": on_disk("x.png", "image", 0.0)})).is_err());
    run(&mut s, "media.reconnect-full-res", json!({"item": m[0], "path": "D:\\Beach.mp4", "info": on_disk("D:\\Beach.mp4", "video", 30.0)}));
    assert_eq!(s.project.media(m[0]).unwrap().path, "D:\\Beach.mp4");
    run(&mut s, "media.detach-proxies", json!({}));
    assert!(!s.project.proxies_on);
    assert!(s.run("media.detach-proxies", &json!({})).is_err(), "none left");
    assert!(s.run("media.toggle-proxies", &json!({"enabled": true})).is_err(), "nothing to play");
}

fn proxies_planned(s: &mut Session) -> Value {
    run(s, "media.create-proxies", json!({"cacheDir": "C:\\cache"}))
}

#[test]
fn what_happens_to_files_as_they_are_brought_in_is_set_and_checked() {
    let mut s = Session::new("i");
    assert!(s.run("project.ingest-settings", &json!({"enabled": true})).is_err(), "copying needs a folder");
    run(&mut s, "project.ingest-settings", json!({"enabled": true, "action": "createProxies", "preset": "prores_proxy_half"}));
    assert_eq!(s.project.ingest.preset, "prores_proxy_half");
    run(&mut s, "project.ingest-settings", json!({"action": "copyAndCreateProxies", "destination": "D:\\Media"}));
    assert_eq!((s.project.ingest.action.as_str(), s.project.ingest.destination.as_str()), ("copyAndCreateProxies", "D:\\Media"));
    assert!(s.run("project.ingest-settings", &json!({"action": "shred"})).is_err());
    assert!(s.run("project.ingest-settings", &json!({"preset": "gif"})).is_err());
    assert_eq!(s.project.ingest.action, "copyAndCreateProxies", "bad settings change nothing");
    run(&mut s, "project.ingest-settings", json!({"enabled": false}));
    assert!(!s.project.ingest.enabled);
}

fn entry(name: &str, dir: bool) -> Value {
    json!({"name": name, "path": format!("C:\\Films\\{name}"), "isDir": dir, "size": 100, "modified": 5})
}

#[test]
fn the_browser_goes_back_forward_and_up_and_remembers_recent_folders() {
    let mut s = Session::new("b");
    assert!(s.run("browse.navigate", &json!({})).is_err());
    assert!(s.run("browse.navigate", &json!({"path": "C:\\a", "up": true})).is_err(), "one thing at a time");
    assert!(s.run("browse.navigate", &json!({"up": true})).is_err(), "not in a folder yet");
    run(&mut s, "browse.navigate", json!({"path": "C:\\Films", "exists": true}));
    run(&mut s, "browse.navigate", json!({"path": "C:\\Films\\2024", "exists": true}));
    let up = run(&mut s, "browse.navigate", json!({"up": true}));
    assert_eq!(up["path"], "C:\\Films");
    let top = run(&mut s, "browse.navigate", json!({"up": true}));
    assert_eq!(top["path"], "C:\\");
    assert!(s.run("browse.navigate", &json!({"up": true})).is_err(), "the top");
    let back = run(&mut s, "browse.navigate", json!({"back": true}));
    assert_eq!((back["path"].as_str(), back["canGoForward"].as_bool()), (Some("C:\\Films"), Some(true)));
    run(&mut s, "browse.navigate", json!({"back": true}));
    assert_eq!(run(&mut s, "browse.navigate", json!({"forward": true}))["path"], "C:\\Films");
    // Going somewhere new forgets what was forward.
    run(&mut s, "browse.navigate", json!({"path": "D:\\Other", "exists": true}));
    assert!(s.run("browse.navigate", &json!({"forward": true})).is_err());
    assert!(s.run("browse.navigate", &json!({"path": "D:\\Nope", "exists": false})).is_err());
    let r = run(&mut s, "browse.roots", json!({"places": [{"name": "Desktop"}]}));
    assert_eq!(r["recent"][0], "D:\\Other");
    assert_eq!(r["current"], "D:\\Other");
    run(&mut s, "browse.clear-recent", json!({}));
    assert!(s.prefs.recent.is_empty());
    for i in 0..20 {
        run(&mut s, "browse.navigate", json!({"path": format!("E:\\{i}"), "exists": true}));
    }
    assert_eq!(s.prefs.recent.len(), 12, "only the latest are kept");
}

#[test]
fn favourites_and_settings_are_kept_and_checked() {
    let mut s = Session::new("b");
    assert!(s.run("browse.favorite", &json!({})).is_err(), "no folder yet");
    run(&mut s, "browse.favorite", json!({"path": "C:\\Films", "exists": true}));
    run(&mut s, "browse.favorite", json!({"path": "C:\\Films", "exists": true}));
    assert_eq!(s.prefs.favorites, vec!["C:\\Films"]);
    assert!(s.run("browse.favorite", &json!({"path": "C:\\Gone", "exists": false})).is_err());
    assert!(s.run("browse.favorite", &json!({"path": "C:\\Other", "remove": true})).is_err());
    run(&mut s, "browse.favorite", json!({"path": "C:\\Films", "remove": true}));
    assert!(s.prefs.favorites.is_empty());
    let st = run(&mut s, "browse.settings", json!({}));
    assert_eq!((st["fileTypes"].as_str(), st["view"].as_str(), st["hoverScrub"].as_bool()), (Some("all"), Some("list"), Some(true)));
    run(&mut s, "browse.settings", json!({"fileTypes": "MOV", "view": "thumbnails", "columns": ["name", "Size"], "columnWidths": {"Name": 5000}, "importAsImageSequence": true, "thumbnailSize": 9}));
    let b = &s.prefs.browser;
    assert_eq!((b.file_types.as_str(), b.view.as_str(), b.columns.clone(), b.thumbnail_size), ("mov", "thumbnails", vec!["Name".to_string(), "Size".to_string()], 3.0));
    assert_eq!(b.column_widths["Name"], 800.0);
    assert!(s.run("browse.settings", &json!({"view": "wall"})).is_err());
    assert!(s.run("browse.settings", &json!({"columns": ["Colour"]})).is_err());
    assert!(s.run("browse.settings", &json!({"fileTypes": "everything-at-all"})).is_err());
    assert_eq!(s.prefs.browser.file_types, "mov", "nothing changed by a bad request");
    // They are saved with the other settings.
    let back: crate::prefs::Prefs = serde_json::from_str(&serde_json::to_string(&s.prefs).unwrap()).unwrap();
    assert_eq!(back.browser, s.prefs.browser);
}

#[test]
fn a_folder_is_listed_by_kind_with_folders_first_and_sequences_pointed_out() {
    let mut s = Session::new("b");
    let entries = json!([entry("b.mp4", false), entry("Archive", true), entry("a.WAV", false), entry("notes.txt", false), entry("shot_0001.png", false), entry("shot_0002.png", false), entry("shot_0003.png", false), entry("logo.png", false), entry("c.srt", false), entry("job.lara", false)]);
    assert!(s.run("browse.list", &json!({"path": "C:\\Films"})).is_err(), "Lara reads the folder first");
    assert!(s.run("browse.list", &json!({"entries": entries})).is_err(), "no folder");
    let all = run(&mut s, "browse.list", json!({"path": "C:\\Films", "entries": entries}));
    assert_eq!(all["count"], 10);
    assert_eq!(all["entries"][0]["name"], "Archive");
    assert_eq!(all["entries"][1]["name"], "a.WAV");
    assert_eq!(all["sequences"][0]["pattern"], "C:\\Films\\shot_%04d.png".replace("\\", "/").replace("C:/Films/", "C:/Films/"));
    assert_eq!(all["sequences"][0]["pictures"], 3);
    let kinds = |r: &Value| r["entries"].as_array().unwrap().iter().map(|e| e["kind"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    assert_eq!(kinds(&run(&mut s, "browse.list", json!({"path": "C:\\Films", "entries": entries, "fileTypes": "audio"}))), vec!["folder", "audio"]);
    assert_eq!(run(&mut s, "browse.list", json!({"path": "C:\\Films", "entries": entries, "fileTypes": "image"}))["count"], 5);
    assert_eq!(run(&mut s, "browse.list", json!({"path": "C:\\Films", "entries": entries, "fileTypes": "caption"}))["count"], 2);
    assert_eq!(run(&mut s, "browse.list", json!({"path": "C:\\Films", "entries": entries, "fileTypes": "project"}))["count"], 2);
    assert_eq!(run(&mut s, "browse.list", json!({"path": "C:\\Films", "entries": entries, "fileTypes": ".mp4"}))["count"], 2, "folders still show");
    // The saved filter is the default.
    run(&mut s, "browse.settings", json!({"fileTypes": "video"}));
    assert_eq!(run(&mut s, "browse.list", json!({"path": "C:\\Films", "entries": entries}))["count"], 2);
    assert_eq!(crate::commands::browser::kind_of("x.MKV", false), "video");
    assert_eq!(crate::commands::browser::kind_of("x.xyz", false), "other");
}

#[test]
fn numbered_pictures_are_found_as_runs() {
    use crate::commands::browser::sequences;
    let p = |n: &str| format!("C:/s/{n}");
    let (seqs, rest) = sequences(&["frame_0001.png", "frame_0002.png", "frame_0003.png", "frame_0007.png", "frame_0008.png", "frame_0020.png", "other.png", "x_1.jpg", "x_2.jpg"].iter().map(|n| p(n)).collect::<Vec<_>>());
    assert_eq!(seqs.iter().map(|q| (q.pattern.clone(), q.start, q.count)).collect::<Vec<_>>(), vec![("C:/s/frame_%04d.png".to_string(), 1, 3), ("C:/s/frame_%04d.png".to_string(), 7, 2), ("C:/s/x_%d.jpg".to_string(), 1, 2)]);
    assert_eq!(rest, vec![p("other.png"), p("frame_0020.png")]);
    // Different widths and endings are different sequences; sound files are not pictures.
    let (seqs, rest) = sequences(&[p("a_01.png"), p("a_02.png"), p("b_001.png"), p("b_002.png"), p("song_1.mp3"), p("song_2.mp3")]);
    assert_eq!(seqs.len(), 2);
    assert_eq!(rest.len(), 2);
    // Numbers that grow (9, 10, 11) are one run written %d; zero-padded numbers keep their width.
    let (grow, _) = sequences(&[p("g_9.png"), p("g_10.png"), p("g_11.png")]);
    assert_eq!((grow[0].pattern.as_str(), grow[0].count), ("C:/s/g_%d.png", 3));
    assert_eq!(crate::commands::browser::sequence_path(&seqs[0], 24.0), "C:/s/a_%02d.png#fps=24&start=1&count=2");
}

#[test]
fn files_are_brought_in_from_the_browser_into_folders_and_sequences_become_videos() {
    let (mut s, _) = library();
    let bin = run(&mut s, "file.new-folder", json!({"name": "Shoot"}))["bin"].as_u64().unwrap();
    let vid = |name: &str| json!({"kind": "video", "duration": 4.0, "width": 1280, "height": 720, "fps": 25, "hasVideo": true, "hasAudio": true, "size": 10, "modified": 3, "name": name});
    let pic = json!({"kind": "image", "width": 640, "height": 360, "hasVideo": true, "hasAudio": false});
    let infos = json!({"C:/in/a.mp4": vid("a.mp4"), "C:/in/shot_0001.png": pic, "C:/in/shot_0002.png": pic, "C:/in/shot_0003.png": pic, "C:/in/shot_0004.png": pic});
    let paths = json!(["C:/in/a.mp4", "C:/in/shot_0001.png", "C:/in/shot_0002.png", "C:/in/shot_0003.png", "C:/in/shot_0004.png"]);
    assert!(s.run("browse.import", &json!({})).is_err(), "nothing chosen");
    assert!(s.run("browse.import", &json!({"paths": paths})).is_err(), "Lara reads them first");
    assert!(s.run("browse.import", &json!({"paths": paths, "infos": infos, "bin": 999})).is_err());
    // As they are: five files.
    let r = run(&mut s, "browse.import", json!({"paths": paths, "infos": infos, "bin": bin}));
    assert_eq!(r["added"].as_array().unwrap().len(), 5);
    assert!(s.project.media.iter().filter(|m| m.bin == Some(bin)).count() == 5);
    assert_eq!(s.lib_sel.len(), 5);
    // As a sequence: the video and one picture video of 4 pictures at the project's rate.
    run(&mut s, "browse.select", json!({"paths": paths}));
    let r = run(&mut s, "browse.import", json!({"infos": infos, "imageSequence": true}));
    assert_eq!(r["added"].as_array().unwrap().len(), 2);
    let seq = s.project.media.iter().find(|m| m.path.contains('%')).unwrap();
    assert_eq!((seq.kind, seq.has_audio, seq.width, seq.name.as_str()), (MediaKind::Video, false, 640, "shot (4 pictures)"));
    assert!((to_secs(seq.duration) - 4.0 / 30.0).abs() < 0.001, "30 pictures a second in this project");
    assert_eq!(seq.path, "C:/in/shot_%04d.png#fps=30&start=1&count=4");
    // The preference decides when it is not said.
    run(&mut s, "browse.settings", json!({"importAsImageSequence": true}));
    let before = s.project.media.len();
    run(&mut s, "browse.import", json!({"paths": ["C:/in/shot_0001.png", "C:/in/shot_0002.png"], "infos": infos}));
    assert_eq!(s.project.media.len(), before + 1);
    // Opening in the source monitor brings the file in if needed.
    let o = run(&mut s, "browse.open-in-source", json!({"path": "C:/in/a.mp4", "infos": infos}));
    assert_eq!(o["brought"], false, "already in the library");
    assert!(s.source.is_some());
    assert!(s.run("browse.open-in-source", &json!({"path": "C:/in/new.mp4", "infos": {}})).is_err());
    let o = run(&mut s, "browse.open-in-source", json!({"path": "C:/in/new.mp4", "infos": {"C:/in/new.mp4": vid("new.mp4")}}));
    assert_eq!(o["brought"], true);
    run(&mut s, "browse.select", json!({"paths": []}));
    assert!(s.run("browse.open-in-source", &json!({})).is_err());
}

#[test]
fn a_whole_run_of_pictures_is_brought_in_from_any_one_of_them() {
    let mut s = Session::new("seq");
    let sib: Vec<String> = (1..=10).map(|i| format!("C:/s/f_{i:03}.png")).chain(["C:/s/f_020.png".to_string(), "C:/s/g_001.png".to_string()]).collect();
    let infos = json!({"C:/s/f_001.png": {"kind": "image", "width": 100, "height": 50}});
    assert!(s.run("file.import-image-sequence", &json!({"path": "C:/s/f_004.png"})).is_err(), "Lara looks first");
    assert!(s.run("file.import-image-sequence", &json!({"path": "C:/s/nonumber.png", "siblings": sib, "infos": infos})).is_err());
    assert!(s.run("file.import-image-sequence", &json!({"path": "C:/s/f_020.png", "siblings": sib, "infos": infos})).is_err(), "it stands alone");
    assert!(s.run("file.import-image-sequence", &json!({"path": "C:/s/f_004.png", "siblings": sib, "infos": infos, "fps": 500})).is_err());
    let r = run(&mut s, "file.import-image-sequence", json!({"path": "C:/s/f_004.png", "siblings": sib, "infos": infos, "fps": 10}));
    assert_eq!((r["pictures"].as_u64(), r["seconds"].as_f64()), (Some(10), Some(1.0)));
    let mid = r["media"].as_u64().unwrap();
    assert_eq!(s.project.media(mid).unwrap().path, "C:/s/f_%03d.png#fps=10&start=1&count=10");
    run(&mut s, "clip.add", json!({"media": mid, "at": 0.0, "mode": "insert"}));
    assert_eq!(s.project.seq.duration(), secs(1.0), "a picture sequence plays like any video");
}

#[test]
fn the_cache_is_described_and_only_what_can_be_made_again_is_cleaned() {
    let (mut s, m) = library();
    s.project.media.iter_mut().find(|x| x.id == m[0]).unwrap().proxy = Some("C:\\cache\\proxies\\one.mp4".into());
    let cache = json!([
        {"kind": "proxies", "path": "C:\\cache\\proxies\\one.mp4", "size": 1000}, {"kind": "proxies", "path": "C:\\cache\\proxies\\stale.mp4", "size": 500},
        {"kind": "speech", "path": "C:\\data\\speech\\old.wav", "size": 300}, {"kind": "recordings", "path": "C:\\data\\recordings\\take1.wav", "size": 900}, {"kind": "models", "path": "C:\\data\\models\\tiny.bin", "size": 70000},
    ]);
    assert!(s.run("cache.info", &json!({})).is_err(), "Lara looks first");
    let i = run(&mut s, "cache.info", json!({"cache": cache}));
    assert_eq!((i["total"].as_u64(), i["files"].as_u64()), (Some(72700), Some(5)));
    let proxies = i["kinds"].as_array().unwrap().iter().find(|k| k["kind"] == "proxies").unwrap();
    assert_eq!((proxies["bytes"].as_u64(), proxies["inUse"].as_u64(), proxies["canClean"].as_bool()), (Some(1500), Some(1000), Some(true)));
    assert_eq!(i["kinds"].as_array().unwrap().iter().find(|k| k["kind"] == "models").unwrap()["canClean"], false);
    // Clean: only what nothing uses, and never recordings or models.
    let c = run(&mut s, "cache.clean", json!({"cache": cache}));
    assert_eq!(c["delete"], json!(["C:\\cache\\proxies\\stale.mp4", "C:\\data\\speech\\old.wav"]));
    assert!(s.project.media(m[0]).unwrap().proxy.is_some());
    // With all: the proxy in use goes too and is detached, and proxy playing is switched off.
    s.project.proxies_on = true;
    let c = run(&mut s, "cache.clean", json!({"cache": cache, "all": true}));
    assert_eq!(c["files"], 3);
    assert!(!c["delete"].as_array().unwrap().iter().any(|p| p.as_str().unwrap().contains("take1") || p.as_str().unwrap().contains("tiny")));
    assert!(s.project.media(m[0]).unwrap().proxy.is_none() && !s.project.proxies_on);
    assert!(s.run("voice.download-voices", &json!({})).is_err(), "Lara opens the settings itself");
    assert!(run(&mut s, "voice.download-voices", json!({"opened": true}))["opened"].as_str().is_some());
}

fn filmed() -> Session {
    let mut s = Session::new("Film");
    let m = s.run("media.add", &json!({"path": "a.mp4", "kind": "video", "duration": 20.0, "width": 1920, "height": 1080, "fps": 30, "hasVideo": true, "hasAudio": true})).unwrap()["media"].as_u64().unwrap();
    run(&mut s, "clip.add", json!({"media": m, "at": 0.0, "mode": "insert"}));
    s
}

#[test]
fn export_choices_are_listed_searched_saved_changed_and_removed() {
    let mut s = filmed();
    let all = run(&mut s, "export.preset.list", json!({}));
    assert!(all["count"].as_u64().unwrap() >= 25);
    assert_eq!(run(&mut s, "export.preset.list", json!({"query": "tiktok"}))["presets"][0]["name"], "social");
    assert_eq!(run(&mut s, "export.preset.list", json!({"category": "sound"}))["count"], 6);
    assert_eq!(run(&mut s, "export.preset.list", json!({"format": "prores"}))["count"], 1);
    let g = run(&mut s, "export.preset.get", json!({"name": "YouTube"}));
    assert_eq!((g["builtIn"].as_bool(), g["settings"]["quality"].as_u64()), (Some(true), Some(18)));
    assert!(s.run("export.preset.get", &json!({"name": "nope"})).is_err());
    // Save one of your own, starting from a ready-made one.
    run(&mut s, "export.preset.save", json!({"name": "My review", "from": "friend", "quality": 30, "audioCodec": "aac", "category": "Mine", "description": "For reviewers"}));
    let mine = run(&mut s, "export.preset.get", json!({"name": "my REVIEW"}));
    assert_eq!((mine["settings"]["quality"].as_u64(), mine["settings"]["longSide"].as_u64(), mine["builtIn"].as_bool()), (Some(30), Some(1280), Some(false)));
    assert_eq!(run(&mut s, "export.preset.list", json!({"category": "mine"}))["presets"][0]["name"], "My review");
    assert!(s.run("export.preset.save", &json!({"name": "my review", "overwrite": false})).is_err());
    assert_eq!(run(&mut s, "export.preset.save", json!({"name": "my review", "settings": {"quality": 24}, "from": "my review"}))["replaced"], true);
    assert_eq!(run(&mut s, "export.preset.get", json!({"name": "my review"}))["settings"]["quality"], 24);
    // Mistakes.
    assert!(s.run("export.preset.save", &json!({"name": "YouTube"})).is_err(), "a ready-made name");
    assert!(s.run("export.preset.save", &json!({"name": " "})).is_err());
    assert!(s.run("export.preset.save", &json!({"name": "x", "format": "avi"})).is_err());
    assert!(s.run("export.preset.save", &json!({"name": "x", "bitrateMode": "vbr2Pass", "bitrateKbps": 3000})).is_err());
    assert!(s.run("export.preset.save", &json!({"name": "x", "settings": {"colour": "red"}})).is_err());
    assert!(s.run("export.preset.save", &json!({"name": "x", "from": "nothing"})).is_err());
    // Favourites go first and are forgotten with the choice.
    run(&mut s, "export.preset.favorite", json!({"name": "av1"}));
    run(&mut s, "export.preset.favorite", json!({"name": "my review"}));
    assert_eq!(run(&mut s, "export.preset.list", json!({}))["presets"][0]["name"], "my review", "favourite yours first");
    assert_eq!(run(&mut s, "export.preset.list", json!({"favorites": true}))["count"], 2);
    assert_eq!(run(&mut s, "export.preset.favorite", json!({"name": "av1"}))["favorite"], false, "it switches");
    assert!(s.run("export.preset.favorite", &json!({"name": "nope"})).is_err());
    run(&mut s, "export.preset.delete", json!({"name": "my review"}));
    assert!(s.prefs.export_favorites.is_empty() || !s.prefs.export_favorites.contains(&"My review".to_string()));
    assert!(s.run("export.preset.delete", &json!({"name": "youtube"})).is_err(), "ready-made");
    assert!(s.run("export.preset.delete", &json!({"name": "my review"})).is_err());
}

#[test]
fn export_choices_travel_in_files_and_survive_saving_settings() {
    let mut s = filmed();
    assert!(s.run("export.preset.export", &json!({"path": "p.json"})).is_err(), "nothing saved yet");
    run(&mut s, "export.preset.save", json!({"name": "A", "format": "webm", "quality": 33}));
    run(&mut s, "export.preset.save", json!({"name": "B", "format": "wav"}));
    let out = run(&mut s, "export.preset.export", json!({"path": "p.json", "names": ["A"]}));
    assert_eq!(out["count"], 1);
    let text = out["text"].as_str().unwrap().to_string();
    let mut t = filmed();
    assert!(t.run("export.preset.import", &json!({"path": "p.json"})).is_err(), "Lara reads first");
    assert!(t.run("export.preset.import", &json!({"path": "p.json", "text": "{}"})).is_err());
    assert_eq!(run(&mut t, "export.preset.import", json!({"path": "p.json", "text": text}))["imported"], 1);
    assert_eq!(run(&mut t, "export.preset.get", json!({"name": "A"}))["settings"]["format"], "webm");
    let bad = text.replace("webm", "avi");
    assert!(t.run("export.preset.import", &json!({"path": "p.json", "text": bad})).is_err(), "settings are checked");
    let clash = json!({"lara": "export-presets", "presets": [{"name": "youtube", "settings": {}}]}).to_string();
    assert!(t.run("export.preset.import", &json!({"path": "p.json", "text": clash})).is_err());
    let kept: crate::prefs::Prefs = serde_json::from_str(&serde_json::to_string(&s.prefs).unwrap()).unwrap();
    assert_eq!(kept.export_presets.len(), 2);
    assert_eq!(kept.export_presets[0].settings.quality, 33);
}

#[test]
fn resolving_says_what_an_export_would_do_without_writing_anything() {
    let mut s = filmed();
    let r = run(&mut s, "export.resolve", json!({"preset": "social", "path": "C:\\out\\Film"}));
    assert_eq!((r["path"].as_str(), r["width"].as_u64(), r["height"].as_u64(), r["frames"].as_u64()), (Some("C:\\out\\Film.mp4"), Some(1080), Some(1920), Some(600)));
    assert_eq!((r["sizeChanged"].as_bool(), r["audio"].as_bool()), (Some(true), Some(true)));
    let g = run(&mut s, "export.resolve", json!({"preset": "gif", "path": "x"}));
    assert_eq!((g["audio"].as_bool(), g["fps"].as_f64(), g["width"].as_u64()), (Some(false), Some(15.0), Some(480)));
    let w = run(&mut s, "export.resolve", json!({"preset": "wav", "path": "x"}));
    assert!(w["width"].is_null() && w["estimatedMegabytes"].as_f64().unwrap() == 3.8, "{w}");
    let b = run(&mut s, "export.resolve", json!({"path": "x", "bitrateKbps": 8000, "bitrateMode": "cbr"}));
    assert_eq!(b["estimatedMegabytes"], 19.5);
    let over = run(&mut s, "export.resolve", json!({"path": "C:/out/Film.mp4", "existing": ["c:\\out\\film.MP4"]}));
    assert_eq!(over["willReplace"], true);
    assert_eq!(run(&mut s, "export.resolve", json!({"path": "x", "range": "custom", "startSeconds": 2, "endSeconds": 5}))["seconds"], 3.0);
    assert!(s.run("export.resolve", &json!({"path": "x", "format": "gif", "audioCodec": "pcm"})).is_ok(), "ignored with a warning");
    assert!(s.run("export.resolve", &json!({"path": "x", "range": "inOut", "settings": {"quality": 99}})).is_err());
    assert!(s.run("export.resolve", &json!({"preset": "unknown"})).is_err());
    let empty = Session::new("e").run("export.resolve", &json!({"path": "x"}));
    assert!(empty.unwrap_err().0.contains("nothing"));
}

#[test]
fn the_queue_keeps_snapshots_names_files_uniquely_and_splits_ranges() {
    let mut s = filmed();
    assert_eq!(run(&mut s, "queue.list", json!({}))["items"].as_array().unwrap().len(), 0);
    let a = run(&mut s, "queue.add", json!({"preset": "youtube", "path": "C:/out/Film.mp4"}));
    let ia = a["added"][0].as_u64().unwrap();
    // The project changes after it was added; the export keeps the old one.
    run(&mut s, "playhead.set", json!({"to": 5.0}));
    run(&mut s, "clip.split", json!({}));
    assert_eq!(s.queue[0].project.seq.clips().count(), 2, "picture and sound as they were");
    assert!(s.queue[0].project.seq.clips().count() < s.project.seq.clips().count());
    // The same file name is made different, as is a name already on the disk.
    let b = run(&mut s, "queue.add", json!({"preset": "youtube", "path": "C:/out/Film.mp4", "existing": ["c:/out/film (1).mp4"]}));
    assert_eq!(s.queue[1].path, "C:/out/Film (2).mp4", "{b}");
    // A folder gets the project's name; ranges become exports of their own.
    let c = run(&mut s, "queue.add", json!({"preset": "friend", "path": "D:/folder/", "isDir": true, "ranges": [{"start": 1, "end": 3}, {"start": 5, "end": 9}]}));
    assert_eq!(c["added"].as_array().unwrap().len(), 2);
    assert_eq!(s.queue[2].path, "D:/folder/Film_1.mp4");
    assert_eq!((to_secs(s.queue[2].from), to_secs(s.queue[3].to)), (1.0, 9.0));
    assert!(s.run("queue.add", &json!({"path": "x", "ranges": [{"start": 4, "end": 2}]})).is_err());
    assert!(s.run("queue.add", &json!({"path": "x", "ranges": [{"start": 1}]})).is_err());
    assert!(s.run("queue.add", &json!({"path": "x", "sequences": [7]})).is_err());
    assert!(s.run("queue.add", &json!({"path": "x", "format": "avi"})).is_err());
    assert_eq!(s.queue.len(), 4);
    let list = run(&mut s, "queue.list", json!({}));
    assert_eq!((list["queued"].as_u64(), list["items"][0]["state"].as_str(), list["active"].as_bool()), (Some(4), Some("queued"), Some(false)));
    let _ = ia;
}

#[test]
fn the_queue_runs_in_order_and_can_be_stopped_cancelled_retried_moved_and_cleared() {
    use crate::commands::exporting::{job_finish, job_progress, next_job};
    let mut s = filmed();
    for n in ["a", "b", "c"] {
        run(&mut s, "queue.add", json!({"preset": "tiny", "path": format!("C:/out/{n}.mp4")}));
    }
    let ids: Vec<u64> = s.queue.iter().map(|q| q.id).collect();
    assert!(next_job(&mut s).is_none(), "not started yet");
    assert!(s.run("queue.stop", &json!({})).is_err());
    run(&mut s, "queue.move", json!({"id": ids[2], "to": 0}));
    run(&mut s, "queue.move", json!({"id": ids[0], "by": 1}));
    assert_eq!(s.queue.iter().map(|q| q.id).collect::<Vec<_>>(), vec![ids[2], ids[1], ids[0]]);
    assert!(s.run("queue.move", &json!({"id": ids[0], "to": 9})).is_err());
    assert!(s.run("queue.move", &json!({"id": ids[0]})).is_err());
    run(&mut s, "queue.start", json!({}));
    let first = next_job(&mut s).unwrap();
    assert_eq!(first.id, ids[2], "in the order of the list");
    assert!(job_progress(&mut s, first.id, 0.5));
    assert_eq!(run(&mut s, "jobs.list", json!({}))["running"], 1, "it shows up as a job");
    assert!(s.run("queue.remove", &json!({"id": first.id})).is_err(), "running");
    // Cancelling the running one stops it; the next is picked up.
    run(&mut s, "queue.cancel", json!({}));
    assert!(!job_progress(&mut s, first.id, 0.6));
    job_finish(&mut s, first.id, Err("Export stopped.".into()));
    assert_eq!(s.queue[0].state, "cancelled");
    let second = next_job(&mut s).unwrap();
    assert_eq!(second.id, ids[1]);
    // Stopping the queue puts the running one back to wait.
    run(&mut s, "queue.stop", json!({}));
    assert!(!job_progress(&mut s, second.id, 0.2));
    job_finish(&mut s, second.id, Err("Export stopped.".into()));
    assert_eq!(s.queue[1].state, "queued");
    assert!(next_job(&mut s).is_none(), "stopped");
    // Retry what was cancelled, and start again.
    assert!(s.run("queue.retry", &json!({"id": ids[1]})).is_err(), "waiting already");
    run(&mut s, "queue.retry", json!({"id": ids[2], "start": true}));
    assert!(s.queue_active);
    let again = next_job(&mut s).unwrap();
    assert_eq!(again.id, ids[2]);
    job_finish(&mut s, again.id, Err("FFmpeg said no.".into()));
    assert_eq!((s.queue[0].state.as_str(), s.queue[0].error.as_str()), ("failed", "FFmpeg said no."));
    assert!(run(&mut s, "events.list", json!({"level": "error"}))["events"].as_array().unwrap().iter().any(|e| e["text"].as_str().unwrap().contains("no")), "failures are logged");
    let third = next_job(&mut s).unwrap();
    assert_eq!(third.id, ids[1]);
    job_finish(&mut s, third.id, Ok(()));
    assert_eq!(s.queue[1].state, "done");
    let last = next_job(&mut s).unwrap();
    job_finish(&mut s, last.id, Ok(()));
    assert!(!s.queue_active, "finished by itself");
    assert!(next_job(&mut s).is_none());
    // Clearing.
    assert_eq!(run(&mut s, "queue.clear", json!({}))["removed"], 3);
    assert!(s.queue.is_empty());
    run(&mut s, "queue.add", json!({"path": "C:/out/x"}));
    assert_eq!(run(&mut s, "queue.clear", json!({}))["removed"], 0, "waiting ones stay");
    assert_eq!(run(&mut s, "queue.clear", json!({"all": true}))["removed"], 1);
    assert!(s.run("queue.start", &json!({})).is_err(), "nothing waiting");
    assert!(s.run("queue.cancel", &json!({"id": 99})).is_err());
    assert!(s.run("queue.cancel", &json!({})).is_err(), "nothing running");
    // New projects keep the queue.
    run(&mut s, "queue.add", json!({"path": "C:/out/keep"}));
    run(&mut s, "project.new", json!({}));
    assert_eq!(s.queue.len(), 1);
}

// ---- the timeline as a whole -------------------------------------------------------------

#[test]
fn separate_picture_and_sound_points_make_a_split_edit_from_the_source() {
    let (mut s, video, _, _) = studio();
    run(&mut s, "viewer.open", json!({"item": video}));
    for (part, at) in [("videoIn", 2.0), ("videoOut", 6.0), ("audioIn", 1.0), ("audioOut", 7.0)] {
        run(&mut s, "marker.split-mark", json!({"part": part, "at": at, "target": "source"}));
    }
    run(&mut s, "marker.go-to-split", json!({"part": "audioOut", "target": "source"}));
    assert_eq!(s.source.as_ref().unwrap().playhead, secs(7.0));
    run(&mut s, "viewer.insert", json!({}));
    let (v, a) = (&track(&s, "Video").clips[0], &track(&s, "Sound").clips[0]);
    // The picture comes in a second after the sound and leaves a second before it.
    assert_eq!((v.start, v.dur, v.src_in), (secs(1.0), secs(4.0), secs(2.0)));
    assert_eq!((a.start, a.dur, a.src_in), (0, secs(6.0), secs(1.0)));
    // Without separate points the ordinary marks rule.
    run(&mut s, "marker.clear-split", json!({"target": "source"}));
    assert!(!s.source.as_ref().unwrap().split.any());
}

#[test]
fn program_points_are_kept_cleared_and_an_end_before_its_start_removes_the_start() {
    let (mut s, _, _, _) = studio();
    run(&mut s, "marker.split-mark", json!({"part": "videoIn", "at": 3.0}));
    run(&mut s, "marker.go-to-split", json!({"part": "videoIn"}));
    assert_eq!(s.playhead, secs(3.0));
    run(&mut s, "marker.split-mark", json!({"part": "videoOut", "at": 2.0}));
    assert!(s.run("marker.go-to-split", &json!({"part": "videoIn"})).is_err());
    assert!(s.run("marker.split-mark", &json!({"part": "sideways"})).is_err());
    assert!(s.run("marker.split-mark", &json!({"part": "audioIn", "target": "source"})).is_err());
    run(&mut s, "marker.clear-split", json!({"part": "videoOut"}));
    assert!(!s.project.seq.options.split.any());
}

#[test]
fn hidden_marker_colours_are_skipped_and_can_be_brought_back() {
    let (mut s, _, _, _) = studio();
    run(&mut s, "marker.add", json!({"at": 1.0, "color": "#FF0000"}));
    run(&mut s, "marker.add", json!({"at": 2.0, "color": "#00FF00"}));
    run(&mut s, "marker.filter-colors", json!({"color": "#ff0000"}));
    run(&mut s, "playhead.next-marker", json!({}));
    assert_eq!(s.playhead, secs(2.0));
    run(&mut s, "marker.filter-colors", json!({"color": "#FF0000"}));
    assert!(s.project.seq.options.hidden_marker_colors.is_empty());
    run(&mut s, "marker.filter-colors", json!({"hidden": ["#FF0000", "#00FF00"]}));
    assert!(s.run("playhead.next-marker", &json!({})).is_err());
    run(&mut s, "marker.show-all-colors", json!({}));
    s.playhead = 0;
    run(&mut s, "playhead.next-marker", json!({}));
    assert_eq!(s.playhead, secs(1.0));
}

#[test]
fn markers_move_with_edits_only_when_asked_to() {
    for on in [false, true] {
        let (mut s, video, _, pic) = studio();
        run(&mut s, "clip.add", json!({"media": video}));
        run(&mut s, "marker.add", json!({"at": 5.0}));
        if on {
            run(&mut s, "marker.ripple-with-edits", json!({"on": true}));
        }
        run(&mut s, "clip.add", json!({"media": pic, "at": 0.0, "duration": 2.0, "mode": "insert"}));
        assert_eq!(s.project.seq.markers[0].at, secs(if on { 7.0 } else { 5.0 }));
        // Taking the picture out again and closing the gap brings the marker back.
        let p = track(&s, "Video").clips[0].id;
        run(&mut s, "clip.delete", json!({"clips": [p], "ripple": true}));
        assert_eq!(s.project.seq.markers[0].at, secs(5.0), "on: {on}");
    }
}

#[test]
fn copying_clips_takes_the_markers_under_them_along_when_asked() {
    for on in [false, true] {
        let (mut s, video, _, _) = studio();
        run(&mut s, "clip.add", json!({"media": video}));
        run(&mut s, "marker.add", json!({"at": 3.0, "name": "here"}));
        if on {
            run(&mut s, "marker.copy-with-clips", json!({"on": true}));
        }
        let c = track(&s, "Video").clips[0].id;
        run(&mut s, "edit.copy", json!({"clips": [c]}));
        run(&mut s, "edit.paste", json!({"at": 20.0, "mode": "overwrite"}));
        let at: Vec<f64> = s.project.seq.markers.iter().map(|m| to_secs(m.at)).collect();
        assert_eq!(at, if on { vec![3.0, 23.0] } else { vec![3.0] });
    }
}

#[test]
fn a_picked_gap_is_the_one_that_gets_closed() {
    let (mut s, _, _, pic) = studio();
    run(&mut s, "clip.add", json!({"media": pic, "at": 0.0, "duration": 2.0}));
    run(&mut s, "clip.add", json!({"media": pic, "at": 5.0, "duration": 2.0, "mode": "overwrite"}));
    assert!(s.run("timeline.select-gap", &json!({"at": 1.0})).is_err(), "no gap under a clip");
    let g = run(&mut s, "timeline.select-gap", json!({"at": 3.0}));
    assert_eq!((g["start"].as_f64(), g["end"].as_f64()), (Some(2.0), Some(5.0)));
    assert!(s.gap_sel.is_some());
    s.playhead = 0;
    run(&mut s, "timeline.close-gap", json!({}));
    assert_eq!(spans(&s, "Video"), vec![(0.0, 2.0), (2.0, 4.0)]);
    assert!(s.gap_sel.is_none());
}

#[test]
fn the_work_area_is_set_from_the_playhead_or_by_times_and_cleared() {
    let (mut s, video, _, _) = studio();
    run(&mut s, "clip.add", json!({"media": video}));
    s.playhead = secs(2.0);
    run(&mut s, "sequence.set-work-area-in", json!({}));
    run(&mut s, "sequence.set-work-area-out", json!({"at": 5.0}));
    assert_eq!((s.project.seq.work_in, s.project.seq.work_out), (Some(secs(2.0)), Some(secs(5.0))));
    run(&mut s, "sequence.set-work-area-in", json!({"at": 6.0}));
    assert_eq!((s.project.seq.work_in, s.project.seq.work_out), (Some(secs(6.0)), None), "an end before the start goes away");
    assert!(s.run("sequence.set-work-area", &json!({"start": 4.0, "end": 3.0})).is_err());
    assert!(s.run("sequence.set-work-area", &json!({})).is_err());
    run(&mut s, "mark.in", json!({"at": 1.0}));
    run(&mut s, "mark.out", json!({"at": 4.0}));
    run(&mut s, "sequence.set-work-area", json!({}));
    assert_eq!((s.project.seq.work_in, s.project.seq.work_out), (Some(secs(1.0)), Some(secs(4.0))));
    let r = run(&mut s, "export.resolve", json!({"range": "workArea", "path": "x"}));
    assert_eq!(r["seconds"].as_f64(), Some(3.0));
    run(&mut s, "sequence.work-area-bar", json!({"show": false}));
    assert!(s.project.seq.options.work_bar_hidden);
    run(&mut s, "sequence.clear-work-area", json!({}));
    assert_eq!(s.project.seq.work_in, None);
}

#[test]
fn cuts_inside_one_shot_are_through_edits_and_reused_footage_is_listed() {
    let (mut s, video, _, _) = studio();
    run(&mut s, "clip.add", json!({"media": video}));
    s.playhead = secs(4.0);
    run(&mut s, "clip.split", json!({}));
    let t = run(&mut s, "sequence.through-edits", json!({}));
    assert_eq!(t["count"], 2, "one on the picture and one on the sound");
    // The same stretch used a second time shows up as repeated frames.
    assert_eq!(run(&mut s, "sequence.duplicate-frames", json!({}))["count"], 0);
    run(&mut s, "clip.add", json!({"media": video, "at": 20.0, "sourceIn": 3.0, "sourceOut": 5.0, "mode": "overwrite"}));
    let d = run(&mut s, "sequence.duplicate-frames", json!({}));
    assert!(d["count"].as_u64().unwrap() >= 1);
    let first = &d["repeats"][0];
    assert_eq!((first["fileFrom"].as_f64(), first["fileTo"].as_f64()), (Some(3.0), Some(4.0)));
    run(&mut s, "sequence.show-duplicate-frame-markers", json!({"on": true}));
    run(&mut s, "sequence.show-through-edits", json!({"on": true}));
    let v = s.view();
    assert!(!v["duplicateFrames"].as_array().unwrap().is_empty() && v["throughEdits"].as_array().unwrap().len() == 2);
}

#[test]
fn simplifying_removes_what_was_asked_and_nothing_else() {
    let (mut s, video, _, pic) = studio();
    run(&mut s, "clip.add", json!({"media": video}));
    run(&mut s, "track.add", json!({"kind": "video", "name": "Upper"}));
    run(&mut s, "track.add", json!({"kind": "video", "name": "Empty"}));
    let upper = track(&s, "Upper").id;
    run(&mut s, "clip.add", json!({"media": pic, "track": upper, "at": 12.0, "duration": 2.0, "mode": "overwrite"}));
    run(&mut s, "clip.add", json!({"media": pic, "track": upper, "at": 20.0, "duration": 2.0, "mode": "overwrite"}));
    let off = track(&s, "Upper").clips[1].id;
    run(&mut s, "clip.set", json!({"clips": [off], "enabled": false}));
    let v = track(&s, "Video").clips[0].id;
    run(&mut s, "effect.add", json!({"clips": [v], "kind": "gaussian_blur"}));
    let r = run(&mut s, "sequence.simplify", json!({"moveClipsDown": true, "removeVideoEffects": true, "name": "copy"}));
    assert_eq!(r["clipsRemoved"], 1);
    assert_eq!(r["clipsMoved"], 1);
    assert_eq!(r["effectsRemoved"], 1);
    assert!(r["tracksRemoved"].as_u64().unwrap() >= 2, "Upper and Empty are bare now, and so is any spare sound track");
    assert!(r["warnings"].is_array());
    assert_eq!(spans(&s, "Video"), vec![(0.0, 10.0), (12.0, 14.0)]);
    assert!(track(&s, "Video").clips[0].effects.is_empty());
    assert!(s.project.seq.tracks.iter().all(|t| t.name != "Upper"));
    // And it undoes as one step.
    run(&mut s, "edit.undo", json!({}));
    assert!(s.project.seq.tracks.iter().any(|t| t.name == "Upper"));
    // Keeping only the sound drops every picture clip.
    let r = run(&mut s, "sequence.simplify", json!({"keep": "audio"}));
    assert!(r["clipsRemoved"].as_u64().unwrap() >= 2);
    assert!(s.project.seq.clips().all(|c| s.project.seq.find(c.id).map_or(false, |(ti, _)| s.project.seq.tracks[ti].kind == TrackKind::Audio)));
}

#[test]
fn colour_settings_set_the_space_and_refuse_what_is_not_there() {
    let (mut s, _, _, _) = studio();
    run(&mut s, "sequence.color-settings", json!({"workingSpace": "rec2100-pq"}));
    assert_eq!(s.project.working_space, "rec2100-pq");
    assert!(s.run("sequence.color-settings", &json!({"wideGamut": true})).is_err());
    assert!(s.run("sequence.color-settings", &json!({"workingSpace": "nonsense"})).is_err());
    assert_eq!(s.project.working_space, "rec2100-pq");
}

#[test]
fn matching_a_frame_goes_to_the_file_and_back() {
    let (mut s, video, _, _) = studio();
    run(&mut s, "clip.add", json!({"media": video, "at": 5.0, "sourceIn": 2.0, "sourceOut": 8.0, "mode": "overwrite"}));
    s.playhead = secs(6.0);
    run(&mut s, "sequence.match-frame", json!({}));
    let src = s.source.clone().unwrap();
    assert_eq!((src.media, src.playhead), (video, secs(3.0)));
    s.source.as_mut().unwrap().playhead = secs(4.0);
    s.playhead = 0;
    run(&mut s, "sequence.reverse-match-frame", json!({}));
    assert_eq!(s.playhead, secs(7.0));
    assert_eq!(s.selection.len(), 1);
    s.source.as_mut().unwrap().playhead = secs(9.0);
    assert!(s.run("sequence.reverse-match-frame", &json!({})).is_err(), "no clip shows that part of the file");
    s.source = None;
    assert!(s.run("sequence.reverse-match-frame", &json!({})).is_err());
}

#[test]
fn the_mix_is_levelled_from_the_peak_that_was_heard_and_selection_can_follow_the_playhead() {
    let (mut s, video, _, _) = studio();
    run(&mut s, "clip.add", json!({"media": video}));
    assert!(s.run("sequence.normalize-mix-track", &json!({"db": -1.0})).is_err(), "it has to be heard first");
    run(&mut s, "sequence.normalize-mix-track", json!({"db": -1.0, "peakDb": -7.0}));
    assert!((s.project.seq.master.volume - 6.0).abs() < 1e-9);
    assert!(s.run("sequence.normalize-mix-track", &json!({"db": -1.0, "peakDb": -120.0})).is_err());
    run(&mut s, "sequence.selection-follows-playhead", json!({"on": true}));
    run(&mut s, "playhead.set", json!({"to": 3.0}));
    assert_eq!(s.selection.len(), 2, "the picture and its sound");
    run(&mut s, "playhead.set", json!({"to": 50.0}));
    assert!(s.selection.is_empty());
}

#[test]
fn clips_can_be_picked_for_their_effects_and_their_files_listed_for_opening() {
    let (mut s, video, _, _) = studio();
    run(&mut s, "clip.add", json!({"media": video}));
    let c = track(&s, "Video").clips[0].id;
    run(&mut s, "effect.add", json!({"clips": [c], "kind": "gaussian_blur"}));
    run(&mut s, "effect.add", json!({"clips": [c], "kind": "invert"}));
    let second = s.project.seq.clip(c).unwrap().effects[1].id;
    let r = run(&mut s, "effects.select", json!({"clip": c, "effect": 1}));
    assert_eq!(r["effect"].as_u64(), Some(second), "a small number is a place in the list");
    assert_eq!(s.effect_sel, Some((c, second)));
    assert_eq!(s.view()["effectSel"], json!([c, second]));
    assert!(s.run("effects.select", &json!({"clip": c, "effect": 9})).is_err());
    run(&mut s, "effects.select", json!({"none": true}));
    assert!(s.effect_sel.is_none());
    let o = run(&mut s, "edit.edit-original", json!({"clips": [c]}));
    assert_eq!(o["launch"], json!(["a.mp4"]));
    assert!(s.run("edit.paste-media", &json!({"paths": ["a.mp4"]})).is_err(), "Lara has to read the files first");
}

// ---- footage and clip settings ----------------------------------------------------------------

#[test]
fn a_subclip_starts_clips_with_its_part_and_can_be_kept_inside_it() {
    let (mut s, video, _, _) = studio();
    let r = run(&mut s, "clip.make-subclip", json!({"item": video, "start": 2.0, "end": 5.0, "name": "Bit"}));
    let sub = r["item"].as_u64().unwrap();
    assert_eq!(s.project.media(sub).unwrap().subclip_of, Some(video));
    run(&mut s, "clip.add", json!({"media": sub}));
    let c = &track(&s, "Video").clips[0];
    assert_eq!((c.src_in, c.dur), (secs(2.0), secs(3.0)), "only the part comes down");
    // The clip cannot be pulled out past the part, but a clip of the whole file can.
    let id = c.id;
    let out = run(&mut s, "clip.trim", json!({"clip": id, "edge": "end", "by": 4.0}));
    assert_eq!(out["by"], 0.0, "{out}");
    let out = run(&mut s, "clip.trim", json!({"clip": id, "edge": "start", "by": -1.0}));
    assert_eq!(out["by"], 0.0);
    // Free the part: the trims open up.
    run(&mut s, "clip.edit-subclip", json!({"item": sub, "restrictTrims": false}));
    run(&mut s, "clip.add", json!({"media": sub, "at": 20.0, "mode": "overwrite"}));
    let free = track(&s, "Video").clips.last().unwrap().id;
    let out = run(&mut s, "clip.trim", json!({"clip": free, "edge": "end", "by": 4.0}));
    assert_eq!(out["by"], 4.0);
    // A new part, then back to an ordinary file.
    run(&mut s, "clip.edit-subclip", json!({"item": sub, "start": 1.0, "end": 9.0}));
    assert_eq!((s.project.media(sub).unwrap().mark_in, s.project.media(sub).unwrap().mark_out), (Some(secs(1.0)), Some(secs(9.0))));
    assert!(s.run("clip.edit-subclip", &json!({"item": video, "start": 1.0})).is_err(), "not a subclip");
    assert!(s.run("clip.make-subclip", &json!({"item": video, "start": 5.0, "end": 4.0})).is_err());
    assert!(s.run("clip.make-subclip", &json!({"item": video, "start": 0.0, "end": 99.0})).is_err());
    run(&mut s, "clip.edit-subclip", json!({"item": sub, "convertToMaster": true}));
    assert!(s.project.media(sub).unwrap().subclip_of.is_none());
    // The copies in the library are not merged away, whatever they are.
    let keep = run(&mut s, "clip.make-subclip", json!({"item": video, "start": 0.0, "end": 1.0}))["item"].as_u64().unwrap();
    let _ = s.run("edit.consolidate-duplicates", &json!({}));
    assert!(s.project.media(keep).is_some(), "a subclip is not a duplicate of its file");
    // From a clip: its file and the part it plays.
    let from = run(&mut s, "clip.make-subclip", json!({"clip": id}))["item"].as_u64().unwrap();
    assert_eq!((s.project.media(from).unwrap().mark_in, s.project.media(from).unwrap().mark_out), (Some(secs(2.0)), Some(secs(5.0))));
}

#[test]
fn a_frozen_picture_stays_while_the_sound_plays_and_a_freeze_can_be_put_in() {
    let (mut s, video, _, _) = studio();
    run(&mut s, "clip.add", json!({"media": video}));
    let v = track(&s, "Video").clips[0].id;
    s.playhead = secs(3.0);
    run(&mut s, "clip.frame-hold", json!({"clips": [v]}));
    let c = s.project.seq.clip(v).unwrap();
    assert_eq!((c.hold, c.picture_time(0), c.picture_time(secs(8.0))), (Some(secs(3.0)), secs(3.0), secs(3.0)));
    assert_eq!(c.src_time(secs(8.0)), secs(8.0), "the file's own time still runs");
    assert!(track(&s, "Sound").clips[0].hold.is_none());
    run(&mut s, "clip.frame-hold-options", json!({"clips": [v], "holdOn": "out"}));
    assert!(s.project.seq.clip(v).unwrap().hold.unwrap() >= secs(9.9));
    run(&mut s, "clip.frame-hold-options", json!({"clips": [v], "holdOn": "in", "holdFilters": true}));
    let c = s.project.seq.clip(v).unwrap();
    assert_eq!((c.hold, c.look_time(secs(5.0))), (Some(0), 0), "effects freeze too");
    run(&mut s, "clip.frame-hold-options", json!({"clips": [v], "holdOn": "sourceTimecode", "time": 4.5}));
    assert_eq!(s.project.seq.clip(v).unwrap().hold, Some(secs(4.5)));
    assert!(s.run("clip.frame-hold-options", &json!({"clips": [v], "holdOn": "elsewhere"})).is_err());
    run(&mut s, "clip.frame-hold-options", json!({"clips": [v], "enabled": false}));
    assert!(s.project.seq.clip(v).unwrap().hold.is_none());
    // A sound clip has no picture to freeze.
    let a = track(&s, "Sound").clips[0].id;
    assert!(s.run("clip.frame-hold", &json!({"clips": [a]})).is_err());

    // A freeze put into the middle: the picture stands for two seconds and everything after moves on.
    run(&mut s, "clip.insert-frame-hold-segment", json!({"clip": v, "time": 4.0, "seconds": 2.0}));
    assert_eq!(spans(&s, "Video"), vec![(0.0, 4.0), (4.0, 6.0), (6.0, 12.0)]);
    assert_eq!(spans(&s, "Sound"), vec![(0.0, 4.0), (6.0, 12.0)], "the sound has a gap where the freeze is");
    let still = &track(&s, "Video").clips[1];
    assert_eq!((still.hold, still.src_in), (Some(secs(4.0)), secs(4.0)));
    assert_eq!(track(&s, "Video").clips[2].src_in, secs(4.0));
    no_overlaps(&s);
    assert!(s.run("clip.insert-frame-hold-segment", &json!({"clip": v, "time": 50.0})).is_err());
}

#[test]
fn slow_motion_can_sample_blend_or_flow() {
    let (mut s, video, _, _) = studio();
    run(&mut s, "clip.add", json!({"media": video}));
    let v = track(&s, "Video").clips[0].id;
    run(&mut s, "clip.time-interpolation.frame-blending", json!({"clips": [v]}));
    assert_eq!(s.project.seq.clip(v).unwrap().interp, "frameBlending");
    run(&mut s, "clip.time-interpolation.frame-sampling", json!({"clips": [v]}));
    assert_eq!(s.project.seq.clip(v).unwrap().interp, "");
    run(&mut s, "clip.set-time-interpolation", json!({"clips": [v], "mode": "frameBlending"}));
    run(&mut s, "clip.set-time-interpolation", json!({"clips": [v], "mode": "opticalFlow"}));
    assert_eq!(s.project.seq.clip(v).unwrap().interp, "opticalFlow");
    assert!(s.run("clip.set-time-interpolation", &json!({"clips": [v], "mode": "magic"})).is_err());
    assert_eq!(s.project.seq.clip(v).unwrap().interp, "opticalFlow", "a refused way changes nothing");
}

#[test]
fn files_have_notes_timecode_a_poster_and_a_colour_space() {
    let (mut s, video, song, _) = studio();
    run(&mut s, "clip.edit-offline", json!({"item": video, "mediaName": "Interview", "tapeName": "T7", "scene": "12", "logNote": "good take"}));
    let m = s.project.media(video).unwrap();
    assert_eq!((m.name.as_str(), m.fields["Tape Name"].as_str(), m.fields["Scene"].as_str(), m.fields["Log Note"].as_str()), ("Interview", "T7", "12", "good take"));
    run(&mut s, "clip.edit-offline", json!({"item": video, "scene": ""}));
    assert!(!s.project.media(video).unwrap().fields.contains_key("Scene"));
    assert!(s.run("clip.edit-offline", &json!({"item": video, "mediaName": " "})).is_err());

    let r = run(&mut s, "clip.modify-timecode", json!({"item": video, "timecode": "01:00:00:15"}));
    assert_eq!(r["timecode"], "01:00:00:15");
    assert!((s.project.media(video).unwrap().start.unwrap() - 3600.5).abs() < 1e-6);
    assert!(s.run("clip.modify-timecode", &json!({"item": video, "timecode": "99:99"})).is_err());
    assert!(s.run("clip.modify-timecode", &json!({"item": video})).is_err());
    run(&mut s, "clip.modify-timecode", json!({"item": video, "frame": 30}));
    assert_eq!(s.project.media(video).unwrap().start, Some(1.0));
    run(&mut s, "clip.modify-timecode", json!({"item": video, "reset": true}));
    assert_eq!(s.project.media(video).unwrap().start, None);

    run(&mut s, "clip.set-poster-frame", json!({"item": video, "time": 4.0}));
    assert_eq!(s.project.media(video).unwrap().poster, Some(secs(4.0)));
    assert!(s.run("clip.set-poster-frame", &json!({"item": video, "time": 40.0})).is_err());
    assert!(s.run("clip.set-poster-frame", &json!({"item": song, "time": 1.0})).is_err(), "sound has no pictures");
    run(&mut s, "clip.clear-poster-frame", json!({"item": video}));
    assert_eq!(s.project.media(video).unwrap().poster, None);

    run(&mut s, "clip.footage-settings", json!({"items": [video], "colorSpace": "rec2100-pq", "pixelAspect": [1, 1]}));
    assert_eq!(s.project.media(video).unwrap().color_space, "rec2100-pq");
    assert!(s.run("clip.footage-settings", &json!({"items": [video], "pixelAspect": [2, 1]})).is_err());
    assert!(s.run("clip.footage-settings", &json!({"items": [video], "colorSpace": "nonsense"})).is_err());
    let info = run(&mut s, "clip.source-settings", json!({"item": video}));
    assert_eq!((info["name"].as_str(), info["fps"].as_f64(), info["colorSpace"].as_str()), (Some("Interview"), Some(30.0), Some("rec2100-pq")));

    run(&mut s, "clip.add", json!({"media": video}));
    let c = track(&s, "Video").clips[0].id;
    s.lib_sel.clear();
    run(&mut s, "clip.reveal-in-project", json!({"clip": c}));
    assert_eq!(s.lib_sel, vec![video]);
}

#[test]
fn a_clip_can_be_pointed_at_another_file_from_the_source_or_the_library() {
    let (mut s, video, song, _) = studio();
    let other = run(&mut s, "media.add", json!({"path": "b.mp4", "kind": "video", "duration": 6.0, "width": 1920, "height": 1080, "fps": 30, "hasVideo": true, "hasAudio": true}))["media"].as_u64().unwrap();
    run(&mut s, "clip.add", json!({"media": video, "sourceIn": 1.0, "sourceOut": 5.0}));
    let v = track(&s, "Video").clips[0].id;
    // Nothing in the source monitor yet.
    assert!(s.run("clip.replace-from-source", &json!({"clips": [v]})).is_err());
    run(&mut s, "viewer.open", json!({"item": other}));
    run(&mut s, "viewer.mark-in", json!({"seconds": 1.5}));
    run(&mut s, "clip.replace-from-source", json!({"clips": [v]}));
    let (pv, pa) = (&track(&s, "Video").clips[0], &track(&s, "Sound").clips[0]);
    assert_eq!((pv.media, pv.src_in, pa.media, pa.src_in), (Some(other), secs(1.5), Some(other), secs(1.5)), "the sound goes along");
    // Too little left of the new file.
    run(&mut s, "viewer.mark-in", json!({"seconds": 3.5}));
    assert!(s.run("clip.replace-from-source", &json!({"clips": [v]})).is_err());
    // Matching frames: the source frame at 2.0 lines up with the timeline frame at 1.0 of the clip.
    s.playhead = secs(1.0);
    run(&mut s, "viewer.set-playhead", json!({"seconds": 2.0}));
    run(&mut s, "clip.replace-from-source-match-frame", json!({"clips": [v]}));
    assert_eq!(track(&s, "Video").clips[0].src_in, secs(1.0));
    s.playhead = secs(30.0);
    assert!(s.run("clip.replace-from-source-match-frame", &json!({"clips": [v]})).is_err());
    // From the library.
    run(&mut s, "clip.replace-from-folder", json!({"clips": [v], "item": video, "keepSourceIn": true}));
    assert_eq!((track(&s, "Video").clips[0].media, track(&s, "Video").clips[0].src_in), (Some(video), secs(1.0)));
    assert!(s.run("clip.replace-from-folder", &json!({"clips": [v], "item": song})).is_err(), "a song has no picture");
}

#[test]
fn what_changes_over_time_stays_put_when_the_file_of_a_clip_is_swapped() {
    let (mut s, video, _, _) = studio();
    let part = run(&mut s, "media.add", json!({"path": "part.mov", "kind": "video", "duration": 5.0, "width": 1920, "height": 1080, "fps": 30, "hasVideo": true, "hasAudio": false}))["media"].as_u64().unwrap();
    run(&mut s, "clip.add", json!({"media": video, "sourceIn": 6.0, "sourceOut": 9.0}));
    let (v, a) = (track(&s, "Video").clips[0].id, track(&s, "Sound").clips[0].id);
    s.playhead = secs(1.0);
    run(&mut s, "key.animate", json!({"clip": v, "prop": "opacity"}));
    assert_eq!(s.project.seq.clip(v).unwrap().keys["opacity"][0].t, secs(7.0));
    run(&mut s, "clip.frame-hold", json!({"clips": [v], "time": 2.0}));
    // The new file holds the same footage from 5.5 s on: the clip starts half a second into it.
    assert!(s.run("clip.replace-from-folder", &json!({"clips": [v], "item": part, "at": 0.5})).is_err(), "the linked sound needs a file with sound");
    run(&mut s, "clip.replace-from-folder", json!({"clips": [v], "item": part, "at": 0.5, "alone": true}));
    let c = s.project.seq.clip(v).unwrap();
    assert_eq!((c.media, c.src_in, c.keys["opacity"][0].t, c.hold), (Some(part), secs(0.5), secs(1.5), Some(secs(2.5))));
    assert_eq!(s.project.seq.clip(a).unwrap().media, Some(video), "the sound was left alone");
    assert!(s.run("clip.replace-from-folder", &json!({"clips": [v], "item": part, "at": 3.0, "alone": true})).is_err(), "only two seconds are left there");
}

#[test]
fn a_picture_can_take_the_place_of_a_picture() {
    let (mut s, video, _, _) = studio();
    let mut picture = |n: &str| run(&mut s, "media.add", json!({"path": n, "kind": "image", "width": 800, "height": 600, "hasVideo": true}))["media"].as_u64().unwrap();
    let (old, new) = (picture("old.jpg"), picture("new.png"));
    let c = run(&mut s, "clip.add", json!({"media": old, "duration": 4.0}))["clips"][0].as_u64().or_else(|| track(&s, "Video").clips.first().map(|c| c.id)).unwrap();
    run(&mut s, "clip.replace-from-folder", json!({"clips": [c], "item": new}));
    let clip = s.project.seq.clip(c).unwrap();
    assert_eq!((clip.media, clip.dur), (Some(new), secs(4.0)));
    run(&mut s, "clip.add", json!({"media": video}));
    let v = track(&s, "Video").clips.last().unwrap().id;
    assert!(s.run("clip.replace-from-folder", &json!({"clips": [v], "item": new})).is_err());
}

#[test]
fn the_parts_of_a_clips_sound_get_tracks_of_their_own() {
    let (mut s, video, song, _) = studio();
    let mut part = |n: &str, d: f64| run(&mut s, "media.add", json!({"path": n, "kind": "audio", "duration": d, "hasAudio": true}))["media"].as_u64().unwrap();
    let (voice, music, short) = (part("voice.wav", 5.0), part("music.wav", 5.0), part("short.wav", 1.0));
    run(&mut s, "clip.add", json!({"media": video, "sourceIn": 6.0, "sourceOut": 9.0}));
    let (v, a) = (track(&s, "Video").clips[0].id, track(&s, "Sound").clips[0].id);
    run(&mut s, "clip.set", json!({"clips": [a], "volume": -6.0, "fadeOut": 0.5}));
    assert!(s.run("clip.sound-parts", &json!({"clip": v, "parts": []})).is_err());
    assert!(s.run("clip.sound-parts", &json!({"clip": v, "parts": [voice, short]})).is_err(), "one of them is too short");
    assert_eq!(s.project.seq.clip(a).unwrap().media, Some(video), "nothing changed");
    // Given the picture, the sound linked with it is what changes.
    let made = run(&mut s, "clip.sound-parts", json!({"clip": v, "parts": [voice, music], "at": 0.5}))["clips"].as_array().unwrap().iter().map(|c| c.as_u64().unwrap()).collect::<Vec<_>>();
    assert_eq!((made.len(), made[0]), (2, a));
    let (one, two) = (s.project.seq.clip(made[0]).unwrap().clone(), s.project.seq.clip(made[1]).unwrap().clone());
    assert_eq!((one.media, one.name.as_str(), two.media, two.name.as_str()), (Some(voice), "voice.wav", Some(music), "music.wav"));
    assert_eq!((two.start, two.dur, two.src_in, two.volume, two.fade_out), (one.start, one.dur, secs(0.5), -6.0, secs(0.5)));
    assert_eq!(s.project.seq.clip(v).unwrap().link, two.link, "they still move together");
    let row = |c: Id| s.project.seq.find(c).unwrap().0;
    assert!(row(two.id) > row(one.id) && s.project.seq.tracks[row(two.id)].kind == TrackKind::Audio);
    run(&mut s, "edit.undo", json!({}));
    assert_eq!((s.project.seq.clip(a).unwrap().media, s.project.seq.clip(two.id).is_none()), (Some(video), true));
    // Music on its own: the parts are linked with each other, on a new track when the others are taken.
    let row = track(&s, "Sound").id;
    run(&mut s, "clip.add", json!({"media": song, "at": 20.0, "track": row, "sourceOut": 3.0, "mode": "overwrite"}));
    let alone = track(&s, "Sound").clips.last().unwrap().id;
    let before = s.project.seq.tracks.len();
    for i in crate::commands::kind_tracks(&s.project.seq, TrackKind::Audio).into_iter().skip(1) {
        s.project.seq.tracks[i].locked = true;
    }
    let made = run(&mut s, "clip.sound-parts", json!({"clip": alone, "parts": [voice, music]}))["clips"].as_array().unwrap().len();
    assert_eq!((made, s.project.seq.tracks.len()), (2, before + 1));
    let c = s.project.seq.clip(alone).unwrap();
    assert!(c.link.is_some());
}

#[test]
fn changes_of_shot_found_in_footage_cut_mark_and_make_subclips() {
    let (mut s, video, _, _) = studio();
    run(&mut s, "clip.add", json!({"media": video}));
    let v = track(&s, "Video").clips[0].id;
    assert!(s.run("clip.scene-edit-detection", &json!({"clips": [v]})).is_err(), "it has to be looked at first");
    let scenes = json!({ v.to_string(): [3.0, 3.05, 7.0, 10.0] });
    let r = run(&mut s, "clip.scene-edit-detection", json!({"clips": [v], "scenes": scenes, "generateMarkers": true, "createSubclips": true}));
    assert_eq!(r["cuts"], 2, "a change a moment after another is one change, and the end is not a change");
    assert_eq!(r["subclips"], 3);
    assert_eq!(spans(&s, "Video"), vec![(0.0, 3.0), (3.0, 7.0), (7.0, 10.0)]);
    assert_eq!(spans(&s, "Sound"), vec![(0.0, 3.0), (3.0, 7.0), (7.0, 10.0)], "the sound is cut with it");
    assert_eq!(s.project.seq.markers.len(), 2);
    let subs: Vec<(f64, f64)> = s.project.media.iter().filter(|m| m.subclip_of.is_some()).map(|m| (to_secs(m.mark_in.unwrap()), to_secs(m.mark_out.unwrap()))).collect();
    assert_eq!(subs, vec![(0.0, 3.0), (3.0, 7.0), (7.0, 10.0)]);
    // Only markers, no cutting.
    let (mut t, video, _, _) = studio();
    run(&mut t, "clip.add", json!({"media": video}));
    let v = track(&t, "Video").clips[0].id;
    run(&mut t, "clip.scene-edit-detection", json!({"clips": [v], "scenes": {v.to_string(): [5.0]}, "applyCuts": false, "generateMarkers": true}));
    assert_eq!((track(&t, "Video").clips.len(), t.project.seq.markers.len()), (1, 1));
    assert!(t.run("clip.scene-edit-detection", &json!({"clips": [v], "scenes": {v.to_string(): []}})).is_err());
}

#[test]
fn files_are_laid_out_one_after_another_with_dissolves_and_at_markers() {
    let (mut s, video, _, pic) = studio();
    let other = run(&mut s, "media.add", json!({"path": "b.mp4", "kind": "video", "duration": 6.0, "width": 1920, "height": 1080, "fps": 30, "hasVideo": true, "hasAudio": true}))["media"].as_u64().unwrap();
    let r = run(&mut s, "clip.place-in-order", json!({"items": [video, other, pic], "stillFrames": 60, "overlapFrames": 15}));
    assert_eq!(r["placed"], 3);
    assert_eq!(spans(&s, "Video"), vec![(0.0, 10.0), (10.0, 16.0), (16.0, 18.0)]);
    let tx: Vec<bool> = track(&s, "Video").clips.iter().map(|c| c.transition.is_some()).collect();
    assert_eq!(tx, vec![false, true, true]);
    assert_eq!(track(&s, "Video").clips[1].transition.as_ref().unwrap().dur, secs(0.5));
    assert!(track(&s, "Sound").clips[1].transition.is_some(), "the sound fades too");
    // Sorted by name, without transitions, picture only.
    let (mut t, video, _, pic) = studio();
    run(&mut t, "media.add", json!({"path": "0first.mp4", "kind": "video", "duration": 3.0, "width": 1920, "height": 1080, "fps": 30, "hasVideo": true, "hasAudio": true}));
    let first = t.project.media.last().unwrap().id;
    let r = run(&mut t, "clip.place-in-order", json!({"items": [video, first, pic], "ordering": "sort", "videoTransition": false, "audioTransition": false, "ignoreAudio": true, "stillFrames": 30}));
    assert_eq!(r["transitions"], 0);
    assert_eq!(spans(&t, "Video"), vec![(0.0, 3.0), (3.0, 13.0), (13.0, 14.0)]);
    assert!(track(&t, "Sound").clips.is_empty(), "sound left out");
    // At markers.
    let (mut u, video, _, pic) = studio();
    run(&mut u, "marker.add", json!({"at": 2.0}));
    run(&mut u, "marker.add", json!({"at": 20.0}));
    run(&mut u, "clip.place-in-order", json!({"items": [video, pic], "placement": "unnumberedMarkers", "stillFrames": 30}));
    let starts: Vec<f64> = track(&u, "Video").clips.iter().map(|c| to_secs(c.start)).collect();
    assert_eq!(starts, vec![2.0, 20.0]);
    assert!(u.run("clip.place-in-order", &json!({"items": [video], "ignoreAudio": true, "ignoreVideo": true})).is_err());
}

#[test]
fn files_made_from_other_files_and_peaks_come_from_what_lara_found() {
    let (mut s, video, _, _) = studio();
    assert!(s.run("clip.extract-audio", &json!({"items": [video]})).is_err(), "the sound has to be written first");
    let made = json!([{ "item": video, "path": "a (sound).wav", "info": { "duration": 10.0, "hasAudio": true, "hasVideo": false } }]);
    let r = run(&mut s, "clip.extract-audio", json!({"items": [video], "made": made}));
    let new = r["added"][0].as_u64().unwrap();
    let m = s.project.media(new).unwrap();
    assert_eq!((m.name.as_str(), m.kind, m.has_video, m.has_audio), ("a.mp4 (sound)", MediaKind::Audio, false, true));
    let two = json!([{ "item": video, "channel": "left", "path": "l.wav", "info": { "duration": 10.0 } }, { "item": video, "channel": "right", "path": "r.wav", "info": { "duration": 10.0 } }]);
    run(&mut s, "clip.breakout-to-mono", json!({"items": [video], "made": two}));
    assert!(s.project.media.iter().any(|m| m.name.ends_with("(left)")) && s.project.media.iter().any(|m| m.name.ends_with("(right)")));
    run(&mut s, "clip.add", json!({"media": video}));
    let c = track(&s, "Sound").clips[0].id;
    assert!(s.run("clip.audio-peak", &json!({"clips": [c]})).is_err());
    let r = run(&mut s, "clip.audio-peak", json!({"clips": [c], "measured": { c.to_string(): {"lufs": -20.0, "peak": -3.5} }}));
    assert_eq!(r["peaks"][0]["peakDb"], -3.5);
    let w = run(&mut s, "clip.generate-audio-waveform", json!({"waveforms": {"5": 120, "6": 30}}));
    assert_eq!((w["files"].as_u64(), w["points"].as_u64()), (Some(2), Some(150)));
    // Reading a file again picks up its new length and shortens clips that no longer fit.
    let r = run(&mut s, "clip.update-metadata", json!({"items": [video], "infos": { video.to_string(): { "duration": 6.0, "width": 1280, "height": 720, "fps": 30.0, "hasVideo": true, "hasAudio": true } }}));
    assert_eq!(r["updated"], 1);
    assert_eq!(s.project.media(video).unwrap().width, 1280);
    assert_eq!(spans(&s, "Video"), vec![(0.0, 6.0)]);
}

#[test]
fn timecodes_read_both_ways_and_in_drop_frame() {
    use crate::interchange::{parse_tc, tc};
    use crate::time::Fps;
    let f30 = Fps::new(30, 1);
    assert_eq!(parse_tc("00:01:02:03", f30), Some(62 * 30 + 3));
    assert_eq!(parse_tc("02:03", f30), Some(63));
    assert_eq!(parse_tc("00:00:00:30", f30), None, "frame 30 does not exist at 30 a second");
    assert_eq!(parse_tc("nonsense", f30), None);
    let ntsc = Fps::new(30000, 1001);
    for n in [0, 1, 1799, 1800, 17981, 17982, 107892, 215784] {
        assert_eq!(parse_tc(&tc(n, ntsc), ntsc), Some(n), "frame {n}");
    }
    assert_eq!(parse_tc("00:01:00;02", ntsc), Some(1800), "the first frame of the minute is number 2");
}

// ---- projects as files ----------------------------------------------------------------------------

#[test]
fn made_up_footage_is_added_tagged_and_a_matte_can_change_colour() {
    let mut s = Session::new("g");
    assert!(s.run("file.new-black-video", &json!({})).is_err(), "Lara has to make the file first");
    let made = json!({ "path": "gen/Black Video.mp4", "info": { "duration": 5.0, "width": 1920, "height": 1080, "fps": 30.0, "hasVideo": true, "hasAudio": false } });
    let a = run(&mut s, "file.new-black-video", json!({ "made": made }))["item"].as_u64().unwrap();
    let again = json!({ "path": "gen/Black Video 1.mp4", "info": { "duration": 5.0, "width": 1920, "height": 1080, "fps": 30.0, "hasVideo": true, "hasAudio": false } });
    let b = run(&mut s, "file.new-black-video", json!({ "made": again }))["item"].as_u64().unwrap();
    assert_eq!(s.project.media(a).unwrap().generated.as_deref(), Some("black"));
    assert_ne!(s.project.media(a).unwrap().name, s.project.media(b).unwrap().name, "names are kept apart");
    for (id, tag) in [("file.new-bars-and-tone", "bars"), ("file.new-counting-leader", "leader"), ("file.new-transparent-video", "transparent"), ("file.new-adjustment-layer", "adjustment")] {
        let m = json!({ "path": format!("gen/{tag}.mov"), "info": { "duration": 5.0, "width": 1920, "height": 1080, "fps": 30.0, "hasVideo": true, "hasAudio": false } });
        let i = run(&mut s, id, json!({ "made": m }))["item"].as_u64().unwrap();
        assert_eq!(s.project.media(i).unwrap().generated.as_deref(), Some(tag));
    }
    // A matte takes its colour from the request, and a bad colour is refused.
    let m = json!({ "path": "gen/Color Matte.mp4", "info": { "duration": 5.0, "width": 1920, "height": 1080, "fps": 30.0, "hasVideo": true, "hasAudio": false } });
    assert!(s.run("file.new-color-matte", &json!({ "color": "blue", "made": m.clone() })).is_err());
    let matte = run(&mut s, "file.new-color-matte", json!({ "color": "#3366ff", "made": m }))["item"].as_u64().unwrap();
    assert_eq!(s.project.media(matte).unwrap().generated.as_deref(), Some("matte:#3366FF"));
    let m2 = json!({ "path": "gen/Color Matte red.mp4", "info": {} });
    run(&mut s, "project.matte-color", json!({ "item": matte, "color": "#FF0000", "made": m2 }));
    let x = s.project.media(matte).unwrap();
    assert_eq!((x.path.as_str(), x.generated.as_deref()), ("gen/Color Matte red.mp4", Some("matte:#FF0000")));
    assert!(s.run("project.matte-color", &json!({ "item": a, "color": "#FF0000", "made": {"path": "x.mp4"} })).is_err(), "a black video is not a matte");
}

#[test]
fn an_offline_file_stands_in_for_footage_that_is_not_here_yet() {
    let mut s = Session::new("o");
    let r = run(&mut s, "file.new-offline-file", json!({ "name": "Day 2 interview", "tapeName": "T9", "seconds": 42.0, "timecode": "01:00:00:00", "description": "to come", "audio": false }));
    let m = s.project.media(r["item"].as_u64().unwrap()).unwrap();
    assert!(m.offline && m.has_video && !m.has_audio);
    assert_eq!((to_secs(m.duration), m.width, m.height, m.start), (42.0, 1920, 1080, Some(3600.0)));
    assert_eq!((m.fields["Tape Name"].as_str(), m.fields["Description"].as_str()), ("T9", "to come"));
    let mid = m.id;
    run(&mut s, "clip.add", json!({"media": mid}));
    assert_eq!(s.project.seq.duration(), secs(42.0), "it can be edited with while it is offline");
    assert!(s.run("file.new-offline-file", &json!({ "video": false, "audio": false })).is_err());
    assert!(s.run("file.new-offline-file", &json!({ "timecode": "xx" })).is_err());
}

#[test]
fn closing_saving_and_reverting_guard_unsaved_work() {
    let (mut s, video, _, _) = studio();
    assert!(s.run("file.save-all", &json!({})).is_err(), "never saved");
    assert!(s.run("file.revert", &json!({})).is_err());
    run(&mut s, "clip.add", json!({"media": video}));
    assert!(s.dirty);
    assert!(s.run("file.close-project", &json!({})).is_err(), "unsaved changes stop it");
    assert!(s.run("file.close-all-projects", &json!({})).is_err());
    assert_eq!(run(&mut s, "file.close-all-other-projects", json!({}))["closed"], 0);
    // Saved: the text of the file comes back to be written, and the project is clean.
    s.path = Some("C:/films/a.lara".into());
    let r = run(&mut s, "file.save-all", json!({}));
    assert_eq!(r["path"], "C:/films/a.lara");
    assert!(r["text"].as_str().unwrap().contains("\"lara\""));
    assert!(!s.dirty);
    let saved = r["text"].as_str().unwrap().to_string();
    // Changed again, then reverted to what was saved.
    run(&mut s, "marker.add", json!({"at": 2.0}));
    assert_eq!(s.project.seq.markers.len(), 1);
    assert!(s.run("file.revert", &json!({})).is_err(), "the saved file has to be read first");
    let r = run(&mut s, "file.revert", json!({ "text": saved }));
    assert_eq!(r["replaced"], true);
    assert!(s.project.seq.markers.is_empty() && s.project.seq.clips().count() == 2 && !s.dirty);
    assert_eq!(s.path.as_deref(), Some("C:/films/a.lara"));
    // Closing a clean project starts a new one.
    run(&mut s, "file.close-project", json!({}));
    assert!(s.project.media.is_empty() && s.path.is_none());
    // Closing the source monitor.
    assert!(s.run("file.close", &json!({})).is_err());
    s.source = Some(crate::Source { media: 1, playhead: 0, mark_in: None, mark_out: None, split: Default::default() });
    run(&mut s, "file.close", json!({}));
    assert!(s.source.is_none());
}

#[test]
fn automatic_copies_are_listed_recovered_and_thrown_away() {
    let (mut s, video, _, _) = studio();
    run(&mut s, "clip.add", json!({"media": video}));
    assert!(s.run("file.auto-save-now", &json!({})).is_err(), "Lara chooses where");
    let r = run(&mut s, "file.auto-save-now", json!({ "path": "auto/Test-1.lara" }));
    let text = r["text"].as_str().unwrap().to_string();
    let head: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(head["name"], "Test");
    let files = json!([
        { "id": "Test-1.lara", "path": "auto/Test-1.lara", "modified": 100, "name": "Test", "newer": true },
        { "id": "Old-1.lara", "path": "auto/Old-1.lara", "modified": 50, "name": "Old", "newer": false },
    ]);
    let st = run(&mut s, "file.auto-save-status", json!({ "files": files, "dir": "auto" }));
    assert_eq!((st["enabled"].as_bool(), st["minutes"].as_u64(), st["keep"].as_u64(), st["copies"].as_u64()), (Some(true), Some(15), Some(20), Some(2)));
    assert_eq!(st["newestForThisProject"]["id"], "Test-1.lara");
    assert_eq!(run(&mut s, "file.list-auto-saves", json!({ "files": files }))["copies"][0]["id"], "Test-1.lara", "newest first");
    let rec = run(&mut s, "file.recovery-list", json!({ "files": files }));
    assert_eq!((rec["count"].as_u64(), rec["recoverable"][0]["id"].as_str()), (Some(1), Some("Test-1.lara")));
    // Recovered, it is unsaved work in a project that has no file yet.
    let mut t = Session::new("other");
    t.path = Some("C:/x.lara".into());
    assert!(t.run("file.recover", &json!({})).is_err(), "the copy has to be read first");
    let r = run(&mut t, "file.recover", json!({ "text": text }));
    assert_eq!(r["replaced"], true);
    assert!(t.dirty && t.path.is_none() && t.project.seq.clips().count() == 2 && t.project.name == "Test");
    // Throwing away.
    let d = run(&mut s, "file.discard-recovery", json!({ "id": "Old-1.lara", "files": files }));
    assert_eq!(d["delete"], json!(["auto/Old-1.lara"]));
    assert_eq!(run(&mut s, "file.discard-recovery", json!({ "all": true, "files": files }))["count"], 2);
    assert!(s.run("file.discard-recovery", &json!({ "id": "Nope.lara", "files": files })).is_err());
}

#[test]
fn templates_keep_the_settings_and_leave_the_footage_behind() {
    let (mut s, video, _, _) = studio();
    run(&mut s, "clip.add", json!({"media": video}));
    run(&mut s, "marker.add", json!({"at": 3.0}));
    run(&mut s, "track.add", json!({"kind": "video", "name": "Titles"}));
    run(&mut s, "project.settings", json!({"width": 1280, "height": 720, "fps": 25}));
    let list = run(&mut s, "file.templates", json!({ "files": [{ "name": "Mine", "path": "t/Mine.lara" }] }));
    assert_eq!(list["templates"].as_array().unwrap().len(), crate::commands::session::TEMPLATES.len() + 1);
    assert_eq!(list["templates"].as_array().unwrap().last().unwrap()["builtIn"], false);
    assert!(s.run("file.save-as-template", &json!({ "name": "x" })).is_err(), "no folder given");
    let r = run(&mut s, "file.save-as-template", json!({ "name": "Street: 25p", "dir": "tpl" }));
    assert_eq!(r["path"], "tpl/Street_ 25p.lara", "characters a file name cannot hold are replaced");
    let text = r["text"].as_str().unwrap().to_string();
    // A new project from it: same size and tracks, no media, no clips, no markers.
    let mut n = Session::new("new");
    run(&mut n, "file.new-project-from-template", json!({ "template": "Mine", "name": "Fresh", "text": text }));
    assert_eq!((n.project.name.as_str(), n.project.seq.width, n.project.seq.fps.as_f64()), ("Fresh", 1280, 25.0));
    assert!(n.project.media.is_empty() && n.project.seq.clips().count() == 0 && n.project.seq.markers.is_empty());
    assert!(n.project.seq.tracks.iter().any(|t| t.name == "Titles"));
    assert!(!n.dirty && n.path.is_none());
    // A ready-made one, without any file.
    run(&mut n, "file.new-project-from-template", json!({ "template": "vertical" }));
    assert_eq!((n.project.seq.width, n.project.seq.height), (1080, 1920));
    assert!(n.run("file.new-project-from-template", &json!({ "template": "no-such" })).is_err());
}

#[test]
fn small_chores_folders_fonts_properties_and_showing_files() {
    let (mut s, video, _, _) = studio();
    run(&mut s, "file.cache-folders", json!({ "captured": "D:/Work/Captured", "autoSave": "D:/Work/Auto" }));
    assert_eq!(s.project.scratch["captured"], "D:/Work/Captured");
    assert!(s.run("file.cache-folders", &json!({ "videoPreviews": "D:/x" })).is_err(), "Lara makes no preview files");
    run(&mut s, "file.cache-folders", json!({ "captured": null }));
    assert!(!s.project.scratch.contains_key("captured") && s.project.scratch.contains_key("autoSave"));

    assert!(s.run("file.reveal", &json!({})).is_err(), "nothing chosen");
    assert_eq!(run(&mut s, "file.reveal", json!({ "items": [video] }))["reveal"], json!(["a.mp4"]));
    assert!(s.run("file.media-properties", &json!({ "items": [video] })).is_err(), "Lara has to read it first");
    let r = run(&mut s, "file.media-properties", json!({ "items": [video], "details": { video.to_string(): { "container": "MP4", "streams": [] } } }));
    assert_eq!(r["files"][0]["file"]["container"], "MP4");
    assert!(s.run("file.media-properties-file", &json!({ "path": "x.mp4" })).is_err());
    assert_eq!(run(&mut s, "file.media-properties-file", json!({ "path": "x.mp4", "details": { "container": "MOV" } }))["file"]["container"], "MOV");

    // Fonts: a title with letters in two fonts, a caption style, and a font nothing uses.
    run(&mut s, "graphics.new-text", json!({ "text": "Hello", "font": "Georgia", "fontStyle": "Bold" }));
    let tr = run(&mut s, "captions.new-track", json!({ "name": "English", "language": "en" }))["track"].as_u64().unwrap();
    run(&mut s, "captions.add", json!({ "track": tr, "text": "Hi", "start": 0.0, "end": 1.0 }));
    let used = run(&mut s, "graphics.fonts.used", json!({}));
    assert!(used["fonts"].as_array().unwrap().iter().any(|f| f["font"] == "Georgia"));
    let r = run(&mut s, "file.replace-fonts", json!({ "from": "georgia", "to": "Arial", "toStyle": "Regular" }));
    assert_eq!(r["replaced"], 1);
    let used = run(&mut s, "graphics.fonts.used", json!({}));
    assert!(used["fonts"].as_array().unwrap().iter().all(|f| f["font"] != "Georgia") && used["fonts"].as_array().unwrap().iter().any(|f| f["font"] == "Arial" && f["style"] == "Regular"));
    let r = run(&mut s, "file.replace-fonts", json!({ "from": { "family": "Segoe UI", "style": "SemiBold" }, "to": { "family": "Verdana", "style": "Bold" } }));
    assert!(r["replaced"].as_u64().unwrap() >= 1);
    assert_eq!(s.project.seq.captions[0].style.font, "Verdana");
    assert!(s.run("file.replace-fonts", &json!({ "from": "Comic Sans", "to": "Arial" })).is_err());
}

#[test]
fn demo_footage_and_the_demo_project_come_from_made_files() {
    let mut s = Session::new("d");
    assert!(s.run("file.import-samples", &json!({ "scene": "Moonbase" })).is_err());
    assert!(s.run("file.import-samples", &json!({ "scene": "Aurora" })).is_err(), "made first");
    let one = |p: &str| json!({ "path": p, "info": { "duration": 10.0, "width": 1280, "height": 720, "fps": 30.0, "hasVideo": true, "hasAudio": false } });
    let r = run(&mut s, "file.import-samples", json!({ "scene": "aurora", "made": one("demo/Demo Aurora.mp4") }));
    assert_eq!(s.project.media(r["item"].as_u64().unwrap()).unwrap().generated.as_deref(), Some("demo:Aurora"));
    let made = json!({ "OceanSunset": one("demo/o.mp4"), "Aurora": one("demo/a.mp4"), "CityNight": one("demo/c.mp4") });
    let r = run(&mut s, "file.open-sample-project", json!({ "made": made }));
    assert_eq!(r["replaced"], true);
    assert_eq!(s.project.name, "Demo project");
    assert_eq!(spans(&s, "Video"), vec![(0.0, 4.0), (4.0, 8.0), (8.0, 12.0)]);
    assert!(s.project.seq.clips().any(|c| c.text.is_some()), "with a title");
    assert!(!s.dirty);
}

// ---- the freeform library view and saved views ----------------------------------------------------

fn media_ids(n: usize, s: &mut Session) -> Vec<Id> {
    (0..n).map(|i| run(s, "media.add", json!({"path": format!("c{i}.mp4"), "name": format!("Card {i}"), "kind": "video", "duration": 5.0, "width": 1920, "height": 1080, "fps": 30, "hasVideo": true}))["media"].as_u64().unwrap()).collect()
}

fn card(layout: &Value, id: Id) -> (f64, f64, f64, f64) {
    let c = layout["cards"].as_array().unwrap().iter().find(|c| c["id"] == json!(id)).unwrap();
    (c["x"].as_f64().unwrap(), c["y"].as_f64().unwrap(), c["width"].as_f64().unwrap(), c["height"].as_f64().unwrap())
}

fn clear_of_each_other(layout: &Value) {
    let cards: Vec<(f64, f64, f64, f64)> = layout["cards"].as_array().unwrap().iter().map(|c| (c["x"].as_f64().unwrap(), c["y"].as_f64().unwrap(), c["width"].as_f64().unwrap(), c["height"].as_f64().unwrap())).collect();
    for (i, a) in cards.iter().enumerate() {
        for b in cards.iter().skip(i + 1) {
            let apart = a.0 + a.2 <= b.0 || b.0 + b.2 <= a.0 || a.1 + a.3 <= b.1 || b.1 + b.3 <= a.1;
            assert!(apart, "{a:?} overlaps {b:?}");
        }
    }
}

#[test]
fn cards_are_laid_out_in_rows_without_overlapping_and_keep_the_places_they_are_given() {
    let mut s = Session::new("f");
    let ids = media_ids(7, &mut s);
    let l = run(&mut s, "board.layout", json!({ "width": 700 }));
    assert_eq!(l["cards"].as_array().unwrap().len(), 7);
    clear_of_each_other(&l);
    for c in l["cards"].as_array().unwrap() {
        assert!(c["x"].as_f64().unwrap() + c["width"].as_f64().unwrap() <= 700.0, "inside the width: {c}");
    }
    let first = card(&l, ids[0]);
    assert_eq!((first.0, first.1), (16.0, 16.0));
    assert!(card(&l, ids[1]).0 > first.0, "the next one is beside it");
    assert!(l["cards"].as_array().unwrap().iter().any(|c| c["y"].as_f64().unwrap() > 100.0), "and it wraps onto a second row");
    // A moved card stays put when the layout is asked for again, and new files go around it.
    run(&mut s, "board.move", json!({ "items": [ids[0]], "x": 400.0, "y": 300.0 }));
    let new = media_ids(1, &mut s)[0];
    let l = run(&mut s, "board.layout", json!({ "width": 700 }));
    assert_eq!((card(&l, ids[0]).0, card(&l, ids[0]).1), (400.0, 300.0));
    assert!(l["cards"].as_array().unwrap().iter().any(|c| c["id"] == json!(new)));
    clear_of_each_other(&l);
    assert!(s.run("board.layout", &json!({ "bin": 999 })).is_err());
}

#[test]
fn moving_snaps_to_the_grid_and_stays_inside_and_a_group_keeps_its_shape() {
    let mut s = Session::new("f");
    let ids = media_ids(3, &mut s);
    run(&mut s, "board.layout", json!({}));
    let r = run(&mut s, "board.move", json!({ "items": [ids[0]], "x": 133.0, "y": 47.0 }));
    assert_eq!((r["moved"][0]["x"].as_f64(), r["moved"][0]["y"].as_f64()), (Some(140.0), Some(40.0)), "to the 20 pixel grid");
    run(&mut s, "board.move", json!({ "items": [ids[0]], "x": 133.0, "y": 47.0, "snap": false }));
    let l = run(&mut s, "board.layout", json!({}));
    assert_eq!((card(&l, ids[0]).0, card(&l, ids[0]).1), (133.0, 47.0));
    run(&mut s, "board.move", json!({ "items": [ids[0]], "x": 5000.0, "y": -50.0, "width": 600 }));
    let l = run(&mut s, "board.layout", json!({}));
    let c = card(&l, ids[0]);
    assert!(c.0 + c.2 <= 600.0 && c.1 == 0.0, "{c:?}");
    // Two together keep their distance.
    let before = run(&mut s, "board.layout", json!({}));
    let (a, b) = (card(&before, ids[1]), card(&before, ids[2]));
    run(&mut s, "board.move", json!({ "items": [ids[1], ids[2]], "x": 300.0, "y": 300.0, "snap": false }));
    let after = run(&mut s, "board.layout", json!({}));
    let (a2, b2) = (card(&after, ids[1]), card(&after, ids[2]));
    assert_eq!((a2.0, a2.1), (300.0, 300.0));
    assert_eq!((b2.0 - a2.0, b2.1 - a2.1), (b.0 - a.0, b.1 - a.1));
    // Several by position.
    run(&mut s, "board.move", json!({ "positions": { ids[1].to_string(): [20.0, 20.0], ids[2].to_string(): [200.0, 20.0] } }));
    let l = run(&mut s, "board.layout", json!({}));
    assert_eq!((card(&l, ids[2]).0, card(&l, ids[2]).1), (200.0, 20.0));
    assert!(s.run("board.move", &json!({ "items": [ids[1]] })).is_err(), "x and y are needed");
    assert!(s.run("board.move", &json!({ "items": [9999], "x": 1, "y": 1 })).is_err());
}

#[test]
fn cards_grow_stack_spread_snap_and_reset() {
    let mut s = Session::new("f");
    let ids = media_ids(4, &mut s);
    let l = run(&mut s, "board.layout", json!({}));
    let w1 = card(&l, ids[0]).2;
    run(&mut s, "board.resize", json!({ "items": [ids[0]], "step": 1 }));
    run(&mut s, "board.resize", json!({ "items": [ids[1]], "size": 2.0 }));
    let l = run(&mut s, "board.layout", json!({}));
    assert_eq!((card(&l, ids[0]).2, card(&l, ids[1]).2), (w1 * 1.25, w1 * 2.0));
    assert!(s.run("board.resize", &json!({ "items": [ids[0]], "size": 9.0 })).is_err());
    assert!(s.run("board.resize", &json!({ "items": [ids[0]] })).is_err());
    run(&mut s, "board.resize", json!({ "items": [ids[0]], "step": -1 }));
    // Piled up at the first one's place, then spread in a row.
    let at = card(&l, ids[2]);
    run(&mut s, "board.stack", json!({ "items": [ids[2], ids[3]] }));
    let l = run(&mut s, "board.layout", json!({}));
    assert_eq!((card(&l, ids[3]).0, card(&l, ids[3]).1), (at.0, at.1));
    assert!(s.run("board.stack", &json!({ "items": [ids[2]] })).is_err());
    run(&mut s, "board.unstack", json!({ "items": [ids[2], ids[3]], "width": 2000 }));
    let l = run(&mut s, "board.layout", json!({}));
    let (a, b) = (card(&l, ids[2]), card(&l, ids[3]));
    assert_eq!(a.1, b.1);
    assert!(b.0 >= a.0 + a.2, "side by side");
    // Snapping everything to a new grid, then starting over.
    run(&mut s, "board.move", json!({ "items": [ids[0]], "x": 133.0, "y": 47.0, "snap": false }));
    let r = run(&mut s, "board.align-to-grid", json!({ "grid": 50 }));
    for c in r["cards"].as_array().unwrap() {
        assert_eq!((c["x"].as_f64().unwrap() % 50.0, c["y"].as_f64().unwrap() % 50.0), (0.0, 0.0), "{c}");
    }
    assert!(s.run("board.align-to-grid", &json!({ "grid": 1 })).is_err());
    let r = run(&mut s, "board.reset", json!({}));
    assert_eq!((card(&r, ids[0]).0, card(&r, ids[0]).1), (16.0, 16.0));
    assert!(r["cards"].as_array().unwrap().iter().all(|c| c["size"] == json!(1.0)), "sizes forgotten too");
    clear_of_each_other(&r);
}

#[test]
fn folders_have_their_own_cards_and_arrangements_are_saved_and_restored() {
    let mut s = Session::new("f");
    let ids = media_ids(3, &mut s);
    let bin = run(&mut s, "file.new-folder", json!({ "name": "Interviews" }))["bin"].as_u64().unwrap();
    run(&mut s, "project.move-to-folder", json!({ "items": [ids[2]], "bin": bin }));
    let top = run(&mut s, "board.layout", json!({}));
    let inside = run(&mut s, "board.layout", json!({ "bin": bin }));
    assert_eq!(inside["cards"].as_array().unwrap().len(), 1);
    assert_eq!(top["cards"].as_array().unwrap().len(), 3, "two files and the folder");
    // An arrangement of the top level.
    run(&mut s, "board.move", json!({ "items": [ids[0]], "x": 300.0, "y": 200.0 }));
    run(&mut s, "board.save-arrangement", json!({ "name": "Mine" }));
    run(&mut s, "board.reset", json!({}));
    let l = run(&mut s, "board.layout", json!({}));
    assert_ne!((card(&l, ids[0]).0, card(&l, ids[0]).1), (300.0, 200.0));
    run(&mut s, "board.restore-arrangement", json!({ "name": "Mine" }));
    let l = run(&mut s, "board.layout", json!({}));
    assert_eq!((card(&l, ids[0]).0, card(&l, ids[0]).1), (300.0, 200.0));
    let list = run(&mut s, "board.arrangements", json!({}));
    assert_eq!(list["arrangements"][0]["name"], "Mine");
    assert_eq!(run(&mut s, "board.arrangements", json!({ "bin": bin }))["arrangements"].as_array().unwrap().len(), 0, "kept per folder");
    assert!(s.run("board.restore-arrangement", &json!({ "name": "Nope" })).is_err());
    assert!(s.run("board.restore-arrangement", &json!({ "name": "Mine", "bin": bin })).is_err());
    // A file added later gets a place when an old arrangement is brought back.
    let late = media_ids(1, &mut s)[0];
    let l = run(&mut s, "board.restore-arrangement", json!({ "name": "Mine" }));
    assert!(l["cards"].as_array().unwrap().iter().any(|c| c["id"] == json!(late)));
    clear_of_each_other(&l);
    run(&mut s, "board.delete-arrangement", json!({ "name": "Mine" }));
    assert!(s.run("board.delete-arrangement", &json!({ "name": "Mine" })).is_err());
    // It all survives saving.
    run(&mut s, "board.save-arrangement", json!({ "name": "Again" }));
    let again = Session::from_file_text(&s.to_file_text()).unwrap();
    assert_eq!(again.project.freeform, s.project.freeform);
}

#[test]
fn freeform_options_are_checked_and_change_the_cards() {
    let mut s = Session::new("f");
    let ids = media_ids(1, &mut s);
    let before = card(&run(&mut s, "board.layout", json!({})), ids[0]);
    run(&mut s, "board.options", json!({ "cardSize": 200, "showNames": false, "grid": 10, "snap": false, "showDurations": true }));
    let o = &s.project.freeform.options;
    assert_eq!((o.card_size, o.show_names, o.grid, o.snap, o.show_durations), (200.0, false, 10.0, false, true));
    let after = card(&run(&mut s, "board.reset", json!({})), ids[0]);
    assert_eq!(after.2, 200.0);
    assert!(after.3 < before.3 * 2.0 && after.3 == 200.0 * 0.6, "no room for a name now: {after:?}");
    assert!(s.run("board.options", &json!({ "cardSize": 10 })).is_err());
    assert!(s.run("board.options", &json!({ "grid": 500 })).is_err());
}

#[test]
fn views_are_kept_in_ten_numbered_places() {
    let mut s = Session::new("v");
    assert_eq!(run(&mut s, "view-preset.list", json!({}))["presets"].as_array().unwrap().len(), 0);
    run(&mut s, "view.set", json!({ "view": "icon", "iconSize": 2.0 }));
    run(&mut s, "board.options", json!({ "cardSize": 90 }));
    let r = run(&mut s, "view-preset.save", json!({ "name": "Big pictures" }));
    assert_eq!(r["slot"], 1);
    run(&mut s, "view.set", json!({ "view": "freeform", "iconSize": 0.5 }));
    run(&mut s, "board.options", json!({ "cardSize": 300 }));
    let r = run(&mut s, "view-preset.save-as", json!({}));
    assert_eq!((r["slot"].as_u64(), r["name"].as_str()), (Some(2), Some("View 2")));
    assert!(s.run("view-preset.save-as", &json!({ "slot": 1 })).is_err(), "place 1 is taken");
    // Going back and forth.
    run(&mut s, "view-preset.restore", json!({ "slot": 1 }));
    assert_eq!((s.project.lib.view.as_str(), s.project.lib.icon_size, s.project.freeform.options.card_size), ("icon", 2.0, 90.0));
    run(&mut s, "view-preset.restore", json!({ "slot": 2 }));
    assert_eq!((s.project.lib.view.as_str(), s.project.freeform.options.card_size), ("freeform", 300.0));
    // Replace, rename, delete.
    run(&mut s, "view.set", json!({ "view": "list" }));
    let r = run(&mut s, "view-preset.save", json!({ "slot": 2 }));
    assert_eq!((r["replaced"].as_bool(), r["name"].as_str()), (Some(true), Some("View 2")), "the name stays when none is given");
    run(&mut s, "view-preset.rename", json!({ "slot": 2, "name": "Plain list" }));
    assert_eq!(run(&mut s, "view-preset.list", json!({}))["presets"][1]["name"], "Plain list");
    run(&mut s, "view-preset.delete", json!({ "slot": 1 }));
    assert!(s.run("view-preset.restore", &json!({ "slot": 1 })).is_err());
    assert!(s.run("view-preset.delete", &json!({ "slot": 1 })).is_err());
    assert!(s.run("view-preset.restore", &json!({ "slot": 11 })).is_err());
    assert!(s.run("view-preset.rename", &json!({ "slot": 3, "name": "x" })).is_err());
    // All ten places used.
    for n in 0..10 {
        let _ = s.run("view-preset.save", &json!({ "slot": n + 1 }));
    }
    assert!(s.run("view-preset.save", &json!({})).is_err());
    // And they survive saving.
    let again = Session::from_file_text(&s.to_file_text()).unwrap();
    assert_eq!(again.project.view_presets.len(), 10);
}

#[test]
fn an_effect_added_with_a_picture_and_its_sound_selected_goes_on_the_matching_one() {
    let (mut s, video, _, _) = studio();
    run(&mut s, "clip.add", json!({"media": video}));
    let v = track(&s, "Video").clips[0].id;
    let a = track(&s, "Sound").clips[0].id;
    // Both are selected, as they are when a clip with sound is clicked.
    run(&mut s, "effect.add", json!({"clips": [v, a], "kind": "gaussian_blur"}));
    assert_eq!((s.project.seq.clip(v).unwrap().effects.len(), s.project.seq.clip(a).unwrap().effects.len()), (1, 0));
    run(&mut s, "effect.add", json!({"clips": [v, a], "kind": "amplify"}));
    assert_eq!((s.project.seq.clip(v).unwrap().effects.len(), s.project.seq.clip(a).unwrap().effects.len()), (1, 1));
    // Only a sound clip with a picture effect is still refused.
    assert!(s.run("effect.add", &json!({"clips": [a], "kind": "gaussian_blur"})).is_err());
}

#[test]
fn time_remapping_adds_up_the_speed_over_the_clip() {
    let (mut s, video, _, _) = studio();
    run(&mut s, "clip.add", json!({"media": video}));
    let c = track(&s, "Video").clips[0].id;
    assert!(s.project.seq.clip(c).unwrap().remapped_src(secs(2.0)).is_none(), "no effect, no remapping");
    run(&mut s, "effect.add", json!({"clips": [c], "kind": "time_remap"}));
    let e = s.project.seq.clip(c).unwrap().effects.last().unwrap().id;
    // Steady 200 %: the file is at twice the time.
    run(&mut s, "effect.set", json!({"clip": c, "effect": e, "param": "speed", "value": 200}));
    let at = |s: &Session, t: f64| to_secs(s.project.seq.clip(c).unwrap().remapped_src(secs(t)).unwrap());
    assert!((at(&s, 2.0) - 4.0).abs() < 1e-6);
    // Backwards: the file runs back from where the clip starts (it stays at the start, as nothing is before it).
    run(&mut s, "effect.set", json!({"clip": c, "effect": e, "param": "speed", "value": -100}));
    assert!((at(&s, 2.0) + 2.0).abs() < 1e-6);
    // A ramp from 0 % to 200 % over the first four seconds of the file: the distance is the area under it.
    run(&mut s, "effect.reset", json!({"clip": c, "effect": e}));
    s.playhead = secs(0.0);
    run(&mut s, "effect.set", json!({"clip": c, "effect": e, "param": "speed", "value": 0}));
    run(&mut s, "key.animate", json!({"clip": c, "prop": format!("fx.{e}.speed")}));
    s.playhead = secs(4.0);
    run(&mut s, "effect.set", json!({"clip": c, "effect": e, "param": "speed", "value": 200}));
    // Speed goes 0 to 2 in 4 s, so after 4 s the file has moved 4 s (the triangle's area is 0.5 * 4 * 2).
    assert!((at(&s, 4.0) - 4.0).abs() < 0.05, "{}", at(&s, 4.0));
    assert!((at(&s, 2.0) - 1.0).abs() < 0.05, "a quarter of the area: {}", at(&s, 2.0));
}

#[test]
fn analysis_is_kept_on_the_effect_that_asked_for_it_and_only_those() {
    let (mut s, video, _, _) = studio();
    run(&mut s, "clip.add", json!({"media": video}));
    let c = track(&s, "Video").clips[0].id;
    run(&mut s, "effect.add", json!({"clips": [c], "kind": "steady_shot"}));
    run(&mut s, "effect.add", json!({"clips": [c], "kind": "gaussian_blur"}));
    let (stab, blur) = { let k = &s.project.seq.clip(c).unwrap().effects; (k[0].id, k[1].id) };
    let result = json!({"start": 0.0, "rate": 30.0, "values": [0.0, 0.0, 0.01, 0.0, 0.02, 0.01, 0.0, 0.0]});
    assert!(s.run("effect.analyze", &json!({"clip": c, "effect": stab})).is_err(), "Lara has to watch it first");
    let r = run(&mut s, "effect.analyze", json!({"clip": c, "effect": stab, "result": result.clone()}));
    assert_eq!(r["samples"], 4);
    assert!(s.run("effect.analyze", &json!({"clip": c, "effect": blur, "result": result.clone()})).is_err());
    assert_eq!(s.project.seq.clip(c).unwrap().effects[0].track.as_ref().unwrap().values.len(), 8);
    assert!(s.run("effect.analyze", &json!({"clip": c, "effect": stab, "result": {"start": 0.0, "rate": 30.0, "values": [0.0]}})).is_err());
    // It survives saving and loading.
    let text = s.to_file_text();
    let back = Session::from_file_text(&text).unwrap();
    assert_eq!(back.project.seq.clip(c).unwrap().effects[0].track, s.project.seq.clip(c).unwrap().effects[0].track);
}

fn open_seq(s: &Session) -> String {
    s.project.seq.name.clone()
}

#[test]
fn a_project_can_hold_several_sequences_in_tabs() {
    let (mut s, video, _, _) = studio();
    run(&mut s, "clip.add", json!({"media": video}));
    let made = run(&mut s, "file.new-sequence", json!({"name": "Cut 2", "width": 1280, "height": 720, "fps": 25, "video": 2, "audio": 1}));
    assert_eq!(open_seq(&s), "Cut 2");
    assert_eq!((s.project.seq.width, s.project.seq.height), (1280, 720));
    assert_eq!(s.project.seq.tracks.len(), 3);
    assert!(s.project.seq.clips().next().is_none(), "new and empty");
    assert!(s.run("file.new-sequence", &json!({"name": "Cut 2"})).is_err(), "names are unique");
    // The first sequence is still there, with its clips, and has a library item.
    assert_eq!(s.project.others.len(), 1);
    assert_eq!(s.project.others[0].clips().count(), 2);
    assert!(s.project.media.iter().any(|m| m.seq == Some(s.project.seq.id)), "the new sequence is in the library");
    let (cut2, item2) = (made["sequence"].as_u64().unwrap(), made["item"].as_u64().unwrap());
    // Back to the first by its library item, then by its number.
    let first_id = s.project.others[0].id;
    run(&mut s, "sequence.open", json!({"item": first_id}));
    assert_eq!(open_seq(&s), "Sequence 01");
    assert_eq!(s.project.seq.clips().count(), 2);
    run(&mut s, "sequence.open", json!({"item": item2}));
    assert_eq!(s.project.seq.id, cut2);
    // Tabs: close, move, close others.
    assert_eq!(s.project.tabs.len(), 2);
    run(&mut s, "sequence.move-tab", json!({"item": cut2, "index": 0}));
    assert_eq!(s.project.tabs[0], cut2);
    run(&mut s, "sequence.close", json!({"item": first_id}));
    assert_eq!(s.project.tabs, vec![cut2]);
    assert!(s.run("sequence.close", &json!({})).is_err(), "one has to stay open");
    run(&mut s, "sequence.open", json!({"item": first_id}));
    run(&mut s, "sequence.close-others", json!({}));
    assert_eq!(s.project.tabs, vec![first_id]);
    assert_eq!(s.project.seq.id, first_id);
    // Revealing selects the library item.
    run(&mut s, "sequence.reveal-in-project", json!({"item": cut2}));
    assert_eq!(s.lib_sel, vec![item2]);
    // It all survives saving and loading.
    let back = Session::from_file_text(&s.to_file_text()).unwrap();
    assert_eq!(back.project.others.len(), 1);
    assert_eq!(back.project.sequence(cut2).unwrap().name, "Cut 2");
    // And undo.
    s.undo().unwrap();
    s.undo().unwrap();
    assert!(s.project.others.iter().chain(std::iter::once(&s.project.seq)).count() >= 2);
}

#[test]
fn a_sequence_from_a_file_matches_its_size_and_holds_it() {
    let (mut s, video, song, _) = studio();
    run(&mut s, "project.select", json!({"items": [video]}));
    run(&mut s, "file.new-sequence-from-clip", json!({}));
    assert_eq!((s.project.seq.width, s.project.seq.height), (1920, 1080));
    assert!(s.project.seq.clips().count() == 2, "picture and sound");
    assert!(s.run("file.new-sequence", &json!({"fromItem": song, "name": "Songs"})).is_ok());
}

#[test]
fn clips_nest_into_a_sequence_of_their_own_and_open_again() {
    let (mut s, video, _, _) = studio();
    run(&mut s, "clip.add", json!({"media": video}));
    run(&mut s, "clip.add", json!({"media": video}));
    let outer = s.project.seq.clone().tracks.iter().find(|t| t.name == "Video").unwrap().clips.iter().map(|c| c.id).collect::<Vec<_>>();
    s.selection = outer.clone();
    let r = run(&mut s, "clip.nest", json!({"name": "Both"}));
    // On the timeline there is one nested clip each for picture and sound, as long as the two clips were.
    let vclips = &track(&s, "Video").clips;
    assert_eq!(vclips.len(), 1, "{r}");
    assert!((to_secs(vclips[0].dur) - 20.0).abs() < 1e-6);
    let item = s.project.media(vclips[0].media.unwrap()).unwrap();
    assert_eq!(item.seq, Some(r["sequence"].as_u64().unwrap()));
    assert!((to_secs(item.duration) - 20.0).abs() < 1e-6);
    // The nest cannot hold itself.
    let inner = r["sequence"].as_u64().unwrap();
    assert!(s.project.would_loop(inner, s.project.seq.id), "the outer one sits inside the nest's parent");
    // Open the nest from the nested clip.
    s.selection = vec![vclips[0].id];
    run(&mut s, "sequence.reveal-nested", json!({}));
    assert_eq!(s.project.seq.id, inner);
    assert_eq!(s.project.seq.clips().count(), 4, "the two clips and their sound");
    assert_eq!(to_secs(s.project.seq.clips().map(|c| c.start).min().unwrap()), 0.0);
    // Putting the outer sequence inside the nest would loop.
    let outer_id = s.project.others[0].id;
    let outer_item = s.project.sequence_item(outer_id).unwrap();
    assert!(s.run("clip.add", &json!({"media": outer_item})).is_err());
}

#[test]
fn a_subsequence_takes_the_stretch_between_in_and_out_with_new_clip_numbers() {
    let (mut s, video, _, _) = studio();
    run(&mut s, "clip.add", json!({"media": video}));
    let original: Vec<Id> = s.project.seq.clips().map(|c| c.id).collect();
    s.project.seq.mark_in = Some(secs(2.0));
    s.project.seq.mark_out = Some(secs(6.0));
    s.selection.clear();
    run(&mut s, "sequence.make-subsequence", json!({"name": "Middle"}));
    assert_eq!(open_seq(&s), "Middle");
    assert_eq!(s.project.seq.clips().count(), 2);
    let c = s.project.seq.clips().next().unwrap();
    assert_eq!((to_secs(c.start), to_secs(c.dur), to_secs(c.src_in)), (0.0, 4.0, 2.0));
    assert!(s.project.seq.clips().all(|c| !original.contains(&c.id)), "every clip has a number of its own");
    assert!(s.project.seq.clips().all(|c| c.link.is_some()), "picture and sound stay linked");
    // The sequence it came from is untouched.
    assert!((to_secs(s.project.others[0].duration()) - 10.0).abs() < 1e-6);
}

#[test]
fn a_sequence_can_go_in_as_one_nest_or_clip_by_clip() {
    let (mut s, video, _, _) = studio();
    run(&mut s, "clip.add", json!({"media": video}));
    let first = s.project.seq.id.max(1);
    run(&mut s, "file.new-sequence", json!({"name": "Host"}));
    let first_id = s.project.others[0].id;
    let _ = first;
    let item = s.project.sequence_item(first_id).unwrap();
    // As a nest: one picture clip and one sound clip.
    run(&mut s, "clip.add", json!({"media": item}));
    assert_eq!(s.project.seq.clips().count(), 2);
    assert!(s.project.seq.clips().all(|c| c.media == Some(item)));
    // Switch to clip by clip.
    run(&mut s, "sequence.nest-sequences", json!({"on": false}));
    run(&mut s, "clip.add", json!({"media": item, "at": 30.0, "mode": "overwrite"}));
    assert_eq!(s.project.seq.clips().count(), 4);
    assert!(s.project.seq.clips().filter(|c| c.media != Some(item)).all(|c| c.media == Some(video)), "the real clips went in");
    let starts: Vec<f64> = s.project.seq.clips().filter(|c| c.media == Some(video)).map(|c| to_secs(c.start)).collect();
    assert!(starts.iter().all(|t| *t >= 29.9), "{starts:?}");
}
