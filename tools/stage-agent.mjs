// Copies the agent's packages to bundle-extra/agent-modules for the installer, without the files that only matter to
// people developing them: type declarations, TypeScript sources, source maps and tests. Licence files are kept.
// Windows programs that some packages carry are left out on other systems.
import { cpSync, existsSync, mkdirSync, readdirSync, rmSync, statSync } from "node:fs";
import { basename, dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const lara = join(dirname(fileURLToPath(import.meta.url)), "..");
const from = join(lara, "agent", "node_modules");
const to = join(lara, "bundle-extra", "agent-modules");
const unneeded = process.platform === "win32"
  ? /\.(map|ts|mts|cts|tsx|flow|tsbuildinfo)$|\.(test|spec)\.[a-z]+$/i
  : /\.(map|ts|mts|cts|tsx|flow|tsbuildinfo|exe|dll)$|\.(test|spec)\.[a-z]+$/i;

/** A package's own test folder: beside its package.json. */
const tests = (f) => /^(test|tests|__tests__)$/.test(basename(f)) && existsSync(join(dirname(f), "package.json"));

rmSync(to, { recursive: true, force: true });
mkdirSync(to, { recursive: true });
cpSync(from, to, { recursive: true, filter: (f) => basename(f) !== ".bin" && !tests(f) && (!unneeded.test(f) || statSync(f).isDirectory()) });

const count = (dir) => readdirSync(dir, { recursive: true, withFileTypes: true }).filter((e) => e.isFile()).length;
console.log(`agent modules: ${count(to)} of ${count(from)} files`);
