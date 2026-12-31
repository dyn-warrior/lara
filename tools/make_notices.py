"""Write bundle-extra/licenses/OPEN-SOURCE.txt: the licence text and copyright of every open-source component inside
Lara's own programs (Rust crates in lara.exe and lara-cli.exe, the JavaScript in Lara's window) and in the agent
folder (its npm packages). MIT, BSD, Apache-2.0, ISC and similar licences ask for these to travel with the program.

usage: python tools/make_notices.py   (from the lara folder)
"""

import json
import os
import re
import shutil
import subprocess

OUT = os.path.join("bundle-extra", "licenses", "OPEN-SOURCE.txt")
LICENCE = re.compile(r"^(licen[cs]e|copying|notice|copyright)([-_.].*)?$", re.I)


def licence_texts(folder):
    out = []
    try:
        names = sorted(os.listdir(folder))
    except OSError:
        return out
    for f in names:
        p = os.path.join(folder, f)
        if LICENCE.match(f) and os.path.isfile(p):
            try:
                out.append((f, open(p, encoding="utf-8", errors="replace").read().strip()))
            except OSError:
                pass
    return out


def rust():
    cargo = shutil.which("cargo") or os.path.join(os.path.expanduser("~"), ".cargo", "bin", "cargo")
    host = re.search(r"^host: (.+)$", subprocess.run([shutil.which("rustc") or cargo.replace("cargo", "rustc"), "-vV"], capture_output=True, text=True, check=True).stdout, re.M).group(1)
    meta = json.loads(subprocess.run([cargo, "metadata", "--format-version", "1", "--filter-platform", host], capture_output=True, text=True, encoding="utf-8", check=True).stdout)
    used = {n["id"] for n in meta["resolve"]["nodes"]}
    items = []
    for p in sorted(meta["packages"], key=lambda p: (p["name"], p["version"])):
        if p["id"] not in used or p["source"] is None:
            continue
        items.append((f"{p['name']} {p['version']}", p.get("license") or "see file", p.get("repository") or "", licence_texts(os.path.dirname(p["manifest_path"]))))
    return items


def npm(root, only=None):
    items = []
    for dp, dn, fn in os.walk(root):
        if "package.json" not in fn or os.path.basename(os.path.dirname(dp)) not in ("node_modules",) and not os.path.basename(os.path.dirname(dp)).startswith("@"):
            continue
        try:
            pkg = json.load(open(os.path.join(dp, "package.json"), encoding="utf-8"))
        except (OSError, ValueError):
            continue
        name = pkg.get("name")
        if not name or (only and name not in only):
            continue
        lic = pkg.get("license") if isinstance(pkg.get("license"), str) else "see file"
        repo = pkg.get("repository")
        repo = repo.get("url", "") if isinstance(repo, dict) else (repo or "")
        items.append((f"{name} {pkg.get('version', '')}", lic, repo, licence_texts(dp)))
    seen, out = set(), []
    for it in sorted(items):
        if it[0] not in seen:
            seen.add(it[0])
            out.append(it)
    return out


def section(title, items):
    lines = ["", "#" * 100, f"# {title} ({len(items)})", "#" * 100, ""]
    for name, lic, repo, texts in items:
        lines.append("-" * 100)
        lines.append(f"{name}    Licence: {lic}    {repo}".rstrip())
        for f, text in texts:
            lines.append(f"--- {f} ---")
            lines.append(text)
        if not texts:
            lines.append(f"(Licence: {lic}; no licence file in the package.)")
        lines.append("")
    return lines


def main():
    lines = [
        "Open-source components in Lara (by VDiT Labs)",
        "=" * 46,
        "",
        "Lara is licensed under the Apache License 2.0. It is built with the open-source components below, each used",
        "under its licence; their copyright notices and licence texts follow. The separate programs installed with Lara",
        "(FFmpeg, Node.js, the AI agent runtime) are listed in THIRD-PARTY.txt.",
    ]
    lines += section("Rust crates in lara.exe and lara-cli.exe", rust())
    lines += section("JavaScript in Lara's window", npm(os.path.join("app", "node_modules"), {"react", "react-dom", "scheduler", "@tauri-apps/api", "@tauri-apps/plugin-dialog"}))
    agent = npm(os.path.join("agent", "node_modules"))
    lines += section("npm packages in the agent folder", agent)
    # Standard texts for the packages that ship without a licence file, taken from a package under that same licence.
    every = rust() + agent
    lines += ["", "#" * 100, "# Standard licence texts", "#" * 100, ""]
    for spdx in ["MIT", "Apache-2.0", "BSD-3-Clause", "MPL-2.0"]:
        text = next((tx for _, lic, _, texts in every if lic == spdx for f, tx in texts if len(tx) > 500 or spdx == "MIT"), "")
        lines += [f"--- {spdx} ---", text or f"(see https://spdx.org/licenses/{spdx}.html)", ""]
    os.makedirs(os.path.dirname(OUT), exist_ok=True)
    open(OUT, "w", encoding="utf-8").write("\n".join(lines) + "\n")
    print(OUT, os.path.getsize(OUT) // 1024, "KB")


if __name__ == "__main__":
    main()
