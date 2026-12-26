---
name: blockout-to-ai-video
description: Make a one-take film where a person moves through changing worlds by building a rough 3D blockout (sets, a posable figure, one flowing camera move, sets flying apart and forming) in the 3D Studio, then having an AI video model repaint it as real footage of the person. Use when someone wants "3D scene to AI video", "Blender + AI style", "the room transforms around me", "one take through different worlds", a previs, or to remake a video made that way.
---

# Blockout to AI video

The 3D does the directing (layout, camera, timing, what changes when); the AI video model does the looks (real
people, materials, light, lens). A grey blockout with a good camera move beats a detailed model with a dull one.

## 1. Plan the take (write it down first)
- The beats with times: "0-3 s office, typing; 3-4.5 s office flies apart, train forms; 4.5-9 s train at night,
  hands behind head; ...". One beat every 3 to 8 s. Same person, same spot (or a short walk), one continuous camera.
- The picture shape and length: vertical 9:16 for shorts. The AI model's longest clip sets the most you can do in one
  go (check the model list: some take a guide video up to 30 or 45 s); longer films are several takes cut together.

## 2. Build the blockout (3D Studio, model3d_* tools)
- Load `model3d_guide` first (People and Set changes sections).
- The person: `me = figure(pose="type", top="#7a1424", bottom=dark, skin=..., hair=..., place=(x, y, 0), turn=(0, 0, deg))`.
  Match their clothes' colours to the real person's (the AI keeps colour and silhouette). Key poses at the beats:
  `animate("me", t=3.5, pose="relax")`. Hold a pose with two keys of the same pose; changes take 0.5 to 1 s.
- Sets: simple blocks at real sizes (desk 0.74 m, seat 0.47 m, door 2 m, carriage 2.6 m wide). Name parts
  by set and put each set in a group: `.group("office")`. Only what the camera sees matters.
- Set changes: `scatter("office", t=3, duration=1.4, mode="out")` and `scatter("train", t=3.6, duration=1.6, mode="in")`.
  Overlap them by about half a second so the frame is never empty. The person and their chair/desk usually stay.
- Camera: one move per beat, keyed with `animate("camera", t=..., position=..., target=..., ease="inout")`; keep it
  moving through the changes (a slow orbit or push-in hides the joins). `fisheye=0.4-0.6` with `fov=60-75` gives the
  wide retro-lens look. Always aim at the person's head or hands.
- Light and world: `world(background="dark", floor="none")` for night scenes; glowing parts (`emissive`) for lamps,
  screens and lanterns; the AI follows where light comes from.

## 3. Check it
- In the Live 3D view, scrub every change: nothing should cross the person's face, the frame should never be empty,
  and the camera path (orange line) should not pass through walls. "Key camera from free view" adds a key from where
  you are looking.
- Render a few frames (`model3d_picture` at the beat times) and look at them.

## 4. The AI pass
- Render the guide video small and fast: `model3d_video(code, quality="draft", width=468, height=832, fps=24)` for
  9:16 (832 on the long side). It goes into the library.
- `generate_video` with `reference_video` = that file, `reference_images` = 1-3 clear photos of the person (face and
  clothes) when they gave them, and a prompt that describes the real look beat by beat: who, where, light, lens,
  "one continuous shot, the room transforms around him", "photoreal", "the camera move and timing follow the guide
  video". Use a model that takes video in (the tool's error lists them). Ask the person before paying; say the price.
- Look at the result's sheets; if one beat fails, fix that part of the blockout or prompt and redo only that take.

## 5. Finish
- Cut takes together on the timeline, add sound (whooshes on the set changes, room tone per world), grade to unify.
- A making-of layout (the AI film over the 3D view) is two tracks: the AI clip and a render or screen recording of
  the 3D Studio.
