---
name: captions-and-titles
description: Captions, subtitles and on-screen text in Lara with Lara's own tools - transcribing speech, making and styling captions (short-form word groups, YouTube lines), fixing caption text and timing, titles and lower thirds, readable type, safe areas for vertical video, and when to use the motion engine for animated text. Load it for any captions or text work.
---

# Captions and titles in Lara

Make text with Lara's caption and title tools, never burned into the picture with code: the person must be able to
retype a word or move a caption.

## Captions from speech
1. `transcript.generate` writes down what is said (the files used on the timeline by default).
2. Fix names and terms: `transcript.inspect`, then `transcript.set` (or fix captions afterwards).
3. `transcript.create-captions` makes captions. For short-form: 2-4 words per caption; for YouTube: one line up to
   about 42 characters.
4. Style once for the whole track: `captions.set-style` (track C1: font, fontStyle, size, color, background,
   backgroundColor, anchor, margin...). Use `command_info` for every option.
5. Check with render_frame at a few captions: readable on a phone, inside the safe area.

Fixes: `captions.set-text` (words), `captions.set-times` (timing), `captions.split` / `captions.merge`.
Subtitles from or to a file: `captions.import`, `captions.export` (SRT, VTT).

## Readable text
- Strong contrast: white with a dark box or shadow on busy pictures; one accent colour for key words.
- Size: captions 5-7% of the picture height on vertical video, 4-5% on 16:9.
- On screen at least as long as it takes to read (about 3 words a second).
- Vertical video: keep text clear of the top 10% and bottom 20% (the app buttons live there); centre third works.

## Titles and lower thirds
- add_title (a styled text graphic: text, size, font, fontStyle, time, seconds), then style_title for colour, stroke,
  shadow and position. Several layers in one title (graphics.new-rectangle behind the text for a bar).
- Lower third: name on line one (bold), role on line two (regular, smaller), bottom-left inside the safe area, 4-6 s.
- Fade titles in and out (0.2-0.4 s) with set_clip fades or opacity keys.

## Animated text
- Simple moves (slide, pop, fade): keys on the title clip (key.set scale, y, opacity with ease smooth) or text
  effects (typewriter, letter_by_letter).
- Kinetic typography and designed motion: the motion engine (motion_guide), or an installed motion-design add-on.
  Render with alpha, import, place on an upper track, then time it with Lara's tools.

## Translation
Captions in another language: export the captions, translate the text, import them as a second caption track.
