//! Shapes as signed distance fields: each shape answers "how far is this point from my surface" (negative inside).
//! Booleans, smooth blends, rounding and hollowing are then simple operations on distances, and a shape can never
//! come out broken (no open edges, no flipped faces).
//!
//! A shape is written as JSON: one key naming the primitive or operation, plus optional modifiers on the same object:
//! `{"box": [1, 0.6, 0.4], "round": 0.03, "move": [0, 0, 0.2], "material": "red"}`.

use crate::math::{v3, M3, V3};
use serde_json::Value;
use std::sync::Arc;

/// A shape, ready to evaluate.
#[derive(Clone, Debug)]
pub enum Node {
    Sphere(f64),
    /// Half sizes, rounding radius.
    Box(V3, f64),
    /// Radius, half height, rounding (upright along Z).
    Cylinder(f64, f64, f64),
    /// Bottom radius, top radius, half height.
    Cone(f64, f64, f64),
    /// Ring radius, tube radius (lying in the XY plane).
    Torus(f64, f64),
    Capsule(V3, V3, f64),
    Ellipsoid(V3),
    /// A 2D outline (XY) pushed up and down Z by half the depth.
    Extrude(Arc<Vec<[f64; 2]>>, f64),
    /// A 2D outline in (radius, height) turned around Z.
    Revolve(Arc<Vec<[f64; 2]>>),
    /// Text from a font: a distance grid in the XZ plane (facing -Y, the default camera), pushed along Y.
    Text(Arc<TextField>, f64),
    Union(Vec<Node>, f64),
    Subtract(Box<Node>, Vec<Node>, f64),
    Intersect(Vec<Node>, f64),
    /// Moved, turned and scaled: inverse rotation, offset, uniform scale.
    Transform(Box<Node>, M3, V3, f64),
    /// Non-uniform scale (distances are made safe by the smallest factor).
    Stretch(Box<Node>, V3),
    Round(Box<Node>, f64),
    Shell(Box<Node>, f64),
    /// Mirrored across a plane through the origin: 0 = X, 1 = Y, 2 = Z (the shape and its mirror image).
    Mirror(Box<Node>, u8),
    /// A material for this part of the shape (index into the scene's materials).
    Paint(Box<Node>, usize),
    /// A part with the sphere that holds it, so unions and cuts can skip it when it is far away (see `optimize`).
    Bounded(Box<Node>, V3, f64),
    /// A shape turned around Z seen as n flat sides (vertices at k * 360 / n degrees).
    Facet(Box<Node>, u32),
    /// Bent, twisted, tapered, laid along a curve or caged.
    Warp(Box<Node>, Arc<crate::fields::Warp>),
    /// A wall of thickness t around the surface: offset -1 puts it inside, 0 centred, 1 outside.
    Solidify(Box<Node>, f64, f64),
    /// The child's cross-section across `axis` at `at`, pushed between `lo` and `hi` along that axis.
    Slab(Box<Node>, u8, f64, f64, f64),
    /// Everything on the side of a plane against its normal: n . p <= offset.
    Half(V3, f64),
    /// The child with the edge where it meets a plane rounded (or chamfered) by w: (child, normal, offset, w, chamfer).
    Rim(Box<Node>, V3, f64, f64, bool),
    /// A box with every edge chamfered: half sizes, chamfer.
    ChamferBox(V3, f64),
    Loft(Arc<crate::fields::Loft>),
    Sweep(Arc<crate::fields::Sweep>),
    /// Screw thread: minor radius, major radius, pitch, turns.
    Thread(f64, f64, f64, f64),
    Sheet(Arc<crate::fields::Sheet>),
    /// Distances sampled on a grid (imported meshes).
    Grid(Arc<crate::fields::Grid>),
    /// A material on the faces facing one way: (child, material, faces, band) where band is how near the surface
    /// a point must be to count.
    PaintFaces(Box<Node>, usize, Faces, f64),
    /// Two shapes joined with a round fillet of radius r where their surfaces meet at an angle (faces that lie in
    /// one plane are not rounded, unlike a smooth union).
    Fillet(Box<Node>, Box<Node>, f64),
}

/// Which faces, by the way they face.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Faces {
    Top,
    Bottom,
    Front,
    Back,
    Left,
    Right,
    Sides,
    All,
}

impl Faces {
    pub fn named(s: &str) -> Option<Faces> {
        Some(match s {
            "top" => Faces::Top,
            "bottom" => Faces::Bottom,
            "front" => Faces::Front,
            "back" => Faces::Back,
            "left" => Faces::Left,
            "right" => Faces::Right,
            "sides" => Faces::Sides,
            "all" => Faces::All,
            _ => return None,
        })
    }
    /// Does a surface with this normal belong?
    pub fn holds(self, n: V3) -> bool {
        const K: f64 = 0.7;
        match self {
            Faces::Top => n.z > K,
            Faces::Bottom => n.z < -K,
            Faces::Front => n.y < -K,
            Faces::Back => n.y > K,
            Faces::Left => n.x < -K,
            Faces::Right => n.x > K,
            Faces::Sides => n.z.abs() <= K,
            Faces::All => true,
        }
    }
}

/// The distance and which material is nearest.
#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub d: f64,
    pub mat: usize,
}

