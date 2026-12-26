---
name: colour-grading
description: Colour-correct and grade video in Lara with Lara's own colour tools, so every setting shows on the Colour page and can be moved by hand - reading the scopes, balancing exposure and white balance, matching shots, skin tones, looks and LUTs, secondary (HSL) fixes, vignettes, and grading a whole sequence consistently. Load it for any colour work.
---

# Colour grading in Lara

Grade only with Lara's colour tools (grade, grade_curve, the grade.* and lut.* commands). Never bake colour into a
file with code or FFmpeg: the person must see the wheels and sliders you moved.

## Order of work
1. **Correct each shot** (make it look real), then **match shots** to each other, then **style** (the look).
2. Small moves look professional. Check with render_frame after each step, and with `scopes.read` at the same time.

## Read before you change
- `grade.inspect` shows a clip's current settings. `scopes.read` (time, scopes) gives numbers for the waveform,
  parade and vectorscope: use them instead of guessing from a picture.
- Targets for normal footage: blacks just above 0, whites just under 100 (IRE), skin on the vectorscope's skin line,
  parade channels roughly level on things that should be neutral (grey, white walls).

## Correct (the basic section, one control per `grade` call)
- exposure (stops), contrast, highlights, shadows, whites, blacks.
- temperature (warmer is higher) and tint for white balance; saturation and vibrance last.
- Typical fixes: underexposed +0.3 to +0.7 exposure, then lift shadows; flat log footage: an input LUT first
  (`grade.set-input-lut`), then contrast 10-25.

## Match
- `grade.apply-match` matches a clip to the picture at another timeline moment (referenceTime). Then check the two
  side by side with render_frame and adjust temperature or exposure by hand if needed.
- Grade one shot of each scene, then copy: paste attributes (edit.paste-attributes) or apply the same values with
  run_commands to all clips of the scene.

## Style
- Looks: `grade.looks` lists them; `grade.use-look` applies one; the person can fine-tune after. Keep looks at
  60-80% strength (`grade.set-look` amount) unless they ask for strong.
- Colour wheels (wheels section): wheel_shadows_hue/amount, wheel_mid_*, wheel_high_*. Teal-orange: shadows hue
  ~195 amount 15-25, highlights hue ~35 amount 10-20.
- Curves: grade_curve master for contrast ("S" curve: [[0,0],[0.25,0.22],[0.75,0.8],[1,1]]); red/green/blue curves
  for tints; the hue curves (huecurves section) for one colour at a time.
- Creative: fade (faded film), shadow and highlight tints.
- Vignette (vig_amount negative darkens edges) to guide the eye; keep it subtle (-10 to -25).

## Secondary fixes (HSL section)
Change one colour only: hsl_hue picks it, hsl_range and hsl_softness widen it, then hsl_saturation, hsl_lightness or
hsl_shift. Use hsl_show to see what is chosen. Good for: greener grass, bluer sky, calming a red shirt, protecting skin.

## Skin
Skin is the priority. After any style, check faces: not orange, not grey. If a look pushes skin, pull it back with HSL
(hue around 20-30) or lower the look's strength.

## Deliver
- LUT for other programs: `grade.save-lut` writes the grade as a .cube.
- Before export, check a few frames of each scene for consistency and that nothing clips (scopes).
