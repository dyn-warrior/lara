# How Lara works

A guide to the code. For building it, see [BUILDING.md](BUILDING.md).

## Layout

- `crates/core`: the engine. Project model, every command (`commands.rs`), undo. No files, no windows. `cargo test -p lara-core`.
- `crates/render`: draws a frame from layers; text.
- `crates/media`: FFmpeg reading and writing, the picture and sound mixers, export.
- `crates/cli`: `lara-cli` runs commands, exports and the MCP server without a window.
- `app/`: the window (Tauri shell in `src-tauri`, React in `src`).
- `agent/`: the chat's harness programs (Claude Agent SDK, OpenAI Agents SDK, Google ADK) and their shared tools.

## The AI editor (Ask Lara)

The chat beside the timeline runs on **Claude, GPT or Gemini, each on its maker's own agent kit**, with the same Lara
tools, skills and rules:

| Model | Harness | Key |
|---|---|---|
| Claude (Opus, Sonnet, Haiku) | Claude Agent SDK (`agent/lara-agent.mjs`): agent loop, thinking, compaction, sub-agents, plan mode, skills on demand | Anthropic (`sk-ant-…`), else OpenRouter |
| GPT (OpenAI) | OpenAI Agents SDK (`agent/lara-agent-openai.mjs`): Responses API with an OpenAI key, Chat Completions through OpenRouter | OpenAI (`sk-…`), else OpenRouter |
| Gemini (Google) | Google Agent Development Kit (`agent/lara-agent-gemini.mjs`): saved sessions, history compaction | Google AI Studio (`AIza…`); through OpenRouter it runs on the OpenAI Agents SDK loop |
| Any other OpenRouter model id | OpenAI Agents SDK, Chat Completions | OpenRouter |

GPT and Gemini share `agent/lara-common.mjs`: Lara's editor and the add-ons over MCP, file and shell tools, `load_skill`
over the same skills folder Claude reads, to-dos, plan mode (`present_plan`), the permission presets, and Lara's own
folders kept off limits. Pictures from `render_frame` reach every model. Switching maker mid-chat hands the new model the
earlier words of the chat. `agent/tests/gemini-runner.test.mjs` checks the Gemini runner with a scripted model.

- **Helpers (sub-agents):** the `agent` tool hands a self-contained task to a helper on the same model, as a nested run of
  the runner's own SDK (an Agents SDK `Agent`, an ADK `LlmAgent` on an `InMemoryRunner`). Role `general` gets every tool
  but helpers and the to-do list; `explore` gets only looking tools (files, web, Lara's inspect tools, `render_frame`).
  Several run at once; their steps show under their line in the chat, and their tokens count in the turn's cost.
- **Web search:** `web_search` uses the maker's own search: OpenAI's `web_search` tool (Responses API) with an OpenAI key,
  Google Search grounding (`@google/genai`) with a Google key, and OpenRouter's web plugin through OpenRouter (the
  maker's native search where OpenRouter has one, otherwise Exa; OpenRouter's reported cost is added to the turn).

- **Keys:** Settings > Ask Lara takes Anthropic, OpenAI, Google AI Studio and OpenRouter keys (a pasted key goes to its
  service by its prefix). Each maker's model uses that maker's key first, otherwise the OpenRouter key. The OpenRouter key
  also pays for AI pictures and video. Keys live in `%APPDATA%\Lara\ai.json`, outside every project, and are never sent
  to the window or written into the programs.
- **Model and effort:** Claude Opus 5.5 by default; Sonnet, Haiku, GPT-6.3 Astra, GPT-6.2 Sol, Gemini 4 Carbon, Gemini 4
  Hydrogen or any model id can be chosen, with the effort level. The small AI jobs inside Lara's tools use the same maker.
- **How it edits:** Lara is an MCP server (`crates/media/src/mcpserve.rs`): about 36 typed tools for common edits, every edit
  one undo step that answers with the new timeline, `timeline_inspect` / `clip_inspect` / `project_inspect`, `render_frame`
  (real pictures, small by default to save tokens), and `find_commands` / `command_info` / `run_command` for the other
  ~590 commands. Lara's media tools (stock, AI pictures and video, motion graphics, styles, footage analysis, relighting)
  are on the same server.