fn smin(a: f64, b: f64, k: f64) -> (f64, f64) {
    if k <= 0.0 {
        return if a < b { (a, 0.0) } else { (b, 1.0) };
    }
    let h = (0.5 + 0.5 * (b - a) / k).clamp(0.0, 1.0);
    (b + (a - b) * h - k * h * (1.0 - h), 1.0 - h)
}

fn smax(a: f64, b: f64, k: f64) -> f64 {
    -smin(-a, -b, k).0
}

/// Signed distance to a closed 2D outline (even-odd rule for inside).
pub fn polygon_distance(pts: &[[f64; 2]], x: f64, y: f64) -> f64 {
    let n = pts.len();
    if n < 3 {
        return f64::MAX;
    }
    let mut d = f64::MAX;
    let mut inside = false;
    let mut j = n - 1;
    for i in 0..n {
        let (a, b) = (pts[i], pts[j]);
        let (ex, ey) = (b[0] - a[0], b[1] - a[1]);
        let (wx, wy) = (x - a[0], y - a[1]);
        let t = ((wx * ex + wy * ey) / (ex * ex + ey * ey).max(1e-18)).clamp(0.0, 1.0);
        let (dx, dy) = (wx - ex * t, wy - ey * t);
        d = d.min(dx * dx + dy * dy);
        if (a[1] > y) != (b[1] > y) && x < (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]) + a[0] {
            inside = !inside;
        }
        j = i;
    }
    if inside {
        -d.sqrt()
    } else {
        d.sqrt()
    }
}

fn extrude(d2: f64, z: f64, half: f64) -> f64 {
    let (wx, wy) = (d2, z.abs() - half);
    wx.max(wy).min(0.0) + (wx.max(0.0).powi(2) + wy.max(0.0).powi(2)).sqrt()
}

