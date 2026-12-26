---
name: pacing-and-transitions
description: Rhythm, pacing and transitions in Lara - how long shots should hold for each format, cutting on action, on the beat and on speech, removing dead air, J and L cuts, when a transition helps and which one, beat markers, speed changes for energy, and building a hook. Load it when assembling or tightening an edit.
---

# Pacing and transitions in Lara

## Pace by format
- Shorts, Reels, TikTok: a change every 0.6-2 s (a cut, a punch-in, text, a sound). The first second must hook.
- YouTube: shots 2-6 s, longer for talking heads with punch-ins every 1-2 sentences.
- Film, documentary, calm brand pieces: let shots breathe (4-10 s); cut when the thought or movement is complete.

## Where to cut
- **On action**: cut in the middle of a movement; the next shot finishes it.
- **On the beat**: put markers on the music's beats (marker.add at each, or from a listening add-on's beat grid),
  then trim cuts to the markers. Cut on strong beats; change scene on bar lines.
- **On speech**: cut on the end of a sentence or a breath, never mid-word. Remove pauses and fillers with
  transcript.remove-pauses and transcript.remove-fillers (then look at the cuts).
- **J and L cuts**: let the next shot's sound start early (J) or the last shot's sound run on (L) for smooth
  conversation edits.

## Transitions: the cut is the default
- Use a transition only for a reason: time passing (cross_dissolve, dip_black), a change of place or energy (whip,
  push, zoom), a jump in a talking head (jump_cut_smoother), a style the person wants (glitch, light_leak).
- Length 0.3-0.6 s; fast styles 0.2-0.3 s. The clips need spare footage around the cut.
- add_transition on the clip the transition leads into; transition_on_every_cut only when the person asks for it.
- Sound: crossfade music with smooth_crossfade; short fades on dialogue cuts that click.

## Energy tools
- Speed ramps (change_speed pieces or time_remap keys) into and out of action.
- Punch-ins (scale 1.15-1.3) to restart attention on a long take.
- A sound effect on a cut (whoosh, hit) makes it feel intentional.
- Freeze frame with a title for a beat of emphasis.

## The hook (first 3 seconds)
Start with the most surprising, beautiful or important moment, or the promise of the video in words on screen. Then
deliver it. Cut anything before the hook that does not earn its time.

## Check
Watch the rhythm through frames at every cut (render_frame small around each cut) and read the timeline lengths:
shots far longer than their neighbours usually need trimming or a punch-in.