- **The chat:** `crates/media/src/claude.rs` starts `agent/lara-agent.mjs` (Node.js and `agent/node_modules` are needed) for
  each message, with Lara's system prompt (`claude::APPEND`, fixed text so the prompt cache keeps it) and the editor's state
  in the message. Permissions (`workspace::PRESETS`) map onto the SDK's permission modes; Plan and `/approve` use its plan mode.
- **Tools' own AI jobs** (describing a frame, sharpening a video prompt, judging footage) use Claude too (`claude::ClaudeBrain`).
- **Your own Claude Code:** Settings shows a `claude mcp add …` command; `lara-cli mcp` bridges stdio to the running app, and
  `lara-cli film.lara mcp` serves a project file directly. The server's token is made on each computer
  (`%APPDATA%\Lara\mcp-server.json`, or `LARA_MCP_TOKEN`).
- **Builds carry no build-machine paths:** `.cargo/config.toml` remaps them (`--remap-path-prefix`).
- **Live tests** (need a key, cost a fraction of a cent): `cargo test -p lara-media live_claude_brain -- --ignored --nocapture`.

## Agent apps in Lara's chat

Ask Lara can run on the person's own AI plan instead of an API key (AI settings, Chat):

- **ChatGPT** through Codex: `@agentclientprotocol/codex-acp`, installed into `<data>/tools/codex-acp`.
- **Gemini** through Google's Antigravity CLI: `agy acp`. (Gemini CLI stopped serving personal Google accounts on 18 June 2026.)
- Claude plans are not offered: Anthropic does not allow other apps to use them. They reach Lara from Claude's own apps over MCP.

Connect installs what is missing, opens the maker's own sign-in and then opens a session; only a session that opened is
kept as connected (`agent-apps.json`). Chat turns never start a sign-in. An app that takes no HTTP MCP servers gets
Lara's tools through `lara-cli mcp`. Lara's own tools run without asking; the app's other tools ask. Code:
`crates/media/src/agentapps.rs`, `agent/lara-agent-acp.mjs` (test: `node agent/tests/acp-runner.test.mjs`),
`app/src/AiSettings.tsx`.

## Other AI assistants

AI settings, Other apps, connects Lara as an MCP server to Claude Desktop, Claude Code, Codex
(`~/.codex/config.toml`) and Antigravity (`~/.gemini/config/mcp_config.json`). "Claude on your phone" starts Claude Code's Remote Control with Lara's tools.
Each runs on the person's own plan in its maker's app; Lara never signs in to those services itself
(`crates/media/src/connect.rs`).

## Accounts

Sign in and Create an account open Lara's website in the person's browser (`/connect`). The website sends a one-time code
to `127.0.0.1`, and Lara trades it for its own session (PKCE; no password is ever typed into Lara). Only `website` is
needed in `lara-service.json`; the website supplies the rest. Code: `crates/media/src/account.rs`, `app/src/Account.tsx`.

## Add-ons

Lara bundles no one else's skills or tools. Work by other people is offered as **add-ons** the person installs with one
click: before their first AI request, and any time from the account menu (Add-ons).

- The suggestions come from Lara's website as a list signed with Ed25519. Lara checks the signature before using it, keeps
  the last good copy for when the website is away, and refuses a list that was changed on the way. Download links must
  be https on an allowed host. `LARA_ADDONS_URL` serves a plain list for tests.
