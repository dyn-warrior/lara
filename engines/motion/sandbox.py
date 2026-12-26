"""Runs one motion scene for Lara with no access to files, programs or the network, and writes its
frames to standard output as raw RGBA. Lara (not this script) turns them into a video.

    python -I sandbox.py <clip|frames> <scene.py> <width> <height> <fps> <duration> <transparent 0|1> <times,...> <readable|dirs>

The scene's code runs with:
- only these modules: math, random, numpy, motion (and a few pure ones listed below),
- no open/exec/eval/compile/input among its builtins,
- an audit hook that refuses writing or deleting files, reading files outside the font folders and the
  folders Lara names (attached pictures), starting programs, network access and loading native code.
  (Python's own helpers that build code internally, like dataclasses and namedtuple, are fine: whatever code
  they make still meets the same hook.)
Errors are printed to standard error as one JSON line so the model can fix its code.
"""
import os
import sys
import json
import traceback
import builtins

mode, scene_path = sys.argv[1], sys.argv[2]
W, H, FPS, DUR = int(sys.argv[3]), int(sys.argv[4]), float(sys.argv[5]), float(sys.argv[6])
FORCE_TRANSPARENT = sys.argv[7] == "1"
TIMES = [float(x) for x in sys.argv[8].split(",") if x] if len(sys.argv) > 8 else []
# Large frames are drawn without supersampling (four times faster); small ones keep it for smoother edges.
SS = 1 if W * H > 1_500_000 else 2
READABLE = [p for p in sys.argv[9].split("|") if p] if len(sys.argv) > 9 else []

ENGINE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, ENGINE)

# Load everything a scene may use before the sandbox restrictions take effect.
import math, random, colorsys, itertools, functools, statistics, cmath, bisect, collections, string, re, dataclasses, typing, copy, operator, fractions, decimal  # noqa: E401,E402
import numpy  # noqa: E402
from PIL import Image, ImageDraw, ImageFilter, ImageFont, ImageChops, ImageOps  # noqa: E402
import motion  # noqa: E402

Image.init()  # every picture format, so nothing needs importing later

with open(scene_path, encoding="utf-8") as f:
    CODE = f.read()

ALLOWED_MODULES = {"math", "random", "numpy", "motion", "PIL", "colorsys", "itertools", "functools", "statistics", "cmath", "bisect",
                   "collections", "string", "re", "dataclasses", "typing", "copy", "operator", "fractions", "decimal"}


def norm(p):
    return os.path.normcase(os.path.abspath(str(p)))


READ_ROOTS = [norm(d) for d in motion.FONT_DIRS] + [norm(r) for r in READABLE] + [
    norm(os.path.dirname(numpy.__file__)), norm(os.path.dirname(Image.__file__)), norm(ENGINE)]
BLOCKED = ("subprocess.", "os.system", "os.exec", "os.spawn", "os.posix_spawn", "os.fork", "os.kill", "os.startfile", "os.remove", "os.unlink",
           "os.rename", "os.replace", "os.rmdir", "os.mkdir", "os.makedirs", "os.chmod", "os.chown", "os.symlink", "os.link", "os.truncate",
           "os.listdir", "os.scandir", "os.walk", "os.putenv", "os.unsetenv", "shutil.", "socket.", "ctypes.", "winreg.", "_winapi.", "msvcrt.",
           "urllib.", "http.", "ftplib.", "smtplib.", "poplib.", "imaplib.", "telnetlib.", "webbrowser.", "sqlite3.", "glob.", "pty.", "fcntl.",
           "resource.", "signal.", "syslog.", "mmap.", "sys.addaudithook", "sys.settrace", "sys.setprofile", "cpython.", "builtins.input")
LOCKED = False
LOADED = False


def hook(event, args):
    if not LOCKED:
        return
    if event == "open":
        path, how = args[0], args[1]
        if isinstance(path, int):
            return  # an already open handle (standard output)
        writing = how is not None and any(ch in str(how) for ch in "wax+")
        flags = args[2] if len(args) > 2 else 0
        if writing or (isinstance(flags, int) and flags & (os.O_WRONLY | os.O_RDWR | os.O_CREAT | os.O_TRUNC | os.O_APPEND)):
            raise PermissionError("Scenes cannot write files.")
        p = norm(path)
        if not any(p == r or p.startswith(r + os.sep) for r in READ_ROOTS):
            raise PermissionError(f"Scenes can only read fonts and attached pictures, not {path}.")
        return
    if event == "import":
        name = str(args[0])
        if name.split(".")[0] not in ALLOWED_MODULES and name not in sys.modules:
            raise ImportError(f"Scenes cannot import {name}. Use math, random, numpy and motion.")
        return
    if event.startswith(BLOCKED):
        raise PermissionError(f"Scenes cannot do that ({event}).")


def safe_import(name, globals=None, locals=None, fromlist=(), level=0):
    if name.split(".")[0] not in ALLOWED_MODULES or level:
        raise ImportError(f"Scenes cannot import {name}. Use math, random, numpy and motion.")
    return __import__(name, globals, locals, fromlist, level)


def explain(e):
    """The error, pointing at the scene's own lines (no paths inside Lara)."""
    frames = traceback.StackSummary.extract(traceback.walk_tb(e.__traceback__), lookup_lines=False)
    where = [f"line {f.lineno}" for f in frames if f.filename == "scene.py"]
    return (f"scene.py {', '.join(where)}: " if where else "") + f"{type(e).__name__}: {e}"


def fail(msg):
    global LOCKED
    LOCKED = False
    sys.stderr.write(json.dumps({"ok": False, "error": msg}) + "\n")
    sys.stderr.flush()
    sys.exit(1)


SAFE_BUILTINS = {k: v for k, v in vars(builtins).items() if k not in
                 ("open", "exec", "eval", "compile", "input", "breakpoint", "help", "exit", "quit", "__import__", "globals", "locals", "vars", "__loader__", "__spec__")}
SAFE_BUILTINS["__import__"] = safe_import

out = sys.stdout.buffer
sys.stdout = sys.stderr  # print() in a scene must not land in the frames
try:
    code = compile(CODE, "scene.py", "exec")
except SyntaxError as e:
    fail(f"The scene code has a syntax error: scene.py line {e.lineno}: {e.msg}")
sys.addaudithook(hook)
LOCKED = True
scene = {"__builtins__": SAFE_BUILTINS, "__name__": "scene"}
try:
    exec(code, scene)
except BaseException as e:  # noqa: BLE001
    fail("The scene code has an error: " + explain(e))
LOADED = True

draw = scene.get("draw")
if not callable(draw):
    fail("The scene must define draw(c, t).")
transparent = FORCE_TRANSPARENT or bool(scene.get("TRANSPARENT", False))
background = None if transparent else scene.get("BACKGROUND", "#000000")
t = 0.0
try:
    if callable(scene.get("setup")):
        scene["setup"](W, H)
    if mode == "frames":
        times = TIMES
    elif len(TIMES) == 2:  # one part of a clip: frames [first, last)
        times = [i / FPS for i in range(int(TIMES[0]), int(TIMES[1]))]
    else:
        times = [i / FPS for i in range(max(1, int(round(DUR * FPS))))]
    for t in times:
        c = motion.Canvas(W, H, background, ss=SS)
        draw(c, t)
        out.write(c.frame().tobytes())
    out.flush()
except BaseException as e:  # noqa: BLE001
    fail(f"The scene failed while drawing (at {t:.2f} s): " + explain(e))
sys.stderr.write(json.dumps({"ok": True, "transparent": transparent, "duration": DUR}) + "\n")
