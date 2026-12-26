//! The renderer: rays from a perspective camera are stepped along by the scene's distance ("sphere tracing") until
//! they reach a surface, which is then lit: soft shadows, ambient occlusion, a sky and floor, glossy reflections for
//! metal and polish, emission, and a filmic tone curve. Several threads share the rows; anti-aliasing takes several
//! rays per pixel.

use crate::math::{clamp01, smoothstep, v3, V3};
use crate::scene::{Backdrop, Camera, Floor, LightKind, Material, Scene};
use crate::shape::Node;

/// How hard to work: draft for previews, final for output.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Quality {
    /// One ray a pixel: quick looks.
    Draft,
    /// Two rays a pixel: video.
    Standard,
    /// Four rays a pixel: stills.
    Final,
}

impl Quality {
    pub fn named(s: &str) -> Quality {
        match s {
            "draft" => Quality::Draft,
            "final" => Quality::Final,
            _ => Quality::Standard,
        }
    }
    /// Sample positions inside a pixel.
    fn samples(self) -> &'static [(f64, f64)] {
        match self {
            Quality::Draft => &[(0.5, 0.5)],
            Quality::Standard => &[(0.25, 0.3), (0.75, 0.7)],
            Quality::Final => &[(0.375, 0.125), (0.875, 0.375), (0.125, 0.625), (0.625, 0.875)],
        }
    }
}

/// The scene at one moment, flattened for fast evaluation.
struct Frame<'a> {
    /// Each object's own material (for its parts that name none), shape, bounding sphere, and which object it is.
    objects: Vec<(usize, Node, V3, f64, usize)>,
    #[allow(dead_code)]
    materials: &'a [Material],
    floor: Option<(f64, &'a Floor)>,
}

const FLOOR: usize = usize::MAX - 1;

impl Frame<'_> {
    /// Distance and material at `p`. Objects far from `p` are judged by their bounding sphere only.
    fn map(&self, p: V3) -> (f64, usize) {
        let (d, m, _) = self.map_ex(p, usize::MAX);
        (d, m)
    }
    /// Distance, material and object at `p`, leaving out object `skip`.
    fn map_ex(&self, p: V3, skip: usize) -> (f64, usize, usize) {
        let mut best = (f64::MAX, usize::MAX, usize::MAX);
        if let Some((z, _)) = self.floor {
            best = (p.z - z, FLOOR, usize::MAX);
        }
        for (own, n, c, r, ob) in &self.objects {
            if *ob == skip {
                continue;
            }
            let bound = (p - *c).len() - r;
            if bound > best.0 {
                continue;
            }
            let h = n.eval(p);
            if h.d < best.0 {
                best = (h.d, if h.mat == usize::MAX { *own } else { h.mat }, *ob);
            }
        }
        best
    }
    fn march_ex(&self, o: V3, d: V3, max_t: f64, steps: usize, skip: usize) -> Option<(f64, usize, usize)> {
        let mut t = 1e-4;
        for _ in 0..steps {
            let (h, m, ob) = self.map_ex(o + d * t, skip);
            let eps = 2e-4 * t.max(1.0);
            if h < eps {
                return Some((t, m, ob));
            }
            t += h * 0.95;
            if t > max_t {
                break;
            }
        }
        None
    }
    fn normal(&self, p: V3, eps: f64) -> V3 {
        let k = [v3(1.0, -1.0, -1.0), v3(-1.0, -1.0, 1.0), v3(-1.0, 1.0, -1.0), v3(1.0, 1.0, 1.0)];
        let mut n = V3::ZERO;
        for d in k {
            n = n + d * self.map(p + d * eps).0;
        }
        n.norm()
    }
    fn march(&self, o: V3, d: V3, max_t: f64, steps: usize) -> Option<(f64, usize)> {
        let mut t = 1e-4;
        for _ in 0..steps {
            let (h, m) = self.map(o + d * t);
            let eps = 2e-4 * t.max(1.0);
            if h < eps {
                return Some((t, m));
            }
            t += h * 0.95;
            if t > max_t {
                break;
            }
        }
        None
    }
    /// How much light reaches `p` from direction `l` (0 shadowed, 1 lit), with soft edges.
    fn shadow(&self, p: V3, l: V3, max_t: f64, steps: usize) -> f64 {
        let mut res: f64 = 1.0;
        let mut t = 0.01;
        for _ in 0..steps {
            let (h, _) = self.map(p + l * t);
            if h < 1e-4 {
                return 0.0;
            }
            res = res.min(10.0 * h / t);
            t += h.clamp(0.005, 0.25);
            if t > max_t {
                break;
            }
        }
        smoothstep(0.0, 1.0, res)
    }
    fn occlusion(&self, p: V3, n: V3, scale: f64) -> f64 {
        let mut occ = 0.0;
        let mut w = 1.0;
        for i in 1..=5 {
            let h = scale * 0.03 * i as f64;
            let d = self.map(p + n * h).0;
            occ += (h - d).max(0.0) * w;
            w *= 0.6;
        }
        clamp01(1.0 - occ * 12.0 / scale.max(0.2))
    }
}

