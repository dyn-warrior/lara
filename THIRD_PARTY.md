# Third-party software in Lara

The main libraries in Lara. The full list with every licence text is
[OPEN-SOURCE.txt](bundle-extra/licenses/OPEN-SOURCE.txt).

| Part | Used for | Licence |
|---|---|---|
| Tauri 2 and its dialog plugin | Window, installer, file pickers | MIT or Apache-2.0 |
| serde, serde_json | Project files and commands | MIT or Apache-2.0 |
| fontdue | Drawing text | MIT or Apache-2.0 |
| cpal | Sound output | Apache-2.0 |
| jpeg-encoder | Preview pictures | MIT or Apache-2.0 |
| React, Vite, TypeScript | Interface | MIT / Apache-2.0 |
| three.js | The 3D Studio's live view (copyright 2010-2026 three.js authors) | MIT |

## FFmpeg

Lara runs FFmpeg and ffprobe as separate programs (it does not link them) to read and write video. They are not in
Lara's installer: at first start Lara offers them as an essential add-on, downloaded by the person from the FFmpeg
builds' own release page into `%APPDATA%\Lara\addons\` (on a Mac, `~/Library/Application Support/Lara/addons/`). Lara also finds them in `LARA_FFMPEG_DIR`, in `ffmpeg/` beside
the program, or on the PATH.

## whisper.cpp

The Mac version includes `whisper-cli` from [whisper.cpp](https://github.com/ggml-org/whisper.cpp) (MIT), a separate
program that turns speech into captions. On Windows, FFmpeg does this itself. The speech models are not included; Lara
downloads the one the person picks.
