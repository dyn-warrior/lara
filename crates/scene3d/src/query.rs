//! Measuring a model: the gap between two parts, a cross-section, the facts a CAD drawing would list (flat faces,
//! holes, symmetry, wall thickness), how every pair of parts meets (the contact graph) and a craftsmanship check.

use crate::math::{v3, V3};
use crate::mesh::mesh_node;
use crate::scene::Scene;
use crate::shape::Node;

fn grad(n: &Node, p: V3, e: f64) -> V3 {
    let g = |o: V3| n.eval(p + o).d - n.eval(p - o).d;
    v3(g(v3(e, 0.0, 0.0)), g(v3(0.0, e, 0.0)), g(v3(0.0, 0.0, e))).norm()
}

fn size_of(n: &Node) -> f64 {
    let (lo, hi) = crate::lang::extent(n);
    (hi - lo).len().max(1e-9)
}

/// The smallest distance between the surfaces of two parts; negative when they overlap (by about that much).
pub fn clearance(a: &Node, b: &Node) -> f64 {
    let (pa, _, _) = mesh_node(a, 56);
    let (pb, _, _) = mesh_node(b, 56);
    if pa.is_empty() || pb.is_empty() {
        return f64::MAX;
    }
    let e = size_of(a).min(size_of(b)) * 1e-4;
    // The best few starting points on each side, then slide along the surface towards the other part.
    let mut cands: Vec<(f64, V3, bool)> = pa.iter().map(|p| (b.eval(*p).d, *p, true)).chain(pb.iter().map(|p| (a.eval(*p).d, *p, false))).collect();
    cands.sort_by(|x, y| x.0.total_cmp(&y.0));
    let mut best = cands[0].0;
    for (_, start, on_a) in cands.into_iter().take(12) {
        let (own, other) = if on_a { (a, b) } else { (b, a) };
        let mut p = start;
        for _ in 0..40 {
            // Onto our own surface, then a step down the other part's distance.
            p = p - grad(own, p, e) * own.eval(p).d;
            let d = other.eval(p).d;
            best = best.min(d);
            let g = grad(other, p, e);
            let n = grad(own, p, e);
            let tangent = g - n * g.dot(n);
            let step = d.abs().max(e) * 0.5;
            if tangent.len() < 1e-6 {
                break;
            }
            p = p - tangent.norm() * step;
        }
        let d = other.eval(p - grad(own, p, e) * own.eval(p).d).d;
        best = best.min(d);
    }
    if best.abs() < 1e-12 {
        0.0
    } else {
        best
    }
}

/// A grid slice of a part at height z: the inside mask, its origin and cell size.
fn slice(n: &Node, z: f64, res: usize) -> (Vec<f64>, usize, usize, V3, f64) {
    let (lo, hi) = crate::lang::extent(n);
    let pad = (hi - lo).max_c() * 0.03 + 1e-6;
    let (lo, hi) = (lo - V3::splat(pad), hi + V3::splat(pad));
    let cell = (hi.x - lo.x).max(hi.y - lo.y) / res as f64;
    let (w, h) = (((hi.x - lo.x) / cell).ceil() as usize + 1, ((hi.y - lo.y) / cell).ceil() as usize + 1);
    let mut d = vec![0.0; w * h];
    for j in 0..h {
        for i in 0..w {
            d[j * w + i] = n.eval(v3(lo.x + i as f64 * cell, lo.y + j as f64 * cell, z)).d;
        }
    }
    (d, w, h, lo, cell)
}

