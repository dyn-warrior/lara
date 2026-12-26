//! Reading meshes made elsewhere (.glb, .obj, .stl) so they can be measured, rendered and combined with built parts:
//! the triangles are read (glTF node transforms baked in, Y-up turned to Z-up, metres turned to the model's unit),
//! welded, and sampled into a distance field (nearest triangle through a bounding-volume tree; inside found by
//! flooding the outside from the edges of the grid).

use crate::fields::{triangle_distance, Grid};
use crate::math::{v3, V3};
use crate::meshops::{weld, TriMesh};
use crate::shape::Node;
use std::sync::Arc;

const MAX_BYTES: u64 = 32 * 1024 * 1024;
const MAX_FACES: usize = 200_000;
const MAX_INSTANCES: usize = 4096;
const MAX_VISITS: usize = 16_384;

/// Read a mesh file. `yup`: turn Y-up into Z-up (default: yes for .glb, no for .obj and .stl). Model units: glTF
/// is in metres and is divided by `unit_m`; OBJ and STL are taken as they are.
pub fn read_mesh(path: &std::path::Path, yup: Option<bool>, unit_m: f64) -> Result<TriMesh, String> {
    let len = std::fs::metadata(path).map_err(|e| format!("cannot read {} ({e})", path.display()))?.len();
    if len > MAX_BYTES {
        return Err(format!("{} is {} MB; the limit is 32 MB", path.display(), len / 1024 / 1024));
    }
    let bytes = std::fs::read(path).map_err(|e| format!("cannot read {} ({e})", path.display()))?;
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    let (mut p, t, default_yup, scale) = match ext.as_str() {
        "glb" => {
            let (p, t) = glb(&bytes)?;
            (p, t, true, 1.0 / unit_m.max(1e-12))
        }
        "obj" => {
            let (p, t) = obj(&String::from_utf8_lossy(&bytes))?;
            (p, t, false, 1.0)
        }
        "stl" => {
            let (p, t) = stl(&bytes)?;
            (p, t, false, 1.0)
        }
        _ => return Err("load reads .glb, .obj and .stl files".into()),
    };
    if t.len() > MAX_FACES {
        return Err(format!("{} has {} triangles; the limit is {MAX_FACES}", path.display(), t.len()));
    }
    if yup.unwrap_or(default_yup) {
        for v in p.iter_mut() {
            *v = v3(v.x, -v.z, v.y);
        }
    }
    for v in p.iter_mut() {
        *v = *v * scale;
    }
    let (mut lo, mut hi) = (V3::splat(f64::MAX), V3::splat(f64::MIN));
    for v in &p {
        lo = lo.min(*v);
        hi = hi.max(*v);
    }
    let m = weld(&p, &t, ((hi - lo).len() * 1e-7).max(1e-12));
    if m.t.is_empty() {
        return Err(format!("{} has no triangles", path.display()));
    }
    Ok(m)
}

fn mat4_mul(a: &[f64; 16], b: &[f64; 16]) -> [f64; 16] {
    // Column-major, as glTF.
    let mut r = [0.0; 16];
    for c in 0..4 {
        for rr in 0..4 {
            r[c * 4 + rr] = (0..4).map(|k| a[k * 4 + rr] * b[c * 4 + k]).sum();
        }
    }
    r
}

fn trs(t: [f64; 3], q: [f64; 4], s: [f64; 3]) -> [f64; 16] {
    let [x, y, z, w] = q;
    let r = [
        1.0 - 2.0 * (y * y + z * z),
        2.0 * (x * y + z * w),
        2.0 * (x * z - y * w),
        2.0 * (x * y - z * w),
        1.0 - 2.0 * (x * x + z * z),
        2.0 * (y * z + x * w),
        2.0 * (x * z + y * w),
        2.0 * (y * z - x * w),
        1.0 - 2.0 * (x * x + y * y),
    ];
    [r[0] * s[0], r[1] * s[0], r[2] * s[0], 0.0, r[3] * s[1], r[4] * s[1], r[5] * s[1], 0.0, r[6] * s[2], r[7] * s[2], r[8] * s[2], 0.0, t[0], t[1], t[2], 1.0]
}

