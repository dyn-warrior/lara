"""motion: a small code-first animation / motion-graphics library.

A scene is a Python file that defines `draw(c, t)`: draw frame `t` (seconds) on the canvas `c`.
`render.py` runs it for every frame and encodes the clip. See API.md for the full reference.
"""
import math
from functools import lru_cache
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFilter, ImageFont

# ---------------------------------------------------------------- timing and easing


def clamp(v, a=0.0, b=1.0):
    return max(a, min(b, v))


def lerp(a, b, u):
    return a + (b - a) * u


def progress(t, start, end):
    """0..1 as t goes from start to end (clamped)."""
    return clamp((t - start) / (end - start)) if end != start else float(t >= end)


def linear(u):
    return clamp(u)


def ease_in(u):
    u = clamp(u)
    return u ** 3


def ease_out(u):
    u = clamp(u)
    return 1 - (1 - u) ** 3


def ease_in_out(u):
    u = clamp(u)
    return 4 * u ** 3 if u < 0.5 else 1 - (-2 * u + 2) ** 3 / 2


def ease_out_back(u, s=1.70158):
    u = clamp(u) - 1
    return 1 + (s + 1) * u ** 3 + s * u ** 2


def ease_out_elastic(u):
    u = clamp(u)
    if u in (0.0, 1.0):
        return u
    return 2 ** (-10 * u) * math.sin((u * 10 - 0.75) * (2 * math.pi) / 3) + 1


def ease_out_bounce(u):
    u = clamp(u)
    n, d = 7.5625, 2.75
    if u < 1 / d:
        return n * u * u
    if u < 2 / d:
        u -= 1.5 / d
        return n * u * u + 0.75
    if u < 2.5 / d:
        u -= 2.25 / d
        return n * u * u + 0.9375
    u -= 2.625 / d
    return n * u * u + 0.984375


def keys(t, frames, easing=ease_in_out):
    """Keyframes: keys(t, [(0, 0), (1, 100), (2, 50)]) -> value at t, eased between keys.
    Values can be numbers or tuples (positions, colours)."""
    if t <= frames[0][0]:
        return frames[0][1]
    for (t0, v0), (t1, v1) in zip(frames, frames[1:]):
        if t <= t1:
            u = easing(progress(t, t0, t1))
            if isinstance(v0, (tuple, list)):
                return tuple(lerp(a, b, u) for a, b in zip(v0, v1))
            return lerp(v0, v1, u)
    return frames[-1][1]


def wiggle(t, freq=2.0, amp=1.0, seed=0):
    """Smooth pseudo-random motion in -amp..amp."""
    return amp * (math.sin(t * freq * 2.1 + seed) * 0.6 + math.sin(t * freq * 3.7 + seed * 1.7) * 0.4)


# ---------------------------------------------------------------- colour


def hexrgb(h, a=255):
    h = h.strip().lstrip("#")
    if len(h) in (3, 4):  # short forms: #fff, #fffa
        h = "".join(ch * 2 for ch in h)
    if len(h) == 8:
        return tuple(int(h[i:i + 2], 16) for i in (0, 2, 4, 6))
    return tuple(int(h[i:i + 2], 16) for i in (0, 2, 4)) + (a,)


def color(c, alpha=None):
    """'#ff8800', (r,g,b) or (r,g,b,a) -> (r,g,b,a); alpha 0..1 multiplies."""
    if isinstance(c, str):
        c = hexrgb(c)
    c = tuple(int(v) for v in c)
    if len(c) == 3:
        c = c + (255,)
    if alpha is not None:
        c = c[:3] + (int(c[3] * clamp(alpha)),)
    return c


def mix(c1, c2, u):
    a, b = color(c1), color(c2)
    return tuple(int(lerp(x, y, clamp(u))) for x, y in zip(a, b))


# ---------------------------------------------------------------- fonts

