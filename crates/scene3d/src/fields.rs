//! The larger shape kinds, each a distance field of its own: deformations (bend, twist, taper, along a curve, a
//! lattice cage), lofts between outlines, sweeps of an outline along a path, screw threads, thick sheets through a
//! grid of points, and sampled fields (imported meshes). Each answers a distance that is never more than the true
//! one, so sphere tracing and meshing stay safe.

use crate::math::{v3, V3};
use crate::shape::{polygon_distance, Node};

// ---------------------------------------------------------------------------------------------
// Axes

/// Local coordinates with the chosen axis last: (a, b, u).
pub fn to_local(p: V3, axis: u8) -> V3 {
    match axis {
        0 => v3(p.y, p.z, p.x),
        1 => v3(p.z, p.x, p.y),
        _ => p,
    }
}

pub fn from_local(q: V3, axis: u8) -> V3 {
    match axis {
        0 => v3(q.z, q.x, q.y),
        1 => v3(q.y, q.z, q.x),
        _ => q,
    }
}

// ---------------------------------------------------------------------------------------------
// Deformations

#[derive(Debug)]
pub enum WarpKind {
    /// Bent towards +a about a circle so the part's length along the axis turns through `angle` radians.
    Bend { angle: f64, lo: f64, len: f64 },
    /// Turned about the axis by `rate` radians per unit of length, from `lo`.
    Twist { rate: f64, lo: f64 },
    /// The cross-section scaled from 1 at `lo` to `1 - factor` at `lo + len`.
    Taper { factor: f64, lo: f64, len: f64 },
    /// The axis laid along a path (points, cumulative lengths, normal and binormal frames), from `lo`.
    Curve { path: Vec<V3>, cum: Vec<f64>, n: Vec<V3>, b: Vec<V3>, lo: f64 },
    /// A cage: the part's box (lo, size) moved to eight corners (bit order x, y, z).
    Lattice { corners: [V3; 8], lo: V3, size: V3 },
}

pub struct Warp {
    pub kind: WarpKind,
    pub axis: u8,
    /// How much the warp can stretch distances (the result is divided by it).
    pub lip: f64,
}

/// Frames along a path that turn as little as possible (parallel transport): normals and binormals per point.
pub fn transport_frames(path: &[V3]) -> (Vec<V3>, Vec<V3>, Vec<V3>) {
    let n = path.len();
    let tan: Vec<V3> = (0..n)
        .map(|i| {
            let a = path[i.saturating_sub(1)];
            let b = path[(i + 1).min(n - 1)];
            (b - a).norm()
        })
        .collect();
    let first = tan[0];
    let helper = if first.z.abs() < 0.9 { v3(0.0, 0.0, 1.0) } else { v3(1.0, 0.0, 0.0) };
    let mut nor = vec![first.cross(helper).cross(first).norm()];
    for i in 1..n {
        // Turn the previous normal by the rotation that takes the previous tangent to this one.
        let prev = nor[i - 1];
        let (t0, t1) = (tan[i - 1], tan[i]);
        let axis = t0.cross(t1);
        let s = axis.len();
        let next = if s < 1e-12 {
            prev
        } else {
            let k = axis / s;
            let c = t0.dot(t1).clamp(-1.0, 1.0);
            prev * c + k.cross(prev) * s + k * (k.dot(prev) * (1.0 - c))
        };
        // Keep it square to the tangent.
        nor.push((next - t1 * next.dot(t1)).norm());
    }
    let bin: Vec<V3> = (0..n).map(|i| tan[i].cross(nor[i]).norm()).collect();
    (tan, nor, bin)
}

/// The nearest point on a polyline: (segment, t in it (unclamped at the two ends), point).
fn nearest_on_path(path: &[V3], p: V3) -> (usize, f64, V3) {
    let mut best = (0usize, 0.0f64, path[0], f64::MAX);
    let last = path.len() - 2;
    for i in 0..=last {
        let (a, b) = (path[i], path[i + 1]);
        let ab = b - a;
        let mut t = (p - a).dot(ab) / ab.dot(ab).max(1e-18);
        let lo = if i == 0 { f64::MIN } else { 0.0 };
        let hi = if i == last { f64::MAX } else { 1.0 };
        t = t.clamp(lo, hi);
        let q = a + ab * t;
        let d = (p - q).dot(p - q);
        if d < best.3 {
            best = (i, t, q, d);
        }
    }
    (best.0, best.1, best.2)
}

