# Licences

## Lara

Lara is Copyright 2026 VDiT Labs and licensed under the [Apache License 2.0](../LICENSE). That covers the editor engine
(`crates/core`), the renderer (`crates/render`), media handling and the AI chat (`crates/media`), the 3D engine
(`crates/scene3d`), the command line (`crates/cli`), the window (`app/`), the chat runners (`agent/`), the built-in
skills and workflows (`skills/`, `workflows/`) and the motion and relighting engines (`engines/`).

The Lara name, logo and icon are not part of the licence. If you publish a changed version, give it your own name and icon.

## Libraries linked into Lara

MIT, Apache-2.0, BSD, ISC, Zlib, Unicode, Unlicense, and MPL-2.0 for a few unmodified crates. Their copyright and licence
texts are in `bundle-extra/licenses/OPEN-SOURCE.txt`, made by `tools/make_notices.py` and shown in the About Lara window.

## Programs installed beside Lara

| Component | Licence | Notes |
|---|---|---|
| Node.js | MIT and the licences of its parts | `node/` in the installer |
| Anthropic Claude Agent SDK and runtime | Anthropic Commercial Terms | Unmodified npm package. Each person uses their own key. |
| OpenAI Agents SDK, OpenAI Node library | MIT | Unmodified npm packages |
| Google Agent Development Kit, Google Gen AI SDK | Apache-2.0 | Unmodified npm packages |
| Other npm packages of the chat | MIT, ISC, Apache-2.0, BSD, Unlicense | Texts in `OPEN-SOURCE.txt` |

FFmpeg is not part of Lara. Lara runs the copy on the computer, or one the person adds on first start from the FFmpeg
builds' own release page.

## Add-ons

Add-ons are other people's work. The person installs them from their makers, and each keeps its maker's licence, which
Lara shows before installing.

## Ideas

| Part of Lara | Idea from | Licence of the source |
|---|---|---|
| Video breakdown (`crates/media/src/breakdown.rs`, `skills/video-breakdown`) | [rea-video](https://github.com/JuneYaooo/rea-video) | Apache-2.0 |
| Workflow folders (`workflows/`) | Interpretable Context Methodology | MIT |

Both are written in Lara's own code and words.

## Adding a dependency

MIT, BSD, Apache-2.0, ISC, Zlib and MPL-2.0 are fine; run `python tools/make_notices.py` afterwards. GPL and LGPL code can
only run as a separate program. AGPL, non-commercial, source-available and unlicensed material cannot go into Lara.
