#!/bin/bash
# Tests a built Mac installer the way a person uses it: opens the .dmg, copies Lara to Applications, checks every
# program inside, edits, speaks, listens and exports with it, then starts the app and takes a picture of the screen.
#
#   tools/check-mac-app.sh <Lara.dmg> <folder for the results>
set -euo pipefail
dmg=$1 out=$2
mkdir -p "$out"
work=$(mktemp -d)
export LARA_DATA_DIR="$work/data" LARA_CACHE_DIR="$work/cache"
fail() { echo "FAILED: $1" >&2; exit 1; }

echo "== Install"
mount=$(hdiutil attach -nobrowse -readonly "$dmg" | grep -o '/Volumes/.*' | tail -1)
ls -la "$mount"
[ -L "$mount/Applications" ] || fail "the disk image has no Applications shortcut"
rm -rf "/Applications/Lara.app"
cp -R "$mount/Lara.app" /Applications/
hdiutil detach -quiet "$mount"
app=/Applications/Lara.app res=/Applications/Lara.app/Contents/Resources
codesign --verify --deep --strict "$app"
plutil -p "$app/Contents/Info.plist"
du -sh "$app"

echo "== Every program is for this processor and starts"
arch=$(uname -m)
find "$app" -type f -size +8k -print0 | while IFS= read -r -d '' f; do
  case $(file -b "$f") in *Mach-O*) lipo -archs "$f" | grep -q "$arch" || fail "$f is not for $arch"; echo "$(lipo -archs "$f")  ${f#"$app"/}" ;; esac
done
if find "$app" -name '*.exe' -o -name '*.dll' | grep .; then fail "Windows files inside"; fi
"$res/node/node" --version
"$res/whisper/whisper-cli" --help > /dev/null 2>&1 || fail "whisper-cli does not start"
otool -L "$res/whisper/whisper-cli" "$res/lara-cli" "$app/Contents/MacOS/lara" | grep -E '/(opt/homebrew|usr/local|Users)/' && fail "links to a library only this computer has"
(cd "$res/agent" && for m in @anthropic-ai/claude-agent-sdk @openai/agents @google/adk @modelcontextprotocol/sdk/client/index.js; do ../node/node --input-type=module -e "await import('$m'); console.log('loads $m')"; done)
claude=$(find "$res/agent/node_modules/@anthropic-ai" -type f -name claude -perm +111 | head -1)
[ -n "$claude" ] || fail "the Claude program is missing or cannot run"
"$claude" --version

echo "== Edit, speak, listen, export"
cli="$res/lara-cli" film="$work/film.lara"
"${LARA_FFMPEG_DIR:?}/ffmpeg" -v error -y -f lavfi -i testsrc2=s=1280x720:r=30:d=4 -f lavfi -i sine=440:d=4 -c:v libx264 -pix_fmt yuv420p -c:a aac "$work/clip.mp4"
"$cli" "$film" add "$work/clip.mp4"
"$cli" "$film" do clip.add '{"media":5,"at":0}'
"$cli" "$film" do text.add '{"text":"Made on a Mac","at":0.5,"duration":3}'
"$cli" "$film" frame 1.5 "$out/frame.png"
"$cli" "$film" export "$work/out.mp4" youtube
"$LARA_FFMPEG_DIR/ffprobe" -v error -show_entries stream=codec_name,width,height,duration -of csv=p=0 "$work/out.mp4" | tee "$work/streams.txt"
grep -q 'h264,1920,1080,4\.' "$work/streams.txt" || fail "the exported film does not hold the whole clip"
"$cli" "$film" do voice.list '{}' | head -c 400; echo
"$cli" "$work/voice.lara" do voice.create '{"text":"Hello from Lara. The quick brown fox jumps over the lazy dog."}'
"$cli" "$work/voice.lara" do transcript.download-model '{"model":"tiny.en"}'
"$cli" "$work/voice.lara" do transcript.generate '{"model":"tiny.en"}'
"$cli" "$work/voice.lara" do transcript.inspect '{}' | tee "$out/transcript.json" | head -c 1500; echo
grep -qi fox "$out/transcript.json" || fail "the speech was not written down"

echo "== Start the app"
open "$app" --env LARA_DATA_DIR="$LARA_DATA_DIR" --env LARA_CACHE_DIR="$LARA_CACHE_DIR"
sleep 12
pgrep -x lara > /dev/null || { cat ~/Library/Logs/DiagnosticReports/lara* 2>/dev/null | head -60; fail "the app closed"; }
screencapture -x "$out/start.png"
curl -s -o /dev/null -w "Lara answers on its own port: %{http_code}\n" --max-time 5 "$(/usr/bin/python3 -c "import json,os;d=json.load(open(os.environ['LARA_DATA_DIR']+'/mcp-server.json'));print(d.get('url') or 'http://127.0.0.1:%s/mcp' % d['port'])")"
osascript -e 'tell application "Lara" to quit'
sleep 3
if pgrep -x lara > /dev/null; then fail "the app did not quit"; fi
echo "All checks passed."
