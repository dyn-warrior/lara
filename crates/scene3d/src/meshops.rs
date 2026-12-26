//! Work on triangle meshes: the checks a solid must pass (closed, manifold, one consistent winding, its genus,
//! volume and area), reducing triangles while keeping it closed (quadric edge collapse), normals smoothed up to an
//! angle, a conformal UV unwrap (least-squares conformal maps, charts packed into the unit square) and tangents.

use crate::math::{v3, V3};
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap, HashSet};

#[derive(Clone, Debug, Default)]
pub struct TriMesh {
    pub p: Vec<V3>,
    pub t: Vec<[u32; 3]>,
}

/// What a solid must be, measured.
#[derive(Clone, Debug, Default)]
pub struct Invariants {
    pub verts: usize,
    pub faces: usize,
    pub edges: usize,
    pub boundary_edges: usize,
    pub non_manifold_edges: usize,
    pub consistent_winding: bool,
    pub nan_verts: usize,
    pub degenerate_faces: usize,
    pub watertight: bool,
    pub volume: f64,
    pub area: f64,
    pub components: usize,
    pub genus: i64,
    pub lo: V3,
    pub hi: V3,
}

impl Invariants {
    /// Every strict rule holds.
    pub fn ok(&self) -> bool {
        self.watertight && self.non_manifold_edges == 0 && self.boundary_edges == 0 && self.consistent_winding && self.nan_verts == 0 && self.volume > 0.0 && self.volume / self.area.max(1e-30).powf(1.5) >= 1e-9
    }
    pub fn line(&self) -> String {
        format!(
            "V={} F={} WT={} NM={} B={} g={} vol={:.6} area={:.6}",
            self.verts,
            self.faces,
            if self.watertight { "ok" } else { "OPEN" },
            self.non_manifold_edges,
            self.boundary_edges,
            self.genus,
            self.volume,
            self.area
        )
    }
}

pub fn weld(p: &[V3], t: &[[u32; 3]], eps: f64) -> TriMesh {
    let mut map: HashMap<(i64, i64, i64), u32> = HashMap::new();
    let mut out = TriMesh::default();
    let mut remap = vec![0u32; p.len()];
    let q = |x: f64| (x / eps).round() as i64;
    for (i, v) in p.iter().enumerate() {
        let key = (q(v.x), q(v.y), q(v.z));
        let id = *map.entry(key).or_insert_with(|| {
            out.p.push(*v);
            (out.p.len() - 1) as u32
        });
        remap[i] = id;
    }
    for tri in t {
        let r = tri.map(|i| remap[i as usize]);
        if r[0] != r[1] && r[1] != r[2] && r[0] != r[2] {
            out.t.push(r);
        }
    }
    out
}

pub fn invariants(m: &TriMesh) -> Invariants {
    let mut inv = Invariants { verts: m.p.len(), faces: m.t.len(), consistent_winding: true, ..Default::default() };
    // Directed half-edges per undirected edge.
    let mut edges: HashMap<(u32, u32), (u32, u32)> = HashMap::new();
    for tri in &m.t {
        for (a, b) in [(tri[0], tri[1]), (tri[1], tri[2]), (tri[2], tri[0])] {
            let e = edges.entry((a.min(b), a.max(b))).or_insert((0, 0));
            if a < b {
                e.0 += 1;
            } else {
                e.1 += 1;
            }
        }
    }
    inv.edges = edges.len();
    for (fwd, back) in edges.values() {
        let total = fwd + back;
        if total == 1 {
            inv.boundary_edges += 1;
        } else if total > 2 {
            inv.non_manifold_edges += 1;
        } else if *fwd != 1 || *back != 1 {
            inv.consistent_winding = false;
        }
    }
    inv.nan_verts = m.p.iter().filter(|v| !(v.x.is_finite() && v.y.is_finite() && v.z.is_finite())).count();
    let (mut lo, mut hi) = (V3::splat(f64::MAX), V3::splat(f64::MIN));
    for v in &m.p {
        lo = lo.min(*v);
        hi = hi.max(*v);
    }
    inv.lo = lo;
    inv.hi = hi;
    for tri in &m.t {
        let [a, b, c] = tri.map(|i| m.p[i as usize]);
        let cr = (b - a).cross(c - a);
        let area = cr.len() / 2.0;
        if area < 1e-12 * (hi - lo).len().powi(2).max(1e-30) {
            inv.degenerate_faces += 1;
        }
        inv.area += area;
        inv.volume += a.dot(b.cross(c)) / 6.0;
    }
    // Connected pieces (by shared vertices).
    let mut parent: Vec<u32> = (0..m.p.len() as u32).collect();
    fn find(p: &mut [u32], x: u32) -> u32 {
        let mut r = x;
        while p[r as usize] != r {
            r = p[r as usize];
        }
        let mut c = x;
        while p[c as usize] != r {
            let n = p[c as usize];
            p[c as usize] = r;
            c = n;
        }
        r
    }
    let mut used = vec![false; m.p.len()];
    for tri in &m.t {
        for &v in tri {
            used[v as usize] = true;
        }
        let (a, b, c) = (find(&mut parent, tri[0]), find(&mut parent, tri[1]), find(&mut parent, tri[2]));
        parent[b as usize] = a;
        let c2 = find(&mut parent, c);
        let a2 = find(&mut parent, a);
        parent[c2 as usize] = a2;
    }
    let mut roots = HashSet::new();
    let mut used_count = 0usize;
    for v in 0..m.p.len() as u32 {
        if used[v as usize] {
            used_count += 1;
            roots.insert(find(&mut parent, v));
        }
    }
    inv.components = roots.len();
    inv.watertight = inv.boundary_edges == 0 && inv.non_manifold_edges == 0 && inv.consistent_winding;
    // Euler: V - E + F = 2 (C - g) for closed surfaces.
    let chi = used_count as i64 - inv.edges as i64 + inv.faces as i64;
    inv.genus = if inv.watertight { (2 * inv.components as i64 - chi) / 2 } else { -1 };
    inv
}

