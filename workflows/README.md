# Lara's workflows

Each folder is a workflow: an ICM workspace (Interpretable Context Methodology: folder structure as agent
architecture), the format Lara uses for workflows.

- `AGENTS.md`: where am I, how to work (always read first, short).
- `CONTEXT.md`: routing to the stages.
- `_config/`: settings for every run, filled once from `setup/questionnaire.md`.
- `stages/NN-name/CONTEXT.md`: one stage's contract (Inputs, Process, Outputs, Check). Its `output/` folder holds what
  it made; the person may edit it before the next stage.

Starting a workflow (Discover → Workflows → Start) copies it into the project's Lara workspace and asks Lara's AI to
run it stage by stage. The AI reads only the files the current stage names, so a run stays small in tokens.
