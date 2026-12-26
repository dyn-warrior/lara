---
name: lara-editing
description: How to drive Lara's editor well and cheaply - looking at the timeline without wasting tokens, finding the right command, grouping changes into one undo, ids, keyframes, and recipes for the everyday edits (J and L cuts, ripple deletes, punch-ins, picture-in-picture, split screens, speed ramps, freeze frames, jump-cut clean-up). Load it before any editing work that goes beyond one or two simple changes.
---

# Editing in Lara

Everything here is done with Lara's tools, so the person can open the timeline and change any of it by hand.

## Look cheaply
- The timeline in the message reminder is current when the person writes. After that, every edit tool answers with
  the timeline as it is: read that, do not call timeline_inspect again after each edit.
- timeline_inspect without json for the overview; with `json: true` only when you need settings or keyframes of a few
  clips. clip_inspect for one clip in full.
- render_frame `size: small` for checks, `full` only to read small text. Two or three frames are usually enough.
- project_inspect lists the library (media ids). Use the ids it gives; never guess.

## Find the right command
- Typed tools cover the common edits. For everything else: `find_commands` with plain words ("ripple delete",
  "freeze frame", "keyframe opacity", "stabilise", "remove pauses"), then `command_info` for exact parameters, then
  `run_command`. One find and one info per new command; remember them for the rest of the chat.
- Effects and transitions: `list_effects` (type picture, sound or transition) once, then use the kinds it lists.
- Several changes that belong together (a sequence of cuts, styling all titles): `run_commands`, so it is one undo.

## Ids and time
- Times are timeline seconds. Splitting, duplicating and pasting make new ids: take ids from the latest answer.
- Clips on a higher video track draw over lower ones. Overlays, titles and picture-in-picture go on upper tracks.
- Keep linked sound with its picture: move, trim and delete them together.

## Keyframes (anything that changes over time)
- `key.set` with clip, prop (a clip setting such as scale, x, y, opacity, rotation, volume, or an effect setting
  as `fx.<effect id>.<setting>`), value, at (seconds) and ease (linear, smooth, slow-start, slow-end, hold).
- Two keys make a move. Ease in and out (`smooth`) for anything that should feel filmed.

## Recipes
- **Ripple delete** (remove and close the gap): delete_clips with `ripple: true`; or timeline.cut-out for a range.
- **J and L cuts** (sound leads or trails the picture): unlink the clip's sound (clip.unlink), then trim the sound
  clip's edge earlier (J) or later (L) than the picture's.
- **Punch-in** (a cut-free zoom on a talking head): set_clip scale 1.15-1.3 on alternate sentences, or key scale for
  a slow push. Re-centre with x and y.
- **Picture-in-picture**: the second clip on an upper track, set_clip scale 0.3-0.4, x and y to a corner, a soft
  drop_shadow effect.
- **Split screen**: two clips on two tracks, each scaled to fill half (fill_frame, then crop effect and x).
- **Speed ramp**: split at the ramp points and change_speed per piece, or the time_remap effect with keys for a smooth
  ramp. change_speed with `ripple: true` keeps later clips in place.
- **Freeze frame**: freeze_frame at the moment; add a title over it for a "that's me" beat.
- **Jump-cut clean-up**: transcript.generate, then transcript.remove-pauses and transcript.remove-fillers; add the
  jump_cut_smoother transition where a cut jumps visibly.
- **Close gaps**: close_gaps after many deletes.
- **Nest**: clip.nest groups clips into one, for effects or speed on the whole group.

## Before you say "done"
render_frame at the cuts you made and at any title; measure_loudness when sound changed; tell the person what changed
and where (times).