fn sky(b: &Backdrop, d: V3) -> V3 {
    match b {
        Backdrop::Gradient(top, bottom) => bottom.lerp(*top, smoothstep(-0.2, 0.6, d.z)),
        Backdrop::Transparent => v3(0.75, 0.78, 0.82).lerp(v3(0.95, 0.96, 0.98), smoothstep(-0.2, 0.6, d.z)),
    }
}

/// What a reflection sees in the direction `d` when it meets nothing: mostly a photo studio's light (a large soft
/// diffuser overhead, brighter upwards, and a softbox glow towards each light, wider on rough surfaces), with some of
/// the scene's own backdrop. Metal reflects only its surroundings, so this is what makes it read as metal on any
/// backdrop, dark ones included.
fn environment(s: &Scene, d: V3, gloss: f64) -> V3 {
    let dome = V3::splat(0.2 + 1.1 * smoothstep(-0.25, 0.9, d.z));
    let mut c = sky(&s.backdrop, d) * 0.3 + dome * 0.7;
    let sharp = 3.0 + 40.0 * gloss * gloss;
    for l in &s.lights {
        if let LightKind::Sun(ld) = l.kind {
            c = c + l.colour * (l.intensity * 0.6 * d.dot(ld).max(0.0).powf(sharp));
        }
    }
    c
}

/// A filmic tone curve (from scene light to display), then the sRGB curve.
fn display(c: V3) -> [f64; 3] {
    let f = |x: f64| {
        let x = x * 0.9;
        let y = (x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14);
        let y = clamp01(y);
        if y <= 0.0031308 {
            y * 12.92
        } else {
            1.055 * y.powf(1.0 / 2.4) - 0.055
        }
    };
    [f(c.x), f(c.y), f(c.z)]
}

pub struct Renderer<'a> {
    scene: &'a Scene,
}