fn apply(m: &[f64; 16], p: V3) -> V3 {
    v3(m[0] * p.x + m[4] * p.y + m[8] * p.z + m[12], m[1] * p.x + m[5] * p.y + m[9] * p.z + m[13], m[2] * p.x + m[6] * p.y + m[10] * p.z + m[14])
}

fn glb(b: &[u8]) -> Result<(Vec<V3>, Vec<[u32; 3]>), String> {
    let u32_at = |o: usize| b.get(o..o + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]) as usize);
    if b.len() < 20 || &b[0..4] != b"glTF" {
        return Err("not a binary glTF (.glb) file".into());
    }
    let jlen = u32_at(12).ok_or("bad glb header")?;
    if b.get(16..20) != Some(b"JSON") {
        return Err("the glb has no JSON chunk".into());
    }
    let json: serde_json::Value = serde_json::from_slice(b.get(20..20 + jlen).ok_or("bad glb JSON chunk")?).map_err(|e| format!("bad glb JSON ({e})"))?;
    let bin_at = 20 + jlen;
    let bin: &[u8] = match (u32_at(bin_at), b.get(bin_at + 4..bin_at + 8)) {
        (Some(n), Some(tag)) if tag == b"BIN\0" => b.get(bin_at + 8..bin_at + 8 + n).ok_or("bad glb BIN chunk")?,
        _ => &[],
    };
    let accessor = |i: usize| -> Result<(Vec<f64>, usize, usize), String> {
        let a = &json["accessors"][i];
        let count = a["count"].as_u64().ok_or("accessor without count")? as usize;
        let comps = match a["type"].as_str() {
            Some("SCALAR") => 1,
            Some("VEC2") => 2,
            Some("VEC3") => 3,
            Some("VEC4") => 4,
            _ => return Err("unsupported accessor type".into()),
        };
        let ct = a["componentType"].as_u64().unwrap_or(5126);
        let size = match ct {
            5120 | 5121 => 1,
            5122 | 5123 => 2,
            _ => 4,
        };
        let view = &json["bufferViews"][a["bufferView"].as_u64().ok_or("sparse or empty accessors are not supported")? as usize];
        let off = view["byteOffset"].as_u64().unwrap_or(0) as usize + a["byteOffset"].as_u64().unwrap_or(0) as usize;
        let stride = view["byteStride"].as_u64().map(|s| s as usize).unwrap_or(comps * size);
        let mut out = Vec::with_capacity(count * comps);
        for e in 0..count {
            for c in 0..comps {
                let o = off + e * stride + c * size;
                let s = bin.get(o..o + size).ok_or("accessor reaches past the buffer")?;
                out.push(match ct {
                    5126 => f32::from_le_bytes([s[0], s[1], s[2], s[3]]) as f64,
                    5125 => u32::from_le_bytes([s[0], s[1], s[2], s[3]]) as f64,
                    5123 => u16::from_le_bytes([s[0], s[1]]) as f64,
                    5122 => i16::from_le_bytes([s[0], s[1]]) as f64,
                    5121 => s[0] as f64,
                    _ => s[0] as i8 as f64,
                });
            }
        }
        Ok((out, count, comps))
    };
    let mut pos = vec![];
    let mut tris = vec![];
    let mut visits = 0usize;
    let mut instances = 0usize;
    let roots: Vec<usize> = match json["scenes"][json["scene"].as_u64().unwrap_or(0) as usize]["nodes"].as_array() {
        Some(a) => a.iter().filter_map(|v| v.as_u64().map(|x| x as usize)).collect(),
        None => (0..json["nodes"].as_array().map(|a| a.len()).unwrap_or(0)).collect(),
    };
    let mut stack: Vec<(usize, [f64; 16])> = roots.into_iter().map(|r| (r, trs([0.0; 3], [0.0, 0.0, 0.0, 1.0], [1.0; 3]))).collect();
    while let Some((ni, parent)) = stack.pop() {
        visits += 1;
        if visits > MAX_VISITS {
            return Err("the glb has too many nodes (over 16384 visits)".into());
        }
        let node = &json["nodes"][ni];
        let name = node["name"].as_str().unwrap_or("");
        // Collision and lower-detail helpers are not part of the visible model.
        let lod = name.rfind("_LOD").and_then(|i| name[i + 4..].parse::<u32>().ok()).map(|n| n >= 1).unwrap_or(false);
        if name.starts_with("UCX_") || lod {
            continue;
        }
        let local = if let Some(m) = node["matrix"].as_array() {
            let mut a = [0.0; 16];
            for (k, v) in m.iter().take(16).enumerate() {
                a[k] = v.as_f64().unwrap_or(0.0);
            }
            a
        } else {
            let f = |k: &str, d: &[f64]| -> Vec<f64> { node[k].as_array().map(|a| a.iter().map(|v| v.as_f64().unwrap_or(0.0)).collect()).unwrap_or_else(|| d.to_vec()) };
            let (t, r, s) = (f("translation", &[0.0; 3]), f("rotation", &[0.0, 0.0, 0.0, 1.0]), f("scale", &[1.0; 3]));
            trs([t[0], t[1], t[2]], [r[0], r[1], r[2], r[3]], [s[0], s[1], s[2]])
        };
        let world = mat4_mul(&parent, &local);
        if let Some(mi) = node["mesh"].as_u64() {
            // GPU instancing: one copy per instance transform.
            let mut copies = vec![world];
            if let Some(inst) = node["extensions"]["EXT_mesh_gpu_instancing"]["attributes"].as_object() {
                let get = |k: &str| inst.get(k).and_then(|v| v.as_u64()).map(|i| accessor(i as usize)).transpose();
                let (t, r, s) = (get("TRANSLATION")?, get("ROTATION")?, get("SCALE")?);
                let n = t.as_ref().map(|x| x.1).or(r.as_ref().map(|x| x.1)).or(s.as_ref().map(|x| x.1)).unwrap_or(0);
                if n > 0 {
                    copies = (0..n)
                        .map(|i| {
                            let tt = t.as_ref().map(|x| [x.0[i * 3], x.0[i * 3 + 1], x.0[i * 3 + 2]]).unwrap_or([0.0; 3]);
                            let rr = r.as_ref().map(|x| [x.0[i * 4], x.0[i * 4 + 1], x.0[i * 4 + 2], x.0[i * 4 + 3]]).unwrap_or([0.0, 0.0, 0.0, 1.0]);
                            let ss = s.as_ref().map(|x| [x.0[i * 3], x.0[i * 3 + 1], x.0[i * 3 + 2]]).unwrap_or([1.0; 3]);
                            mat4_mul(&world, &trs(tt, rr, ss))
                        })
                        .collect();
                }
            }
            instances += copies.len();
            if instances > MAX_INSTANCES {
                return Err("the glb has too many mesh instances (over 4096)".into());
            }
            for prim in json["meshes"][mi as usize]["primitives"].as_array().cloned().unwrap_or_default() {
                if prim["mode"].as_u64().unwrap_or(4) != 4 {
                    continue;
                }
                let Some(pa) = prim["attributes"]["POSITION"].as_u64() else { continue };
                let (p, count, _) = accessor(pa as usize)?;
                let idx: Vec<u32> = match prim["indices"].as_u64() {
                    Some(i) => accessor(i as usize)?.0.into_iter().map(|x| x as u32).collect(),
                    None => (0..count as u32).collect(),
                };
                for m in &copies {
                    let base = pos.len() as u32;
                    for k in 0..count {
                        pos.push(apply(m, v3(p[k * 3], p[k * 3 + 1], p[k * 3 + 2])));
                    }
                    for c in idx.chunks(3) {
                        if c.len() == 3 && (c[0] as usize) < count && (c[1] as usize) < count && (c[2] as usize) < count {
                            tris.push([base + c[0], base + c[1], base + c[2]]);
                        }
                    }
                    if tris.len() > MAX_FACES {
                        return Err(format!("the glb has over {MAX_FACES} triangles"));
                    }
                }
            }
        }
        if let Some(children) = node["children"].as_array() {
            for c in children.iter().filter_map(|v| v.as_u64()) {
                stack.push((c as usize, world));
            }
        }
    }
    Ok((pos, tris))
}

