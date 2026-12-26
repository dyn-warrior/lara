# Lara motion scenes: code-made animation and motion graphics

A scene is Python code that defines `draw(c, t)`. It is called once per frame with a fresh
canvas `c` and the time `t` in seconds (0 to DURATION). Everything is stateless: compute each
frame from `t` (use `progress`, easings and `keys` for timing). `from motion import *` is
available; `math`, `random` and `numpy as np` can be imported.

Optional module constants: `DURATION` (s, default 5), `WIDTH`/`HEIGHT` (default 1920×1080),
`FPS` (30), `TRANSPARENT` (False; True = alpha channel for overlays such as lower thirds, titles
over footage, stickers), `BACKGROUND` ("#000000" when not transparent). Optional
`setup(width, height)` runs once before the first frame (precompute things there).

```python
from motion import *
DURATION = 4
TRANSPARENT = True

def draw(c, t):
    u = ease_out_back(progress(t, 0.2, 0.8))           # slide in
    out = ease_in(progress(t, 3.3, 3.8))                # slide out
    x = lerp(-700, 120, u) - 900 * out
    c.rect(x, 820, 620, 110, fill="#111827", radius=14, alpha=0.9)
    c.rect(x, 820, 10, 110, fill="#f59e0b")
    c.text(x + 40, 860, "ALEX RIVERA", 52, "sans-bold", "#ffffff", anchor="lm")
    c.text_reveal(x + 40, 905, "Director of Photography", progress(t, 0.6, 1.4), 30, font_name="sans", fill="#d1d5db", anchor="lm")
```

## Timing
- `progress(t, start, end)` → 0..1 (clamped). `lerp(a, b, u)`, `clamp(v, a=0, b=1)`
- Easings (0..1 → 0..1): `linear, ease_in, ease_out, ease_in_out, ease_out_back, ease_out_elastic, ease_out_bounce`
- `keys(t, [(0, v0), (1.5, v1), (3, v2)], easing=ease_in_out)` → keyframed value; values may be numbers or tuples (x, y) / colours
- `wiggle(t, freq=2, amp=10, seed=0)` → smooth organic motion

## Colour
`"#rrggbb"`, `"#rrggbbaa"`, `(r,g,b)`, `(r,g,b,a)`. `mix(c1, c2, u)` blends. Every draw call takes `alpha=` (0..1).

## Canvas `c` (coordinates in output pixels, origin top-left; `c.w`, `c.h` = size)
- `c.fill(color)`, `c.gradient(top, bottom, x=0, y=0, w=None, h=None, horizontal=False)`
- `c.rect(x, y, w, h, fill, outline=None, width=0, radius=0, alpha=None, blur=0)`
- `c.circle(cx, cy, r, fill, outline=None, width=0, alpha=None, blur=0)`, `c.ellipse(cx, cy, rx, ry, …)`
- `c.polygon([(x, y), …], fill, …)`, `c.star(cx, cy, r_outer, r_inner=None, points=5, rotation=0, fill=…)`
- `c.line([(x, y), …], fill, width=2, alpha=None, blur=0)` (polyline, round caps), `c.arc(cx, cy, r, start_deg, end_deg, fill, width)`
- `c.glow(cx, cy, r, fill, alpha=0.6)` soft light; any shape with `blur=` becomes soft
- `c.text(x, y, s, size, font_name="sans-bold", fill="#fff", anchor="mm", alpha=None, stroke=0, stroke_fill="#000", shadow=(dx, dy, blur, color), tracking=0)`
  - anchor: horizontal `l/m/r` + vertical `t/m/b/s` (s = baseline). Fonts: `sans, sans-bold, black, condensed, serif, serif-bold, mono, impact` or a .ttf path
- `c.text_reveal(x, y, s, u, size, mode="chars"|"words", **text_kwargs)` typewriter reveal
- `c.text_size(s, size, font_name)` → (w, h)
- `c.image(path | PIL image | Canvas, x, y, w=None, h=None, alpha=None, anchor="lt", rotation=0)`
- `g = c.layer()` → blank canvas; draw a group on it, then `c.image(g, 0, 0, alpha=…, rotation=…)`; `c.vignette(0.5)`, `c.blur(r)`

## Particles
`particles(c, t, n=60, seed=0, origin=(x, y), spread=(sx, sy), velocity=(vx, vy), jitter=(jx, jy), gravity=0, life=2, rate=None, size=(start_r, end_r), fill="#fff", fade=True, start=0)`
Stateless emitter (sparks, snow, confetti, smoke, bubbles). Vary `seed` for independent systems.

## Tips
- Animate everything from `t`. Stagger elements: `progress(t, 0.2 + i * 0.08, 0.7 + i * 0.08)`.
- Motion feels good with ease_out for entrances, ease_in for exits, ease_out_back for "pop".
- Transparent clips go on an upper video track over footage; opaque clips are full-frame shots.
- Keep frames cheap: blur and glow are the slowest calls; avoid hundreds of them per frame.
