# Contributing to Lara

Bug reports, fixes, new effects, skills and workflows are all welcome.

## Before you start

- **Bugs:** open an issue with the steps, what you expected and what happened. A small project file or a screenshot helps.
- **Larger changes:** open an issue first, so we can agree on the approach before you spend time on it.
- **Security problems:** follow [SECURITY.md](SECURITY.md) and do not open a public issue.

## Making a change

1. Fork the repository and create a branch.
2. Set it up with [docs/BUILDING.md](docs/BUILDING.md). [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) explains where things are.
3. Make the change and add a test for it.
4. Run `npm test` and `npm run check`.
5. Open a pull request that says what changed and how you checked it. Add a screenshot for interface changes.

## Good places to begin

| You want to add | Look at |
|---|---|
| A visual effect or transition | `crates/core/src/effects.rs` (its settings) and `crates/render/src/effects2.rs` (the picture) |
| An editing command | `crates/core/src/commands/` |
| A skill for the AI | `skills/`, with `skills/write-a-skill` as the guide |
| A workflow | `workflows/README.md` |
| Something in the interface | `app/src/` |

## Guidelines

- Every edit goes through a command, so it can be undone and the AI can use it too.
- Lara edits with its own tools. The AI writes code only for motion graphics, 3D and generated media.
- Interface text is short and plain.
- Do not add code or assets copied from another product. Check the licence of every new dependency against
  [docs/LICENSING.md](docs/LICENSING.md).

By contributing, you agree that your work is licensed under the [Apache License 2.0](LICENSE).