fn obj(s: &str) -> Result<(Vec<V3>, Vec<[u32; 3]>), String> {
    let mut pos = vec![];
    let mut tris = vec![];
    for line in s.lines() {
        let mut it = line.split_whitespace();
        match it.next() {
            Some("v") => {
                let c: Vec<f64> = it.take(3).filter_map(|x| x.parse().ok()).collect();
                if c.len() == 3 {
                    pos.push(v3(c[0], c[1], c[2]));
                }
            }
            Some("f") => {
                let idx: Vec<u32> = it
                    .filter_map(|w| w.split('/').next().and_then(|x| x.parse::<i64>().ok()))
                    .map(|i| if i < 0 { (pos.len() as i64 + i) as u32 } else { (i - 1) as u32 })
                    .collect();
                for k in 1..idx.len().saturating_sub(1) {
                    tris.push([idx[0], idx[k], idx[k + 1]]);
                }
            }
            _ => {}
        }
    }
    if tris.iter().any(|t| t.iter().any(|&i| i as usize >= pos.len())) {
        return Err("the obj refers to vertices it does not have".into());
    }
    Ok((pos, tris))
}

fn stl(b: &[u8]) -> Result<(Vec<V3>, Vec<[u32; 3]>), String> {
    let binary = b.len() >= 84 && {
        let n = u32::from_le_bytes([b[80], b[81], b[82], b[83]]) as usize;
        84 + n * 50 == b.len()
    };
    let mut pos = vec![];
    if binary {
        let n = u32::from_le_bytes([b[80], b[81], b[82], b[83]]) as usize;
        for i in 0..n {
            let o = 84 + i * 50 + 12;
            for k in 0..3 {
                let f = |j: usize| {
                    let q = o + k * 12 + j * 4;
                    f32::from_le_bytes([b[q], b[q + 1], b[q + 2], b[q + 3]]) as f64
                };
                pos.push(v3(f(0), f(1), f(2)));
            }
        }
    } else {
        for line in String::from_utf8_lossy(b).lines() {
            let mut it = line.split_whitespace();
            if it.next() == Some("vertex") {
                let c: Vec<f64> = it.take(3).filter_map(|x| x.parse().ok()).collect();
                if c.len() == 3 {
                    pos.push(v3(c[0], c[1], c[2]));
                }
            }
        }
    }
    let tris = (0..pos.len() as u32 / 3).map(|i| [3 * i, 3 * i + 1, 3 * i + 2]).collect();
    Ok((pos, tris))
}

