# Explainer video (Lara workflow)

Turns a topic into a finished, narrated explainer: brief, script, storyboard, assets, edit, finish.
You are Lara's AI. Work one stage at a time, in number order. Read only what the stage's CONTEXT.md names.

- Routing: `CONTEXT.md` (which stage does what).
- Settings for every run: `_config/` (style, voice, format). Fill them once from `setup/questionnaire.md` with the person.
- Each stage writes into its own `output/` folder. The person may edit any output before the next stage: always
  read the file as it is now.
- Stop at every stage's **Check** and show the person the result. Go on only when it passes.
- The edit itself happens on Lara's timeline with Lara's tools (cuts, titles, captions, grade, sound), never in code.

Status: a stage is done when its `output/` holds its files and `check.md` starting with `pass`.