// ---------------------------------------------------------------------------------------------
// Decimation

#[derive(Clone, Copy, Default)]
struct Quadric([f64; 10]);

impl Quadric {
    fn plane(n: V3, d: f64, w: f64) -> Quadric {
        let (a, b, c) = (n.x, n.y, n.z);
        Quadric([a * a * w, a * b * w, a * c * w, a * d * w, b * b * w, b * c * w, b * d * w, c * c * w, c * d * w, d * d * w])
    }
    fn add(self, o: Quadric) -> Quadric {
        let mut r = self.0;
        for (x, y) in r.iter_mut().zip(o.0) {
            *x += y;
        }
        Quadric(r)
    }
    fn cost(&self, p: V3) -> f64 {
        let q = &self.0;
        let (x, y, z) = (p.x, p.y, p.z);
        q[0] * x * x + 2.0 * q[1] * x * y + 2.0 * q[2] * x * z + 2.0 * q[3] * x + q[4] * y * y + 2.0 * q[5] * y * z + 2.0 * q[6] * y + q[7] * z * z + 2.0 * q[8] * z + q[9]
    }
    fn best(&self) -> Option<V3> {
        let q = &self.0;
        let m = [v3(q[0], q[1], q[2]), v3(q[1], q[4], q[5]), v3(q[2], q[5], q[7])];
        let r = v3(-q[3], -q[6], -q[8]);
        let det = m[0].dot(m[1].cross(m[2]));
        if det.abs() < 1e-12 {
            return None;
        }
        Some(v3(r.dot(m[1].cross(m[2])) / det, m[0].dot(r.cross(m[2])) / det, m[0].dot(m[1].cross(r)) / det))
    }
}