impl<'a> Renderer<'a> {
    pub fn new(scene: &'a Scene) -> Renderer<'a> {
        Renderer { scene }
    }

    /// Where a ray from `eye` along `dir` first meets the scene at time `t` (the floor included), and the name of
    /// what it met. For picking and for checks.
    pub fn first_hit(&self, eye: V3, dir: V3, t: f64) -> Option<(V3, String)> {
        let s = self.scene;
        let objects: Vec<(usize, Node, V3, f64)> = s.at(t).into_iter().map(|(i, n, c, r)| (i, n.optimize(), c, r)).collect();
        let names: Vec<(usize, usize)> = objects.iter().enumerate().map(|(k, o)| (k, o.0)).collect();
        let floor = match &s.floor {
            Floor::None => None,
            f => Some((s.floor_height(), f)),
        };
        // Tag each object with its index (as its "material") to know which one was hit.
        let tagged: Vec<(usize, Node, V3, f64, usize)> = objects.into_iter().enumerate().map(|(k, (_, n, c, r))| (k, Node::Paint(Box::new(n), k), c, r, k)).collect();
        let frame = Frame { objects: tagged, materials: &s.materials, floor };
        let (hit_t, m) = frame.march(eye, dir.norm(), 1e4, 1000)?;
        let name = if m == FLOOR { "floor".to_string() } else { names.iter().find(|x| x.0 == m).map(|x| s.objects[x.1].name.clone()).unwrap_or_default() };
        Some((eye + dir.norm() * hit_t, name))
    }

    /// Render the scene at time `t` to RGBA pixels (straight alpha; opaque unless the backdrop is transparent).
    pub fn render(&self, w: u32, h: u32, t: f64, q: Quality) -> Vec<u8> {
        let s = self.scene;
        let objects: Vec<(usize, Node, V3, f64, usize)> = s.at(t).into_iter().map(|(i, n, c, r)| (s.objects[i].material, n.optimize(), c, r, i)).collect();
        let floor = match &s.floor {
            Floor::None => None,
            f => Some((s.floor_height(), f)),
        };
        let frame = Frame { objects, materials: &s.materials, floor };
        let cam = s.camera_at(t);
        let (bc, br) = s.bounds(t);
        let reach = (cam.eye - bc).len() + br * 4.0 + 50.0;
        let (w, h) = (w.max(1), h.max(1));
        let mut out = vec![0u8; (w * h * 4) as usize];
        let rows: Vec<(usize, &mut [u8])> = out.chunks_mut((w * 4) as usize).enumerate().collect();
        let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).max(1);
        let next = std::sync::atomic::AtomicUsize::new(0);
        let rows = std::sync::Mutex::new(rows.into_iter().map(Some).collect::<Vec<_>>());
        std::thread::scope(|sc| {
            for _ in 0..threads {
                sc.spawn(|| loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    let row = {
                        let mut g = rows.lock().unwrap_or_else(|p| p.into_inner());
                        match g.get_mut(i) {
                            Some(r) => r.take(),
                            None => break,
                        }
                    };
                    let Some((y, px)) = row else { break };
                    for x in 0..w as usize {
                        let c = self.pixel(&frame, &cam, x, y, w, h, q, reach);
                        px[x * 4..x * 4 + 4].copy_from_slice(&c);
                    }
                });
            }
        });
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn pixel(&self, f: &Frame, cam: &Camera, x: usize, y: usize, w: u32, h: u32, q: Quality, reach: f64) -> [u8; 4] {
        let (mut col, mut alpha) = (V3::ZERO, 0.0);
        let fwd = (cam.target - cam.eye).norm();
        let right = fwd.cross(cam.up.norm()).norm();
        let right = if right.len() < 0.5 { fwd.cross(v3(0.0, 1.0, 0.0)).norm() } else { right };
        let up = right.cross(fwd);
        let tan = (cam.fov.to_radians() / 2.0).tan();
        let aspect = w as f64 / h as f64;
        let samples = q.samples();
        for (sx, sy) in samples {
            let u = ((x as f64 + sx) / w as f64 * 2.0 - 1.0) * tan * aspect;
            let v = (1.0 - (y as f64 + sy) / h as f64 * 2.0) * tan;
            let (origin, dir) = match cam.ortho {
                // Orthographic: parallel rays from a plane through the eye.
                Some(hgt) => (cam.eye + right * (u / tan * hgt / 2.0) + up * (v / tan * hgt / 2.0), fwd),
                None if cam.fisheye > 0.0 => {
                    // Fish-eye: the angle from the middle grows with the distance on the picture (equidistant), mixed
                    // with the normal lens by `fisheye`; the picture's short side keeps the field of view.
                    let r = (u * u + v * v).sqrt();
                    if r < 1e-9 {
                        (cam.eye, fwd)
                    } else {
                        let flat = r.atan();
                        let fish = r / tan * (cam.fov.to_radians() / 2.0);
                        let a = (flat + (fish - flat) * cam.fisheye).min(std::f64::consts::PI * 0.98);
                        (cam.eye, (fwd * a.cos() + (right * u + up * v) * (a.sin() / r)).norm())
                    }
                }
                None => (cam.eye, (fwd + right * u + up * v).norm()),
            };
            let (c, a) = self.shade(f, origin, dir, q, reach, 0);
            col = col + c * a;
            alpha += a;
        }
        let k = samples.len() as f64;
        let alpha = alpha / k;
        // Colour is premultiplied while summing; unpremultiply for straight alpha.
        let col = if alpha > 1e-6 { col / (k * alpha) } else { V3::ZERO };
        let d = display(col);
        [(d[0] * 255.0).round() as u8, (d[1] * 255.0).round() as u8, (d[2] * 255.0).round() as u8, (clamp01(alpha) * 255.0).round() as u8]
    }

