// Tests updating the way a person does it: builds an older Lara that looks for updates on this computer, installs it,
// presses Update and Restart in its window, and checks that the new version opens with the same project.
// It installs Lara, so run it on a computer made for tests (GitHub Actions).
//
//   node tools/check-update.mjs <new package: Lara-Setup-x64.exe or Lara.app.tar.gz> <folder for the pictures>
import { execFileSync, spawn, spawnSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

if (!process.env.CI) throw new Error("This installs Lara on the computer. Run it on GitHub Actions.");
const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const [pack, out] = [resolve(process.argv[2]), resolve(process.argv[3])];
const mac = process.platform === "darwin";
const work = mkdtempSync(join(tmpdir(), "lara-update-"));
mkdirSync(out, { recursive: true });
const nap = (s) => new Promise((r) => setTimeout(r, s * 1000));
const NEW = JSON.parse(readFileSync(join(root, "app/src-tauri/tauri.conf.json"), "utf8")).version;
const OLD = "0.0.9", PORT = 8791;
const tauri = (...a) => execFileSync(process.execPath, [join(root, "app/node_modules/@tauri-apps/cli/tauri.js"), ...a], { cwd: join(root, "app"), stdio: ["ignore", "ignore", "inherit"], env: { ...process.env, MACOSX_DEPLOYMENT_TARGET: "13.5" } });
const step = (t) => console.log(`== ${t}`);
async function until(what, seconds, f) {
  for (let i = 0; i < seconds; i++) { const v = await f(); if (v) { console.log(`ok: ${what}`); return v; } await nap(1); }
  shot("failed");
  throw new Error(`FAILED: ${what}`);
}

step("Sign the new version and build an older one");
const key = join(work, "key");
tauri("signer", "generate", "--ci", "-p", "", "-w", key);
copyFileSync(pack, join(work, "package"));
tauri("signer", "sign", "-f", key, "-p", "", "--app-version", NEW, join(work, "package"));
const manifest = JSON.stringify({
  version: NEW, notes: "Test",
  platforms: { [mac ? (process.arch === "arm64" ? "darwin-aarch64" : "darwin-x86_64") : "windows-x86_64"]: { url: `http://127.0.0.1:${PORT}/package`, signature: readFileSync(join(work, "package.sig"), "utf8"), size: readFileSync(pack).length } },
});
const config = join(work, "old.json");
writeFileSync(config, JSON.stringify({
  version: OLD,
  plugins: { updater: { endpoints: [`http://127.0.0.1:${PORT}/updates.json`], dangerousInsecureTransportProtocol: true, pubkey: readFileSync(`${key}.pub`, "utf8") } },
  bundle: { windows: { nsis: { compression: "none" } } },
}));
tauri("build", "--config", config, "--bundles", mac ? "app" : "nsis");
createServer((q, r) => (q.url === "/package" ? r.end(readFileSync(pack)) : r.end(manifest))).listen(PORT, "127.0.0.1");

const powershell = (c) => spawnSync("powershell", ["-NoProfile", "-Command", c], { encoding: "utf8" }).stdout.trim();
const script = (c) => spawnSync("osascript", ["-e", c], { encoding: "utf8" }).stdout.trim();
function shot(name) {
  const file = join(out, `update-${name}.png`);
  if (mac) spawnSync("screencapture", ["-x", file]);
  else powershell(`Add-Type -A System.Windows.Forms,System.Drawing; $b=[Windows.Forms.Screen]::PrimaryScreen.Bounds; $i=New-Object Drawing.Bitmap $b.Width,$b.Height; [Drawing.Graphics]::FromImage($i).CopyFromScreen(0,0,0,0,$i.Size); $i.Save('${file}')`);
}
const film = join(work, "My film.lara");

if (mac) {
  step("Install the older version");
  const app = "/Applications/Lara.app";
  rmSync(app, { recursive: true, force: true });
  execFileSync("cp", ["-R", join(root, "target/release/bundle/macos/Lara.app"), app]);
  const version = () => execFileSync("defaults", ["read", `${app}/Contents/Info`, "CFBundleShortVersionString"], { encoding: "utf8" }).trim();
  if (version() !== OLD) throw new Error(`the older version is ${version()}`);
  execFileSync(`${app}/Contents/Resources/lara-cli`, [film, "do", "text.add", '{"text":"Hello","at":0,"duration":3}']);
  const pid = () => spawnSync("pgrep", ["-x", "lara"], { encoding: "utf8" }).stdout.trim();
  const windowTitle = () => script('tell application "System Events" to tell process "Lara" to get name of window 1');
  // Clicks a place in the window, measured from its middle or from its bottom-left corner.
  const click = (x, y) => script(`tell application "System Events" to tell process "Lara"\nset {x, y} to position of window 1\nset {w, h} to size of window 1\nclick at {${x}, ${y}}\nend tell`);
  spawnSync("open", [app, "--env", `LARA_DATA_DIR=${work}/data`, "--env", `LARA_CACHE_DIR=${work}/cache`, "--args", film]);
  await nap(12);
  click("x + (w div 2)", "y + (h div 2) + 124"); await nap(3);
  click("x + (w div 2)", "y + (h div 2) + 100"); await nap(5);
  script('tell application "System Events" to key code 53'); await nap(3);
  shot("1-notice");
  const first = pid();
  step("Press Update, then Restart to update");
  const button = () => click("x + 70", "y + h - 85");
  button();
  await until("the new version is downloaded", 60, () => existsSync(join(work, "data/updates", `Lara-${NEW}.package`)));
  await nap(2); shot("2-ready"); button();
  await until("the new version is installed", 60, () => version() === NEW);
  await until("Lara opened again", 60, () => pid() && pid() !== first && windowTitle().includes("My film"));
  execFileSync("codesign", ["--verify", "--deep", "--strict", app]);
  await nap(6); shot("3-updated");
  script('tell application "Lara" to quit');
} else {
  step("Install the older version");
  const setup = readdirSync(join(root, "target/release/bundle/nsis")).find((f) => f.includes(OLD));
  execFileSync(join(root, "target/release/bundle/nsis", setup), ["/S"]);
  const dir = join(process.env.LOCALAPPDATA, "Lara");
  const version = () => powershell("(Get-ItemProperty HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Lara).DisplayVersion");
  if (version() !== OLD) throw new Error(`the older version is ${version()}`);
  execFileSync(join(dir, "lara-cli.exe"), [film, "do", "text.add", '{"text":"Hello","at":0,"duration":3}']);
  // Another app keeps Lara's command line open during the update.
  const other = spawn(join(dir, "lara-cli.exe"), ["mcp"], { stdio: ["pipe", "ignore", "ignore"] });
  const debug = 9333;
  const app = spawn(join(dir, "lara.exe"), [film], { stdio: "ignore", env: { ...process.env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${debug}` } });
  const page = await until("the window opens", 60, () => fetch(`http://127.0.0.1:${debug}/json`).then((r) => r.json()).then((l) => l.find((p) => p.url.includes("tauri.localhost"))).catch(() => null));
  const ws = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((r) => (ws.onopen = r));
  let id = 0;
  const run = (expression) => new Promise((done) => {
    const mine = ++id;
    const hear = (m) => { const d = JSON.parse(m.data); if (d.id === mine) { ws.removeEventListener("message", hear); done(d.result?.result?.value); } };
    ws.addEventListener("message", hear);
    ws.send(JSON.stringify({ id: mine, method: "Runtime.evaluate", params: { expression } }));
  });
  const press = (text, inside = "body") => run(`(() => { const b = [...document.querySelectorAll('${inside} button')].find((b) => b.offsetParent !== null && b.innerText.trim().startsWith('${text}')); b?.click(); return !!b; })()`);
  await until("the welcome screen", 30, () => press("Continue without an account").then(async (ok) => ok || (await press("Use Lara without an account"))));
  await nap(1); await press("Skip for now"); await nap(3); shot("1-notice");
  step("Press Update, then Restart to update");
  await until("the notice has Update", 40, () => press("Update", ".upd-card"));
  await nap(1); shot("2-downloading");
  await until("the new version is downloaded and Restart is pressed", 90, () => press("Restart to update", ".upd-card"));
  await until("the old version closed", 60, () => app.exitCode !== null);
  await nap(4); shot("3-installing");
  await until("the new version is installed", 240, () => version() === NEW);
  await until("Lara opened again with the same project", 60, () => powershell("(Get-Process lara -ErrorAction SilentlyContinue).MainWindowTitle").includes("My film"));
  const file = powershell(`(Get-Item '${join(dir, "lara.exe")}').VersionInfo.FileVersion`);
  if (!file.startsWith(NEW)) throw new Error(`lara.exe is ${file}`);
  if (other.exitCode !== null) throw new Error("the other app's Lara was stopped");
  if (!existsSync(join(dir, "lara-cli.exe")) || !readdirSync(dir).some((f) => f.endsWith(".old"))) throw new Error("the running command line was not replaced");
  await nap(6); shot("4-updated");
  other.kill();
  powershell("Stop-Process -Name lara -Force");
}
console.log(`Updated ${OLD} to ${NEW}. All checks passed.`);
process.exit(0);