struct Cand {
    cost: f64,
    a: u32,
    b: u32,
    stamp: (u32, u32),
    to: V3,
}
impl PartialEq for Cand {
    fn eq(&self, o: &Self) -> bool {
        self.cost == o.cost
    }
}
impl Eq for Cand {}
impl PartialOrd for Cand {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Cand {
    fn cmp(&self, o: &Self) -> Ordering {
        o.cost.total_cmp(&self.cost)
    }
}

/// Collapse edges, cheapest first by the quadric error, until about `ratio` of the triangles are left. Only edges
/// whose triangles all pass `allowed` (by normal) may go. Collapses that would break the link condition (and with it
/// the surface's closedness) or flip a triangle are refused.
pub fn decimate(m: &TriMesh, ratio: f64, allowed: &dyn Fn(V3) -> bool) -> TriMesh {
    let target = ((m.t.len() as f64) * ratio.clamp(0.0, 1.0)).round().max(4.0) as usize;
    collapse(m, target, f64::INFINITY, true, allowed)
}

/// Remove triangles that do not change the shape by more than `max_err` (flat and gently curved areas become a
/// few large triangles; edges and curves keep their detail).
pub fn simplify(m: &TriMesh, max_err: f64) -> TriMesh {
    collapse(m, 4, max_err * max_err * 3.0, false, &|_| true)
}

fn collapse(m: &TriMesh, target: usize, max_cost: f64, area_weighted: bool, allowed: &dyn Fn(V3) -> bool) -> TriMesh {
    let mut pos = m.p.clone();
    let mut tris = m.t.clone();
    let mut alive = vec![true; tris.len()];
    let mut vt: Vec<Vec<u32>> = vec![vec![]; pos.len()];
    for (i, t) in tris.iter().enumerate() {
        for &v in t {
            vt[v as usize].push(i as u32);
        }
    }
    let normal = |p: &[V3], t: [u32; 3]| (p[t[1] as usize] - p[t[0] as usize]).cross(p[t[2] as usize] - p[t[0] as usize]);
    let mut quad = vec![Quadric::default(); pos.len()];
    let mut ok_face = vec![true; tris.len()];
    for (i, t) in tris.iter().enumerate() {
        let cr = normal(&pos, *t);
        let area = cr.len() / 2.0;
        let n = cr.norm();
        ok_face[i] = allowed(n);
        let q = Quadric::plane(n, -n.dot(pos[t[0] as usize]), if area_weighted { area.max(1e-30) } else { 1.0 });
        for &v in t {
            quad[v as usize] = quad[v as usize].add(q);
        }
    }
    let mut stamp = vec![0u32; pos.len()];
    let mut heap = BinaryHeap::new();
    let neighbours = |vt: &Vec<Vec<u32>>, tris: &Vec<[u32; 3]>, alive: &Vec<bool>, v: u32| -> HashSet<u32> {
        let mut s = HashSet::new();
        for &f in &vt[v as usize] {
            if alive[f as usize] {
                for &w in &tris[f as usize] {
                    if w != v {
                        s.insert(w);
                    }
                }
            }
        }
        s
    };
    let candidate = |a: u32, b: u32, pos: &Vec<V3>, quad: &Vec<Quadric>, stamp: &Vec<u32>| -> Cand {
        let q = quad[a as usize].add(quad[b as usize]);
        let mid = (pos[a as usize] + pos[b as usize]) / 2.0;
        let mut best = (q.cost(mid), mid);
        for p in [q.best(), Some(pos[a as usize]), Some(pos[b as usize])].into_iter().flatten() {
            // The optimum must stay near the edge (far optima come from nearly flat quadrics).
            if (p - mid).len() > (pos[a as usize] - pos[b as usize]).len() * 2.0 {
                continue;
            }
            let c = q.cost(p);
            if c < best.0 {
                best = (c, p);
            }
        }
        Cand { cost: best.0.max(0.0), a, b, stamp: (stamp[a as usize], stamp[b as usize]), to: best.1 }
    };
    let mut seen = HashSet::new();
    for t in &tris {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            if seen.insert((a.min(b), a.max(b))) {
                heap.push(candidate(a.min(b), a.max(b), &pos, &quad, &stamp));
            }
        }
    }
    let mut count = tris.len();
    while count > target {
        let Some(c) = heap.pop() else { break };
        if c.cost > max_cost {
            break;
        }
        let (a, b) = (c.a, c.b);
        if stamp[a as usize] != c.stamp.0 || stamp[b as usize] != c.stamp.1 {
            continue;
        }
        let fa: Vec<u32> = vt[a as usize].iter().copied().filter(|f| alive[*f as usize]).collect();
        let fb: Vec<u32> = vt[b as usize].iter().copied().filter(|f| alive[*f as usize]).collect();
        if fa.is_empty() || fb.is_empty() {
            continue;
        }
        if fa.iter().chain(&fb).any(|f| !ok_face[*f as usize]) {
            continue;
        }
        // Link condition: the edge's two ends share exactly the two vertices across its two triangles.
        let shared: Vec<u32> = fa.iter().copied().filter(|f| tris[*f as usize].contains(&b)).collect();
        if shared.len() != 2 {
            continue;
        }
        let (na, nb) = (neighbours(&vt, &tris, &alive, a), neighbours(&vt, &tris, &alive, b));
        if na.intersection(&nb).count() != 2 {
            continue;
        }
        // No triangle may flip or collapse.
        let mut bad = false;
        for &f in fa.iter().chain(&fb) {
            if shared.contains(&f) {
                continue;
            }
            let t = tris[f as usize];
            let before = normal(&pos, t);
            let moved: [V3; 3] = t.map(|v| if v == a || v == b { c.to } else { pos[v as usize] });
            let after = (moved[1] - moved[0]).cross(moved[2] - moved[0]);
            if before.dot(after) <= 0.0 || after.len() < before.len() * 1e-4 {
                bad = true;
                break;
            }
        }
        if bad {
            continue;
        }
        // Collapse b into a.
        pos[a as usize] = c.to;
        quad[a as usize] = quad[a as usize].add(quad[b as usize]);
        for f in &shared {
            alive[*f as usize] = false;
            count -= 1;
        }
        for &f in &fb {
            if alive[f as usize] {
                for v in tris[f as usize].iter_mut() {
                    if *v == b {
                        *v = a;
                    }
                }
                vt[a as usize].push(f);
            }
        }
        vt[b as usize].clear();
        stamp[a as usize] += 1;
        stamp[b as usize] += 1;
        for w in neighbours(&vt, &tris, &alive, a) {
            heap.push(candidate(a.min(w), a.max(w), &pos, &quad, &stamp));
        }
    }
    // Compact.
    let mut remap = vec![u32::MAX; pos.len()];
    let mut out = TriMesh::default();
    for (i, t) in tris.iter().enumerate() {
        if !alive[i] {
            continue;
        }
        let mut nt = [0u32; 3];
        for (k, &v) in t.iter().enumerate() {
            if remap[v as usize] == u32::MAX {
                remap[v as usize] = out.p.len() as u32;
                out.p.push(pos[v as usize]);
            }
            nt[k] = remap[v as usize];
        }
        out.t.push(nt);
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Normals

/// Normals per triangle corner: averaged over the triangles around each vertex whose faces turn less than `angle`
/// degrees from this one (0 = flat). Weighted by corner angle and area when `weighted`.
pub fn corner_normals(m: &TriMesh, angle: f64, weighted: bool) -> Vec<[V3; 3]> {
    let fnorm: Vec<V3> = m.t.iter().map(|t| (m.p[t[1] as usize] - m.p[t[0] as usize]).cross(m.p[t[2] as usize] - m.p[t[0] as usize])).collect();
    if angle <= 0.0 {
        return fnorm.iter().map(|n| [n.norm(); 3]).collect();
    }
    let cos_lim = angle.to_radians().cos();
    let mut vt: Vec<Vec<(u32, usize)>> = vec![vec![]; m.p.len()];
    for (i, t) in m.t.iter().enumerate() {
        for (k, &v) in t.iter().enumerate() {
            vt[v as usize].push((i as u32, k));
        }
    }
    let corner_angle = |f: usize, k: usize| {
        let t = m.t[f];
        let (p, a, b) = (m.p[t[k] as usize], m.p[t[(k + 1) % 3] as usize], m.p[t[(k + 2) % 3] as usize]);
        (a - p).norm().dot((b - p).norm()).clamp(-1.0, 1.0).acos()
    };
    m.t.iter()
        .enumerate()
        .map(|(f, t)| {
            let own = fnorm[f].norm();
            let mut out = [V3::ZERO; 3];
            for (k, &v) in t.iter().enumerate() {
                let mut sum = V3::ZERO;
                for &(g, kk) in &vt[v as usize] {
                    let n = fnorm[g as usize];
                    if n.norm().dot(own) >= cos_lim {
                        let w = if weighted { corner_angle(g as usize, kk) } else { 1.0 };
                        sum = sum + if weighted { n * w } else { n.norm() };
                    }
                }
                out[k] = if sum.len() > 1e-30 { sum.norm() } else { own };
            }
            out
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------
// UV unwrap

/// UVs per triangle corner in [0, 1]^2: charts grown over faces that turn less than `angle` degrees from the
/// chart's first face, each flattened by least-squares conformal maps, then packed with `margin` between them.
pub fn unwrap(m: &TriMesh, angle: f64, margin: f64) -> Vec<[[f64; 2]; 3]> {
    let nf = m.t.len();
    let fnorm: Vec<V3> = m.t.iter().map(|t| (m.p[t[1] as usize] - m.p[t[0] as usize]).cross(m.p[t[2] as usize] - m.p[t[0] as usize]).norm()).collect();
    // Faces across each edge.
    let mut edge_faces: HashMap<(u32, u32), Vec<u32>> = HashMap::new();
    for (i, t) in m.t.iter().enumerate() {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            edge_faces.entry((a.min(b), a.max(b))).or_default().push(i as u32);
        }
    }
    let cos_lim = angle.to_radians().cos();
    let mut chart = vec![usize::MAX; nf];
    let mut charts: Vec<Vec<u32>> = vec![];
    for seed in 0..nf {
        if chart[seed] != usize::MAX {
            continue;
        }
        let id = charts.len();
        let dir = fnorm[seed];
        let mut members = vec![seed as u32];
        chart[seed] = id;
        let mut k = 0;
        while k < members.len() && members.len() < 6000 {
            let f = members[k] as usize;
            k += 1;
            let t = m.t[f];
            for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                for &g in &edge_faces[&(a.min(b), a.max(b))] {
                    if chart[g as usize] == usize::MAX && fnorm[g as usize].dot(dir) >= cos_lim {
                        chart[g as usize] = id;
                        members.push(g);
                    }
                }
            }
        }
        charts.push(members);
    }
    let mut uv = vec![[[0.0; 2]; 3]; nf];
    let mut rects: Vec<(usize, f64, f64)> = vec![];
    let mut boxes: Vec<([f64; 2], [f64; 2])> = vec![];
    for (ci, faces) in charts.iter().enumerate() {
        let flat = lscm(m, faces);
        // Scale to the chart's true area, so texel density is even.
        let (mut a3, mut a2) = (0.0, 0.0);
        for (fi, f) in faces.iter().enumerate() {
            let t = m.t[*f as usize];
            a3 += (m.p[t[1] as usize] - m.p[t[0] as usize]).cross(m.p[t[2] as usize] - m.p[t[0] as usize]).len() / 2.0;
            let c = flat[fi];
            a2 += ((c[1][0] - c[0][0]) * (c[2][1] - c[0][1]) - (c[2][0] - c[0][0]) * (c[1][1] - c[0][1])).abs() / 2.0;
        }
        let s = if a2 > 1e-30 { (a3 / a2).sqrt() } else { 1.0 };
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for (fi, f) in faces.iter().enumerate() {
            for k in 0..3 {
                let p = [flat[fi][k][0] * s, flat[fi][k][1] * s];
                uv[*f as usize][k] = p;
                lo = [lo[0].min(p[0]), lo[1].min(p[1])];
                hi = [hi[0].max(p[0]), hi[1].max(p[1])];
            }
        }
        rects.push((ci, hi[0] - lo[0], hi[1] - lo[1]));
        boxes.push((lo, hi));
    }
    // Pack, growing the square until every chart fits.
    let area: f64 = rects.iter().map(|r| r.1 * r.2).sum();
    let longest = rects.iter().map(|r| r.1.max(r.2)).fold(0.0, f64::max);
    let mut side = area.sqrt().max(longest) * 1.05 + 1e-9;
    let placed = loop {
        let pad = side * margin;
        if let Some(p) = maxrects(side, &rects.iter().map(|r| (r.1 + pad, r.2 + pad)).collect::<Vec<_>>()) {
            break p;
        }
        side *= 1.1;
    };
    let pad = side * margin;
    for (ci, faces) in charts.iter().enumerate() {
        let (ox, oy) = placed[ci];
        let lo = boxes[ci].0;
        for f in faces {
            for k in 0..3 {
                let p = uv[*f as usize][k];
                uv[*f as usize][k] = [(p[0] - lo[0] + ox + pad / 2.0) / side, (p[1] - lo[1] + oy + pad / 2.0) / side];
            }
        }
    }
    uv
}

/// Places rectangles (w, h) in a square of `side` (best short side fit); None if they do not fit.
fn maxrects(side: f64, rects: &[(f64, f64)]) -> Option<Vec<(f64, f64)>> {
    let mut free: Vec<[f64; 4]> = vec![[0.0, 0.0, side, side]];
    let mut order: Vec<usize> = (0..rects.len()).collect();
    order.sort_by(|a, b| rects[*b].1.max(rects[*b].0).total_cmp(&rects[*a].1.max(rects[*a].0)));
    let mut out = vec![(0.0, 0.0); rects.len()];
    for i in order {
        let (w, h) = rects[i];
        let mut best: Option<(f64, f64, f64, f64)> = None;
        for f in &free {
            if w <= f[2] + 1e-12 && h <= f[3] + 1e-12 {
                let short = (f[2] - w).min(f[3] - h);
                if best.map(|b| short < b.0).unwrap_or(true) {
                    best = Some((short, f[0], f[1], 0.0));
                }
            }
        }
        let (_, x, y, _) = best?;
        out[i] = (x, y);
        let used = [x, y, w, h];
        let mut next = vec![];
        for f in free {
            let overlap = used[0] < f[0] + f[2] && used[0] + used[2] > f[0] && used[1] < f[1] + f[3] && used[1] + used[3] > f[1];
            if !overlap {
                next.push(f);
                continue;
            }
            if used[0] > f[0] {
                next.push([f[0], f[1], used[0] - f[0], f[3]]);
            }
            if used[0] + used[2] < f[0] + f[2] {
                next.push([used[0] + used[2], f[1], f[0] + f[2] - used[0] - used[2], f[3]]);
            }
            if used[1] > f[1] {
                next.push([f[0], f[1], f[2], used[1] - f[1]]);
            }
            if used[1] + used[3] < f[1] + f[3] {
                next.push([f[0], used[1] + used[3], f[2], f[1] + f[3] - used[1] - used[3]]);
            }
        }
        // Drop free rectangles inside others.
        let keep: Vec<bool> = (0..next.len())
            .map(|a| {
                !(0..next.len()).any(|b| {
                    a != b && {
                        let (p, q) = (next[a], next[b]);
                        p[0] >= q[0] && p[1] >= q[1] && p[0] + p[2] <= q[0] + q[2] && p[1] + p[3] <= q[1] + q[3] && (a > b || p != q)
                    }
                })
            })
            .collect();
        free = next.into_iter().zip(keep).filter(|(_, k)| *k).map(|(f, _)| f).collect();
    }
    Some(out)
}

/// Flatten a chart (its faces) conformally; returns UVs per face corner, in the chart's face order.
fn lscm(m: &TriMesh, faces: &[u32]) -> Vec<[[f64; 2]; 3]> {
    let mut local: HashMap<u32, usize> = HashMap::new();
    let mut verts: Vec<u32> = vec![];
    for f in faces {
        for &v in &m.t[*f as usize] {
            local.entry(v).or_insert_with(|| {
                verts.push(v);
                verts.len() - 1
            });
        }
    }
    let nv = verts.len();
    // Pin the two vertices farthest apart (roughly: farthest from the first, then farthest from that).
    let far = |from: usize| (0..nv).max_by(|a, b| (m.p[verts[*a] as usize] - m.p[verts[from] as usize]).len().total_cmp(&(m.p[verts[*b] as usize] - m.p[verts[from] as usize]).len())).unwrap_or(0);
    let p0 = far(0);
    let p1 = far(p0);
    let dist = (m.p[verts[p1] as usize] - m.p[verts[p0] as usize]).len().max(1e-12);
    let pins: HashMap<usize, [f64; 2]> = [(p0, [0.0, 0.0]), (p1, [dist, 0.0])].into_iter().collect();
    // Unknowns: u, v of each free vertex.
    let mut index = vec![usize::MAX; nv];
    let mut nfree = 0;
    for i in 0..nv {
        if !pins.contains_key(&i) {
            index[i] = nfree;
            nfree += 1;
        }
    }
    // Rows: two per face, each with up to 6 entries; pinned values move to the right-hand side.
    let mut rows: Vec<(Vec<(usize, f64)>, f64)> = vec![];
    for f in faces {
        let t = m.t[*f as usize];
        let [a, b, c] = t.map(|v| m.p[v as usize]);
        let e1 = b - a;
        let nrm = e1.cross(c - a);
        let area = nrm.len() / 2.0;
        if area < 1e-20 {
            continue;
        }
        let ex = e1.norm();
        let ey = nrm.norm().cross(ex);
        let q = [[0.0, 0.0], [e1.len(), 0.0], [(c - a).dot(ex), (c - a).dot(ey)]];
        // Gradients of the three linear basis functions.
        let g: Vec<[f64; 2]> = (0..3)
            .map(|k| {
                let (i, j) = ((k + 1) % 3, (k + 2) % 3);
                let e = [q[j][0] - q[i][0], q[j][1] - q[i][1]];
                [-e[1] / (2.0 * area), e[0] / (2.0 * area)]
            })
            .collect();
        let w = area.sqrt();
        // r_x = sum u g_x + v g_y ; r_y = sum u g_y - v g_x
        for comp in 0..2 {
            let mut row = vec![];
            let mut rhs = 0.0;
            for k in 0..3 {
                let lv = local[&t[k]];
                let (cu, cv) = if comp == 0 { (g[k][0] * w, g[k][1] * w) } else { (g[k][1] * w, -g[k][0] * w) };
                if let Some(p) = pins.get(&lv) {
                    rhs -= cu * p[0] + cv * p[1];
                } else {
                    row.push((2 * index[lv], cu));
                    row.push((2 * index[lv] + 1, cv));
                }
            }
            rows.push((row, rhs));
        }
    }
    // Conjugate gradients on the normal equations.
    let n = 2 * nfree;
    let mut x = vec![0.0; n];
    // Start from a planar projection for faster convergence.
    for i in 0..nv {
        if index[i] != usize::MAX {
            let p = m.p[verts[i] as usize] - m.p[verts[p0] as usize];
            let ax = (m.p[verts[p1] as usize] - m.p[verts[p0] as usize]).norm();
            let nn = faces.iter().map(|f| {
                let t = m.t[*f as usize];
                (m.p[t[1] as usize] - m.p[t[0] as usize]).cross(m.p[t[2] as usize] - m.p[t[0] as usize])
            }).fold(V3::ZERO, |s, v| s + v).norm();
            let ay = nn.cross(ax).norm();
            x[2 * index[i]] = p.dot(ax);
            x[2 * index[i] + 1] = p.dot(ay);
        }
    }
    let apply = |x: &[f64]| -> Vec<f64> {
        let mut out = vec![0.0; n];
        for (row, _) in &rows {
            let r: f64 = row.iter().map(|(i, c)| c * x[*i]).sum();
            for (i, c) in row {
                out[*i] += c * r;
            }
        }
        out
    };
    let mut b = vec![0.0; n];
    for (row, rhs) in &rows {
        for (i, c) in row {
            b[*i] += c * rhs;
        }
    }
    if n > 0 {
        let ax = apply(&x);
        let mut r: Vec<f64> = b.iter().zip(&ax).map(|(p, q)| p - q).collect();
        let mut p = r.clone();
        let mut rr: f64 = r.iter().map(|v| v * v).sum();
        let tol = rr.max(1e-30) * 1e-14;
        for _ in 0..(n.min(2000)) {
            if rr < tol {
                break;
            }
            let ap = apply(&p);
            let pap: f64 = p.iter().zip(&ap).map(|(a, b)| a * b).sum();
            if pap.abs() < 1e-300 {
                break;
            }
            let alpha = rr / pap;
            for i in 0..n {
                x[i] += alpha * p[i];
                r[i] -= alpha * ap[i];
            }
            let rr2: f64 = r.iter().map(|v| v * v).sum();
            let beta = rr2 / rr;
            for i in 0..n {
                p[i] = r[i] + beta * p[i];
            }
            rr = rr2;
        }
    }
    let at = |lv: usize| -> [f64; 2] {
        match pins.get(&lv) {
            Some(p) => *p,
            None => [x[2 * index[lv]], x[2 * index[lv] + 1]],
        }
    };
    let mut out: Vec<[[f64; 2]; 3]> = faces.iter().map(|f| m.t[*f as usize].map(|v| at(local[&v]))).collect();
    // Keep the chart the right way round (counter-clockwise faces).
    let signed: f64 = out.iter().map(|c| (c[1][0] - c[0][0]) * (c[2][1] - c[0][1]) - (c[2][0] - c[0][0]) * (c[1][1] - c[0][1])).sum();
    if signed < 0.0 {
        for c in out.iter_mut() {
            for p in c.iter_mut() {
                p[1] = -p[1];
            }
        }
    }
    out
}

/// Tangents (xyz, handedness) per vertex from the UVs: the direction U grows in on the surface, kept square to the
/// normal (the usual per-vertex method of MikkTSpace-style bakers).
pub fn uv_tangents(p: &[V3], n: &[V3], uv: &[[f64; 2]], t: &[[u32; 3]]) -> Vec<[f64; 4]> {
    let mut tan = vec![V3::ZERO; p.len()];
    let mut bit = vec![V3::ZERO; p.len()];
    for tri in t {
        let [i0, i1, i2] = tri.map(|i| i as usize);
        let (e1, e2) = (p[i1] - p[i0], p[i2] - p[i0]);
        let (du1, dv1, du2, dv2) = (uv[i1][0] - uv[i0][0], uv[i1][1] - uv[i0][1], uv[i2][0] - uv[i0][0], uv[i2][1] - uv[i0][1]);
        let det = du1 * dv2 - du2 * dv1;
        if det.abs() < 1e-20 {
            continue;
        }
        let r = 1.0 / det;
        let sd = (e1 * dv2 - e2 * dv1) * r;
        let td = (e2 * du1 - e1 * du2) * r;
        for i in [i0, i1, i2] {
            tan[i] = tan[i] + sd;
            bit[i] = bit[i] + td;
        }
    }
    (0..p.len())
        .map(|i| {
            let nn = n[i];
            let mut tt = tan[i] - nn * nn.dot(tan[i]);
            if tt.len() < 1e-12 {
                tt = nn.cross(if nn.z.abs() < 0.9 { v3(0.0, 0.0, 1.0) } else { v3(1.0, 0.0, 0.0) });
            }
            let tt = tt.norm();
            let w = if nn.cross(tt).dot(bit[i]) < 0.0 { -1.0 } else { 1.0 };
            [tt.x, tt.y, tt.z, w]
        })
        .collect()
}

/// Tangents around an axis (for brushed, spun metal).
pub fn radial_tangents(p: &[V3], n: &[V3], origin: V3, axis: V3) -> Vec<[f64; 4]> {
    let ax = axis.norm();
    (0..p.len())
        .map(|i| {
            let r = p[i] - origin;
            let mut t = ax.cross(r);
            t = t - n[i] * n[i].dot(t);
            if t.len() < 1e-12 {
                t = n[i].cross(if n[i].z.abs() < 0.9 { v3(0.0, 0.0, 1.0) } else { v3(1.0, 0.0, 0.0) });
            }
            let t = t.norm();
            [t.x, t.y, t.z, 1.0]
        })
        .collect()
}

/// Make a closed mesh manifold where two sheets touch along an edge or at a vertex (surface nets can pinch them
/// together): around each edge shared by more than two triangles, each triangle is paired with the next one met
/// turning into its own solid, then every vertex is copied once per fan of triangles joined through it. Returns the
/// index of the original vertex for every vertex of the result.
pub fn make_manifold(m: &mut TriMesh) -> Vec<u32> {
    // Triangles across each edge, with the edge's direction in that triangle.
    let mut edges: HashMap<(u32, u32), Vec<(u32, bool)>> = HashMap::new();
    for (f, t) in m.t.iter().enumerate() {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            edges.entry((a.min(b), a.max(b))).or_default().push((f as u32, a < b));
        }
    }
    let mut origin: Vec<u32> = (0..m.p.len() as u32).collect();
    if edges.values().all(|v| v.len() == 2) {
        // Edges are fine; vertices may still be pinched (handled below with the plain pairing).
    }
    // Which triangle continues each triangle's surface across each of its edges.
    let mut across: HashMap<(u32, u32, u32), u32> = HashMap::new();
    for (&(a, b), fs) in &edges {
        if fs.len() == 2 {
            across.insert((fs[0].0, a, b), fs[1].0);
            across.insert((fs[1].0, a, b), fs[0].0);
            continue;
        }
        let (pa, pb) = (m.p[a as usize], m.p[b as usize]);
        let e = (pb - pa).norm();
        let wing = |f: u32| {
            let t = m.t[f as usize];
            let c = t.iter().copied().find(|v| *v != a && *v != b).unwrap_or(a);
            let w = m.p[c as usize] - pa;
            (w - e * w.dot(e)).norm()
        };
        let normal = |f: u32| {
            let t = m.t[f as usize];
            (m.p[t[1] as usize] - m.p[t[0] as usize]).cross(m.p[t[2] as usize] - m.p[t[0] as usize]).norm()
        };
        let (fwd, back): (Vec<u32>, Vec<u32>) = (fs.iter().filter(|x| x.1).map(|x| x.0).collect(), fs.iter().filter(|x| !x.1).map(|x| x.0).collect());
        let mut used: HashSet<u32> = HashSet::new();
        for f in fwd {
            let (u, n) = (wing(f), normal(f));
            let v = (-n - e * (-n).dot(e)).norm();
            let best = back
                .iter()
                .copied()
                .filter(|g| !used.contains(g))
                .min_by(|g, h| {
                    let ang = |x: u32| {
                        let w = wing(x);
                        let t = w.dot(v).atan2(w.dot(u));
                        if t < 1e-9 {
                            t + std::f64::consts::TAU
                        } else {
                            t
                        }
                    };
                    ang(*g).total_cmp(&ang(*h))
                });
            if let Some(g) = best {
                used.insert(g);
                across.insert((f, a, b), g);
                across.insert((g, a, b), f);
            }
        }
    }
    // Split every vertex into one copy per fan.
    let mut vt: Vec<Vec<u32>> = vec![vec![]; m.p.len()];
    for (f, t) in m.t.iter().enumerate() {
        for &v in t {
            vt[v as usize].push(f as u32);
        }
    }
    let mut tris = m.t.clone();
    for v in 0..m.p.len() as u32 {
        let fs = &vt[v as usize];
        if fs.len() < 2 {
            continue;
        }
        let mut seen: HashSet<u32> = HashSet::new();
        let mut first = true;
        for &start in fs {
            if seen.contains(&start) {
                continue;
            }
            // Walk the fan through edges at v.
            let mut fan = vec![start];
            seen.insert(start);
            let mut k = 0;
            while k < fan.len() {
                let f = fan[k];
                k += 1;
                let t = m.t[f as usize];
                for &w in t.iter().filter(|w| **w != v) {
                    if let Some(&g) = across.get(&(f, v.min(w), v.max(w))) {
                        if fs.contains(&g) && seen.insert(g) {
                            fan.push(g);
                        }
                    }
                }
            }
            if first {
                first = false;
                continue;
            }
            let copy = m.p.len() as u32;
            m.p.push(m.p[v as usize]);
            origin.push(v);
            for f in fan {
                for x in tris[f as usize].iter_mut() {
                    if *x == v {
                        *x = copy;
                    }
                }
            }
        }
    }
    m.t = tris;
    origin
}