fn trilinear(c: &[V3; 8], t: V3) -> V3 {
    let lx = |a: V3, b: V3| a.lerp(b, t.x);
    let y0 = lx(c[0], c[1]).lerp(lx(c[2], c[3]), t.y);
    let y1 = lx(c[4], c[5]).lerp(lx(c[6], c[7]), t.y);
    y0.lerp(y1, t.z)
}

/// The derivative of the trilinear map at `t`: columns d/dtx, d/dty, d/dtz.
fn trilinear_jacobian(c: &[V3; 8], t: V3) -> [V3; 3] {
    let dx = {
        let y0 = (c[1] - c[0]).lerp(c[3] - c[2], t.y);
        let y1 = (c[5] - c[4]).lerp(c[7] - c[6], t.y);
        y0.lerp(y1, t.z)
    };
    let dy = {
        let a = c[0].lerp(c[1], t.x);
        let b = c[2].lerp(c[3], t.x);
        let e = c[4].lerp(c[5], t.x);
        let f = c[6].lerp(c[7], t.x);
        (b - a).lerp(f - e, t.z)
    };
    let dz = {
        let a = c[0].lerp(c[1], t.x).lerp(c[2].lerp(c[3], t.x), t.y);
        let b = c[4].lerp(c[5], t.x).lerp(c[6].lerp(c[7], t.x), t.y);
        b - a
    };
    [dx, dy, dz]
}

fn solve3(m: [V3; 3], r: V3) -> Option<V3> {
    // Columns m[0], m[1], m[2]; Cramer's rule.
    let det = m[0].dot(m[1].cross(m[2]));
    if det.abs() < 1e-14 {
        return None;
    }
    Some(v3(r.dot(m[1].cross(m[2])) / det, m[0].dot(r.cross(m[2])) / det, m[0].dot(m[1].cross(r)) / det))
}

/// The largest stretch of the inverse of a 3x3 map (columns), roughly (the largest column norm of the inverse).
fn inverse_stretch(m: [V3; 3]) -> f64 {
    let e = [v3(1.0, 0.0, 0.0), v3(0.0, 1.0, 0.0), v3(0.0, 0.0, 1.0)];
    let mut worst: f64 = 0.0;
    for r in e {
        if let Some(x) = solve3(m, r) {
            worst = worst.max(x.len());
        } else {
            return 1e3;
        }
    }
    worst * 3f64.sqrt()
}

impl Warp {
    /// Bend, twist or taper a part whose extent along `axis` is lo..hi, reaching `reach` from the axis.
    pub fn new(kind: WarpKind, axis: u8, reach: f64) -> Warp {
        let lip = match &kind {
            WarpKind::Bend { angle, len, .. } => {
                let r = len / angle.abs().max(1e-9);
                if reach >= r * 0.95 {
                    20.0
                } else {
                    (r / (r - reach)).max(1.0)
                }
            }
            WarpKind::Twist { rate, .. } => (1.0 + (rate * reach).powi(2)).sqrt(),
            WarpKind::Taper { factor, len, .. } => {
                let s_min = (1.0 - factor.max(0.0)).max(0.05).min(1.0 - factor.min(0.0));
                (1.0 + (factor * reach / len.max(1e-9)).powi(2)).sqrt() / s_min.min(1.0)
            }
            WarpKind::Curve { path, .. } => {
                // The sharpest turn of the path limits how far from it distances stay true.
                let mut k: f64 = 0.0;
                for w in path.windows(3) {
                    let (a, b) = ((w[1] - w[0]), (w[2] - w[1]));
                    let ang = a.norm().dot(b.norm()).clamp(-1.0, 1.0).acos();
                    let seg = (a.len() + b.len()) / 2.0;
                    k = k.max(ang / seg.max(1e-9));
                }
                let lip: f64 = if k * reach >= 0.9 { 10.0 } else { 1.0 / (1.0 - k * reach) };
                lip.max(1.0) * 1.25
            }
            WarpKind::Lattice { corners, lo: _, size } => {
                let mut worst: f64 = 1.0;
                for t in [v3(0.0, 0.0, 0.0), v3(1.0, 0.0, 0.0), v3(0.0, 1.0, 0.0), v3(1.0, 1.0, 0.0), v3(0.0, 0.0, 1.0), v3(1.0, 0.0, 1.0), v3(0.0, 1.0, 1.0), v3(1.0, 1.0, 1.0), V3::splat(0.5)] {
                    let j = trilinear_jacobian(corners, t);
                    // From world to the part's own space: size * J^-1.
                    let scaled = [j[0] / size.x.max(1e-9), j[1] / size.y.max(1e-9), j[2] / size.z.max(1e-9)];
                    worst = worst.max(inverse_stretch(scaled));
                }
                worst.min(20.0)
            }
        };
        Warp { kind, axis, lip }
    }

