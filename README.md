<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/logo-dark.png">
  <img src="docs/images/logo-light.png" alt="Lara" width="440">
</picture>

### Video editing, but you're still the director.

A free, open-source video editor with an AI that edits on your timeline.<br>
Tell it what you want, watch it work, then change anything by hand.

[![Download for Windows and Mac](https://img.shields.io/badge/Download_for_Windows_and_Mac-111111?style=for-the-badge&logo=data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHZpZXdCb3g9IjAgMCAyNCAyNCIgZmlsbD0iI2ZmZiI+PHBhdGggZD0iTTExIDNoMnY5bDMuNS0zLjUgMS40IDEuNEwxMiAxNS44IDYuMSA5LjlsMS40LTEuNEwxMSAxMnpNNCAxOWgxNnYySDR6Ii8+PC9zdmc+)](https://laravdit.xyz/download)

[![CI](https://github.com/dyn-warrior/lara/actions/workflows/ci.yml/badge.svg)](https://github.com/dyn-warrior/lara/actions/workflows/ci.yml)
[![Licence](https://img.shields.io/badge/licence-Apache_2.0-3b9bff)](LICENSE)
[![Stars](https://img.shields.io/github/stars/dyn-warrior/lara?color=3b9bff)](https://github.com/dyn-warrior/lara/stargazers)

[Website](https://laravdit.xyz) · [Install](#install) · [Features](#what-you-can-do) · [Build from source](#build-from-source) · [Contribute](CONTRIBUTING.md)

</div>

<br>

![Lara's AI cutting four shots to music, adding a title and captions](docs/images/ai-edit.gif)

<div align="center"><sub>The start of one request, recorded in Lara and shown at 3× speed: <i>"Cut these four shots together with soft dissolves over the music. Add the title NORTHERN LIGHT, a short caption on each shot, and a cinematic look."</i></sub></div>

## Why Lara

Most AI video tools hand you a finished clip you can't change. Lara edits the way you do: real cuts, transitions, titles,
captions and colour on a real timeline. Every step the AI takes can be undone, moved or adjusted.

- **A complete editor on its own.** No AI, account or internet needed to cut, grade, mix and export.
- **Your AI, your choice.** Claude, GPT, Gemini or any OpenRouter model with your own key, or your ChatGPT or Google plan.
- **Your files stay with you.** Projects, footage and keys are kept on your computer. The AI service gets only what it needs to help.
- **No watermark.**

## Install

Download Lara from [laravdit.xyz](https://laravdit.xyz/download). On first start, accept FFmpeg, which Lara uses to read
and write video.

**Windows** (10 or 11, 64-bit): run **Lara-Setup-x64.exe**. It installs for your user only and needs no admin rights.

**Mac** (macOS 13.5 or newer): open **Lara-Mac-Apple-Silicon.dmg** (M1 or later) or **Lara-Mac-Intel.dmg**, and drag Lara
to Applications.

8 GB of memory, 16 GB for 4K.

> **The first start shows a warning** because Lara is not code-signed yet. On Windows, choose **More info**, then **Run
> anyway**. On a Mac, close the warning, open **System Settings → Privacy & Security** and choose **Open Anyway**.
>
> To check a file first, run `Get-FileHash <file>` in PowerShell or `shasum -a 256 <file>` on a Mac. For 0.2.0:
>
> | File | SHA-256 |
> |---|---|
> | Lara-Setup-x64.exe | `172e38616236ba08163a82dfdce18c73c875e05cfcb7a69119957a54f6244f35` |
> | Lara-Mac-Apple-Silicon.dmg | `6b8e434d8dfe73b88754593d7aedd87d51d0ec664524e3d8762ebff03279eeeb` |
> | Lara-Mac-Intel.dmg | `8c6460652300b2128a49eb59b65429e344cc2b4943e5cc925e7769586f9fd21c` |

Lara then updates itself: a notice appears when there is a new version, and **Settings → Updates** checks for one.

## What you can do

| | |
|---|---|
| **Edit** | Multi-track timeline, ripple, roll, slip and slide trims, multicam, speed changes, keyframes, markers, proxies |
| **Ask Lara** | Edit by chat, draw on a frame to say what should change, review a plan before it runs |
| **Effects** | 340 video and audio effects and transitions, masks, keying, blend modes |
| **Colour** | Wheels, curves, scopes, looks, LUTs, shot matching, single-colour correction |
| **Sound** | Mixer, EQ, compression, noise and hum repair, ducking, loudness targets |
| **Words** | Automatic captions, transcript editing, titles, text to speech |
| **3D Studio** | Build scenes with Lara's own 3D engine, key the camera, send the shot to the timeline, export GLB, OBJ, STL or STEP |
| **Motion graphics** | Animated titles and explainers made by the AI, placed as clips |
| **Move projects** | Final Cut Pro XML, FCPXML, EDL, AAF and OTIO |

### Edit

![The editor with a title, transitions, music and captions on the timeline](docs/images/edit.webp)

### Colour

![The Colour page with scopes, curves and wheels](docs/images/colour.webp)

### 3D Studio

![The 3D Studio with a free view and a camera view](docs/images/3d.webp)

## Use it from other AI apps

Lara is also an [MCP](https://modelcontextprotocol.io) server. Connect Claude Desktop, Claude Code, Codex or Antigravity
in **Settings → Other apps** with one click, and edit the open project from there.

There is a command line too:

```
lara-cli film.lara add clip.mp4
lara-cli film.lara do clip.add '{"media": 5}'
lara-cli film.lara export out.mp4 youtube
```

## Build from source

You need [Rust](https://rustup.rs), [Node.js 20+](https://nodejs.org) and [FFmpeg](https://ffmpeg.org/download.html).

```
git clone https://github.com/dyn-warrior/lara.git
cd lara
npm run setup
npm run dev
```

[Building Lara](docs/BUILDING.md) has the details, and [How Lara works](docs/ARCHITECTURE.md) is a tour of the code.

| Part | Built with |
|---|---|
| Engine, renderer, media, 3D | Rust (`crates/`) |
| Window | Tauri, React, TypeScript (`app/`) |
| AI chat | Claude Agent SDK, OpenAI Agents SDK, Google ADK (`agent/`) |

## Contribute

Bug reports, effects, skills, workflows and fixes are welcome. Start with [CONTRIBUTING.md](CONTRIBUTING.md).
Linux support is open for anyone who wants to help.

If Lara is useful to you, a star helps other people find it.

## Licence

[Apache License 2.0](LICENSE). Copyright 2026 VDiT Labs. The Lara name and logo are not covered by the licence. Parts made
by others keep their own licences, listed in [docs/LICENSING.md](docs/LICENSING.md). The Claude Agent SDK, installed from
npm, is under Anthropic's own terms.