impl Node {
    pub fn eval(&self, p: V3) -> Hit {
        let plain = |d: f64| Hit { d, mat: usize::MAX };
        match self {
            Node::Sphere(r) => plain(p.len() - r),
            Node::Box(b, r) => {
                let q = p.abs() - *b + V3::splat(*r);
                plain(q.max(V3::ZERO).len() + q.max_c().min(0.0) - r)
            }
            Node::Cylinder(r, h, round) => {
                let (dx, dz) = ((p.x * p.x + p.y * p.y).sqrt() - (r - round), p.z.abs() - (h - round));
                plain(dx.max(dz).min(0.0) + (dx.max(0.0).powi(2) + dz.max(0.0).powi(2)).sqrt() - round)
            }
            Node::Cone(r1, r2, h) => {
                // Distance to a capped cone (frustum) from its 2D section (radius, height).
                let q = [(p.x * p.x + p.y * p.y).sqrt(), p.z];
                let k1 = [*r2, *h];
                let k2 = [r2 - r1, 2.0 * h];
                let ca = [q[0] - q[0].min(if q[1] < 0.0 { *r1 } else { *r2 }), q[1].abs() - h];
                let dot2 = |a: [f64; 2]| a[0] * a[0] + a[1] * a[1];
                let t = (((k1[0] - q[0]) * k2[0] + (k1[1] - q[1]) * k2[1]) / dot2(k2)).clamp(0.0, 1.0);
                let cb = [q[0] - k1[0] + k2[0] * t, q[1] - k1[1] + k2[1] * t];
                let s = if cb[0] < 0.0 && ca[1] < 0.0 { -1.0 } else { 1.0 };
                plain(s * dot2(ca).min(dot2(cb)).sqrt())
            }
            Node::Torus(big, small) => plain(((p.x * p.x + p.y * p.y).sqrt() - big).hypot(p.z) - small),
            Node::Capsule(a, b, r) => {
                let (pa, ba) = (p - *a, *b - *a);
                let h = (pa.dot(ba) / ba.dot(ba).max(1e-18)).clamp(0.0, 1.0);
                plain((pa - ba * h).len() - r)
            }
            Node::Ellipsoid(r) => {
                let k0 = v3(p.x / r.x, p.y / r.y, p.z / r.z).len();
                let k1 = v3(p.x / (r.x * r.x), p.y / (r.y * r.y), p.z / (r.z * r.z)).len();
                plain(if k1 > 1e-12 { k0 * (k0 - 1.0) / k1 } else { -r.x.min(r.y).min(r.z) })
            }
            Node::Extrude(pts, half) => plain(extrude(polygon_distance(pts, p.x, p.y), p.z, *half)),
            Node::Revolve(pts) => plain(polygon_distance(pts, (p.x * p.x + p.y * p.y).sqrt(), p.z)),
            Node::Text(field, half) => plain(extrude(field.sample(p.x, p.z), p.y, *half)),
            Node::Union(parts, k) => {
                let mut best = Hit { d: f64::MAX, mat: usize::MAX };
                for n in parts {
                    if let Node::Bounded(_, c, r) = n {
                        if *k <= 0.0 && (p - *c).len() - r > best.d {
                            continue;
                        }
                    }
                    let h = n.eval(p);
                    if best.d == f64::MAX {
                        best = h;
                        continue;
                    }
                    let (d, w) = smin(best.d, h.d, *k);
                    best = Hit { d, mat: if w < 0.5 { best.mat } else { h.mat } };
                }
                best
            }
            Node::Subtract(base, cuts, k) => {
                let mut h = base.eval(p);
                for c in cuts {
                    // A cut far from here cannot change the distance (its own distance is at least that far).
                    if let Node::Bounded(_, cc, r) = c {
                        let lower = (p - *cc).len() - r;
                        if lower > 0.0 && -lower < h.d - k {
                            continue;
                        }
                    }
                    h.d = smax(h.d, -c.eval(p).d, *k);
                }
                h
            }
            Node::Intersect(parts, k) => {
                let mut best: Option<Hit> = None;
                for n in parts {
                    let h = n.eval(p);
                    best = Some(match best {
                        None => h,
                        Some(b) => Hit { d: smax(b.d, h.d, *k), mat: if h.d > b.d { h.mat } else { b.mat } },
                    });
                }
                best.unwrap_or(Hit { d: f64::MAX, mat: usize::MAX })
            }
            Node::Transform(n, inv, off, s) => {
                let q = inv.apply(p - *off) / *s;
                let mut h = n.eval(q);
                h.d *= s;
                h
            }
            Node::Stretch(n, s) => {
                let mut h = n.eval(v3(p.x / s.x, p.y / s.y, p.z / s.z));
                h.d *= s.x.min(s.y).min(s.z);
                h
            }
            Node::Round(n, r) => {
                let mut h = n.eval(p);
                h.d -= r;
                h
            }
            Node::Shell(n, t) => {
                let mut h = n.eval(p);
                h.d = h.d.abs() - t / 2.0;
                h
            }
            Node::Mirror(n, axis) => {
                let q = match axis {
                    0 => v3(p.x.abs(), p.y, p.z),
                    1 => v3(p.x, p.y.abs(), p.z),
                    _ => v3(p.x, p.y, p.z.abs()),
                };
                n.eval(q)
            }
            Node::Paint(n, m) => {
                let mut h = n.eval(p);
                h.mat = *m;
                h
            }
            Node::Bounded(n, _, _) => n.eval(p),
            Node::Facet(n, sides) => {
                let sector = std::f64::consts::TAU / *sides as f64;
                let rho = p.x.hypot(p.y);
                let a = p.y.atan2(p.x).rem_euclid(sector) - sector / 2.0;
                let c = (sector / 2.0).cos();
                let mut h = n.eval(v3(rho * a.cos() / c, 0.0, p.z));
                h.d *= c;
                h
            }
            Node::Warp(n, w) => {
                let mut h = n.eval(w.unwarp(p));
                h.d = h.d * w.scale_at(p) / w.lip;
                h
            }
            Node::Solidify(n, t, off) => {
                let mut h = n.eval(p);
                h.d = (h.d - off * t / 2.0).abs() - t / 2.0;
                h
            }
            Node::Slab(n, axis, at, lo, hi) => {
                let mut q = p;
                let x = match axis {
                    0 => std::mem::replace(&mut q.x, *at),
                    1 => std::mem::replace(&mut q.y, *at),
                    _ => std::mem::replace(&mut q.z, *at),
                };
                let mut h = n.eval(q);
                h.d = extrude(h.d, x - (lo + hi) / 2.0, (hi - lo) / 2.0);
                h
            }
            Node::Half(n, off) => plain(n.dot(p) - off),
            Node::Rim(c, nrm, off, w, chamfer) => {
                let mut h = c.eval(p);
                // The side walls alone: the cross-section a little below the face, measured in its plane.
                let below = nrm.dot(p) - (off - 2.0 * w);
                let side = c.eval(p - *nrm * below).d;
                let (a, b) = (side, nrm.dot(p) - off);
                let rim = if *chamfer {
                    a.max(b).max((a + b + w) * std::f64::consts::FRAC_1_SQRT_2)
                } else {
                    let (u, v) = ((w + a).max(0.0), (w + b).max(0.0));
                    (-w).min(a.max(b)) + u.hypot(v)
                };
                h.d = h.d.max(rim);
                h
            }
            Node::ChamferBox(b, w) => {
                let q = p.abs() - *b;
                let boxd = q.max(V3::ZERO).len() + q.max_c().min(0.0);
                let s = std::f64::consts::FRAC_1_SQRT_2;
                let e = ((q.x + q.y + w) * s).max((q.y + q.z + w) * s).max((q.x + q.z + w) * s);
                plain(boxd.max(e))
            }
            Node::Loft(l) => plain(l.eval(p)),
            Node::Sweep(s) => plain(s.eval(p)),
            Node::Thread(r0, r1, pitch, turns) => plain(crate::fields::thread_distance(p, *r0, *r1, *pitch, *turns)),
            Node::Sheet(s) => plain(s.eval(p)),
            Node::Grid(g) => plain(g.eval(p)),
            Node::Fillet(a, b, r) => {
                let (ha, hb) = (a.eval(p), b.eval(p));
                let near = if ha.d < hb.d { ha } else { hb };
                if ha.d >= *r || hb.d >= *r {
                    return near;
                }
                // How much the two surfaces turn from each other here: none when they face the same way.
                let e = r * 0.05;
                let grad = |n: &Node| {
                    let g = |o: V3| n.eval(p + o).d - n.eval(p - o).d;
                    v3(g(v3(e, 0.0, 0.0)), g(v3(0.0, e, 0.0)), g(v3(0.0, 0.0, e))).norm()
                };
                let c = grad(a).dot(grad(b));
                let k = r * (1.0 - ((c - 0.7) / 0.27).clamp(0.0, 1.0));
                if k <= 1e-12 {
                    return near;
                }
                let (u, w) = ((k - ha.d).max(0.0), (k - hb.d).max(0.0));
                // The radius changes from place to place, so steps through the fillet are kept shorter.
                Hit { d: (k.max(ha.d.min(hb.d)) - u.hypot(w)) * 0.7, mat: near.mat }
            }
            Node::PaintFaces(n, m, faces, band) => {
                let mut h = n.eval(p);
                if h.d.abs() < *band {
                    let e = band * 0.25;
                    let g = |o: V3| n.eval(p + o).d - n.eval(p - o).d;
                    let nrm = v3(g(v3(e, 0.0, 0.0)), g(v3(0.0, e, 0.0)), g(v3(0.0, 0.0, e))).norm();
                    if faces.holds(nrm) {
                        h.mat = *m;
                    }
                }
                h
            }
        }
    }

