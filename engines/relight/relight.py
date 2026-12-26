"""Relight a clip of a person, on this computer, for free.

Lara's own relighting (no paid service): the person is cut out on every frame (MediaPipe's selfie segmenter),
a rounded body shape is built from the cut-out (distance from its edge) and the picture's own fine detail,
and new light is put on it: a key light from a direction and colour, a rim light on the far edge, and the
background dimmed and tinted. The cut-out is smoothed over time so it does not flicker.

    python relight.py IN.mp4 OUT.mp4 [--angle 135] [--color #ffb070] [--strength 60] [--rim 40]
                      [--rim-color #70a0ff] [--background 45] [--bg-color #101828] [--start S] [--end S]

Angle: where the light comes from, in degrees (0 right, 90 above, 180 left, 270 below).
Writes OUT.mp4 (H.264, the sound copied) and OUT-check.jpg (before | after) to look at.
"""

import argparse
import os
import subprocess
import sys
import urllib.request

import numpy as np

MODEL_URL = "https://storage.googleapis.com/mediapipe-models/image_segmenter/selfie_segmenter/float16/latest/selfie_segmenter.tflite"


def hexcol(s):
    s = s.lstrip("#")
    return np.array([int(s[i:i + 2], 16) / 255.0 for i in (0, 2, 4)], dtype=np.float32)


def ffmpeg_exe():
    try:
        import imageio_ffmpeg
        return imageio_ffmpeg.get_ffmpeg_exe()
    except Exception:
        return "ffmpeg"


def probe(path):
    import cv2
    cap = cv2.VideoCapture(path)
    w, h = int(cap.get(cv2.CAP_PROP_FRAME_WIDTH)), int(cap.get(cv2.CAP_PROP_FRAME_HEIGHT))
    fps = cap.get(cv2.CAP_PROP_FPS) or 30.0
    n = int(cap.get(cv2.CAP_PROP_FRAME_COUNT))
    cap.release()
    return w, h, fps, n


def model_path():
    d = os.path.join(os.environ.get("APPDATA", os.path.expanduser("~")), "Lara", "tools", "models")
    os.makedirs(d, exist_ok=True)
    p = os.path.join(d, "selfie_segmenter.tflite")
    if not os.path.isfile(p) or os.path.getsize(p) < 10000:
        urllib.request.urlretrieve(MODEL_URL, p)
    return p