// ---------------------------------------------------------------------------------------------
// Distance field

struct Bvh {
    lo: Vec<V3>,
    hi: Vec<V3>,
    /// For a leaf: (start, count) into `order`; for an inner node: (left, right) with count 0.
    kids: Vec<(u32, u32, u32)>,
    order: Vec<u32>,
}

impl Bvh {
    fn build(m: &TriMesh) -> Bvh {
        let cent: Vec<V3> = m.t.iter().map(|t| (m.p[t[0] as usize] + m.p[t[1] as usize] + m.p[t[2] as usize]) / 3.0).collect();
        let mut b = Bvh { lo: vec![], hi: vec![], kids: vec![], order: (0..m.t.len() as u32).collect() };
        fn node(b: &mut Bvh, m: &TriMesh, cent: &[V3], start: usize, end: usize) -> u32 {
            let (mut lo, mut hi) = (V3::splat(f64::MAX), V3::splat(f64::MIN));
            for &f in &b.order[start..end] {
                for &v in &m.t[f as usize] {
                    lo = lo.min(m.p[v as usize]);
                    hi = hi.max(m.p[v as usize]);
                }
            }
            let id = b.lo.len() as u32;
            b.lo.push(lo);
            b.hi.push(hi);
            b.kids.push((start as u32, (end - start) as u32, 1));
            if end - start <= 8 {
                return id;
            }
            let ext = hi - lo;
            let axis = if ext.x >= ext.y && ext.x >= ext.z { 0 } else if ext.y >= ext.z { 1 } else { 2 };
            let key = |f: &u32| {
                let c = cent[*f as usize];
                [c.x, c.y, c.z][axis]
            };
            b.order[start..end].sort_by(|x, y| key(x).total_cmp(&key(y)));
            let mid = (start + end) / 2;
            let l = node(b, m, cent, start, mid);
            let r = node(b, m, cent, mid, end);
            b.kids[id as usize] = (l, r, 0);
            id
        }
        if !m.t.is_empty() {
            node(&mut b, m, &cent, 0, m.t.len());
        }
        b
    }