/// Connected regions of cells where `inside(cell)` holds; returns (labels, count, regions touching the border).
fn regions(w: usize, h: usize, inside: impl Fn(usize) -> bool) -> (Vec<i32>, usize, Vec<bool>) {
    let mut label = vec![-1i32; w * h];
    let mut count = 0usize;
    let mut border = vec![];
    for start in 0..w * h {
        if label[start] >= 0 || !inside(start) {
            continue;
        }
        let mut stack = vec![start];
        label[start] = count as i32;
        let mut touches = false;
        while let Some(c) = stack.pop() {
            let (x, y) = (c % w, c / w);
            if x == 0 || y == 0 || x == w - 1 || y == h - 1 {
                touches = true;
            }
            let mut push = |nx: usize, ny: usize| {
                let k = ny * w + nx;
                if label[k] < 0 && inside(k) {
                    label[k] = count as i32;
                    stack.push(k);
                }
            };
            if x > 0 {
                push(x - 1, y);
            }
            if x + 1 < w {
                push(x + 1, y);
            }
            if y > 0 {
                push(x, y - 1);
            }
            if y + 1 < h {
                push(x, y + 1);
            }
        }
        border.push(touches);
        count += 1;
    }
    (label, count, border)
}

/// A cross-section at height z: how many closed outline loops it has and its area.
pub fn section(n: &Node, z: f64) -> (usize, f64) {
    let (d, w, h, _, cell) = slice(n, z, 320);
    let area: f64 = d.iter().map(|v| (0.5 - v / cell).clamp(0.0, 1.0)).sum::<f64>() * cell * cell;
    let (_, solids, _) = regions(w, h, |k| d[k] < 0.0);
    let (_, empties, border) = regions(w, h, |k| d[k] >= 0.0);
    let holes = (0..empties).filter(|i| !border[*i]).count();
    (solids + holes, area)
}

/// The holes in a slice: (centre, diameter of a circle of the same area).
fn holes_at(n: &Node, z: f64) -> Vec<(V3, f64)> {
    let (d, w, h, lo, cell) = slice(n, z, 200);
    let (label, count, border) = regions(w, h, |k| d[k] >= 0.0);
    let mut out = vec![];
    for r in 0..count {
        if border[r] {
            continue;
        }
        let cells: Vec<usize> = (0..w * h).filter(|k| label[*k] == r as i32).collect();
        let area = cells.len() as f64 * cell * cell;
        let (sx, sy) = cells.iter().fold((0.0, 0.0), |(a, b), k| (a + (k % w) as f64, b + (k / w) as f64));
        let c = v3(lo.x + sx / cells.len() as f64 * cell, lo.y + sy / cells.len() as f64 * cell, z);
        out.push((c, 2.0 * (area / std::f64::consts::PI).sqrt()));
    }
    out
}