    /// The same shape, with every part of a union and every cut wrapped with its bounding sphere so evaluation can
    /// skip far parts. Call once before rendering or meshing.
    pub fn optimize(self) -> Node {
        let wrap = |n: Node| {
            let n = n.optimize();
            let (c, r) = n.bounds();
            Node::Bounded(Box::new(n), c, r)
        };
        match self {
            Node::Union(parts, k) => {
                // Large unions are split into halves so whole groups of far parts are skipped at once.
                if parts.len() > 8 {
                    let mut parts = parts;
                    let rest = parts.split_off(parts.len() / 2);
                    return Node::Union(vec![wrap(Node::Union(parts, k)), wrap(Node::Union(rest, k))], k);
                }
                Node::Union(parts.into_iter().map(wrap).collect(), k)
            }
            Node::Subtract(b, cuts, k) => Node::Subtract(Box::new(b.optimize()), cuts.into_iter().map(wrap).collect(), k),
            Node::Intersect(parts, k) => Node::Intersect(parts.into_iter().map(Node::optimize).collect(), k),
            Node::Transform(n, m, o, s) => Node::Transform(Box::new(n.optimize()), m, o, s),
            Node::Stretch(n, s) => Node::Stretch(Box::new(n.optimize()), s),
            Node::Round(n, r) => Node::Round(Box::new(n.optimize()), r),
            Node::Shell(n, t) => Node::Shell(Box::new(n.optimize()), t),
            Node::Mirror(n, a) => Node::Mirror(Box::new(n.optimize()), a),
            Node::Paint(n, m) => Node::Paint(Box::new(n.optimize()), m),
            Node::Facet(n, k) => Node::Facet(Box::new(n.optimize()), k),
            Node::Warp(n, w) => Node::Warp(Box::new(n.optimize()), w),
            Node::Solidify(n, t, o) => Node::Solidify(Box::new(n.optimize()), t, o),
            Node::Slab(n, a, at, lo, hi) => Node::Slab(Box::new(n.optimize()), a, at, lo, hi),
            Node::Rim(n, nr, o, w, c) => Node::Rim(Box::new(n.optimize()), nr, o, w, c),
            Node::PaintFaces(n, m, f, b) => Node::PaintFaces(Box::new(n.optimize()), m, f, b),
            Node::Fillet(a, b, r) => Node::Fillet(Box::new(a.optimize()), Box::new(b.optimize()), r),
            other => other,
        }
    }