    /// Distance to the nearest triangle and that triangle.
    fn nearest(&self, m: &TriMesh, p: V3) -> (f64, u32) {
        let mut best = (f64::MAX, 0u32);
        let mut stack = vec![0u32];
        let box_d = |i: u32| {
            let (lo, hi) = (self.lo[i as usize], self.hi[i as usize]);
            let q = (lo - p).max(p - hi).max(V3::ZERO);
            q.len()
        };
        while let Some(i) = stack.pop() {
            if box_d(i) >= best.0 {
                continue;
            }
            let (a, b, leaf) = self.kids[i as usize];
            if leaf == 1 {
                for &f in &self.order[a as usize..(a + b) as usize] {
                    let t = m.t[f as usize];
                    let d = triangle_distance(p, m.p[t[0] as usize], m.p[t[1] as usize], m.p[t[2] as usize]);
                    if d < best.0 {
                        best = (d, f);
                    }
                }
            } else {
                let (da, db) = (box_d(a), box_d(b));
                if da < db {
                    stack.push(b);
                    stack.push(a);
                } else {
                    stack.push(a);
                    stack.push(b);
                }
            }
        }
        best
    }
}

/// A sampled distance field for a mesh, about `res` cells along its longest side.
pub fn mesh_field(m: &TriMesh, res: usize) -> Grid {
    let bvh = Bvh::build(m);
    let (mut lo, mut hi) = (V3::splat(f64::MAX), V3::splat(f64::MIN));
    for v in &m.p {
        lo = lo.min(*v);
        hi = hi.max(*v);
    }
    let pad = (hi - lo).max_c() * 0.05 + 1e-6;
    let (lo, hi) = (lo - V3::splat(pad), hi + V3::splat(pad));
    let cell = (hi - lo).max_c() / res as f64;
    let n = [((hi.x - lo.x) / cell).ceil() as usize + 1, ((hi.y - lo.y) / cell).ceil() as usize + 1, ((hi.z - lo.z) / cell).ceil() as usize + 1];
    let total = n[0] * n[1] * n[2];
    let mut d = vec![0f32; total];
    let mut near_sign = vec![0i8; total];
    let fnorm: Vec<V3> = m.t.iter().map(|t| (m.p[t[1] as usize] - m.p[t[0] as usize]).cross(m.p[t[2] as usize] - m.p[t[0] as usize]).norm()).collect();
    let threads = std::thread::available_parallelism().map(|x| x.get()).unwrap_or(4);
    let per = total.div_ceil(threads).max(1);
    std::thread::scope(|sc| {
        for (g, (dc, sc2)) in d.chunks_mut(per).zip(near_sign.chunks_mut(per)).enumerate() {
            let (bvh, fnorm) = (&bvh, &fnorm);
            sc.spawn(move || {
                for (k, (v, s)) in dc.iter_mut().zip(sc2.iter_mut()).enumerate() {
                    let idx = g * per + k;
                    let (i, j, kk) = (idx % n[0], (idx / n[0]) % n[1], idx / (n[0] * n[1]));
                    let p = lo + v3(i as f64, j as f64, kk as f64) * cell;
                    let (dist, f) = bvh.nearest(m, p);
                    *v = dist as f32;
                    let t = m.t[f as usize];
                    *s = if (p - m.p[t[0] as usize]).dot(fnorm[f as usize]) >= 0.0 { 1 } else { -1 };
                }
            });
        }
    });
    // Outside: everything reachable from the grid's edge without passing within a cell of the surface.
    let idx = |i: usize, j: usize, k: usize| (k * n[1] + j) * n[0] + i;
    let mut outside = vec![false; total];
    let mut stack = vec![];
    let band = (cell * 0.9) as f32;
    for k in 0..n[2] {
        for j in 0..n[1] {
            for i in 0..n[0] {
                if (i == 0 || j == 0 || k == 0 || i == n[0] - 1 || j == n[1] - 1 || k == n[2] - 1) && d[idx(i, j, k)] > band {
                    outside[idx(i, j, k)] = true;
                    stack.push((i, j, k));
                }
            }
        }
    }
    while let Some((i, j, k)) = stack.pop() {
        let mut go = |a: usize, b: usize, c: usize| {
            let q = idx(a, b, c);
            if !outside[q] && d[q] > band {
                outside[q] = true;
                stack.push((a, b, c));
            }
        };
        if i > 0 {
            go(i - 1, j, k);
        }
        if i + 1 < n[0] {
            go(i + 1, j, k);
        }
        if j > 0 {
            go(i, j - 1, k);
        }
        if j + 1 < n[1] {
            go(i, j + 1, k);
        }
        if k > 0 {
            go(i, j, k - 1);
        }
        if k + 1 < n[2] {
            go(i, j, k + 1);
        }
    }
    for q in 0..total {
        let inside = if d[q] > band { !outside[q] } else { near_sign[q] < 0 };
        if inside {
            d[q] = -d[q];
        }
    }
    Grid { lo, cell, n, d }
}

