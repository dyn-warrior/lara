---
name: camera-language
description: Direct the camera like a cinematographer in any code-made or edited video - choose a lens for every shot (14, 24, 35, 50, 85, 135, 200 mm), a shot size, a move (dolly, truck, crane, orbit, push, pull, whip, rack focus, dolly zoom), depth of field and a shot order, and turn them into camera settings for 3D or web animation code, or editor punch-ins. Use for every storyboard, every 3D or 2.5D shot, and whenever footage is reframed, so no shot is a static, default-lens picture.
---

# Camera language

A default camera (one lens, eye height, standing still) is what makes code-made video look cheap. Every shot gets a
**lens, a size, a height, a move and a focus**, chosen for what the moment means, and the storyboard names them:

```
camera: "85 mm, medium close-up, eye level, slow push-in 4%, shallow focus on the drop, background soft"
```

## 1. Lenses (full-frame 35 mm equivalents)

| Lens | Vertical FOV (16:9) | Feels like | Use it for |
|---|---|---|---|
| 14 mm | 81° | vast, distorted, dramatic | establishing a huge space, a dramatic low angle, a POV rush |
| 24 mm | 53° | wide, immersive, depth | establishing, environments, moving through a world |
| 35 mm | 38° | natural wide, documentary | walking with a subject, two people in their place |
| 50 mm | 27° | the human eye, honest | medium shots, explaining, neutral coverage |
| 85 mm | 16° | flattering, intimate, separated | close-ups, faces, a hero object, emotion |
| 135 mm | 10° | compressed, isolated, voyeur | details, a subject cut out of a busy background |
| 200 mm | 7° | very compressed, stacked layers | sun or moon huge behind a figure, heat haze, stacked city or mountains, tension |
| 100 mm macro | 13° | the hidden world | drops, textures, mechanisms, cells |

Rules: **vary the lens across a sequence** (wide establishes, long isolates); go longer as emotion rises; a
wide lens close to the subject exaggerates, a long lens far away compresses (sun behind a figure: 200 mm from far).
Lens changes are cuts, not zooms (a zoom is a deliberate, rare effect).

**In three.js:** `camera.filmGauge = 35; camera.setFocalLength(85); camera.updateProjectionMatrix();` or
`fov = 2 * atan(12 / mm)` in degrees (vertical, 24 mm sensor height). **In CSS 2.5D:** a longer lens
is a larger `perspective` (35 mm ~ 900 px, 85 mm ~ 2200 px, 200 mm ~ 5000 px) and smaller parallax between layers.
**On footage in the editor:** a punch-in (scale 115-130 %) reads as a longer lens; never punch past the source's
resolution.

## 2. Shot sizes and heights

Extreme wide (the world) → wide (subject in place) → medium (waist up / the object and its context) → medium
close-up → close-up (the face / the part) → extreme close-up (an eye, a detail) → insert (the object that matters).
Heights: eye level (neutral), low angle (power, scale, awe), high angle (smallness, overview), bird's eye (map,
pattern), Dutch tilt (unease, rarely).

**Order:** establish wide, then move in as the idea narrows; cut back out when the place or idea changes. Two
consecutive shots differ in size by at least two steps or in angle by 30° or more (otherwise it is a jump cut).
Keep the 180° line between two subjects.

## 3. Moves (every shot moves)

| Move | What it says | Typical |
|---|---|---|
| Push-in (dolly in) | attention, realisation, tension rising | 3-8 % scale or 0.5-2 m over the shot, ease in-out |
| Pull-out (dolly out) | reveal, context, ending, loneliness | reveal the thing the close-up was part of |
| Truck / track | travel with a subject, parallax | foreground passes faster than background |
| Crane / pedestal up | arrival, freedom, overview, grandeur | rise past the subject to the sky or the map |
| Orbit (arc) | examine an object, hero moment | 10-40° around the subject over 3-6 s |
| Pan / tilt | follow, survey | slow; motivated by a look or a movement |
| Whip pan | energy, time jump, transition | 6-10 frames of motion blur, cut inside the blur |
| Rack focus | shift attention between two depths | over 12-24 frames, on the word that names the new subject |
| Dolly zoom (vertigo) | shock, a world shifting | dolly in while widening (or the reverse), rare |
| Handheld drift | urgency, documentary truth | 0.3-1 % noise, low frequency; never on calm moments |
| Locked-off with slow drift | calm, reading time | the minimum: 1-2 % drift so the frame is never dead |

Moves are **motivated** (by an action, a look, the narration naming something) and **eased** (power2 / power3
in-out; expo for arrivals). The last 6-10 frames of a shot keep moving so the cut lands on motion (cut-the-curve).

## 4. Depth of field and light

Shallow focus (f/1.4-2.8 look) separates a subject, long lenses make it stronger; deep focus (f/8-11) shows a whole
system. In three.js use the bokeh / depth-of-field pass with the focus distance on the subject; animate the focus
distance for a rack. Light from the side or behind (rim) gives shape; a key from the sun's direction keeps the world
consistent. Haze or fog between layers sells depth on long lenses.

## 5. In the storyboard, every shot

`camera`: lens, size, height, move (start → end), focus. Across the film: at least three different lenses, at
least one close-up per idea, a wide every time the place changes, no two neighbouring shots with the same size and
lens. The reviewer checks these.
