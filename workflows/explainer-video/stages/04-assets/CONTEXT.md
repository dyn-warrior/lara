# Stage 4: Assets

Make or fetch everything the storyboard lists.

## Inputs
- `../03-storyboard/output/storyboard.md`.
- `_config/`.

## Process
1. Voice-over first (its length sets the timing): the person's recording, or speak_text.
2. Stock: find and get only what the board names.
3. Motion graphics and 3D: build each in the working folder, render at the timeline's size and frame rate (alpha for overlays), look at frames before the full render.
4. Bring everything into the library with import_media. Do not place anything yet.

## Outputs
- The files in Lara's library.
- `output/assets.md`: each beat with its files, credits and costs.

## Check
Every beat in the board has its asset. Frames of each motion graphic were looked at.
