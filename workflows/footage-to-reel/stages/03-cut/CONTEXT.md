# Stage 3: Cut

Build the reel on Lara's timeline.

## Inputs
- `../02-select/output/selects.md`.

## Process
1. Set the timeline to 9:16 if it is not.
2. Add each moment with add_clip and trim to its times; fill the frame (fill_frame) and reframe where the subject is off-centre.
3. Lay the music and cut on its beats.
4. render_frame at a few cuts to check.

## Outputs
- The cut on the timeline.
- `output/cut.md`: moment to timeline time.

## Check
The person watches the cut.
