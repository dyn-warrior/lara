// Prepares a fresh checkout: checks the tools, installs packages and stages the files the app is built with.
// Safe to run again at any time.
import { spawnSync } from "node:child_process";
import { chmodSync, copyFileSync, existsSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const stage = join(root, "bundle-extra");
const windows = process.platform === "win32";
const mac = process.platform === "darwin";

const has = (cmd, arg = "--version") => spawnSync(cmd, [arg], { stdio: "ignore" }).status === 0;
const step = (text) => console.log(`\n> ${text}`);
function run(command, cwd = root) {
  const r = spawnSync(command, { cwd, stdio: "inherit", shell: true });
  if (r.status !== 0) {
    console.error(`\nSetup stopped: "${command}" failed.`);
    process.exit(1);
  }
}

step("Checking tools");
if (Number(process.versions.node.split(".")[0]) < 20) {
  console.error("Lara needs Node.js 20 or newer: https://nodejs.org");
  process.exit(1);
}
if (!has("cargo")) {
  console.error("Rust is missing. Install it from https://rustup.rs, open a new terminal and run setup again.");
  process.exit(1);
}
if (!windows && !mac) console.warn("Lara runs on Windows and macOS. Other systems are not supported yet.");
if (!has("ffmpeg", "-version")) {
  console.warn("FFmpeg is not on the PATH. Lara can add it on first start; the tests need it: https://ffmpeg.org/download.html");
}

// Folders of the build computer stay out of the programs (panic messages and debug information).
const cargoConfig = join(root, ".cargo", "config.toml");
if (!existsSync(cargoConfig)) {
  step("Writing .cargo/config.toml");
  const map = [[process.env.CARGO_HOME || join(homedir(), ".cargo"), "/cargo"], [process.env.RUSTUP_HOME || join(homedir(), ".rustup"), "/rustup"], [root, "/lara"]];
  mkdirSync(dirname(cargoConfig), { recursive: true });
  writeFileSync(cargoConfig, `[build]\nrustflags = [\n${map.map(([from, to]) => `  ${JSON.stringify(`--remap-path-prefix=${from.replace(/[\\/]$/, "")}=${to}`)},\n`).join("")}]\n`);
}

step("Installing packages");
run("npm ci", join(root, "app"));
run("npm ci", join(root, "agent"));

step("Staging files for the app");
mkdirSync(join(stage, "node"), { recursive: true });
const node = join(stage, "node", windows ? "node.exe" : "node");
if (!existsSync(node)) copyFileSync(process.execPath, node);
const service = join(stage, "lara-service.json");
if (!existsSync(service)) copyFileSync(join(root, "service", "lara-service.json"), service);
run("node tools/stage-agent.mjs");

// FFmpeg builds for Macs come without speech recognition, so Lara brings the same engine as a program of its own.
const whisper = join(stage, "whisper", "whisper-cli");
if (mac && !existsSync(whisper)) {
  step("Building the speech recogniser");
  const tag = "v1.9.6", commit = "00c1630c14fc8fc187aa4c5ae3975d81ac2e6517";
  const src = join(root, "target", "whisper.cpp");
  rmSync(src, { recursive: true, force: true });
  run(`git clone --quiet --depth 1 --branch ${tag} https://github.com/ggml-org/whisper.cpp "${src}"`);
  if (spawnSync("git", ["rev-parse", "HEAD"], { cwd: src }).stdout.toString().trim() !== commit) {
    console.error("The speech recogniser's source is not the version Lara expects.");
    process.exit(1);
  }
  const flags = ["CMAKE_BUILD_TYPE=Release", "CMAKE_OSX_DEPLOYMENT_TARGET=13.5", "BUILD_SHARED_LIBS=OFF", "GGML_NATIVE=OFF", "GGML_METAL=OFF", "GGML_OPENMP=OFF", "WHISPER_BUILD_TESTS=OFF", "WHISPER_BUILD_SERVER=OFF", "WHISPER_SDL2=OFF"];
  run(`cmake -S . -B build ${flags.map((f) => `-D${f}`).join(" ")}`, src);
  run("cmake --build build --target whisper-cli --config Release -j 4", src);
  mkdirSync(dirname(whisper), { recursive: true });
  copyFileSync(join(src, "build", "bin", "whisper-cli"), whisper);
  chmodSync(whisper, 0o755);
  copyFileSync(join(src, "LICENSE"), join(stage, "licenses", "WHISPER.txt"));
}

step("Building the command line");
run("cargo build --release -p lara-cli");
const target = process.env.CARGO_TARGET_DIR || join(root, "target");
const cli = windows ? "lara-cli.exe" : "lara-cli";
copyFileSync(join(target, "release", cli), join(stage, cli));

console.log("\nReady. Start Lara with: npm run dev");