/// A mesh file as a shape.
pub fn load_node(path: &std::path::Path, yup: Option<bool>, unit_m: f64) -> Result<Node, String> {
    let m = read_mesh(path, yup, unit_m)?;
    let res = if m.t.len() > 50_000 { 128 } else { 96 };
    Ok(Node::Grid(Arc::new(mesh_field(&m, res))))
}

/// A report on a mesh file: counts, the solid checks, size.
pub fn inspect_file(path: &std::path::Path, unit: &str, yup: Option<bool>) -> Result<(String, serde_json::Value), String> {
    let (sym, m_per) = crate::scene::unit_named(unit).ok_or(format!("unknown unit {unit}"))?;
    let m = read_mesh(path, yup, m_per)?;
    let inv = crate::meshops::invariants(&m);
    let size = inv.hi - inv.lo;
    let text = format!(
        "{}: {} ok={}\nbbox [{:.4}, {:.4}, {:.4}] .. [{:.4}, {:.4}, {:.4}] {sym}, size {:.4} x {:.4} x {:.4} {sym}, {} piece(s)",
        path.display(),
        inv.line(),
        inv.ok(),
        inv.lo.x,
        inv.lo.y,
        inv.lo.z,
        inv.hi.x,
        inv.hi.y,
        inv.hi.z,
        size.x,
        size.y,
        size.z,
        inv.components
    );
    let json = serde_json::json!({
        "file": path.display().to_string(), "unit": sym, "verts": inv.verts, "faces": inv.faces, "watertight": inv.watertight,
        "non_manifold_edges": inv.non_manifold_edges, "boundary_edges": inv.boundary_edges, "genus": inv.genus, "volume": inv.volume,
        "area": inv.area, "components": inv.components, "ok": inv.ok(), "bbox": [[inv.lo.x, inv.lo.y, inv.lo.z], [inv.hi.x, inv.hi.y, inv.hi.z]],
    });
    Ok((text, json))
}
