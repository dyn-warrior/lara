# Building Lara

Lara runs on Windows 10 and 11 (64-bit) and on macOS 13.5 or newer (Apple silicon and Intel).

## What you need

| | |
|---|---|
| [Rust](https://rustup.rs) | stable. On Windows, with the Visual Studio C++ build tools that rustup offers to install; on a Mac, with Xcode's command line tools (`xcode-select --install`) and [CMake](https://cmake.org) |
| [Node.js](https://nodejs.org) | 20 or newer |
| [FFmpeg](https://ffmpeg.org/download.html) | `ffmpeg` and `ffprobe` on the PATH, or their folder in `LARA_FFMPEG_DIR` |

WebView2 is part of Windows 11 and of up-to-date Windows 10.

## Commands

Run these in the repository folder.

| Command | What it does |
|---|---|
| `npm run setup` | Installs packages and prepares `bundle-extra/`. Run it once, and again after changing the packages in `agent/`. |
| `npm run dev` | Starts Lara with live reload of the interface |
| `npm run build` | Builds the program in `target/release/` |
| `npm test` | Runs the Rust tests |
| `npm run check` | Type-checks and builds the interface |
| `npm run installer` | Makes the installer: `target/release/bundle/nsis/` on Windows, `target/release/bundle/dmg/` on a Mac |

The first build compiles everything and takes several minutes.

## Settings for development

| Variable | Use |
|---|---|
| `LARA_DATA_DIR` | A separate folder for settings, keys and chats, so a test copy does not touch your own Lara |
| `LARA_CACHE_DIR` | A separate folder for previews and proxies |
| `LARA_FFMPEG_DIR` | The folder that holds `ffmpeg` and `ffprobe` |
| `LARA_WEBSITE` | Another website for accounts and add-ons |
| `LARA_ADDONS_URL` | A plain add-on list, for tests |

Accounts and add-on suggestions come from Lara's website, set in `service/lara-service.json`. The editor works without it.

## Command line

`lara-cli` edits projects without a window:

```
lara-cli film.lara add clip1.mp4 clip2.mp4 music.mp3
lara-cli film.lara do clip.add '{"media": 5}'
lara-cli film.lara frame 2.5 frame.png
lara-cli film.lara export out.mp4 youtube
lara-cli commands
```

## Licence notices

After changing dependencies, run `python tools/make_notices.py` (Python 3) and commit
`bundle-extra/licenses/OPEN-SOURCE.txt`.

## Updates

An installed Lara looks for a newer version at the address under `plugins.updater` in `app/src-tauri/tauri.conf.json`
and accepts only packages signed with the matching key, for the version they announce. If you publish your own build,
put your own address and public key there (`npx tauri signer generate`), or remove the address to turn updates off.

The version number is in `Cargo.toml`, `package.json`, `app/package.json` and `app/src-tauri/tauri.conf.json`.
The address answers with this file, one entry per kind of computer:

```json
{
  "version": "0.2.0",
  "notes": "What is new, in a few lines.",
  "platforms": {
    "windows-x86_64": { "url": "https://…/Lara-Setup-x64.exe", "signature": "…", "size": 164150579 },
    "darwin-aarch64": { "url": "https://…/Lara-Mac-Apple-Silicon.app.tar.gz", "signature": "…", "size": 0 },
    "darwin-x86_64": { "url": "https://…/Lara-Mac-Intel.app.tar.gz", "signature": "…", "size": 0 }
  }
}
```

`tools/check-update.mjs` updates an older Lara to the new one on a clean computer; GitHub Actions runs it on Windows
and on both kinds of Mac.