- Installing downloads the add-on from its maker into `%APPDATA%\Lara\addons\<id>\` and runs nothing from it. No AI
  tokens are spent. Skills inside an add-on are found by the chat like any other skill (`agent::skill_roots`).
- Each add-on keeps its maker's licence. Lara does not ship, modify or redistribute them.
- An add-on can also be a program. Its catalog entry then says what Lara sets up when the person installs it (a private
  Python environment inside the add-on's folder, its packages, its own set-up commands), an MCP server it brings for
  the chat, and which of Lara's places for add-ons it fills: `listen` (a file to a listening timeline, used when
  footage is analysed), `sound-list` / `sound-make` (designed sound effects, the `list_sfx` / `make_sfx` tools),
  `cutout` (Remove background), `stems` (Split voice and music) and `voice-list` / `voice-make` (natural voices).
- When a button or the AI needs a place nothing fills, Lara offers the add-on on the list that does
  (`app/src/AddonJobs.tsx`; for the AI `find_addons` and `install_addon` in `crates/media/src/addon_jobs.rs`). An entry
  can carry small helper programs (`files`) and models to download (`fetch`, each checked against its SHA-256).
  Only program names inside the add-on's own folder can be run; Lara's code names no add-on.
- Code: `crates/media/src/addons.rs`, the window in `app/src/Addons.tsx`.

## Discover and workflows

- **Discover** (the Discover button beside Edit, Colour and 3D Studio) is Lara's own place to find and install
  workflows, skills and tools: suggested add-ons (the website's signed list), what is installed, and a search of all
  of GitHub (a pasted link or `owner/name` finds that repository). READMEs are read inside Lara and links open in
  Lara's browser window. Searching, reading and installing use no AI; GitHub answers are cached (an hour for searches
  and repository checks, a day for READMEs). GitHub's limit without sign-in is 60 requests an hour: Lara uses
  `LARA_GITHUB_TOKEN`, else the GitHub CLI's sign-in when there is one, and reads files from raw.githubusercontent.com.
- **Repositories as apps** (`crates/media/src/apps.rs`): before installing, Lara reads a repository's own files
  (package.json and lock files, requirements/pyproject, .env.example, starters, the latest release, the README's
  Requirements section) and checks this computer (Node.js version, NVIDIA GPU and its memory, a running ComfyUI). It
  shows what is needed (✓ have, ↓ Lara installs it, ✕ set up separately) and the exact steps. Install and set up
  runs them: npm/pnpm/yarn, a private Python environment made with uv (it fetches the Python version asked for;
  PyTorch's CUDA build on NVIDIA computers), the Node.js add-on when Node.js is missing, or a release's Windows
  program. Start runs the app (its output in `lara-run.log`) and opens its address in Lara's browser; apps Lara
  started stop when Lara closes. What Lara cannot set up can be handed to the chat ("Ask Lara to finish the setup").
- **Workflows** use the ICM format (Interpretable Context Methodology, MIT: folder structure as agent architecture):
  `AGENTS.md`, `CONTEXT.md`, `_config/`, `setup/questionnaire.md`, and `stages/NN-name/` each with a `CONTEXT.md`
  contract (Inputs, Process, Outputs, Check) and an `output/` folder. Lara's own are in `workflows/` (shipped with
  Lara); others install as add-ons. Starting one copies it into the project's Lara workspace and hands the chat a
  short message; the AI then reads one stage at a time, so a run stays small in tokens.
- Code: `crates/media/src/addons.rs` (search, readme, install_repo, kind_of, workflows, start_workflow),
  `crates/media/src/apps.rs` (inspect, setup, start, status, stop), `app/src/Discover.tsx`.

## Video breakdown

Drop a video into the chat (or paste a link) and ask how it was made or what style it has. The AI studies the whole
video with the `breakdown_*` tools (`crates/media/src/breakdown.rs`) and the `video-breakdown` skill:

- **Sampling follows the length:** every 0.25 s up to 20 s, 0.5 s up to a minute, 1 s up to three minutes, then
  sparser (about 300 frames at most), plus a frame at every picture change, so fast motion graphics are not missed.
- **Frames are read as sheets:** 12 time-stamped frames per picture, four sheets per call: far fewer tokens than
  single frames, and the motion reads as a strip. `breakdown_zoom` looks at one fast stretch every 0.1 s or finer.
- **Measured too:** cuts per minute, shot lengths, speech, pauses and loud accents (beats and sounds with the
  listening add-on).
- **Written up and cleaned up:** the breakdown (what each shot is made of, packaging, motion, look, rhythm, sound,
  and how to make it with Lara's tools) is saved in the workspace's `breakdowns/` folder; `breakdown_finish` deletes
  the sheets and any downloaded copy. Leftovers from an unfinished chat are removed after six hours.
- Links download through Lara's downloader (720p, only to study). The method follows rea-video's ideas (see
  [LICENSING.md](LICENSING.md)).

## Link downloader (`crates/media/src/download.rs`)

Every link Lara downloads (video breakdown, free YouTube clips) goes through one place, built so YouTube's
"Sign in to confirm you're not a bot" check rarely stops it:
- yt-dlp is updated every three days, with its challenge solver (`yt-dlp[default]`), and at once when YouTube refuses.
- It runs with Lara's own Node.js as its JavaScript runtime.
- When YouTube refuses, Lara tries other YouTube player clients one at a time (mweb, web_embedded, tv_simply,
  web_safari) and remembers the one that worked.
- Last, it uses the person's own YouTube sign-in: account menu, "Sign in to YouTube for downloads" opens Google's
  sign-in in Lara's browser window; after it, the YouTube and Google cookies are kept in Lara's private folder on
  the computer (`private/youtube-cookies.txt`) and used only when YouTube refuses. "Sign out" deletes them.
- `LARA_DEBUG_DOWNLOAD=1` prints each attempt.

## 3D Studio

The **3D Studio** button above the player (beside Edit and Colour) opens a page for 3D models and scenes made from code
with Lara's own 3D engine (`crates/scene3d`). Write or pick a LaraShape script, build and preview it (iso, front, top,
4 views...), export it as `.glb` / `.obj` / `.stl` / `.3mf` / `.step` / `.blend` / `.svg` / `.png`, and put a picture or
a turning video on the timeline. You can also start an AI video from the picture, or ask Lara to build it.

- **Live 3D view** (three.js, `app/src/Viewport3D.tsx`). Two views side by side: a free view to look around (drag,
  right-drag, wheel; click a part to find its line in the script) showing the scene camera, its path and keys; and
  the shot through the scene camera in the picture's shape (16:9, 9:16...). Below them a timeline to play and scrub
  with every key marked, the camera's position and lens at that moment, and "Key camera from free view", which adds
  a camera key from where you are looking. The engine meshes each part once (`crates/scene3d/src/live.rs`); the view
  moves the meshes with the same keys and easing as the renderer, so scrubbing is instant and matches the render.
  Lara's engine stays the modeller and the final renderer; "Render this frame" renders the current time.
- **People.** `figure(pose=..., top=, bottom=, skin=, hair=, place=, turn=)` is a posable mannequin (20 poses:
  stand, sit, type, relax with hands behind the head, walk and run cycles, ballroom hold, crouch...). Poses are keyed
  over time (`animate("me", t=3, pose="relax")`) and blend smoothly (`crates/scene3d/src/figure.rs`).
- **Set changes.** `scatter("office", t=3, mode="out")` sends a set's parts flying apart and away; `mode="in"`
  brings a set in from all sides. **Lens:** `camera(fisheye=0.6)`.
- **AI video from the animation.** Renders the animation as a small guide video and has an AI video model that takes
  video in repaint it as real footage, following its camera and timing (skill `skills/blockout-to-ai-video`).
- **The engine.** Distance-field modelling with:
  - primitives, lofts, sweeps, threads, gears, sheets, text, and imported meshes;
  - booleans, chamfers and fillets by edge, face extrude and inset, shells, deformations, patterns, instances and
    groups;
  - a CPU renderer (studio light, glass, vertex colours, animation, video with alpha);
  - checks and measurements: closed-solid checks, genus, clearances, sections, features, and lint with a contact graph.

- **For agents.** The `model3d_*` tools are in Lara's chat and its MCP server: guide, eval, inspect, tx, export,
  picture, video. `eval` is transactional and strict, and answers with what changed. The system prompt tells the AI to
  ask the person before using the 3D Studio. The built-in skill `skills/3d-studio` holds the craft.
- **Command line.** `lara-cli 3d eval|lint|render|draw|inspect|spec` (`lara-cli 3d help`); `render --time 3.5 --height 1920` renders any moment.
- **Code.**
  - `crates/scene3d` is the engine; `tests/parity.rs` exercises every capability.
  - `crates/media/src/studio3d.rs` holds the tools.
  - `app/src/Studio3D.tsx` is the page.