    /// A sphere (centre, radius) that holds the whole shape.
    pub fn bounds(&self) -> (V3, f64) {
        let join = |a: (V3, f64), b: (V3, f64)| -> (V3, f64) {
            let d = (b.0 - a.0).len();
            if d + b.1 <= a.1 {
                return a;
            }
            if d + a.1 <= b.1 {
                return b;
            }
            let r = (d + a.1 + b.1) / 2.0;
            let c = if d > 1e-12 { a.0 + (b.0 - a.0) * ((r - a.1) / d) } else { a.0 };
            (c, r)
        };
        match self {
            Node::Sphere(r) => (V3::ZERO, *r),
            Node::Box(b, _) => (V3::ZERO, b.len()),
            Node::Cylinder(r, h, _) => (V3::ZERO, r.hypot(*h)),
            Node::Cone(r1, r2, h) => (V3::ZERO, r1.max(*r2).hypot(*h)),
            Node::Torus(big, small) => (V3::ZERO, big + small),
            Node::Capsule(a, b, r) => ((*a + *b) / 2.0, (*b - *a).len() / 2.0 + r),
            Node::Ellipsoid(r) => (V3::ZERO, r.max_c()),
            Node::Extrude(pts, half) => {
                let r = pts.iter().map(|q| q[0].hypot(q[1])).fold(0.0, f64::max);
                (V3::ZERO, r.hypot(*half))
            }
            Node::Revolve(pts) => (V3::ZERO, pts.iter().map(|q| q[0].hypot(q[1])).fold(0.0, f64::max)),
            Node::Text(f, half) => (V3::ZERO, f.radius().hypot(*half)),
            Node::Intersect(parts, k) => {
                // Inside every part at once: the tightest part's sphere holds it.
                let b = parts.iter().map(Node::bounds).min_by(|x, y| x.1.total_cmp(&y.1)).unwrap_or((V3::ZERO, 0.0));
                (b.0, b.1 + k)
            }
            Node::Union(parts, k) => {
                let mut b = parts.first().map(Node::bounds).unwrap_or((V3::ZERO, 0.0));
                for n in parts.iter().skip(1) {
                    b = join(b, n.bounds());
                }
                (b.0, b.1 + k)
            }
            Node::Subtract(base, _, _) => base.bounds(),
            Node::Transform(n, inv, off, s) => {
                let (c, r) = n.bounds();
                (inv.transpose().apply(c * *s) + *off, r * s)
            }
            Node::Stretch(n, s) => {
                let (c, r) = n.bounds();
                (c.mul(*s), r * s.max_c())
            }
            Node::Round(n, r) => {
                let b = n.bounds();
                (b.0, b.1 + r)
            }
            Node::Shell(n, t) => {
                let b = n.bounds();
                (b.0, b.1 + t)
            }
            Node::Mirror(n, axis) => {
                let (c, r) = n.bounds();
                let m = match axis {
                    0 => v3(-c.x, c.y, c.z),
                    1 => v3(c.x, -c.y, c.z),
                    _ => v3(c.x, c.y, -c.z),
                };
                join((c, r), (m, r))
            }
            Node::Paint(n, _) | Node::PaintFaces(n, _, _, _) | Node::Rim(n, _, _, _, _) => n.bounds(),
            Node::Bounded(_, c, r) => (*c, *r),
            Node::Facet(n, _) => n.bounds(),
            Node::Warp(n, w) => {
                let (c, r) = n.bounds();
                match &w.kind {
                    crate::fields::WarpKind::Lattice { corners, .. } => {
                        let (mut lo, mut hi) = (corners[0], corners[0]);
                        for k in corners {
                            lo = lo.min(*k);
                            hi = hi.max(*k);
                        }
                        ((lo + hi) / 2.0, (hi - lo).len() / 2.0 + r * 0.25)
                    }
                    crate::fields::WarpKind::Curve { path, .. } => {
                        let (mut lo, mut hi) = (path[0], path[0]);
                        for k in path {
                            lo = lo.min(*k);
                            hi = hi.max(*k);
                        }
                        ((lo + hi) / 2.0, (hi - lo).len() / 2.0 + r)
                    }
                    // Bends and twists keep the part within reach of where it was.
                    _ => (c, r * 1.6),
                }
            }
            Node::Solidify(n, t, o) => {
                let b = n.bounds();
                (b.0, b.1 + t * (1.0 + o.max(0.0)))
            }
            Node::Slab(n, axis, _, lo, hi) => {
                let (c, r) = n.bounds();
                let mid = (lo + hi) / 2.0;
                let c2 = match axis {
                    0 => v3(mid, c.y, c.z),
                    1 => v3(c.x, mid, c.z),
                    _ => v3(c.x, c.y, mid),
                };
                (c2, r.hypot((hi - lo) / 2.0) + (c - c2).len())
            }
            Node::Half(_, _) => (V3::ZERO, 1e6),
            Node::ChamferBox(b, _) => (V3::ZERO, b.len()),
            Node::Loft(l) => l.bounds(),
            Node::Sweep(s) => s.bounds(),
            Node::Thread(_, r1, pitch, turns) => (V3::ZERO, r1.hypot(pitch * turns / 2.0)),
            Node::Sheet(s) => s.bounds(),
            Node::Grid(g) => g.bounds(),
            Node::Fillet(a, b, r) => {
                let (ba, bb) = (a.bounds(), b.bounds());
                let d = (bb.0 - ba.0).len();
                if d + bb.1 <= ba.1 {
                    (ba.0, ba.1 + r)
                } else if d + ba.1 <= bb.1 {
                    (bb.0, bb.1 + r)
                } else {
                    let rad = (d + ba.1 + bb.1) / 2.0;
                    let c = if d > 1e-12 { ba.0 + (bb.0 - ba.0) * ((rad - ba.1) / d) } else { ba.0 };
                    (c, rad + r)
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Text

/// A 2D signed distance grid made from a line of text, in metres, centred on the origin.
pub struct TextField {
    w: usize,
    h: usize,
    /// Signed distance per cell, in cells (negative inside the letters).
    d: Vec<f32>,
    /// Metres per cell.
    cell: f64,
}

/// Squared distances along one line to the nearest set cell (a lower envelope of parabolas).
fn edt_1d(f: &[f64], out: &mut [f64]) {
    let n = f.len();
    let mut v = vec![0usize; n];
    let mut z = vec![0f64; n + 1];
    let mut k = 0usize;
    z[0] = f64::NEG_INFINITY;
    z[1] = f64::INFINITY;
    for q in 1..n {
        loop {
            let p = v[k];
            let s = ((f[q] + (q * q) as f64) - (f[p] + (p * p) as f64)) / (2.0 * q as f64 - 2.0 * p as f64);
            if s <= z[k] && k > 0 {
                k -= 1;
                continue;
            }
            k += 1;
            v[k] = q;
            z[k] = s;
            z[k + 1] = f64::INFINITY;
            break;
        }
    }
    k = 0;
    for (q, o) in out.iter_mut().enumerate() {
        while z[k + 1] < q as f64 {
            k += 1;
        }
        let p = v[k];
        *o = (q as f64 - p as f64).powi(2) + f[p];
    }
}

fn edt(mask: &[bool], w: usize, h: usize) -> Vec<f64> {
    const BIG: f64 = 1e12;
    let mut g: Vec<f64> = mask.iter().map(|&m| if m { 0.0 } else { BIG }).collect();
    let mut col = vec![0.0; h];
    let mut out = vec![0.0; h.max(w)];
    for x in 0..w {
        for y in 0..h {
            col[y] = g[y * w + x];
        }
        edt_1d(&col, &mut out[..h]);
        for y in 0..h {
            g[y * w + x] = out[y];
        }
    }
    let mut row = vec![0.0; w];
    for y in 0..h {
        row.copy_from_slice(&g[y * w..(y + 1) * w]);
        edt_1d(&row, &mut out[..w]);
        g[y * w..(y + 1) * w].copy_from_slice(&out[..w]);
    }
    g
}

impl TextField {
    /// Lay out `text` in `font` with capital letters about `size` metres tall.
    pub fn new(text: &str, font: &lara_render::Font, size: f64) -> Option<TextField> {
        const PX: f32 = 160.0;
        let pad = 24i32;
        let glyphs: Vec<(lara_render::Glyph, f32)> = {
            let mut pen = 0.0f32;
            text.chars()
                .map(|c| {
                    let g = font.glyph(c, PX);
                    let at = pen;
                    pen += g.advance;
                    (g, at)
                })
                .collect()
        };
        if glyphs.is_empty() {
            return None;
        }
        let width = glyphs.last().map(|(g, at)| at + g.advance).unwrap_or(0.0).ceil() as i32 + 2 * pad;
        let (top, bottom) = glyphs.iter().fold((0i32, 0i32), |(t, b), (g, _)| (t.max(g.ymin + g.h as i32), b.min(g.ymin)));
        let height = top - bottom + 2 * pad;
        let (w, h) = (width.max(8) as usize, height.max(8) as usize);
        let mut cover = vec![0u8; w * h];
        for (g, at) in &glyphs {
            for gy in 0..g.h {
                for gx in 0..g.w {
                    let x = pad + *at as i32 + g.xmin + gx as i32;
                    let y = pad + (top - (g.ymin + g.h as i32)) + gy as i32;
                    if x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h {
                        let c = &mut cover[y as usize * w + x as usize];
                        *c = (*c).max(g.cover[gy * g.w + gx]);
                    }
                }
            }
        }
        let inside: Vec<bool> = cover.iter().map(|&c| c >= 128).collect();
        if !inside.iter().any(|&b| b) {
            return None;
        }
        let outside: Vec<bool> = inside.iter().map(|&b| !b).collect();
        let (to_in, to_out) = (edt(&inside, w, h), edt(&outside, w, h));
        let d: Vec<f32> = (0..w * h).map(|i| if inside[i] { -(to_out[i].sqrt() as f32) + 0.5 } else { to_in[i].sqrt() as f32 - 0.5 }).collect();
        // Capital height is about 0.7 of the pixel size.
        let cell = size / (PX as f64 * 0.7);
        Some(TextField { w, h, d, cell })
    }

    fn radius(&self) -> f64 {
        (self.w as f64).hypot(self.h as f64) * self.cell / 2.0
    }

    /// Distance at (x, z) in metres, the text centred on the origin and upright.
    pub fn sample(&self, x: f64, z: f64) -> f64 {
        let fx = x / self.cell + self.w as f64 / 2.0;
        let fy = self.h as f64 / 2.0 - z / self.cell;
        let (cx, cy) = (fx.clamp(0.0, self.w as f64 - 1.001), fy.clamp(0.0, self.h as f64 - 1.001));
        let (x0, y0) = (cx.floor() as usize, cy.floor() as usize);
        let (tx, ty) = (cx - x0 as f64, cy - y0 as f64);
        let at = |x: usize, y: usize| self.d[y * self.w + x] as f64;
        let v = (at(x0, y0) * (1.0 - tx) + at(x0 + 1, y0) * tx) * (1.0 - ty) + (at(x0, y0 + 1) * (1.0 - tx) + at(x0 + 1, y0 + 1) * tx) * ty;
        // Outside the grid, add the distance to its edge so the field stays a safe lower bound.
        let outside = (fx - cx).hypot(fy - cy);
        (v + outside) * self.cell
    }
}

// ---------------------------------------------------------------------------------------------
// From JSON

/// Turns JSON shapes into nodes; `materials` names the scene's materials, `path` says where an error is.
pub struct Parser<'a> {
    pub materials: &'a [String],
}

fn num(v: &Value, what: &str, path: &str) -> Result<f64, String> {
    v.as_f64().ok_or_else(|| format!("{path}: {what} must be a number (got {v})."))
}

pub fn vec3(v: &Value, path: &str) -> Result<V3, String> {
    match v {
        Value::Array(a) if a.len() == 3 => Ok(v3(num(&a[0], "x", path)?, num(&a[1], "y", path)?, num(&a[2], "z", path)?)),
        Value::Number(_) => {
            let s = num(v, "the value", path)?;
            Ok(v3(s, s, s))
        }
        _ => Err(format!("{path}: expected [x, y, z] (got {v}).")),
    }
}

fn points(v: &Value, path: &str) -> Result<Vec<[f64; 2]>, String> {
    let a = v.as_array().ok_or_else(|| format!("{path}: expected a list of [x, y] points."))?;
    let pts: Vec<[f64; 2]> = a.iter().map(|p| match p.as_array().map(|q| (q.first().and_then(Value::as_f64), q.get(1).and_then(Value::as_f64))) {
        Some((Some(x), Some(y))) => Ok([x, y]),
        _ => Err(format!("{path}: each point is [x, y] (got {p}).")),
    }).collect::<Result<_, _>>()?;
    if pts.len() < 3 {
        return Err(format!("{path}: an outline needs at least 3 points."));
    }
    Ok(pts)
}

/// The shape kinds and operations a shape can name.
pub const KINDS: &[&str] = &["sphere", "box", "cylinder", "cone", "torus", "capsule", "ellipsoid", "extrude", "revolve", "text", "union", "subtract", "intersect", "array", "radial"];

impl Parser<'_> {
    pub fn node(&self, v: &Value, path: &str) -> Result<Node, String> {
        let o = v.as_object().ok_or_else(|| format!("{path}: a shape is an object such as {{\"sphere\": 0.5}} (got {v})."))?;
        let kinds: Vec<&String> = o.keys().filter(|k| KINDS.contains(&k.as_str())).collect();
        let kind = match kinds.as_slice() {
            [k] => k.as_str(),
            [] => return Err(format!("{path}: name one shape: {} (keys given: {}).", KINDS.join(", "), o.keys().cloned().collect::<Vec<_>>().join(", "))),
            many => return Err(format!("{path}: one shape per object, but it names {} (put them in a \"union\").", many.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(" and "))),
        };
        let a = &o[kind];
        let p = format!("{path}.{kind}");
        let get = |k: &str| a.get(k).filter(|x| !x.is_null());
        let req = |k: &str| get(k).ok_or_else(|| format!("{p}: needs \"{k}\"."));
        let pos = |x: f64, what: &str| if x > 0.0 { Ok(x) } else { Err(format!("{p}: {what} must be above 0.")) };
        let smooth = o.get("smooth").and_then(Value::as_f64).unwrap_or(0.0).max(0.0);
        let list = |v: &Value| -> Result<Vec<Node>, String> {
            let items = v.as_array().ok_or_else(|| format!("{p}: expected a list of shapes."))?;
            if items.is_empty() {
                return Err(format!("{p}: the list is empty."));
            }
            items.iter().enumerate().map(|(i, s)| self.node(s, &format!("{p}[{i}]"))).collect()
        };
        let mut n = match kind {
            "sphere" => Node::Sphere(pos(if a.is_number() { num(a, "r", &p)? } else { num(req("r")?, "r", &p)? }, "r")?),
            "box" => {
                let (size, round) = if a.is_array() { (vec3(a, &p)?, 0.0) } else { (vec3(req("size")?, &p)?, get("round").and_then(Value::as_f64).unwrap_or(0.0)) };
                if size.x <= 0.0 || size.y <= 0.0 || size.z <= 0.0 {
                    return Err(format!("{p}: every size must be above 0."));
                }
                let half = size / 2.0;
                Node::Box(half, round.clamp(0.0, half.x.min(half.y).min(half.z)))
            }
            "cylinder" => {
                let (r, h) = (pos(num(req("r")?, "r", &p)?, "r")?, pos(num(req("h")?, "h", &p)?, "h")?);
                Node::Cylinder(r, h / 2.0, get("round").and_then(Value::as_f64).unwrap_or(0.0).clamp(0.0, r.min(h / 2.0)))
            }
            "cone" => Node::Cone(num(req("r1")?, "r1", &p)?.max(0.0), get("r2").and_then(Value::as_f64).unwrap_or(0.0).max(0.0), pos(num(req("h")?, "h", &p)?, "h")? / 2.0),
            "torus" => Node::Torus(pos(num(req("R")?, "R", &p)?, "R")?, pos(num(req("r")?, "r", &p)?, "r")?),
            "capsule" => Node::Capsule(vec3(req("from")?, &p)?, vec3(req("to")?, &p)?, pos(num(req("r")?, "r", &p)?, "r")?),
            "ellipsoid" => {
                let r = vec3(a, &p)?;
                if r.x <= 0.0 || r.y <= 0.0 || r.z <= 0.0 {
                    return Err(format!("{p}: every radius must be above 0."));
                }
                Node::Ellipsoid(r)
            }
            "extrude" => Node::Extrude(Arc::new(points(req("points")?, &format!("{p}.points"))?), pos(num(req("depth")?, "depth", &p)?, "depth")? / 2.0),
            "revolve" => {
                let pts = points(req("profile")?, &format!("{p}.profile"))?;
                if pts.iter().any(|q| q[0] < 0.0) {
                    return Err(format!("{p}.profile: points are [radius, height] with radius 0 or more."));
                }
                Node::Revolve(Arc::new(pts))
            }
            "text" => {
                let text = if a.is_string() { a.as_str().unwrap_or("") } else { req("text")?.as_str().unwrap_or("") };
                if text.trim().is_empty() {
                    return Err(format!("{p}: the text is empty."));
                }
                let size = get("size").and_then(Value::as_f64).unwrap_or(0.5).max(0.01);
                let depth = get("depth").and_then(Value::as_f64).unwrap_or(size * 0.25).max(0.001);
                let font = match get("font").and_then(Value::as_str) {
                    Some(f) => lara_render::Font::named(f).ok_or_else(|| format!("{p}: the font {f} is not installed (give a font file name such as arialbd.ttf or segoeuib.ttf)."))?,
                    None => lara_render::Font::system().ok_or_else(|| format!("{p}: no font found on this computer."))?,
                };
                let field = TextField::new(text, &font, size).ok_or_else(|| format!("{p}: the text has no letters this font can draw."))?;
                Node::Text(Arc::new(field), depth / 2.0)
            }
            "union" => Node::Union(list(a)?, smooth),
            "intersect" => Node::Intersect(list(a)?, smooth),
            "subtract" => {
                let mut items = list(a)?;
                if items.len() < 2 {
                    return Err(format!("{p}: give the shape first, then one or more shapes to cut out of it."));
                }
                let base = items.remove(0);
                Node::Subtract(Box::new(base), items, smooth)
            }
            "array" => {
                let shape = self.node(req("shape")?, &format!("{p}.shape"))?;
                let count = get("count").and_then(Value::as_u64).unwrap_or(2).clamp(1, 200) as usize;
                let step = vec3(req("step")?, &p)?;
                Node::Union((0..count).map(|i| Node::Transform(Box::new(shape.clone()), M3::ID, step * i as f64, 1.0)).collect(), 0.0)
            }
            "radial" => {
                let shape = self.node(req("shape")?, &format!("{p}.shape"))?;
                let count = get("count").and_then(Value::as_u64).unwrap_or(6).clamp(1, 200) as usize;
                let radius = get("radius").and_then(Value::as_f64).unwrap_or(0.0);
                Node::Union(
                    (0..count)
                        .map(|i| {
                            let a = 360.0 * i as f64 / count as f64;
                            let rot = M3::euler(v3(0.0, 0.0, a));
                            Node::Transform(Box::new(Node::Transform(Box::new(shape.clone()), M3::ID, v3(radius, 0.0, 0.0), 1.0)), rot.transpose(), V3::ZERO, 1.0)
                        })
                        .collect(),
                    0.0,
                )
            }
            _ => unreachable!(),
        };
        // Modifiers, in this order: round, shell, mirror, scale, turn, move, material.
        let known = ["smooth", "round", "shell", "mirror", "scale", "rotate", "move", "material"];
        if let Some(k) = o.keys().find(|k| !KINDS.contains(&k.as_str()) && !known.contains(&k.as_str())) {
            return Err(format!("{path}: unknown setting \"{k}\" (settings beside a shape: {}).", known.join(", ")));
        }
        if let Some(r) = o.get("round").and_then(Value::as_f64).filter(|r| *r > 0.0 && !matches!(kind, "box")) {
            n = Node::Round(Box::new(n), r);
        }
        if let Some(t) = o.get("shell").and_then(Value::as_f64) {
            n = Node::Shell(Box::new(n), pos(t, "shell")?);
        }
        if let Some(m) = o.get("mirror").and_then(Value::as_str) {
            let axis = match m {
                "x" => 0,
                "y" => 1,
                "z" => 2,
                _ => return Err(format!("{path}: mirror is \"x\", \"y\" or \"z\".")),
            };
            n = Node::Mirror(Box::new(n), axis);
        }
        let scale = match o.get("scale") {
            None => None,
            Some(v) => Some(vec3(v, &format!("{path}.scale"))?),
        };
        let rot = o.get("rotate").map(|v| vec3(v, &format!("{path}.rotate"))).transpose()?.unwrap_or(V3::ZERO);
        let mv = o.get("move").map(|v| vec3(v, &format!("{path}.move"))).transpose()?.unwrap_or(V3::ZERO);
        n = place(n, scale, rot, mv)?;
        if let Some(m) = o.get("material").and_then(Value::as_str) {
            let i = self.materials.iter().position(|x| x == m).ok_or_else(|| format!("{path}: no material called \"{m}\" (materials: {}).", self.materials.join(", ")))?;
            n = Node::Paint(Box::new(n), i);
        }
        Ok(n)
    }
}

/// Scale, then turn, then move a node.
pub fn place(n: Node, scale: Option<V3>, rot: V3, mv: V3) -> Result<Node, String> {
    let mut n = n;
    let mut s = 1.0;
    if let Some(sc) = scale {
        if sc.x <= 0.0 || sc.y <= 0.0 || sc.z <= 0.0 {
            return Err("scale must be above 0.".into());
        }
        if (sc.x - sc.y).abs() < 1e-12 && (sc.y - sc.z).abs() < 1e-12 {
            s = sc.x;
        } else {
            n = Node::Stretch(Box::new(n), sc);
        }
    }
    if s != 1.0 || rot != V3::ZERO || mv != V3::ZERO {
        n = Node::Transform(Box::new(n), M3::euler(rot).transpose(), mv, s);
    }
    Ok(n)
}

/// Shown by identity: copies that share it are the same shape (used to find repeated parts).
impl std::fmt::Debug for TextField {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "TextField@{:p}", self)
    }
}
