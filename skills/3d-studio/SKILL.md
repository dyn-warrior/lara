---
name: 3d-studio
description: Build 3D objects and scenes with Lara's own 3D engine (LaraShape) - products, props, 3D titles and logos, set pieces, buildings, machines and mechanical parts, simple characters, animated shots and turntables - then put them on the timeline as a still or a video, use a render as the first frame of an AI video, or export them (GLB, OBJ, STL, 3MF, STEP, Blender, SVG drawings). Use whenever something should be modelled in 3D, a 3D-looking shot is wanted, or a part must be made for printing or CAD.
---

# 3D Studio

## Ask first
Before the first 3D build in a chat, ask the person whether they want a 3D model made. Say in one sentence what you
would build and how it would appear in the video (a still, a turning shot, an animated shot, an overlay, or the
start of an AI video), and wait for a yes. A request written from the 3D Studio page ("I am in the 3D Studio and want
you to use it") is already a yes.

## Tools
- `model3d_guide`: the language reference. Read it once per chat. `topic` gives depth on one subject: warp,
  curves, uv, rebuild, scene, query, grammar.
- `model3d_eval` {code, reset, preview, out, scene, view, size, strict}: adds code to the session's model.
  It is transactional: code that fails, or (strict, the default) makes a part that is not a closed solid, changes
  nothing and the error names the line. The answer lists changed parts first (`+` new, `~` changed) with
  `V F WT NM g vol bbox size tags`, folds unchanged parts, prints query notes, and says `sync:` for files that are
  now out of date. `out: ["look.png", "model.glb"]` builds, renders and exports in one turn. `preview: "iso"` gives a
  draft picture: open it with Read and look.
- `model3d_inspect`: the model without changing it. `part` gives one part with its features (flat faces, holes,
  symmetry, wall thickness); `lint: true` the craftsmanship check and contact graph (profile general, mechanical or
  print); `topic` a language topic.
- `model3d_tx` {action: save_point | return_to | undo | reset, tag}: make a save point before a risky change.
- `model3d_export` {path or paths, scene, view, size, detail}: .glb (game engines, Blender, web), .obj, .stl
  (printing), .3mf (slicers, keeps units), .step (CAD), .blend (needs Blender installed), .svg (a dimensioned
  three-view drawing), .png, .lshape (the script). `scene: false` takes only the part changed last.
- `model3d_picture` {view, quality, add, at} and `model3d_video` {seconds, orbit, quality, at}: final pictures and
  videos for the edit. Transparent worlds give overlays with alpha. Video costs about 1-4 s a frame at full HD.

## How to build well
1. Picture the object from real references and real sizes: a mug is 0.1 m tall and 0.08 m wide; a phone
   0.15 x 0.07 x 0.008 m; a table top 0.75 m high; a door 2 x 0.9 m. For printed or machined parts write
   `units("mm")` first and model in millimetres.
2. Block the big forms first (one statement per part, a name and a material for each), preview, then refine: cuts,
   bevels, details, small parts. Keep shared sizes as variables (`w = 40`) and repeated pieces as `def` functions.
3. Pick the right primitive: `lathe` for turned things (bottles, vases, lamps, chess pieces), `blend_outlines` for shapes
   that change outline with height (a square base into a round neck, a hull), `sweep_along` for an outline along a path
   (rails, frames, horns, tapered handles), `raise_outline` (with `holes=`) for flat outlines, `rod`/`arc_rod` with
   `bezier(...)` or `nurbs(...)` for cables and bent rods, `screw` for screws, `gear` for real involute gears,
   `surface` for thin curved panels, `letters` for words, `import_mesh("file.glb")` to start from an existing mesh.
4. Edges: `soften(edges, w, facets=1)` is a flat chamfer, `facets=3` or more rounds it. Choose the edges:
   `vertical` (corners seen from above), `top_edge`, `bottom_edge`, `outer_edge`, `seam` (only where parts were joined),
   `all`. Real objects are never razor sharp: 1-2% of the size reads right.
5. Faces: `push_faces(top, d)` pushes a face out (negative d pushes it in); `recess(top, amt, depth)` makes a pocket
   (depth > 0) or a raised panel (depth < 0). Faces: top, bottom, front, back, left, right, sides, all.
6. Shape changes: `warp("bend", angle=)`, `warp("twist", angle=)`, `warp("taper", factor=)`,
   `warp("curve", path=bezier(...))`, `warp("lattice", corners=[...])`; `thicken(t)` for even walls;
   `slice(normal=, offset=)` to cut a part by a plane; `mirror`, `repeat`, `repeat_around` for symmetry and patterns.
7. Make every cutter a little longer than what it cuts, so no two faces lie exactly flush.
8. Put things on the floor (`base_z=0`) or on each other (`.rest_on(base)`, Z only: move it in X/Y yourself).
9. Repeated parts: `copies(part, place=[...], name=...)` copies share one mesh in the export; `group("a/b")` builds a
   hierarchy; `anchor("base")` gives game-ready origins; `label_spot(...)` marks where a label goes.
10. Materials sell the shot. Plastic: roughness 0.3-0.5. Ceramic and paint: 0.35-0.5. Wood, clay, cloth: 0.6-0.9.
    Polished metal: metallic 1, roughness 0.15-0.3; brushed 0.4. Glass or water: transmission 0.9, ior 1.45 or
    1.33. Smoke or tinted film: alpha 0.2-0.5. Glow: emissive 2-6 on a dark world. `vertex_paint(...)` bakes gradients,
    toon ramps and occlusion. Metal needs something to reflect: keep a lighter floor under metal objects.
11. Camera: `camera(azimuth, elevation, fov)`. 15-30 degrees of elevation reads well for products; 5-10 makes things
    heroic; fov 25-35 is a product lens, 50-70 a wide establishing shot. `orbit=360` makes a turntable.
12. Light: `lights("studio")` clean, "soft" gentle, "dramatic" contrast, "sunset" warm and low.

## Check before you call it done
- Read the eval answer: every part `WT=ok NM=0`, sizes as intended, no surprise genus (g counts holes through a part).
- `model3d_inspect` with `lint: true`: fix FLOATING parts, INTERSECTING pairs you did not mean (join them with plus or
  shift them), NEAR_GAP pairs (close or open the gap), THIN_WALL. For printing use profile "print" (overhangs, bed,
  size); for machined parts "mechanical".
- `gap_between(a, b)`, `cross_section(part, z)` and `shape_report(part)` in the script measure exactly what you need.
- Look at a preview from two views (iso and front, or quad) and fix what you see.

## Animation
`duration(6)` sets the length. `animate("part", t=..., move=..., rotate=..., scale=..., ease="inout")` adds a key:
two or more keys per part, values blended between them. Ideas: a product rising into frame (move z from -0.3 to 0),
a logo turning to face the camera (rotate z from -30 to 0), parts assembling one after another, a gentle float.

## Shots, not statues: direct the camera
A 3D shot should move like a film shot. Plan it like a cinematographer: what the shot shows, where the eye goes, one
clear move, eased in and out.
- Key the camera with `animate("camera", t=..., azimuth=, elevation=, distance=, fov=, target=(x,y,z), position=(x,y,z), ease="inout")`.
  - Push-in (reveal detail): distance 6 to 2.5, fov steady.
  - Crane up (scale, arrival): elevation 5 to 40.
  - Arc (show form): azimuth -60 to 20 at a fixed distance.
  - Dolly past (energy): key `position` and `target` together.
  - Dolly zoom (unease): distance up while fov goes down.
  - Turntable: `camera(orbit=360)`.
- Move the subject too: parts rising into frame, assembling one after another, a logo turning to face the camera. A small
  float or slow turn keeps a still product alive.
- Lens: fov 25-35 for products and close-ups, 45-60 for scenes, 70+ for wide establishing shots. Low elevation
  (5-10 degrees) makes things heroic; 15-30 reads well for products.
- Light and world set the mood: `lights("dramatic")` with `world(background="dark")` for night and glow, `"sunset"` for
  warm, `"soft"` for clean commerce.
- Length: 3-6 s per shot for social, 6-10 s for a hero product shot. `duration(...)` sets it.
- Before rendering video: look at stills at the start, middle and end of the move (`model3d_picture` with view "camera" and `time`),
  and fix the framing.

## Into the video
- A still: `model3d_picture` with `add: true` and `at`.
- A moving shot as it is (clean 3D look): `model3d_video` with `at`.
- An overlay (only the object and its shadow over the footage): `world(background="transparent", floor="shadow")`,
  then `model3d_video` and put it on an upper track.
- Then time it, fade it and grade it on the timeline with Lara's tools, and tell the person that they can open and
  change the script in the 3D Studio (the 3D Studio button above the player).

## 3D to video: a realistic or stylised shot from your 3D shot
The 3D render fixes what AI video is bad at: exact shapes, proportions, product details, and above all the camera move
and timing. The AI video model then supplies what 3D is slow at: real materials, light, surroundings, atmosphere. Only
when the person wants it: AI video costs money, and Lara asks them to approve each take with its price.
1. Build the scene at real sizes. Rough or simple materials are fine; shapes and silhouettes matter. Keep the
   background simple (`world(background="studio")`), so the model can replace it.
2. Key the camera move and any part motion, check stills along the move, then render with `model3d_video`. Keep it
   to the length the model makes (usually 5-10 s) at the sequence's shape.
3. `generate_video` with `reference_video` set to that render, and a prompt that describes the final shot:
   - Subject and materials: "frosted glass perfume bottle with brushed gold cap".
   - Setting: "on wet black stone, morning mist".
   - Light: "low warm backlight, soft rim, caustics".
   - Style: "macro commercial, shallow depth of field, 35mm film grain".
   - The same camera move in words: "slow push-in, slight arc left".

   Do not ask for a different move than the render has. Only models that take video in can follow it (the tool lists
   them); otherwise use a `model3d_picture` still as `first_frame` and describe the move in the prompt.
4. Look at the result (render_frame at start, middle, end). Shapes and logos should match the render; if the model
   drifted, say so and offer one more take rather than spending again unasked.
5. Several shots of one product: reuse the same scene and materials, change only the camera keys, and give every
   prompt the same description of the product and look, so the shots cut together.

## Example: a perfume product shot
```
glass = material("glass", color="#c9e4ee", transmission=0.9, ior=1.45, roughness=0.08)
gold = material("gold", color="#d4a640", metallic=1, roughness=0.25)
marble = material("marble", color="#efece6", roughness=0.35)
stand = cylinder(0.12, 0.03, base_z=0).soften(top_edge, 0.004, facets=3).material(marble)
bottle = blend_outlines([(0, [(0.035 * cos(2 * pi * k / 32), 0.02 * sin(2 * pi * k / 32)) for k in range(32)]), (0.09, [(0.03 * cos(2 * pi * k / 32), 0.017 * sin(2 * pi * k / 32)) for k in range(32)])]).rest_on(stand).material(glass)
neck = cylinder(0.008, 0.012).rest_on(bottle).material(gold)
cap = cylinder(0.016, 0.03, facets=8).soften(all, 0.002, facets=2).rest_on(neck).material(gold)
camera(azimuth=-45, elevation=12, fov=28, orbit=40)
lights("soft")
duration(5)
```

## Example: a printable bracket
```
units("mm")
_plate = block(60, 40, 5, base_z=0).soften(vertical, 4, facets=4).minus(cylinder(2.6, 20), place=[(-22, -12, 0), (22, -12, 0)])
_wall = block(60, 5, 35, base_z=0, place=(0, 17.5, 0)).soften(top_edge, 1, facets=2)
bracket = _plate.plus(_wall).soften(seam, 3).minus(cylinder(3.2, 20, axis=y), place=[(-15, 17.5, 22), (15, 17.5, 22)])
```
Then lint with profile "print" and export .3mf (keeps millimetres) or .stl.
