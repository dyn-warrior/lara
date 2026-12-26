---
name: video-breakdown
description: Watch a whole video (a file or a link) and work out how it was made and what style it uses - shot by shot what each picture is (filmed, AI, 3D, code-made motion graphics, screen recording, still photo moved), the motion graphics and transitions, text and captions, colour and look, edit rhythm and sound - then write a style guide and a remake plan with Lara's tools. Use when someone shares a video or link and asks "how was this made", "what style is this", "break this down", "make one like this" or "remake this".
---

# Video breakdown

You are reverse-engineering a video: what each shot is made of, what sits on top of it, how it moves, how it is cut
and how it sounds. Every claim needs evidence you saw on a sheet or measured. When you cannot tell, say "not sure"
and what would settle it ("filmed or AI: probably AI, 70%, hands warp at 4.2 s").

## 1. Watch it (tools)

1. `breakdown_start` with the file path or link. It samples by length: short videos every 0.25-0.5 s (motion
   graphics are fast), long ones every few seconds, plus a frame at every picture change. Frames come as sheets of
   12, each frame stamped with its time. It also measures cuts per minute, shot lengths, speech, pauses, loud accents
   and (with a listening add-on) the beats and sounds.
2. Read **every** sheet in order (`breakdown_sheets`, 4 at a time). Several sheets per step is the cheap way: never
   ask for single frames of a whole video.
3. `breakdown_zoom` (every 0.1 s, or 1/30 s for one transition) on anything too fast to read: a transition, a
   title animating in, a whip, a speed ramp, a graphic that is half there on the sheet. Zoom every distinct kind of
   transition and text animation once; that is where the style lives.
4. For a long video (over 5 minutes), give each part to a helper (role explore) with the breakdown id and its sheet
   numbers, and merge their notes.

## 2. What to work out

**Each shot's picture** (one of these):
- filmed (the maker's own camera: sensor grain moving frame to frame, handheld shake, real physics)
- film or TV footage cut in (letterboxed, a known actor or show, broadcast lighting, a channel logo)
- AI video (too-perfect skin and light, gliding camera, hands, text or objects that warp or melt, flickering texture)
- AI presenter / avatar (fixed front-on camera, only mouth and head move)
- 3D render (clean materials but real texture such as wood or cloth, stable geometry, no warping)
- code-made motion graphics (flat colours, few colours, straight edges, a background that does not move while
  elements do, smooth gradients, glows on dark, particles or wireframes)
- screen recording or screenshot (UI, small text, scrolling)
- still photo moved (the whole frame zooms or pans as one flat picture: Ken Burns)
- held still frame
- 2D animation (stable lines and flat fills, characters animated on twos)
- stop motion (real clay, felt or paper, jerky motion, slight flicker)
On filmed shots, also note AI changes: face swap, lip sync, restyle, background replaced.

**On top of the picture (the packaging):** captions (words per card, font weight and case, colour, outline or box,
keyword highlight, position, how they enter), titles and labels, stickers, emoji, picture-in-picture, progress
bars, logos, a frame or border, persistent layers (a watermark, a corner title).

**Motion:** for each transition kind, what it is (cut, crossfade, whip pan, zoom-through, push, slide, mask wipe,
glitch, flash, match cut, morph), how long (frames), and its easing (sharp start, overshoot, smooth). For text and
graphics: how they enter and leave (slide, pop with overshoot, scale, type-on, per-word or per-letter stagger,
blur in), how long, and whether motion is constant (camera drift, slow zoom) or still between beats.

**Look:** framing (wide, medium, close, extreme close), camera (locked, handheld, gimbal, drone, top-down),
lighting (soft front, key + fill, side, back, neon colour, daylight), colour and grade (natural, teal-orange,
warm film, high contrast, black and white, pastel, desaturated), grain, vignette, sharpness, aspect ratio.

**Rhythm:** cuts per minute, shortest and average shot, where it speeds up or slows down, cuts on the beat or on
words, the hook in the first 1-3 seconds, the sections in order with their lengths, the ending.

**Sound:** voice (real person or text-to-speech; tone, pace), music (genre, tempo, energy, where it drops or
stops), sound effects and what picture event each one lands on (whoosh on a transition, pop on a caption), and the
loud accents the measurement found.

## 3. Write it

A breakdown in the person's language, short and concrete:
1. **In one line**: what the video is and the formula ("15 s product teaser: 0.4 s cuts, white kinetic type on
   black, whoosh on every word, beat drop at 9 s reveals the product").
2. **Style guide**: look, palette (hex colours you can read off the frames), fonts (closest free match), caption
   style, transition kinds with durations and easing, motion rules, pace numbers, sound.
3. **Shot list**: time, what we see, what it is made of, packaging, transition out.
4. **How to make it with Lara**, per shot or per kind of shot:
   - filmed shots: what to film (framing, light, kit) or free stock (`find_broll`)
   - edit, speed ramps, crossfades, colour, captions, music and sound: Lara's editor tools, effects and
     transitions (`list_effects`), `find_music`, `find_sound` / `make_sfx`
   - code-made motion graphics and kinetic type: the motion tools (`motion_guide`), or HyperFrames / Remotion
     skills when installed
   - 3D: the 3D Studio (ask the person first), or three.js skills when installed
   - AI shots: `generate_image` / `generate_video` (they cost money: the tools ask)
5. **Not sure**: what you could not settle, and how.

Save it with `breakdown_finish` (report = the breakdown, name = a short file name). If the person wants to keep
making videos in this style, offer `save_style` **before** finishing: the recipe from the style guide, and
`preview: "file"` with the breakdown's video path. Always call `breakdown_finish` at the end, even without a
report: it deletes the frame sheets (and the downloaded copy, unless keep_video) so they do not pile up.

## Rules

- Borrow the form, never the content: when remaking, use the person's own words, footage, faces, voice, music and
  logos, not the reference's. Downloads are only for studying.
- Do not judge "filmed or AI" from style alone: a cartoon 3D look can be AI or a real render; look for warping,
  flicker and broken physics, and say how sure you are.
- Text that is part of a motion graphic is the graphic, not a caption laid on top.
- Missing metadata proves nothing: platforms strip it.