FONT_FILES = {
    "sans": ["segoeui.ttf", "arial.ttf", "Arial.ttf", "DejaVuSans.ttf"],
    "sans-bold": ["segoeuib.ttf", "arialbd.ttf", "Arial Bold.ttf", "DejaVuSans-Bold.ttf"],
    "black": ["seguibl.ttf", "ariblk.ttf", "arialbd.ttf", "Arial Black.ttf"],
    "condensed": ["bahnschrift.ttf", "ARIALNB.TTF", "arialbd.ttf", "Arial Narrow Bold.ttf"],
    "serif": ["georgia.ttf", "times.ttf", "Georgia.ttf", "DejaVuSerif.ttf"],
    "serif-bold": ["georgiab.ttf", "timesbd.ttf", "Georgia Bold.ttf", "DejaVuSerif-Bold.ttf"],
    "mono": ["consola.ttf", "cour.ttf", "Courier New.ttf", "DejaVuSansMono.ttf"],
    "impact": ["impact.ttf", "ariblk.ttf", "Impact.ttf"],
}
FONT_DIRS = [Path("C:/Windows/Fonts"), Path("/usr/share/fonts/truetype/dejavu"), Path("/Library/Fonts"),
             Path("/System/Library/Fonts/Supplemental"), Path("/System/Library/Fonts")]


@lru_cache(maxsize=256)
def font(name="sans-bold", size=64):
    """A font by style name (sans, sans-bold, black, condensed, serif, serif-bold, mono, impact)
    or a .ttf path."""
    candidates = [name] if name.lower().endswith((".ttf", ".otf")) else FONT_FILES.get(name, [name])
    for f in candidates:
        for d in [Path(".")] + FONT_DIRS:
            p = Path(f) if Path(f).is_absolute() else d / f
            if p.exists():
                return ImageFont.truetype(str(p), int(size))
    return ImageFont.load_default(int(size))


# ---------------------------------------------------------------- canvas