    /// Colour and coverage of one ray.
    fn shade(&self, f: &Frame, eye: V3, dir: V3, q: Quality, reach: f64, depth: u32) -> (V3, f64) {
        self.shade_ex(f, eye, dir, q, reach, depth, usize::MAX)
    }

    #[allow(clippy::too_many_arguments)]
    fn shade_ex(&self, f: &Frame, eye: V3, dir: V3, q: Quality, reach: f64, depth: u32, skip: usize) -> (V3, f64) {
        let s = self.scene;
        let steps = if q == Quality::Draft { 220 } else { 400 };
        let transparent = s.backdrop == Backdrop::Transparent;
        let Some((t, mat, ob)) = f.march_ex(eye, dir, reach, steps, skip) else {
            return if transparent { (V3::ZERO, 0.0) } else { (sky(&s.backdrop, dir), 1.0) };
        };
        let p = eye + dir * t;
        let n = f.normal(p, 1e-4 * t.max(1.0));
        let shadow_steps = if q == Quality::Draft { 48 } else { 96 };
        let scene_scale = s.bounds(0.0).1.max(0.1);
        if mat == FLOOR {
            let Some((_, floor)) = f.floor else { return (V3::ZERO, 0.0) };
            let mut lit = 0.0;
            let mut total = 0.0;
            for l in &s.lights {
                if let LightKind::Sun(d) = l.kind {
                    let sh = if l.shadows { f.shadow(p + n * 1e-3, d, scene_scale * 6.0, shadow_steps) } else { 1.0 };
                    lit += l.intensity * sh * d.z.max(0.0);
                    total += l.intensity * d.z.max(0.0);
                }
            }
            let ao = f.occlusion(p, n, scene_scale);
            let shade = if total > 0.0 { lit / total } else { 1.0 } * (0.35 + 0.65 * ao);
            // The floor fades into the backdrop far from the scene, like a studio cyclorama.
            let fade = smoothstep(scene_scale * 2.5, scene_scale * 7.0, v3(p.x, p.y, 0.0).len());
            return match floor {
                Floor::Shadow => {
                    let dark = (1.0 - shade) * (1.0 - fade);
                    if transparent {
                        (V3::ZERO, clamp01(dark * 0.75))
                    } else {
                        (sky(&s.backdrop, dir) * (1.0 - dark * 0.7), 1.0)
                    }
                }
                Floor::Solid(c, _) => {
                    let base = c.mul(s.ambient * 0.9 + V3::splat(1.3 * shade));
                    let bg = if transparent { base } else { sky(&s.backdrop, dir) };
                    (base.lerp(bg, fade), if transparent { 1.0 - fade } else { 1.0 })
                }
                Floor::None => (V3::ZERO, 0.0),
            };
        }
        let m = &s.materials[mat.min(s.materials.len() - 1)];
        let v = -dir;
        // Baked vertex colours (gradients, toon ramps, occlusion) take the place of the material's colour.
        let base = match s.objects.get(ob).and_then(|o| o.opts.vcolor.as_ref()) {
            Some(vc) => vc.colour(m.colour, p, n, f.occlusion(p, n, scene_scale)),
            None => m.colour,
        };
        let f0 = V3::splat(0.04).lerp(base, m.metallic);
        let diffuse_colour = base * (1.0 - m.metallic);
        let shininess = (2.0 / (m.roughness.powi(4) + 1e-4) - 2.0).clamp(2.0, 20000.0);
        let mut col = V3::ZERO;
        for l in &s.lights {
            let (ld, atten, max_t) = match l.kind {
                LightKind::Sun(d) => (d, 1.0, scene_scale * 6.0),
                LightKind::Point(pos) => {
                    let to = pos - p;
                    let dist = to.len();
                    (to / dist, 1.0 / (dist * dist).max(0.01), dist)
                }
            };
            let ndl = n.dot(ld);
            if ndl <= 0.0 {
                continue;
            }
            let sh = if l.shadows { f.shadow(p + n * 2e-3, ld, max_t, shadow_steps) } else { 1.0 };
            let hv = (ld + v).norm();
            let fres = f0 + (V3::splat(1.0) - f0) * (1.0 - hv.dot(v).max(0.0)).powi(5);
            let spec = fres * ((shininess + 8.0) / 25.0 * n.dot(hv).max(0.0).powf(shininess));
            let light = l.colour * (l.intensity * atten * sh * ndl);
            col = col + (diffuse_colour * 0.8 + spec).mul(light);
        }
        let ao = f.occlusion(p, n, scene_scale);
        // Sky light from above and a little bounce from below.
        let ambient = s.ambient * (0.6 + 0.4 * n.z.max(-1.0));
        col = col + diffuse_colour.mul(ambient) * ao;
        // Glossy and metal surfaces reflect the scene (one bounce) or the sky.
        let rdir = (dir - n * 2.0 * dir.dot(n)).norm();
        let fres = f0 + (V3::splat(1.0) - f0) * (1.0 - n.dot(v).max(0.0)).powi(5);
        let gloss = (1.0 - m.roughness).powi(2);
        if gloss > 0.05 || m.metallic > 0.3 {
            let env = match f.march(p + n * 2e-3, rdir, reach, steps / 2) {
                Some((rt, rm)) => {
                    let rp = p + rdir * rt;
                    if rm == FLOOR {
                        match f.floor {
                            Some((_, Floor::Solid(c, _))) => *c * 0.9,
                            _ => sky(&s.backdrop, rdir) * 0.7,
                        }
                    } else {
                        let rmat = &s.materials[rm.min(s.materials.len() - 1)];
                        let rn = f.normal(rp, 1e-3);
                        rmat.colour * (0.35 + 0.65 * rn.dot(v3(0.0, 0.0, 1.0)).max(0.0)) + rmat.emissive
                    }
                }
                None => environment(s, rdir, gloss),
            };
            let blur = 0.35 + 0.65 * gloss;
            col = col + env.mul(fres) * (blur * ao.max(0.4) * (0.6 + 0.4 * m.metallic));
        }
        let col = col + m.emissive;
        // See-through and glass: what lies behind, tinted, under the surface's own light.
        let clear = (1.0 - m.alpha).max(m.transmission * (1.0 - m.metallic));
        if clear > 0.01 && depth < 3 {
            let (behind, ba) = self.shade_ex(f, p + dir * 1e-3, dir, q, reach, depth + 1, ob);
            let tint = if m.transmission > 0.0 { V3::splat(1.0).lerp(base, 0.6) } else { V3::splat(1.0) };
            let surface = if m.transmission > 0.0 { col * 0.35 } else { col };
            let a = 1.0 - clear * (1.0 - ba);
            return (surface * (1.0 - clear) + behind.mul(tint) * clear + if m.transmission > 0.0 { col * 0.25 * clear } else { V3::ZERO }, a.max(1.0 - clear));
        }
        (col, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_maps_black_and_white() {
        assert_eq!(display(V3::ZERO), [0.0, 0.0, 0.0]);
        assert!(display(V3::splat(10.0))[0] > 0.98);
    }
}