/// Facts about a part for checking it like a CAD model: flat faces, holes, symmetry and wall thickness.
pub fn features(n: &Node, unit: &str) -> String {
    let (lo, hi) = crate::lang::extent(n);
    let size = (hi - lo).max_c().max(1e-9);
    let (pos, nrm, tris) = mesh_node(n, 72);
    if tris.is_empty() {
        return "no surface".into();
    }
    // Flat faces: triangles grouped by direction and offset.
    let mut planes: Vec<(V3, f64, f64)> = vec![];
    let mut total = 0.0;
    for t in &tris {
        let [a, b, c] = t.map(|i| pos[i as usize]);
        let cr = (b - a).cross(c - a);
        let area = cr.len() / 2.0;
        total += area;
        if area < 1e-18 {
            continue;
        }
        let fnrm = cr.norm();
        let off = fnrm.dot(a);
        match planes.iter_mut().find(|p| p.0.dot(fnrm) > 0.996 && (p.1 - off).abs() < size * 0.004) {
            Some(p) => p.2 += area,
            None => planes.push((fnrm, off, area)),
        }
    }
    planes.retain(|p| p.2 > total * 0.02);
    planes.sort_by(|a, b| b.2.total_cmp(&a.2));
    let name_of = |v: V3| {
        let axes = [(v3(0.0, 0.0, 1.0), "top"), (v3(0.0, 0.0, -1.0), "bottom"), (v3(0.0, -1.0, 0.0), "front"), (v3(0.0, 1.0, 0.0), "back"), (v3(-1.0, 0.0, 0.0), "left"), (v3(1.0, 0.0, 0.0), "right")];
        axes.iter().find(|(a, _)| a.dot(v) > 0.98).map(|(_, s)| s.to_string()).unwrap_or_else(|| format!("({:.2}, {:.2}, {:.2})", v.x, v.y, v.z))
    };
    let plane_list: Vec<String> = planes.iter().take(10).map(|p| format!("{} at {:.4}", name_of(p.0), p.1)).collect();
    // Holes through levels of the part.
    let mut bores: Vec<String> = vec![];
    let mut seen: Vec<(V3, f64)> = vec![];
    for k in 1..6 {
        let z = lo.z + (hi.z - lo.z) * k as f64 / 6.0;
        for (c, dia) in holes_at(n, z) {
            if seen.iter().any(|(s, d)| (s.x - c.x).hypot(s.y - c.y) < size * 0.02 && (d - dia).abs() < size * 0.02) {
                continue;
            }
            seen.push((c, dia));
            bores.push(format!("bore d={dia:.4} at ({:.3}, {:.3}) z={z:.3}", c.x, c.y));
        }
    }
    // Bosses: separate solid islands in a slice near the top.
    let (d, w, h, _, _) = slice(n, lo.z + (hi.z - lo.z) * 0.9, 160);
    let (_, islands, _) = regions(w, h, |k| d[k] < 0.0);
    // Mirror symmetry about the centre planes.
    let c = (lo + hi) / 2.0;
    let mut sym = vec![];
    for (axis, name) in [(0usize, "x"), (1, "y"), (2, "z")] {
        let mut worst: f64 = 0.0;
        for i in 0..400 {
            let r = |s: u64| {
                let mut x = (i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ s.wrapping_mul(0xD6E8_FEB8_6659_FD93);
                x ^= x >> 29;
                x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
                (x >> 11) as f64 / (1u64 << 53) as f64
            };
            let p = lo + (hi - lo).mul(v3(r(1), r(2), r(3)));
            let mut q = p;
            match axis {
                0 => q.x = 2.0 * c.x - p.x,
                1 => q.y = 2.0 * c.y - p.y,
                _ => q.z = 2.0 * c.z - p.z,
            }
            worst = worst.max((n.eval(p).d - n.eval(q).d).abs());
        }
        if worst < size * 0.004 {
            sym.push(name);
        }
    }
    // Wall thickness: from surface points straight inwards to the far side.
    let mut thick = vec![];
    let step = (pos.len() / 300).max(1);
    for i in (0..pos.len()).step_by(step) {
        let (p, nn) = (pos[i], nrm[i]);
        let mut t = size * 1e-3;
        let mut inside_seen = false;
        for _ in 0..200 {
            let d = n.eval(p - nn * t).d;
            if d < 0.0 {
                inside_seen = true;
                t += (-d).max(size * 2e-4);
            } else {
                break;
            }
            if t > size * 2.0 {
                break;
            }
        }
        if inside_seen {
            thick.push(t);
        }
    }
    thick.sort_by(|a, b| a.total_cmp(b));
    let wall = if thick.is_empty() { "wall: n/a".to_string() } else { format!("wall min {:.4} median {:.4} {unit}", thick[thick.len() / 20], thick[thick.len() / 2]) };
    format!(
        "planes: {} [{}]; {}; islands near top: {}; symmetric about: {}; {}",
        planes.len(),
        plane_list.join(", "),
        if bores.is_empty() { "no holes".into() } else { bores.join("; ") },
        islands,
        if sym.is_empty() { "none".into() } else { sym.join(", ") },
        wall
    )
}

/// How two parts meet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Contact {
    Intersecting,
    Contact,
    NearGap,
    Disjoint,
}

impl Contact {
    pub fn word(self) -> &'static str {
        match self {
            Contact::Intersecting => "INTERSECTING",
            Contact::Contact => "CONTACT",
            Contact::NearGap => "NEAR_GAP",
            Contact::Disjoint => "DISJOINT",
        }
    }
}

/// One finding of the craftsmanship check.
#[derive(Clone, Debug)]
pub struct Finding {
    pub level: &'static str,
    pub part: String,
    pub code: &'static str,
    pub message: String,
}