    /// The point in the part's own (unwarped) space that lands on `p`.
    pub fn unwarp(&self, p: V3) -> V3 {
        match &self.kind {
            WarpKind::Lattice { corners, lo, size } => {
                // Newton's method from the box guess.
                let (mut clo, mut chi) = (corners[0], corners[0]);
                for c in corners {
                    clo = clo.min(*c);
                    chi = chi.max(*c);
                }
                let span = (chi - clo).max(V3::splat(1e-9));
                let mut t = v3((p.x - clo.x) / span.x, (p.y - clo.y) / span.y, (p.z - clo.z) / span.z);
                for _ in 0..8 {
                    let f = trilinear(corners, t) - p;
                    if f.len() < 1e-9 {
                        break;
                    }
                    match solve3(trilinear_jacobian(corners, t), f) {
                        Some(dt) => t = t - dt,
                        None => break,
                    }
                }
                *lo + size.mul(t)
            }
            kind => {
                let q = to_local(p, self.axis);
                let r = match kind {
                    WarpKind::Bend { angle, lo, len } => {
                        let (sign, th) = if *angle < 0.0 { (-1.0, -angle) } else { (1.0, *angle) };
                        let a = q.x * sign;
                        let uu = q.z - lo;
                        let r = len / th.max(1e-9);
                        // From the centre of the bend.
                        let (vx, vy) = (a - r, uu);
                        let phi = vy.atan2(-vx);
                        let (a0, u0) = if uu <= 0.0 && phi <= 0.0 {
                            (a, uu)
                        } else if phi > th || (phi < 0.0 && uu > 0.0) {
                            // Past the end: straight on along the end's tangent.
                            let (e, nr) = ((th.sin(), th.cos()), (-th.cos(), th.sin()));
                            let s = vx * e.0 + vy * e.1;
                            let rho = vx * nr.0 + vy * nr.1;
                            (r - rho, len + s)
                        } else {
                            let rho = vx.hypot(vy);
                            (r - rho, phi * r)
                        };
                        v3(a0 * sign, q.y, u0 + lo)
                    }
                    WarpKind::Twist { rate, lo } => {
                        let ang = -rate * (q.z - lo);
                        let (s, c) = ang.sin_cos();
                        v3(q.x * c - q.y * s, q.x * s + q.y * c, q.z)
                    }
                    WarpKind::Taper { factor, lo, len } => {
                        let t = ((q.z - lo) / len.max(1e-9)).clamp(0.0, 1.0);
                        let s = (1.0 - factor * t).max(0.02);
                        v3(q.x / s, q.y / s, q.z)
                    }
                    WarpKind::Curve { path, cum, n, b, lo } => {
                        let (i, t, c) = nearest_on_path(path, p);
                        let seg = cum[i + 1] - cum[i];
                        let s = cum[i] + t * seg;
                        let tt = t.clamp(0.0, 1.0);
                        let nn = n[i].lerp(n[i + 1], tt).norm();
                        let bb = b[i].lerp(b[i + 1], tt).norm();
                        let d = p - c;
                        // Written straight into the part's own axis frame.
                        return from_local(v3(d.dot(nn), d.dot(bb), lo + s), self.axis);
                    }
                    WarpKind::Lattice { .. } => unreachable!(),
                };
                from_local(r, self.axis)
            }
        }
    }

