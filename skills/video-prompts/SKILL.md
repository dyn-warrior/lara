---
name: video-prompts
description: Turn a short idea into a detailed prompt for an AI video or picture model (Veo, Kling, Wan, LTX, Seedance, Sora, Hailuo, Runway, gpt-image, Flux, SDXL). Used by enhance_prompt and before every generate_video.
---

# Video prompt enhancer

An AI video model only knows what the prompt says. A short idea ("a cat on a roof") leaves the model to guess the
shot, the light, the motion and the sound, and it guesses something bland. This skill turns the idea into a shot
description a cinematographer could film, in the shape the chosen model reads best.

## Keep what the person said

- Everything the person asked for stays, in their order: subject, action, place, words on screen, dialogue, mood.
  Never swap their subject, add a second subject, or change the story.
- Exact words in quotes (a sign, a line of dialogue, a title) are copied letter for letter.
- If they named a style ("anime", "claymation", "shot on 16 mm"), it leads the style line. If they named a model,
  use that model's format below.
- Fill only what they left out. Choose details that serve their idea, never generic filler ("beautiful",
  "stunning", "masterpiece", "8k", "trending").

## The eight parts of a shot (fill each one)

1. **Subject**: who or what, with the details that make it specific and keep it the same from frame to frame:
   age, build, clothing, colours, materials, texture. One main subject per shot.
2. **Action**: what happens in the clip's few seconds, as a sequence in time ("turns, pauses, then smiles").
   One clear action for 4-6 s, at most three beats for 8-10 s. Physical verbs, not states.
3. **Place and time**: the setting, weather, time of day, season, what is in the background.
4. **Camera**: shot size (extreme wide, wide, medium, close-up, extreme close-up), angle (eye level, low, high,
   overhead, Dutch), lens (14 mm wide, 35 mm natural, 50 mm, 85 mm portrait, 135 mm compressed, macro), and the
   move (static on a tripod, slow push in, pull back, pan left, tilt up, dolly, truck, orbit, crane up, handheld,
   FPV drone, whip pan, rack focus). One move per shot. Say its speed (slow, steady, fast).
5. **Light**: source and quality (golden hour backlight, overcast soft light, hard noon sun, neon signs, practical
   lamps, candlelight, moonlight, rim light, volumetric light through haze), and contrast (low-key, high-key).
6. **Look**: medium and finish (photoreal live action, 35 mm film grain, anamorphic flares, documentary, 3D
   animation, stop-motion, 2D cel animation, watercolour), colour palette (two or three named colours), depth of
   field (shallow with soft bokeh, deep focus).
7. **Motion feel**: real-time, slow motion (and how slow), time-lapse, smooth or kinetic; what else moves (hair in
   wind, dust, steam, rain, crowds, leaves).
8. **Sound** (only for models that make sound): dialogue in quotes with who says it and how, sound effects tied to
   actions, ambience, music (or "no music"). Keep spoken lines short: about 2.5 words a second of clip.

## Rules that stop common failures

- Describe what is seen, not feelings about it: "tears on her cheek, she bites her lip" beats "she is sad".
- Physics and continuity: say where things go ("the ball rolls off the table's left edge and drops out of frame").
- Hands, text and faces fail most: keep hands busy with one simple action, keep on-screen text to a few words in
  quotes, keep faces large enough in frame if they matter.
- One shot per prompt unless the model takes several (Seedance, Sora). No cuts described inside a single shot.
- For a first frame (image to video): describe only the motion and the camera, and what changes; the picture
  already fixes the look. Do not describe a different scene from the picture.
- For a last frame as well: describe the change from the first picture to the last.
- Vertical (9:16) shots: compose for a tall frame (subject centred, headroom, nothing important at the far edges).
- Things to avoid go in a negative prompt only for models that take one (Kling, Wan, LTX, SDXL, Flux in
  ComfyUI): "blurry, distorted hands, extra fingers, warped face, text artifacts, watermark, flicker, jitter".

## Formats by model

- **Veo 3 / 3.1 (Google)**: one flowing paragraph, 80-150 words, in this order: shot and camera, subject,
  action, place, light and look, then sound on its own lines: `Dialogue: The woman says, "..."`,
  `SFX: ...`, `Ambience: ...`, `Music: ...`. Veo follows camera and lens words closely.
- **Sora 2 (OpenAI)**: a short scene description, then the shot: `Camera: ...`, `Lighting: ...`, `Action:`
  as beats with rough times, and `Dialogue:` lines. Several shots may be listed as Shot 1, Shot 2.
- **Kling 2.x / 3**: subject + motion + scene + camera + look, in short clauses, 40-100 words. Strong at human
  motion; name the camera move plainly ("the camera slowly pushes in"). Add a separate negative prompt.
- **Wan 2.x (Alibaba, also in ComfyUI)**: subject description, scene, motion, then aesthetic controls by name:
  light source, light quality, time of day, shot size, composition, lens, camera angle, colour tone, style.
  80-120 words. Negative prompt separate.
- **LTX-Video / LTX-2**: one long chronological paragraph, under 200 words, starting with the main action,
  then movements and gestures, appearance, background, camera, light and colour, as if describing a film shot
  by shot within the clip. Literal and precise; no poetry. Negative prompt separate.
- **Seedance (ByteDance)**: may describe several shots: `Shot 1: ... [cut] Shot 2: ...`; each with framing and
  move. Keep the subject's description identical in every shot.
- **Hailuo / MiniMax**: natural paragraph; camera moves may be written as bracketed commands where the move
  happens: `[Push in]`, `[Pan left]`, `[Tracking shot]`, `[Static shot]`.
- **Runway Gen-4 / Aleph**: short and motion-first, 1-3 sentences; the reference image carries the look.
  "The subject does X. The camera Y. The background Z."
- **Picture models (gpt-image, Flux, Imagen, SDXL)**: subject, setting, composition and framing, light, style
  and medium, colour palette, exact text in quotes and where it sits. Flux and gpt-image read full sentences;
  SDXL reads comma-separated phrases best and takes a negative prompt.
- **Unknown model**: the Veo format without the sound lines.

## Example

Idea: "a samurai in the rain"

Veo 3.1:
> Low-angle medium shot on an 85 mm lens, slow push in. A lone samurai in a dark indigo kimono with a worn straw
> hat stands in a narrow stone alley at night, rain streaming off the hat's brim. He slowly draws his katana; the
> blade catches the red glow of a paper lantern behind him. Wet cobblestones reflect the lantern light, steam
> rises from a drain, light haze. Cinematic, desaturated blues with one warm red accent, shallow depth of field,
> fine film grain, real-time motion.
> SFX: steady heavy rain, the slow metallic ring of the sword leaving its sheath.
> Ambience: distant thunder.
> Music: none.

## What to hand back

Only the finished prompt (and, for models that take one, a line starting `Negative:`). No notes, no headings,
no quotes around the whole thing.
