---
name: motion-titles
description: Design rules for animated titles, lower thirds, end cards, callouts and kinetic text made with the motion tools.
---

# Motion titles

Use with motion_guide, motion_preview and motion_create.

## Plan
1. Read the project (project_state): size, frame rate, where the graphic goes and how long that moment lasts.
2. If the person attached a reference picture or a logo, take its colours, fonts and layout from the attachment note (ask see_image for anything unclear: exact colours, font style, spacing).
3. Decide the job of the graphic: name and role (lower third), opening title, chapter card, end card with call to action, callout pointing at something, a number counting up, captions.

## Design rules
- Keep everything inside the title-safe area: 5% in from every edge. Lower thirds sit in the bottom third, left-aligned at about 6% from the left edge.
- One idea per graphic. Two text sizes at most (title and subtitle); the subtitle about 55–65% of the title size.
- Text must contrast with what is behind it: put light text on a dark bar or panel, or add a soft shadow. Check over the real footage with motion_preview and `at`.
- Timing for a lower third: in over 0.4–0.6 s (ease_out_back or ease_out), hold 3–5 s, out over 0.3–0.4 s (ease_in). Titles: hold at least as long as it takes to read the words twice.
- Stagger elements by 0.06–0.12 s (bar first, then the title, then the subtitle) instead of moving everything at once.
- Motion should be purposeful: slide in from the side the text reads from, scale up slightly from 92–96%, or reveal with text_reveal. Avoid constant wobble.
- Transparent overlays (TRANSPARENT = True) for anything over footage; opaque (with BACKGROUND) only for full-screen cards.
- Colours: use the brand or reference colours; otherwise one accent colour on near-black (#0f172a, #111827) with white text.

## Check, then make
1. motion_preview with times at the end of the entrance, the middle of the hold and just before the exit, and `at` set to where it will go.
2. Fix everything the descriptions flag (cut off, hard to read, overlapping) and preview again if it changed a lot.
3. motion_create with a clear name and `at`. Report the file, where it was placed, and how long it lasts.