class Canvas:
    """One frame. Coordinates are output pixels (0,0 top-left); drawing is supersampled ×ss for
    smooth edges. Colours: '#rrggbb', '#rrggbbaa', (r,g,b) or (r,g,b,a). Every draw call takes an
    optional `alpha` (0..1)."""

    def __init__(self, width, height, background=None, ss=2):
        self.w, self.h, self.ss = width, height, ss
        bg = color(background) if background is not None else (0, 0, 0, 0)
        self.img = Image.new("RGBA", (width * ss, height * ss), bg)
        self._layer = None
        self.d = ImageDraw.Draw(self.img)

    # -- internal: draw on a temporary layer and composite, so alpha blends correctly
    def _draw(self, fn, blur=0):
        layer = Image.new("RGBA", self.img.size, (0, 0, 0, 0))
        fn(ImageDraw.Draw(layer))
        if blur:
            layer = layer.filter(ImageFilter.GaussianBlur(blur * self.ss))
        self.img.alpha_composite(layer)

    def _s(self, v):
        return v * self.ss

    def _p(self, pts):
        return [(x * self.ss, y * self.ss) for x, y in pts]

    # -- shapes
    def rect(self, x, y, w, h, fill=None, outline=None, width=0, radius=0, alpha=None, blur=0):
        box = [self._s(x), self._s(y), self._s(x + w), self._s(y + h)]
        f = color(fill, alpha) if fill is not None else None
        o = color(outline, alpha) if outline is not None else None
        if radius:
            self._draw(lambda d: d.rounded_rectangle(box, radius=self._s(radius), fill=f, outline=o, width=int(self._s(width))), blur)
        else:
            self._draw(lambda d: d.rectangle(box, fill=f, outline=o, width=int(self._s(width))), blur)

    def ellipse(self, cx, cy, rx, ry, fill=None, outline=None, width=0, alpha=None, blur=0):
        box = [self._s(cx - abs(rx)), self._s(cy - abs(ry)), self._s(cx + abs(rx)), self._s(cy + abs(ry))]
        f = color(fill, alpha) if fill is not None else None
        o = color(outline, alpha) if outline is not None else None
        self._draw(lambda d: d.ellipse(box, fill=f, outline=o, width=int(self._s(width))), blur)

    def circle(self, cx, cy, r, fill=None, outline=None, width=0, alpha=None, blur=0):
        self.ellipse(cx, cy, r, r, fill, outline, width, alpha, blur)

    def polygon(self, pts, fill=None, outline=None, width=0, alpha=None, blur=0):
        f = color(fill, alpha) if fill is not None else None
        o = color(outline, alpha) if outline is not None else None
        self._draw(lambda d: d.polygon(self._p(pts), fill=f, outline=o, width=int(self._s(width))), blur)

    def line(self, pts, fill="#ffffff", width=2, alpha=None, blur=0, round_caps=True):
        c = color(fill, alpha)

        def fn(d):
            d.line(self._p(pts), fill=c, width=max(1, int(self._s(width))), joint="curve")
            if round_caps:
                r = self._s(width) / 2
                for x, y in (pts[0], pts[-1]):
                    d.ellipse([x * self.ss - r, y * self.ss - r, x * self.ss + r, y * self.ss + r], fill=c)
        self._draw(fn, blur)

    def arc(self, cx, cy, r, start_deg, end_deg, fill="#ffffff", width=4, alpha=None):
        box = [self._s(cx - r), self._s(cy - r), self._s(cx + r), self._s(cy + r)]
        self._draw(lambda d: d.arc(box, start_deg, end_deg, fill=color(fill, alpha), width=int(self._s(width))))

    def star(self, cx, cy, r_outer, r_inner=None, points=5, rotation=0, **kw):
        r_inner = r_inner if r_inner is not None else r_outer * 0.45
        pts = []
        for i in range(points * 2):
            r = r_outer if i % 2 == 0 else r_inner
            a = math.radians(rotation - 90) + math.pi * i / points
            pts.append((cx + r * math.cos(a), cy + r * math.sin(a)))
        self.polygon(pts, **kw)

    def gradient(self, top, bottom, x=0, y=0, w=None, h=None, horizontal=False, alpha=None):
        """A linear gradient filling a rectangle (the whole frame by default)."""
        w, h = w or self.w, h or self.h
        W, H = int(self._s(w)), int(self._s(h))
        a, b = np.array(color(top, alpha), float), np.array(color(bottom, alpha), float)
        u = np.linspace(0, 1, W if horizontal else H)
        ramp = a[None, :] * (1 - u[:, None]) + b[None, :] * u[:, None]
        arr = np.repeat(ramp[None, :, :], H, 0) if horizontal else np.repeat(ramp[:, None, :], W, 1)
        layer = Image.fromarray(arr.astype(np.uint8))
        full = Image.new("RGBA", self.img.size, (0, 0, 0, 0))
        full.paste(layer, (int(self._s(x)), int(self._s(y))))
        self.img.alpha_composite(full)

    def glow(self, cx, cy, r, fill="#ffffff", alpha=0.6):
        """A soft radial light."""
        self.circle(cx, cy, r * 0.5, fill, alpha=alpha, blur=r * 0.4)

    # -- text
    def text(self, x, y, s, size=64, font_name="sans-bold", fill="#ffffff", anchor="mm", alpha=None,
             stroke=0, stroke_fill="#000000", shadow=None, tracking=0, blur=0):
        """Draw text with its anchor point at (x, y). anchor: two letters, horizontal l/m/r and
        vertical t/m/b/s (baseline), e.g. 'mm' centre, 'lt' top-left. shadow: (dx, dy, blur, colour)."""
        f = font(font_name, self._s(size))
        if shadow:
            dx, dy, sb, sc = shadow
            self.text(x + dx, y + dy, s, size, font_name, sc, anchor, alpha, stroke, sc, None, tracking, sb)
        c = color(fill, alpha)
        sf = color(stroke_fill, alpha)
        if not tracking:
            self._draw(lambda d: d.text((self._s(x), self._s(y)), s, font=f, fill=c, anchor=anchor,
                                        stroke_width=int(self._s(stroke)), stroke_fill=sf), blur)
            return
        # letter spacing: lay the characters out one by one
        widths = [f.getlength(ch) + self._s(tracking) for ch in s]
        total = sum(widths) - self._s(tracking)
        start = {"l": 0, "m": total / 2, "r": total}[anchor[0]]
        cx = self._s(x) - start

        def fn(d):
            nonlocal cx
            for ch, w in zip(s, widths):
                d.text((cx, self._s(y)), ch, font=f, fill=c, anchor="l" + anchor[1], stroke_width=int(self._s(stroke)), stroke_fill=sf)
                cx += w
        self._draw(fn, blur)

    def text_size(self, s, size=64, font_name="sans-bold"):
        f = font(font_name, size)
        l, t, r, b = f.getbbox(s)
        return r - l, b - t

    def text_reveal(self, x, y, s, u, size=64, mode="chars", **kw):
        """Typewriter (mode='chars') or word-by-word (mode='words') reveal; u is 0..1 progress."""
        if mode == "words":
            words = s.split(" ")
            s = " ".join(words[: int(round(clamp(u) * len(words)))])
        else:
            s = s[: int(round(clamp(u) * len(s)))]
        if s:
            self.text(x, y, s, size, **kw)

    # -- images and other canvases
    def image(self, src, x, y, w=None, h=None, alpha=None, anchor="lt", rotation=0):
        """Place an image file path, PIL image or Canvas."""
        im = src.img if isinstance(src, Canvas) else (Image.open(src).convert("RGBA") if isinstance(src, (str, Path)) else src.convert("RGBA"))
        if w or h:
            iw, ih = im.size
            w = w or iw * (h / ih) / (self.ss if isinstance(src, Canvas) else 1)
            h = h or ih * (w / iw) / (self.ss if isinstance(src, Canvas) else 1)
            im = im.resize((int(self._s(w)), int(self._s(h))), Image.LANCZOS)
        if rotation:
            im = im.rotate(-rotation, expand=True, resample=Image.BICUBIC)
        if alpha is not None:
            a = im.getchannel("A").point(lambda v: int(v * clamp(alpha)))
            im.putalpha(a)
        px = self._s(x) - {"l": 0, "m": im.width / 2, "r": im.width}[anchor[0]]
        py = self._s(y) - {"t": 0, "m": im.height / 2, "b": im.height}[anchor[1]]
        self.img.alpha_composite(im, (int(px), int(py)))

    def layer(self):
        """A blank transparent canvas the same size, to draw a group and then place it with
        `c.image(group, 0, 0, alpha=…, rotation=…)` or transform it."""
        return Canvas(self.w, self.h, None, self.ss)

    # -- whole-frame effects
    def fill(self, c, alpha=None):
        self.rect(0, 0, self.w, self.h, fill=c, alpha=alpha)

    def vignette(self, strength=0.5):
        self.ellipse(self.w / 2, self.h / 2, self.w * 0.75, self.h * 0.75, fill=None, outline="#000000", width=self.w * 0.35, alpha=strength, blur=self.w * 0.08)

    def blur(self, radius):
        self.img = self.img.filter(ImageFilter.GaussianBlur(radius * self.ss))

    def frame(self):
        """The finished frame at output size (RGBA)."""
        return self.img.resize((self.w, self.h), Image.LANCZOS)


# ---------------------------------------------------------------- particles


def particles(c, t, n=60, seed=0, origin=(0, 0), spread=(0, 0), velocity=(0, -100), jitter=(60, 60),
              gravity=0.0, life=2.0, rate=None, size=(4, 1), fill="#ffffff", fade=True, start=0.0):
    """A stateless particle system: each particle i is born at start + i/rate and lives `life`
    seconds. Returns nothing; draws on c."""
    rng = np.random.default_rng(seed)
    rate = rate or n / life
    for i in range(n):
        born = start + i / rate
        age = t - born
        if age < 0 or age > life:
            rng.random(6)
            continue
        ox = origin[0] + rng.uniform(-spread[0], spread[0])
        oy = origin[1] + rng.uniform(-spread[1], spread[1])
        vx = velocity[0] + rng.uniform(-jitter[0], jitter[0])
        vy = velocity[1] + rng.uniform(-jitter[1], jitter[1])
        rng.random(2)
        u = age / life
        x = ox + vx * age
        y = oy + vy * age + 0.5 * gravity * age * age
        r = lerp(size[0], size[1], u)
        c.circle(x, y, max(0.5, r), fill, alpha=(1 - u) if fade else 1)