pub struct LintReport {
    pub findings: Vec<Finding>,
    /// (a, b, kind, distance)
    pub contacts: Vec<(String, String, Contact, f64)>,
    pub tolerance: f64,
}

impl LintReport {
    pub fn text(&self, report_disjoint: bool, unit: &str) -> String {
        let mut out = vec![];
        for f in &self.findings {
            out.push(format!("LINT [{}] {} {}: {}", f.level, f.code, f.part, f.message));
        }
        if self.findings.is_empty() {
            out.push("LINT ok: nothing to fix.".into());
        }
        out.push(format!("CONTACT GRAPH (tolerance {:.6} {unit}):", self.tolerance));
        let mut shown = 0;
        for (a, b, k, d) in &self.contacts {
            if *k == Contact::Disjoint && !report_disjoint {
                continue;
            }
            shown += 1;
            out.push(format!("  {a} - {b}: {} ({d:+.6} {unit})", k.word()));
        }
        if shown == 0 {
            out.push("  (no parts touch or nearly touch)".into());
        }
        out.join("\n")
    }

    pub fn json(&self) -> serde_json::Value {
        serde_json::json!({
            "findings": self.findings.iter().map(|f| serde_json::json!({ "level": f.level, "part": f.part, "code": f.code, "message": f.message })).collect::<Vec<_>>(),
            "contacts": self.contacts.iter().map(|(a, b, k, d)| serde_json::json!({ "a": a, "b": b, "kind": k.word(), "distance": d })).collect::<Vec<_>>(),
            "tolerance": self.tolerance,
        })
    }
}