    /// A scale on the child's distance at `p` (tapers shrink distances where they narrow the part).
    pub fn scale_at(&self, p: V3) -> f64 {
        match &self.kind {
            WarpKind::Taper { factor, lo, len } => {
                let q = to_local(p, self.axis);
                let t = ((q.z - lo) / len.max(1e-9)).clamp(0.0, 1.0);
                (1.0 - factor * t).max(0.02)
            }
            _ => 1.0,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Loft

/// Solid between outlines at heights: each outline is resampled to the same number of points, and the outline at
/// any height between two is blended (straight or smooth).
pub struct Loft {
    pub z: Vec<f64>,
    pub rings: Vec<Vec<[f64; 2]>>,
    pub smooth: bool,
    pub lip: f64,
}

/// Resample a closed outline to `n` points spaced evenly along it, counter-clockwise, starting nearest the +X axis.
pub fn resample(poly: &[[f64; 2]], n: usize) -> Vec<[f64; 2]> {
    let mut pts = poly.to_vec();
    let area: f64 = (0..pts.len()).map(|i| {
        let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
        a[0] * b[1] - b[0] * a[1]
    }).sum();
    if area < 0.0 {
        pts.reverse();
    }
    // Start at the point with the smallest angle from +X (about the outline's centre).
    let cx = pts.iter().map(|p| p[0]).sum::<f64>() / pts.len() as f64;
    let cy = pts.iter().map(|p| p[1]).sum::<f64>() / pts.len() as f64;
    let start = (0..pts.len()).min_by(|&i, &j| {
        let ai = (pts[i][1] - cy).atan2(pts[i][0] - cx).abs();
        let aj = (pts[j][1] - cy).atan2(pts[j][0] - cx).abs();
        ai.total_cmp(&aj)
    }).unwrap_or(0);
    pts.rotate_left(start);
    let m = pts.len();
    let lens: Vec<f64> = (0..m).map(|i| {
        let (a, b) = (pts[i], pts[(i + 1) % m]);
        (b[0] - a[0]).hypot(b[1] - a[1])
    }).collect();
    let total: f64 = lens.iter().sum();
    let mut out = Vec::with_capacity(n);
    let (mut seg, mut acc) = (0usize, 0.0);
    for k in 0..n {
        let target = total * k as f64 / n as f64;
        while seg < m - 1 && acc + lens[seg] < target {
            acc += lens[seg];
            seg += 1;
        }
        let t = ((target - acc) / lens[seg].max(1e-18)).clamp(0.0, 1.0);
        let (a, b) = (pts[seg], pts[(seg + 1) % m]);
        out.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
    }
    out
}

impl Loft {
    pub fn new(sections: Vec<(f64, Vec<[f64; 2]>)>, smooth: bool, segs: usize) -> Loft {
        let mut sections = sections;
        sections.sort_by(|a, b| a.0.total_cmp(&b.0));
        let n = segs.max(sections.iter().map(|s| s.1.len()).max().unwrap_or(8) * 2).clamp(8, 256);
        let rings: Vec<Vec<[f64; 2]>> = sections.iter().map(|s| resample(&s.1, n)).collect();
        let z: Vec<f64> = sections.iter().map(|s| s.0).collect();
        // The steepest slope of any point between two outlines bounds how wrong the level distance can be.
        let mut slope: f64 = 0.0;
        for i in 0..rings.len() - 1 {
            let dz = (z[i + 1] - z[i]).max(1e-9);
            for k in 0..n {
                let (a, b) = (rings[i][k], rings[i + 1][k]);
                slope = slope.max((b[0] - a[0]).hypot(b[1] - a[1]) / dz);
            }
        }
        let lip = (1.0 + slope * slope).sqrt() * if smooth { 1.15 } else { 1.0 };
        Loft { z, rings, smooth, lip }
    }

    fn ring_point(&self, i: usize, t: f64, k: usize) -> [f64; 2] {
        let r = &self.rings;
        let (a, b) = (r[i][k], r[i + 1][k]);
        if !self.smooth || r.len() < 3 {
            return [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
        }
        // Catmull-Rom through the neighbouring outlines.
        let p0 = r[i.saturating_sub(1)][k];
        let p3 = r[(i + 2).min(r.len() - 1)][k];
        let cr = |p0: f64, p1: f64, p2: f64, p3: f64| {
            let t2 = t * t;
            let t3 = t2 * t;
            0.5 * ((2.0 * p1) + (-p0 + p2) * t + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2 + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3)
        };
        [cr(p0[0], a[0], b[0], p3[0]), cr(p0[1], a[1], b[1], p3[1])]
    }

    pub fn eval(&self, p: V3) -> f64 {
        let (z0, z1) = (self.z[0], *self.z.last().unwrap_or(&self.z[0]));
        let zc = p.z.clamp(z0, z1);
        let mut i = 0;
        while i + 2 < self.z.len() && zc > self.z[i + 1] {
            i += 1;
        }
        let t = ((zc - self.z[i]) / (self.z[i + 1] - self.z[i]).max(1e-12)).clamp(0.0, 1.0);
        let n = self.rings[0].len();
        // Distance to the outline at this height (even-odd inside test).
        let mut d = f64::MAX;
        let mut inside = false;
        let mut prev = self.ring_point(i, t, n - 1);
        for k in 0..n {
            let a = self.ring_point(i, t, k);
            let (ex, ey) = (prev[0] - a[0], prev[1] - a[1]);
            let (wx, wy) = (p.x - a[0], p.y - a[1]);
            let s = ((wx * ex + wy * ey) / (ex * ex + ey * ey).max(1e-18)).clamp(0.0, 1.0);
            let (dx, dy) = (wx - ex * s, wy - ey * s);
            d = d.min(dx * dx + dy * dy);
            if (a[1] > p.y) != (prev[1] > p.y) && p.x < (prev[0] - a[0]) * (p.y - a[1]) / (prev[1] - a[1]) + a[0] {
                inside = !inside;
            }
            prev = a;
        }
        let d2 = if inside { -d.sqrt() } else { d.sqrt() };
        let dz = (z0 - p.z).max(p.z - z1);
        let out = d2.max(dz).min(0.0) + (d2.max(0.0).powi(2) + dz.max(0.0).powi(2)).sqrt();
        out / self.lip
    }

    pub fn bounds(&self) -> (V3, f64) {
        let r = self.rings.iter().flatten().map(|q| q[0].hypot(q[1])).fold(0.0, f64::max);
        let (z0, z1) = (self.z[0], *self.z.last().unwrap_or(&0.0));
        (v3(0.0, 0.0, (z0 + z1) / 2.0), r.hypot((z1 - z0) / 2.0) * if self.smooth { 1.2 } else { 1.0 })
    }
}

// ---------------------------------------------------------------------------------------------
// Sweep

/// An outline carried along a 3D path, square to it, growing to `scale_end` and turning by `twist` radians on the
/// way. A closed sweep joins its ends (a ring).
pub struct Sweep {
    pub profile: Vec<[f64; 2]>,
    pub path: Vec<V3>,
    pub cum: Vec<f64>,
    pub nor: Vec<V3>,
    pub bin: Vec<V3>,
    pub scale_end: f64,
    pub twist: f64,
    pub closed: bool,
    pub lip: f64,
}

impl Sweep {
    pub fn new(profile: Vec<[f64; 2]>, mut path: Vec<V3>, scale_end: f64, twist: f64, closed: bool) -> Sweep {
        if closed && path.first() != path.last() {
            path.push(path[0]);
        }
        let mut cum = vec![0.0];
        for w in path.windows(2) {
            let l = cum.last().copied().unwrap_or(0.0) + (w[1] - w[0]).len();
            cum.push(l);
        }
        let (_, nor, bin) = transport_frames(&path);
        let reach = profile.iter().map(|q| q[0].hypot(q[1])).fold(0.0, f64::max) * scale_end.max(1.0);
        let warp = Warp::new(WarpKind::Curve { path: path.clone(), cum: cum.clone(), n: nor.clone(), b: bin.clone(), lo: 0.0 }, 2, reach);
        let total = cum.last().copied().unwrap_or(1.0).max(1e-9);
        let lip = warp.lip * (1.0 + (twist * reach / total).powi(2)).sqrt() * (1.0 + ((scale_end - 1.0).abs() * reach / total)).max(1.0);
        Sweep { profile, path, cum, nor, bin, scale_end, twist, closed, lip }
    }

    pub fn eval(&self, p: V3) -> f64 {
        let (i, t, c) = nearest_on_path(&self.path, p);
        let seg = self.cum[i + 1] - self.cum[i];
        let total = *self.cum.last().unwrap_or(&1.0);
        let s_raw = self.cum[i] + t * seg;
        let s = s_raw.clamp(0.0, total);
        let tt = t.clamp(0.0, 1.0);
        let nn = self.nor[i].lerp(self.nor[i + 1], tt).norm();
        let bb = self.bin[i].lerp(self.bin[i + 1], tt).norm();
        let d = p - c;
        let f = s / total.max(1e-9);
        let scale = 1.0 + (self.scale_end - 1.0) * f;
        let ang = -self.twist * f;
        let (sn, cs) = ang.sin_cos();
        let (a, b) = (d.dot(nn), d.dot(bb));
        let (a, b) = (a * cs - b * sn, a * sn + b * cs);
        let d2 = polygon_distance(&self.profile, a / scale, b / scale) * scale;
        let out = if self.closed {
            d2
        } else {
            let ax = (-s_raw).max(s_raw - total);
            d2.max(ax).min(0.0) + (d2.max(0.0).powi(2) + ax.max(0.0).powi(2)).sqrt()
        };
        out / self.lip
    }

    pub fn bounds(&self) -> (V3, f64) {
        let (mut lo, mut hi) = (self.path[0], self.path[0]);
        for p in &self.path {
            lo = lo.min(*p);
            hi = hi.max(*p);
        }
        let reach = self.profile.iter().map(|q| q[0].hypot(q[1])).fold(0.0, f64::max) * self.scale_end.max(1.0);
        ((lo + hi) / 2.0, (hi - lo).len() / 2.0 + reach)
    }
}

// ---------------------------------------------------------------------------------------------
// Thread

/// A screw thread: a core of radius `r0` with a ridge out to `r1`, `pitch` apart, `turns` times round, centred on
/// the origin along Z.
pub fn thread_distance(p: V3, r0: f64, r1: f64, pitch: f64, turns: f64) -> f64 {
    let h = pitch * turns;
    let rho = (p.x * p.x + p.y * p.y).sqrt();
    let ang = p.y.atan2(p.x);
    let z = p.z + h / 2.0;
    // The height within one turn of the helix through this angle.
    let w = z - pitch * ang / std::f64::consts::TAU;
    let wf = w - pitch * (w / pitch).round();
    // A V ridge with a small flat crest, its flanks at about 60 degrees.
    let half = pitch * 0.45;
    let depth = r1 - r0;
    let r = r0 + depth * (1.0 - (wf.abs() / half).min(1.0)).min(0.92) / 0.92;
    let slope = depth / half;
    let helix = (1.0 + (pitch / (std::f64::consts::TAU * r0.max(1e-9))).powi(2)).sqrt();
    let d = (rho - r) / (1.0 + slope * slope).sqrt() / helix;
    let caps = (-z).max(z - h);
    d.max(caps)
}

// ---------------------------------------------------------------------------------------------
// Sheet

/// A thick surface through a grid of points (rows of columns), `t` thick. Closed sheets join the last column to the
/// first (a tube or a hull).
pub struct Sheet {
    pub tris: Vec<[V3; 3]>,
    pub half: f64,
}

/// Distance from `p` to a triangle.
pub fn triangle_distance(p: V3, a: V3, b: V3, c: V3) -> f64 {
    let (ba, pa, cb, pb, ac, pc) = (b - a, p - a, c - b, p - b, a - c, p - c);
    let nor = ba.cross(ac);
    let sign = |x: f64| if x >= 0.0 { 1.0 } else { -1.0 };
    let outside = sign(ba.cross(nor).dot(pa)) + sign(cb.cross(nor).dot(pb)) + sign(ac.cross(nor).dot(pc)) < 2.0;
    let d2 = if outside {
        let seg = |e: V3, w: V3| (e * (e.dot(w) / e.dot(e).max(1e-30)).clamp(0.0, 1.0) - w).dot(e * (e.dot(w) / e.dot(e).max(1e-30)).clamp(0.0, 1.0) - w);
        seg(ba, pa).min(seg(cb, pb)).min(seg(ac, pc))
    } else {
        let x = nor.dot(pa);
        x * x / nor.dot(nor).max(1e-30)
    };
    d2.sqrt()
}

impl Sheet {
    pub fn new(grid: &[Vec<V3>], t: f64, closed: bool) -> Sheet {
        let mut tris = vec![];
        for r in 0..grid.len().saturating_sub(1) {
            let cols = grid[r].len().min(grid[r + 1].len());
            let last = if closed { cols } else { cols.saturating_sub(1) };
            for c in 0..last {
                let c1 = (c + 1) % cols;
                let (a, b, cc, d) = (grid[r][c], grid[r][c1], grid[r + 1][c1], grid[r + 1][c]);
                tris.push([a, b, cc]);
                tris.push([a, cc, d]);
            }
        }
        Sheet { tris, half: t / 2.0 }
    }
    pub fn eval(&self, p: V3) -> f64 {
        self.tris.iter().map(|t| triangle_distance(p, t[0], t[1], t[2])).fold(f64::MAX, f64::min) - self.half
    }
    pub fn bounds(&self) -> (V3, f64) {
        let (mut lo, mut hi) = (V3::splat(f64::MAX), V3::splat(f64::MIN));
        for t in &self.tris {
            for p in t {
                lo = lo.min(*p);
                hi = hi.max(*p);
            }
        }
        ((lo + hi) / 2.0, (hi - lo).len() / 2.0 + self.half)
    }
}

// ---------------------------------------------------------------------------------------------
// Sampled fields

/// Distances sampled on a grid (imported meshes, remeshed parts), read back by trilinear blending.
pub struct Grid {
    pub lo: V3,
    pub cell: f64,
    pub n: [usize; 3],
    pub d: Vec<f32>,
}

impl Grid {
    pub fn eval(&self, p: V3) -> f64 {
        let f = (p - self.lo) / self.cell;
        let max = [self.n[0] as f64 - 1.001, self.n[1] as f64 - 1.001, self.n[2] as f64 - 1.001];
        let c = v3(f.x.clamp(0.0, max[0]), f.y.clamp(0.0, max[1]), f.z.clamp(0.0, max[2]));
        let (i, j, k) = (c.x.floor() as usize, c.y.floor() as usize, c.z.floor() as usize);
        let (tx, ty, tz) = (c.x - i as f64, c.y - j as f64, c.z - k as f64);
        let at = |i: usize, j: usize, k: usize| self.d[(k * self.n[1] + j) * self.n[0] + i] as f64;
        let lx = |j: usize, k: usize| at(i, j, k) * (1.0 - tx) + at(i + 1, j, k) * tx;
        let v = (lx(j, k) * (1.0 - ty) + lx(j + 1, k) * ty) * (1.0 - tz) + (lx(j, k + 1) * (1.0 - ty) + lx(j + 1, k + 1) * ty) * tz;
        v + (f - c).len() * self.cell
    }
    pub fn bounds(&self) -> (V3, f64) {
        let size = v3(self.n[0] as f64 - 1.0, self.n[1] as f64 - 1.0, self.n[2] as f64 - 1.0) * self.cell;
        (self.lo + size / 2.0, size.len() / 2.0)
    }

    /// Sample a node's distances on a grid of about `res` cells along its longest side.
    pub fn sample(node: &Node, res: usize) -> Grid {
        let (lo, hi) = crate::lang::extent(node);
        let pad = (hi - lo).max_c() * 0.06 + 1e-4;
        let (lo, hi) = (lo - V3::splat(pad), hi + V3::splat(pad));
        let cell = (hi - lo).max_c() / res.max(8) as f64;
        let n = [((hi.x - lo.x) / cell).ceil() as usize + 1, ((hi.y - lo.y) / cell).ceil() as usize + 1, ((hi.z - lo.z) / cell).ceil() as usize + 1];
        let mut d = vec![0f32; n[0] * n[1] * n[2]];
        let threads = std::thread::available_parallelism().map(|x| x.get()).unwrap_or(4);
        let slab = n[0] * n[1];
        let per = n[2].div_ceil(threads).max(1);
        std::thread::scope(|sc| {
            for (g, chunk) in d.chunks_mut(slab * per).enumerate() {
                sc.spawn(move || {
                    for (idx, v) in chunk.iter_mut().enumerate() {
                        let k = g * per + idx / slab;
                        let j = (idx % slab) / n[0];
                        let i = idx % n[0];
                        *v = node.eval(lo + v3(i as f64, j as f64, k as f64) * cell).d as f32;
                    }
                });
            }
        });
        Grid { lo, cell, n, d }
    }
}

// ---------------------------------------------------------------------------------------------
// Curves

/// Points along a Bezier curve through control points (de Casteljau), `segs` pieces.
pub fn bezier(ctrl: &[V3], segs: usize) -> Vec<V3> {
    (0..=segs)
        .map(|i| {
            let t = i as f64 / segs as f64;
            let mut pts = ctrl.to_vec();
            while pts.len() > 1 {
                pts = pts.windows(2).map(|w| w[0].lerp(w[1], t)).collect();
            }
            pts[0]
        })
        .collect()
}

/// Points along a clamped NURBS curve of `degree` (Cox-de Boor), with optional weights, `segs` pieces.
pub fn nurbs(ctrl: &[V3], degree: usize, segs: usize, weights: Option<&[f64]>) -> Vec<V3> {
    let n = ctrl.len();
    let p = degree.min(n - 1).max(1);
    // Clamped, evenly spaced knots.
    let m = n + p + 1;
    let knots: Vec<f64> = (0..m)
        .map(|i| {
            if i <= p {
                0.0
            } else if i >= n {
                1.0
            } else {
                (i - p) as f64 / (n - p) as f64
            }
        })
        .collect();
    fn basis(i: usize, p: usize, t: f64, k: &[f64], n: usize) -> f64 {
        if p == 0 {
            let last = t >= 1.0 && k[i + 1] >= 1.0 && k[i] < 1.0 && i + 1 == n;
            return if (k[i] <= t && t < k[i + 1]) || last { 1.0 } else { 0.0 };
        }
        let a = if k[i + p] > k[i] { (t - k[i]) / (k[i + p] - k[i]) * basis(i, p - 1, t, k, n) } else { 0.0 };
        let b = if k[i + p + 1] > k[i + 1] { (k[i + p + 1] - t) / (k[i + p + 1] - k[i + 1]) * basis(i + 1, p - 1, t, k, n) } else { 0.0 };
        a + b
    }
    (0..=segs)
        .map(|s| {
            let t = s as f64 / segs as f64;
            let (mut num, mut den) = (V3::ZERO, 0.0);
            for i in 0..n {
                let w = weights.and_then(|w| w.get(i)).copied().unwrap_or(1.0);
                let b = basis(i, p, t, &knots, n) * w;
                num = num + ctrl[i] * b;
                den += b;
            }
            if den > 1e-12 {
                num / den
            } else {
                ctrl[if t < 0.5 { 0 } else { n - 1 }]
            }
        })
        .collect()
}

/// Shown by identity: copies that share it are the same shape (used to find repeated parts).
impl std::fmt::Debug for Warp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Warp@{:p}", self)
    }
}

/// Shown by identity: copies that share it are the same shape (used to find repeated parts).
impl std::fmt::Debug for Loft {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Loft@{:p}", self)
    }
}

/// Shown by identity: copies that share it are the same shape (used to find repeated parts).
impl std::fmt::Debug for Sweep {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Sweep@{:p}", self)
    }
}

/// Shown by identity: copies that share it are the same shape (used to find repeated parts).
impl std::fmt::Debug for Sheet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Sheet@{:p}", self)
    }
}

/// Shown by identity: copies that share it are the same shape (used to find repeated parts).
impl std::fmt::Debug for Grid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Grid@{:p}", self)
    }
}