def blur(a, r):
    import cv2
    if r < 1:
        return a
    k = int(r) * 2 + 1
    return cv2.GaussianBlur(a, (k, k), 0)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("src")
    ap.add_argument("out")
    ap.add_argument("--angle", type=float, default=135.0)
    ap.add_argument("--color", default="#ffb070")
    ap.add_argument("--strength", type=float, default=60.0)
    ap.add_argument("--rim", type=float, default=40.0)
    ap.add_argument("--rim-color", default="#70a0ff")
    ap.add_argument("--background", type=float, default=45.0)
    ap.add_argument("--bg-color", default="#101828")
    ap.add_argument("--start", type=float, default=None)
    ap.add_argument("--end", type=float, default=None)
    a = ap.parse_args()

    import cv2
    import mediapipe as mp
    from mediapipe.tasks import python as mpt
    from mediapipe.tasks.python import vision

    w, h, fps, _ = probe(a.src)
    if w == 0:
        sys.exit("RELIGHT STOPPED: the clip could not be read.")
    seg = vision.ImageSegmenter.create_from_options(vision.ImageSegmenterOptions(
        base_options=mpt.BaseOptions(model_asset_path=model_path()),
        running_mode=vision.RunningMode.VIDEO, output_confidence_masks=True))

    key_col, rim_col, bg_col = hexcol(a.color), hexcol(a.rim_color), hexcol(a.bg_color)
    k_str, r_str, bg_dim = a.strength / 100.0, a.rim / 100.0, a.background / 100.0
    ang = np.deg2rad(a.angle)
    light = np.array([np.cos(ang), -np.sin(ang), 0.55], dtype=np.float32)  # x right, y down, z towards the camera
    light /= np.linalg.norm(light)
    side = np.array([-light[0], -light[1]], dtype=np.float32)  # the rim lights the far edge
    scale = max(w, h) / 1920.0

    ff = ffmpeg_exe()
    pre = []
    if a.start is not None:
        pre += ["-ss", f"{a.start:.3f}"]
    dur = []
    if a.end is not None:
        dur = ["-t", f"{(a.end - (a.start or 0.0)):.3f}"]
    reader = subprocess.Popen([ff, "-v", "error", *pre, "-i", a.src, *dur, "-f", "rawvideo", "-pix_fmt", "rgb24", "-"], stdout=subprocess.PIPE)
    tmp = a.out + ".video.mp4"
    writer = subprocess.Popen([ff, "-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", f"{w}x{h}", "-r", f"{fps}", "-i", "-",
                               "-c:v", "libx264", "-preset", "medium", "-crf", "17", "-pix_fmt", "yuv420p", tmp], stdin=subprocess.PIPE)
    prev = None
    frame_bytes = w * h * 3
    i = 0
    check = None
    while True:
        buf = reader.stdout.read(frame_bytes)
        if len(buf) < frame_bytes:
            break
        rgb = np.frombuffer(buf, np.uint8).reshape(h, w, 3)
        res = seg.segment_for_video(mp.Image(image_format=mp.ImageFormat.SRGB, data=np.ascontiguousarray(rgb)), int(i * 1000 / fps))
        m = res.confidence_masks[0].numpy_view().astype(np.float32)
        if m.shape != (h, w):
            m = cv2.resize(m, (w, h), interpolation=cv2.INTER_LINEAR)
        if m.mean() > 0.5:  # some models give the background's confidence
            m = 1.0 - m
        m = np.clip((m - 0.35) / 0.3, 0.0, 1.0)
        m = blur(m, 2 * scale)
        prev = m if prev is None else prev * 0.55 + m * 0.45  # steady over time
        m = prev

        img = rgb.astype(np.float32) / 255.0
        lum = img @ np.array([0.2126, 0.7152, 0.0722], dtype=np.float32)
        # A rounded body from the cut-out (height grows away from its edge), plus the picture's fine detail.
        hard = (m > 0.5).astype(np.uint8)
        body = 0.12 * max(w, h)  # how far in from the edge the body is fully rounded
        dist = cv2.distanceTransform(hard, cv2.DIST_L2, cv2.DIST_MASK_PRECISE).astype(np.float32)
        height = np.sqrt(np.clip(dist / body, 0.0, 1.0)) + blur(lum, 0.004 * max(w, h)) * 0.08
        height = blur(height, 0.025 * max(w, h))
        gy, gx = np.gradient(height)
        g = 0.35 * body
        nx, ny, nz = -gx * g, -gy * g, np.ones_like(gx)
        n = np.sqrt(nx * nx + ny * ny + nz * nz)
        nx, ny, nz = nx / n, ny / n, nz / n
        ndl = np.clip(nx * light[0] + ny * light[1] + nz * light[2], 0.0, 1.0)
        # Rim: a soft band just inside the edge of the cut-out, on the side away from the light.
        edge = np.clip(m - blur(m, 0.02 * max(w, h)), 0.0, 1.0) * m * 2.0
        facing = np.clip(nx * side[0] + ny * side[1], 0.0, 1.0)
        rim = blur(np.clip(edge * facing * 1.5, 0.0, 1.0), 0.003 * max(w, h)) * r_str * 0.8

        shade = (1.0 - k_str * 0.55) + k_str * 1.1 * ndl  # darker away from the light, brighter towards it
        lit = img * shade[..., None] * (1.0 - k_str * 0.35 + k_str * 0.35 * key_col)[None, None, :] / max(1e-3, (1.0 - k_str * 0.35 + k_str * 0.35 * key_col).mean())
        lit = lit + rim[..., None] * rim_col[None, None, :] * (0.4 + 0.6 * lum[..., None])
        bg = img * (1.0 - bg_dim) + bg_col[None, None, :] * bg_dim * 0.6 + img * bg_col[None, None, :] * bg_dim * 0.4
        out = lit * m[..., None] + bg * (1.0 - m[..., None])
        out8 = (np.clip(out, 0.0, 1.0) * 255.0 + 0.5).astype(np.uint8)
        writer.stdin.write(out8.tobytes())
        if check is None and i >= int(fps):
            check = np.concatenate([rgb, out8], axis=1)
        i += 1
    reader.wait()
    writer.stdin.close()
    writer.wait()
    if i == 0:
        sys.exit("RELIGHT STOPPED: no frames were read.")
    # Restore the original audio.
    audio = [ff, "-v", "error", "-y", "-i", tmp, *pre, "-i", a.src, *dur, "-map", "0:v:0", "-map", "1:a:0?", "-c:v", "copy", "-c:a", "aac", "-b:a", "192k", "-shortest", a.out]
    subprocess.run(audio, check=True)
    os.remove(tmp)
    if check is not None:
        cv2.imwrite(os.path.splitext(a.out)[0] + "-check.jpg", cv2.cvtColor(check, cv2.COLOR_RGB2BGR))
    print(f"RELIT {i} frames -> {a.out}")


if __name__ == "__main__":
    main()