/// The deterministic craftsmanship check and the contact graph. Profiles: "general", "mechanical", "print".
pub fn lint(scene: &Scene, profile: &str, tolerance: Option<f64>) -> LintReport {
    let objs: Vec<(usize, Node, V3, f64)> = scene.at(0.0).into_iter().map(|(i, n, c, r)| (i, n.optimize(), c, r)).collect();
    let ext: Vec<(V3, V3)> = objs.iter().map(|o| crate::lang::extent(&o.1)).collect();
    let (mut glo, mut ghi) = (V3::splat(f64::MAX), V3::splat(f64::MIN));
    for (lo, hi) in &ext {
        glo = glo.min(*lo);
        ghi = ghi.max(*hi);
    }
    let diag = (ghi - glo).len().max(1e-9);
    let tol = tolerance.unwrap_or(5e-4 * diag);
    let mut contacts = vec![];
    let mut touching = vec![false; objs.len()];
    for i in 0..objs.len() {
        for j in i + 1..objs.len() {
            let ((_, a, ca, ra), (_, b, cb, rb)) = (&objs[i], &objs[j]);
            let far = (*ca - *cb).len() - ra - rb;
            let (kind, d) = if far > 20.0 * tol {
                (Contact::Disjoint, far)
            } else {
                let d = clearance(a, b);
                let k = if d < -tol {
                    Contact::Intersecting
                } else if d <= tol {
                    Contact::Contact
                } else if d <= 20.0 * tol {
                    Contact::NearGap
                } else {
                    Contact::Disjoint
                };
                (k, d)
            };
            if matches!(kind, Contact::Intersecting | Contact::Contact) {
                touching[i] = true;
                touching[j] = true;
            }
            contacts.push((scene.objects[objs[i].0].name.clone(), scene.objects[objs[j].0].name.clone(), kind, d));
        }
    }
    let unit = &scene.unit.0;
    let metres = scene.unit.1;
    let mut findings = vec![];
    let mut add = |level: &'static str, part: &str, code: &'static str, message: String| findings.push(Finding { level, part: part.to_string(), code, message });
    for (k, (i, node, _, _)) in objs.iter().enumerate() {
        let ob = &scene.objects[*i];
        let (lo, hi) = ext[k];
        let size = hi - lo;
        // Floating: touches nothing and is above the lowest point of the scene.
        if !touching[k] && lo.z > glo.z + tol && objs.len() > 1 {
            add("WARN", &ob.name, "FLOATING", format!("touches no other part and hangs {:.4} {unit} above the ground; rest it on something (.rest_on(part)) or join it", lo.z - glo.z));
        }
        if ob.material == 0 && node.eval((lo + hi) / 2.0).mat == usize::MAX {
            add("INFO", &ob.name, "NO_MATERIAL", "has no material; give it one with .material(...)".into());
        }
        let softened = ob.opts.tags.iter().any(|t| ["soften", "round", "smooth_surface", "smooth"].contains(&t.as_str())) || matches!(node, Node::Box(_, r) if *r > 0.0);
        let boxy = ob.opts.tags.iter().any(|t| ["block", "raise_outline", "cylinder", "hollow_cylinder", "gear"].contains(&t.as_str()));
        if boxy && !softened && profile != "print" {
            add("INFO", &ob.name, "RAZOR_EDGES", format!("edges are perfectly sharp; real objects are softened: soften(all, {:.4}) (about 1-2% of its size)", size.max_c() * 0.015));
        }
        if size.max_c() < diag * 0.004 {
            add("WARN", &ob.name, "TINY", format!("is only {:.5} {unit} across, too small to see or make", size.max_c()));
        }
        // Thin walls.
        let min_wall = match profile {
            "print" => 0.0008 / metres,
            "mechanical" => 0.001 / metres,
            _ => diag * 0.002,
        };
        let f = features(node, unit);
        if let Some(w) = f.split("wall min ").nth(1).and_then(|s| s.split_whitespace().next()).and_then(|s| s.parse::<f64>().ok()) {
            if w < min_wall {
                add("WARN", &ob.name, "THIN_WALL", format!("has walls about {w:.4} {unit} thick (below {min_wall:.4} {unit})"));
            }
        }
        if profile == "print" {
            if lo.z < -tol {
                add("WARN", &ob.name, "BELOW_BED", format!("goes {:.4} {unit} below z = 0 (the print bed)", -lo.z));
            }
            let mm = size.max_c() * metres * 1000.0;
            if mm > 300.0 {
                add("WARN", &ob.name, "TOO_BIG", format!("is {mm:.0} mm across; most printers build up to about 250-300 mm"));
            }
            // Overhangs: downward faces steeper than 45 degrees that are not on the bottom.
            let (pos, _, tris) = mesh_node(node, 64);
            let (mut over, mut total) = (0.0, 0.0);
            for t in &tris {
                let [a, b, c] = t.map(|q| pos[q as usize]);
                let cr = (b - a).cross(c - a);
                let area = cr.len() / 2.0;
                total += area;
                let nz = cr.norm().z;
                let zmin = a.z.min(b.z).min(c.z);
                if nz < -std::f64::consts::FRAC_1_SQRT_2 && zmin > lo.z + size.z * 0.02 {
                    over += area;
                }
            }
            if total > 0.0 && over / total > 0.01 {
                add("WARN", &ob.name, "OVERHANG", format!("{:.0}% of its surface overhangs more than 45 degrees; it needs supports or a new orientation", over / total * 100.0));
            }
        }
        if profile == "mechanical" && ob.opts.tags.iter().any(|t| t == "cut") && !softened {
            add("INFO", &ob.name, "SHARP_INSIDE_CORNERS", "has cuts with sharp inside corners (stress raisers); give the cut smooth= or soften the part".into());
        }
    }
    for (a, b, k, d) in &contacts {
        match k {
            Contact::Intersecting => add("WARN", &format!("{a}+{b}"), "INTERSECTING", format!("{a} and {b} overlap by {:.5} {unit}; join them with plus() or move them apart", -d)),
            Contact::NearGap => add("WARN", &format!("{a}+{b}"), "NEAR_GAP", format!("{a} and {b} almost touch (gap {d:.5} {unit}); close the gap or open it up")),
            _ => {}
        }
    }
    LintReport { findings, contacts, tolerance: tol }
}
