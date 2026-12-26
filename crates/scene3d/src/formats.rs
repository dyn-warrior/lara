//! Export: parts are meshed (once per distinct shape, so repeated parts share one mesh), reduced, given normals,
//! UVs, tangents and vertex colours as each part asks, placed under their group and pivot, and written as glTF
//! (.glb), Wavefront (.obj + .mtl), STL, 3MF, STEP (AP214), an SVG three-view drawing, a PNG picture, or a Blender
//! file (through a Blender on this computer).

use crate::math::{v3, M3, V3};
use crate::meshops::{self, TriMesh};
use crate::scene::{Decal, Pivot, Scene, Tangents};
use crate::shape::Node;
use std::collections::HashMap;

#[derive(Clone, Debug)]
pub struct ExportOptions {
    /// Every part (otherwise only `part`, or the part changed last).
    pub scene_all: bool,
    pub part: Option<String>,
    /// Mesh cells along a part's longest side.
    pub detail: usize,
    /// Auto-smooth angle for parts that set none (None: the scene's).
    pub smooth: Option<f64>,
    /// Pivot for parts that set none (None: the scene's).
    pub pivot: Option<Pivot>,
    pub t: f64,
    /// Flat areas are merged into larger triangles while the surface moves less than this fraction of the part's
    /// size (0 keeps every triangle of the meshing).
    pub simplify: f64,
}

impl Default for ExportOptions {
    fn default() -> Self {
        ExportOptions { scene_all: true, part: None, detail: 160, smooth: None, pivot: None, t: 0.0, simplify: 2e-4 }
    }
}

/// One mesh ready to write (in its own space).
pub struct PartMesh {
    pub pos: Vec<V3>,
    pub nrm: Vec<V3>,
    pub uv: Option<Vec<[f64; 2]>>,
    pub tan: Option<Vec<[f64; 4]>>,
    pub col: Option<Vec<[f64; 4]>>,
    /// Triangles per material.
    pub prims: Vec<(usize, Vec<[u32; 3]>)>,
    /// Vertex colours replace the material colour (the material is written white).
    pub white: bool,
    /// The checks on the welded mesh.
    pub inv: meshops::Invariants,
}

/// A part placed in the world: which mesh, and how it is moved there.
pub struct Placed {
    pub name: String,
    pub group: Option<String>,
    pub mesh: usize,
    pub t: V3,
    /// World from local rotation.
    pub r: M3,
    pub s: f64,
    pub decals: Vec<Decal>,
}

pub struct Prepared {
    pub meshes: Vec<PartMesh>,
    pub nodes: Vec<Placed>,
    pub unit: (String, f64),
    pub notes: Vec<String>,
}

impl Placed {
    pub fn world(&self, p: V3) -> V3 {
        self.r.apply(p * self.s) + self.t
    }
}

/// Peel a rigid placement off a shape (so equal shapes placed differently share a mesh).
fn split_rigid(n: &Node) -> (Node, V3, M3, f64) {
    if let Node::Transform(c, inv, off, s) = n {
        let r = inv.transpose();
        let rt = r.mul(*inv);
        let ortho = (0..3).all(|i| (0..3).all(|j| (rt.0[i][j] - if i == j { 1.0 } else { 0.0 }).abs() < 1e-9));
        if ortho {
            return ((**c).clone(), *off, r, *s);
        }
    }
    (n.clone(), V3::ZERO, M3::ID, 1.0)
}

/// Mesh, reduce and dress one shape as its part asks.
fn build_mesh(scene: &Scene, node: &Node, ob: &crate::scene::Object, opts: &ExportOptions) -> PartMesh {
    let node = node.clone().optimize();
    let (lo, hi) = crate::lang::extent(&node);
    let diag = (hi - lo).len().max(1e-9);
    let res = match ob.opts.remesh {
        Some(v) if v > 0.0 => (diag / v).round() as usize,
        Some(_) => 28,
        None => opts.detail,
    }
    .clamp(8, 400);
    let (p, _, t) = crate::mesh::mesh_node(&node, res);
    let mut m = TriMesh { p, t };
    if opts.simplify > 0.0 {
        m = meshops::simplify(&m, opts.simplify * diag);
    }
    if let Some((ratio, faces)) = ob.opts.decimate {
        let allow = move |n: V3| faces.map(|f| f.holds(n)).unwrap_or(true);
        m = meshops::decimate(&m, ratio, &allow);
    }
    let inv = meshops::invariants(&m);
    let angle = ob.opts.smooth.or(opts.smooth).unwrap_or(scene.smooth);
    let cn = meshops::corner_normals(&m, angle, ob.opts.weighted);
    let cuv = ob.opts.unwrap.map(|(a, margin)| meshops::unwrap(&m, a, margin));
    // One vertex per distinct (position, normal, uv).
    let q = |x: f64| (x * 1e5).round() as i64;
    let mut key: HashMap<(u32, [i64; 3], [i64; 2]), u32> = HashMap::new();
    let (mut pos, mut nrm, mut uv) = (vec![], vec![], vec![]);
    let mut tris = vec![];
    for (f, tri) in m.t.iter().enumerate() {
        let mut out = [0u32; 3];
        for k in 0..3 {
            let n = cn[f][k];
            let u = cuv.as_ref().map(|c| c[f][k]).unwrap_or([0.0, 0.0]);
            let id = *key.entry((tri[k], [q(n.x), q(n.y), q(n.z)], [q(u[0]), q(u[1])])).or_insert_with(|| {
                pos.push(m.p[tri[k] as usize]);
                nrm.push(n);
                uv.push(u);
                (pos.len() - 1) as u32
            });
            out[k] = id;
        }
        tris.push(out);
    }
    let tan = match &ob.opts.tangents {
        Some(Tangents::Mikk) if cuv.is_some() => Some(meshops::uv_tangents(&pos, &nrm, &uv, &tris)),
        Some(Tangents::Mikk) => {
            // No UVs: tangents around the part's own vertical axis.
            Some(meshops::radial_tangents(&pos, &nrm, (lo + hi) / 2.0, v3(0.0, 0.0, 1.0)))
        }
        Some(Tangents::Radial(o, a)) => {
            let origin = o.unwrap_or((lo + hi) / 2.0);
            // The axis a turned part spins about is the one its extent is most even around.
            let axis = a.unwrap_or_else(|| {
                let s = hi - lo;
                if (s.x - s.y).abs() <= (s.y - s.z).abs().min((s.x - s.z).abs()) {
                    v3(0.0, 0.0, 1.0)
                } else if (s.y - s.z).abs() <= (s.x - s.z).abs() {
                    v3(1.0, 0.0, 0.0)
                } else {
                    v3(0.0, 1.0, 0.0)
                }
            });
            Some(meshops::radial_tangents(&pos, &nrm, origin, axis))
        }
        None => None,
    };
    let base = scene.materials[ob.material.min(scene.materials.len() - 1)].colour;
    let col = ob.opts.vcolor.as_ref().map(|vc| {
        let scale = diag;
        pos.iter()
            .zip(&nrm)
            .map(|(p, n)| {
                let occ = if vc.ao > 0.0 {
                    let mut o = 0.0;
                    let mut w = 1.0;
                    for i in 1..=5 {
                        let h = scale * 0.02 * i as f64;
                        o += (h - node.eval(*p + *n * h).d).max(0.0) * w;
                        w *= 0.6;
                    }
                    (1.0 - o * 8.0 / scale).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                let c = vc.colour(base, *p, *n, occ);
                [c.x, c.y, c.z, 1.0]
            })
            .collect()
    });
    // Triangles by material (the shape's own paint, else the part's).
    let mut by: Vec<(usize, Vec<[u32; 3]>)> = vec![];
    for t in tris {
        let c = (pos[t[0] as usize] + pos[t[1] as usize] + pos[t[2] as usize]) / 3.0;
        let mat = match node.eval(c).mat {
            usize::MAX => ob.material,
            m => m,
        }
        .min(scene.materials.len() - 1);
        match by.iter_mut().find(|b| b.0 == mat) {
            Some(b) => b.1.push(t),
            None => by.push((mat, vec![t])),
        }
    }
    PartMesh { pos, nrm, uv: cuv.map(|_| uv), tan, col, prims: by, white: ob.opts.vcolor.as_ref().map(|v| !v.multiply).unwrap_or(false), inv }
}

/// Choose the parts, mesh them (sharing equal shapes) and place them.
pub fn prepare(scene: &Scene, opts: &ExportOptions) -> Result<Prepared, String> {
    let mut notes = vec![];
    let objs = scene.at(opts.t);
    let chosen: Vec<&(usize, Node, V3, f64)> = if opts.scene_all {
        objs.iter().collect()
    } else {
        let want = opts.part.clone().or_else(|| scene.last.clone()).or_else(|| scene.objects.last().map(|o| o.name.clone()));
        let picked: Vec<_> = objs.iter().filter(|o| Some(&scene.objects[o.0].name) == want.as_ref()).collect();
        if picked.is_empty() {
            return Err(format!("There is no visible part called {}.", want.unwrap_or_default()));
        }
        if objs.len() > 1 {
            notes.push(format!("NOTE: only the part {} was exported ({} parts in the scene; export with scene to take them all).", scene.objects[picked[0].0].name, objs.len()));
        }
        picked
    };
    let pivots = opts.pivot.map(|p| p != Pivot::Origin).unwrap_or(false) || scene.pivot != Pivot::Origin || chosen.iter().any(|o| scene.objects[o.0].opts.pivot.is_some());
    let mut meshes = vec![];
    let mut nodes = vec![];
    let mut shared: HashMap<String, usize> = HashMap::new();
    for (i, node, _, _) in chosen {
        let ob = &scene.objects[*i];
        let pivot = ob.opts.pivot.or(opts.pivot).unwrap_or(scene.pivot);
        // Baked colours follow the part's own coordinates, so only instances (which keep them) share a mesh.
        let vc_alone = ob.opts.vcolor.is_some() && ob.opts.proto.is_none();
        let (inner, t, r, s) = if pivots || vc_alone { (node.clone(), V3::ZERO, M3::ID, 1.0) } else { split_rigid(node) };
        let key = format!("{:?}|{}|{:?}|{:?}|{:?}|{:?}|{:?}|{}", inner, ob.material, ob.opts.smooth, ob.opts.decimate, ob.opts.unwrap, ob.opts.tangents, ob.opts.remesh, ob.opts.weighted);
        let mi = match shared.get(&key) {
            Some(m) if !pivots && !vc_alone => *m,
            _ => {
                let mut pm = build_mesh(scene, &inner, ob, opts);
                if pm.prims.is_empty() {
                    notes.push(format!("{} has no surface and was left out.", ob.name));
                    continue;
                }
                // Pivot: geometry relative to the chosen point, the node moved there.
                let mut tt = t;
                if pivots {
                    let (mut lo, mut hi) = (V3::splat(f64::MAX), V3::splat(f64::MIN));
                    for p in &pm.pos {
                        lo = lo.min(*p);
                        hi = hi.max(*p);
                    }
                    let pv = match pivot {
                        Pivot::Origin => V3::ZERO,
                        Pivot::Center => (lo + hi) / 2.0,
                        Pivot::Base => v3((lo.x + hi.x) / 2.0, (lo.y + hi.y) / 2.0, lo.z),
                        Pivot::At(p) => p,
                    };
                    for p in pm.pos.iter_mut() {
                        *p = *p - pv;
                    }
                    tt = pv;
                }
                meshes.push(pm);
                let id = meshes.len() - 1;
                shared.insert(key, id);
                nodes.push(Placed { name: ob.name.clone(), group: ob.opts.group.clone(), mesh: id, t: tt, r, s, decals: ob.opts.decals.clone() });
                continue;
            }
        };
        nodes.push(Placed { name: ob.name.clone(), group: ob.opts.group.clone(), mesh: mi, t, r, s, decals: ob.opts.decals.clone() });
    }
    if nodes.is_empty() {
        return Err("Nothing to export: no visible part has a surface.".into());
    }
    Ok(Prepared { meshes, nodes, unit: scene.unit.clone(), notes })
}

/// Write `path` by its extension. Answers with (parts, triangles, notes).
pub fn export(scene: &Scene, path: &std::path::Path, opts: &ExportOptions) -> Result<(usize, usize, Vec<String>), String> {
    export_many(scene, &[path.to_path_buf()], opts).map(|mut v| v.remove(0))
}

/// Write several files from one meshing.
pub fn export_many(scene: &Scene, paths: &[std::path::PathBuf], opts: &ExportOptions) -> Result<Vec<(usize, usize, Vec<String>)>, String> {
    let needs_mesh = paths.iter().any(|p| !matches!(p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase().as_str(), "svg" | "png"));
    let prep = if needs_mesh { Some(prepare(scene, opts)?) } else { None };
    paths.iter().map(|p| write_one(scene, p, opts, prep.as_ref())).collect()
}

fn write_one(scene: &Scene, path: &std::path::Path, opts: &ExportOptions, prep: Option<&Prepared>) -> Result<(usize, usize, Vec<String>), String> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    if ext == "svg" {
        let svg = blueprint(scene, opts)?;
        std::fs::write(path, svg).map_err(|e| format!("Could not write {} ({e}).", path.display()))?;
        return Ok((scene.objects.len(), 0, vec![]));
    }
    if ext == "png" {
        let px = crate::render_view(scene, "iso", 1024, 1024, opts.t, crate::Quality::Final)?;
        std::fs::write(path, png(1024, 1024, &px)).map_err(|e| format!("Could not write {} ({e}).", path.display()))?;
        return Ok((scene.objects.len(), 0, vec![]));
    }
    let prep = prep.ok_or("internal: no meshes prepared")?;
    let tris: usize = prep.nodes.iter().map(|n| prep.meshes[n.mesh].prims.iter().map(|p| p.1.len()).sum::<usize>()).sum();
    let bytes = match ext.as_str() {
        "glb" => glb(scene, prep),
        "stl" => stl(prep),
        "obj" => {
            let mtl = path.with_extension("mtl");
            std::fs::write(&mtl, mtl_text(scene, prep)).map_err(|e| format!("Could not write {} ({e}).", mtl.display()))?;
            obj(scene, prep, mtl.file_name().and_then(|n| n.to_str()).unwrap_or("scene.mtl")).into_bytes()
        }
        "3mf" => three_mf(scene, prep),
        "step" | "stp" => step(scene, prep, path.file_stem().and_then(|s| s.to_str()).unwrap_or("model")),
        "blend" => {
            blend(scene, prep, path)?;
            return Ok((prep.nodes.len(), tris, prep.notes.clone()));
        }
        _ => return Err("Export as .glb, .obj, .stl, .3mf, .step, .svg, .png or .blend.".into()),
    };
    std::fs::write(path, bytes).map_err(|e| format!("Could not write {} ({e}).", path.display()))?;
    Ok((prep.nodes.len(), tris, prep.notes.clone()))
}

// ---------------------------------------------------------------------------------------------
// glTF

/// Z-up to Y-up: (x, y, z) -> (x, z, -y).
fn yup(p: V3) -> [f64; 3] {
    [p.x, p.z, -p.y]
}

fn quat(m: M3) -> [f64; 4] {
    let r = m.0;
    let tr = r[0][0] + r[1][1] + r[2][2];
    let (x, y, z, w);
    if tr > 0.0 {
        let s = (tr + 1.0).sqrt() * 2.0;
        w = 0.25 * s;
        x = (r[2][1] - r[1][2]) / s;
        y = (r[0][2] - r[2][0]) / s;
        z = (r[1][0] - r[0][1]) / s;
    } else if r[0][0] > r[1][1] && r[0][0] > r[2][2] {
        let s = (1.0 + r[0][0] - r[1][1] - r[2][2]).sqrt() * 2.0;
        w = (r[2][1] - r[1][2]) / s;
        x = 0.25 * s;
        y = (r[0][1] + r[1][0]) / s;
        z = (r[0][2] + r[2][0]) / s;
    } else if r[1][1] > r[2][2] {
        let s = (1.0 + r[1][1] - r[0][0] - r[2][2]).sqrt() * 2.0;
        w = (r[0][2] - r[2][0]) / s;
        x = (r[0][1] + r[1][0]) / s;
        y = 0.25 * s;
        z = (r[1][2] + r[2][1]) / s;
    } else {
        let s = (1.0 + r[2][2] - r[0][0] - r[1][1]).sqrt() * 2.0;
        w = (r[1][0] - r[0][1]) / s;
        x = (r[0][2] + r[2][0]) / s;
        y = (r[1][2] + r[2][1]) / s;
        z = 0.25 * s;
    }
    [x, y, z, w]
}

fn glb(scene: &Scene, prep: &Prepared) -> Vec<u8> {
    use serde_json::json;
    let um = prep.unit.1;
    let mut bin: Vec<u8> = vec![];
    let mut views = vec![];
    let mut accessors = vec![];
    let mut meshes_j = vec![];
    let mut materials = vec![];
    let mut mat_index: HashMap<(usize, bool), usize> = HashMap::new();
    let mut used_ext: Vec<&str> = vec![];
    let push_f32 = |bin: &mut Vec<u8>, views: &mut Vec<serde_json::Value>, accessors: &mut Vec<serde_json::Value>, data: &[f32], comps: usize, ty: &str, minmax: bool| -> usize {
        let start = bin.len();
        for x in data {
            bin.extend_from_slice(&x.to_le_bytes());
        }
        views.push(json!({ "buffer": 0, "byteOffset": start, "byteLength": bin.len() - start, "target": 34962 }));
        let mut a = json!({ "bufferView": views.len() - 1, "componentType": 5126, "count": data.len() / comps, "type": ty });
        if minmax {
            let (mut lo, mut hi) = (vec![f32::MAX; comps], vec![f32::MIN; comps]);
            for c in data.chunks(comps) {
                for k in 0..comps {
                    lo[k] = lo[k].min(c[k]);
                    hi[k] = hi[k].max(c[k]);
                }
            }
            a["min"] = json!(lo);
            a["max"] = json!(hi);
        }
        accessors.push(a);
        accessors.len() - 1
    };
    for pm in &prep.meshes {
        let pos: Vec<f32> = pm.pos.iter().flat_map(|p| yup(*p * um).map(|x| x as f32)).collect();
        let nrm: Vec<f32> = pm.nrm.iter().flat_map(|n| yup(*n).map(|x| x as f32)).collect();
        let mut attrs = json!({
            "POSITION": push_f32(&mut bin, &mut views, &mut accessors, &pos, 3, "VEC3", true),
            "NORMAL": push_f32(&mut bin, &mut views, &mut accessors, &nrm, 3, "VEC3", false),
        });
        if let Some(uv) = &pm.uv {
            let d: Vec<f32> = uv.iter().flat_map(|u| [u[0] as f32, 1.0 - u[1] as f32]).collect();
            attrs["TEXCOORD_0"] = json!(push_f32(&mut bin, &mut views, &mut accessors, &d, 2, "VEC2", false));
        }
        if let Some(t) = &pm.tan {
            let d: Vec<f32> = t.iter().flat_map(|q| {
                let y = yup(v3(q[0], q[1], q[2]));
                [y[0] as f32, y[1] as f32, y[2] as f32, q[3] as f32]
            }).collect();
            attrs["TANGENT"] = json!(push_f32(&mut bin, &mut views, &mut accessors, &d, 4, "VEC4", false));
        }
        if let Some(c) = &pm.col {
            let d: Vec<f32> = c.iter().flat_map(|q| q.map(|x| x as f32)).collect();
            attrs["COLOR_0"] = json!(push_f32(&mut bin, &mut views, &mut accessors, &d, 4, "VEC4", false));
        }
        let mut prims = vec![];
        for (mat, tris) in &pm.prims {
            let start = bin.len();
            for t in tris {
                for i in t {
                    bin.extend_from_slice(&i.to_le_bytes());
                }
            }
            views.push(json!({ "buffer": 0, "byteOffset": start, "byteLength": bin.len() - start, "target": 34963 }));
            accessors.push(json!({ "bufferView": views.len() - 1, "componentType": 5125, "count": tris.len() * 3, "type": "SCALAR" }));
            let idx = accessors.len() - 1;
            let mi = *mat_index.entry((*mat, pm.white)).or_insert_with(|| {
                let s = &scene.materials[*mat];
                let base = if pm.white { [1.0, 1.0, 1.0] } else { [s.colour.x, s.colour.y, s.colour.z] };
                let peak = s.emissive.max_c();
                let mut m = json!({
                    "name": if pm.white { format!("{}_vertex_colours", s.name) } else { s.name.clone() },
                    "pbrMetallicRoughness": { "baseColorFactor": [base[0], base[1], base[2], s.alpha], "metallicFactor": s.metallic, "roughnessFactor": s.roughness },
                    "emissiveFactor": if peak > 1.0 { [s.emissive.x / peak, s.emissive.y / peak, s.emissive.z / peak] } else { [s.emissive.x, s.emissive.y, s.emissive.z] },
                    "doubleSided": s.double_sided,
                });
                if s.alpha < 1.0 {
                    m["alphaMode"] = json!("BLEND");
                }
                let mut ext = serde_json::Map::new();
                if peak > 1.0 {
                    ext.insert("KHR_materials_emissive_strength".into(), json!({ "emissiveStrength": peak }));
                }
                if s.transmission > 0.0 {
                    ext.insert("KHR_materials_transmission".into(), json!({ "transmissionFactor": s.transmission }));
                }
                if (s.ior - 1.5).abs() > 1e-9 || s.transmission > 0.0 {
                    ext.insert("KHR_materials_ior".into(), json!({ "ior": s.ior }));
                }
                if !ext.is_empty() {
                    m["extensions"] = serde_json::Value::Object(ext);
                }
                materials.push(m);
                materials.len() - 1
            });
            prims.push(json!({ "attributes": attrs.clone(), "indices": idx, "material": mi }));
        }
        while bin.len() % 4 != 0 {
            bin.push(0);
        }
        meshes_j.push(json!({ "primitives": prims }));
    }
    for m in &materials {
        if let Some(e) = m.get("extensions").and_then(|e| e.as_object()) {
            for k in e.keys() {
                let k: &str = match k.as_str() {
                    "KHR_materials_emissive_strength" => "KHR_materials_emissive_strength",
                    "KHR_materials_transmission" => "KHR_materials_transmission",
                    _ => "KHR_materials_ior",
                };
                if !used_ext.contains(&k) {
                    used_ext.push(k);
                }
            }
        }
    }
    // Nodes: groups as parents, then the parts.
    let mut nodes: Vec<serde_json::Value> = vec![];
    let mut children: Vec<Vec<usize>> = vec![];
    let mut roots: Vec<usize> = vec![];
    let mut group_node: HashMap<String, usize> = HashMap::new();
    let mut all_decals = vec![];
    let c = M3([[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]]);
    for pl in &prep.nodes {
        // Make (or find) each level of the group path.
        let mut parent: Option<usize> = None;
        if let Some(g) = &pl.group {
            let mut path = String::new();
            for seg in g.split('/').filter(|s| !s.is_empty()) {
                if !path.is_empty() {
                    path.push('/');
                }
                path.push_str(seg);
                let id = match group_node.get(&path) {
                    Some(i) => *i,
                    None => {
                        nodes.push(json!({ "name": seg }));
                        children.push(vec![]);
                        let i = nodes.len() - 1;
                        group_node.insert(path.clone(), i);
                        match parent {
                            Some(p) => children[p].push(i),
                            None => roots.push(i),
                        }
                        i
                    }
                };
                parent = Some(id);
            }
        }
        let r = c.mul(pl.r).mul(c.transpose());
        let mut n = json!({ "name": pl.name, "mesh": pl.mesh });
        if pl.t != V3::ZERO {
            n["translation"] = json!(yup(pl.t * um));
        }
        if r != M3::ID {
            n["rotation"] = json!(quat(r));
        }
        if (pl.s - 1.0).abs() > 1e-12 {
            n["scale"] = json!([pl.s, pl.s, pl.s]);
        }
        if !pl.decals.is_empty() {
            let ds: Vec<serde_json::Value> = pl
                .decals
                .iter()
                .map(|d| json!({ "label": d.label, "size": [d.size.x * um, d.size.y * um, d.size.z * um], "at": yup(d.at * um), "normal": yup(d.normal), "up": yup(d.up), "mode": d.mode, "part": pl.name }))
                .collect();
            n["extras"] = json!({ "decals": ds.clone() });
            all_decals.extend(ds);
        }
        nodes.push(n);
        children.push(vec![]);
        let i = nodes.len() - 1;
        match parent {
            Some(p) => children[p].push(i),
            None => roots.push(i),
        }
    }
    for (i, ch) in children.iter().enumerate() {
        if !ch.is_empty() {
            nodes[i]["children"] = json!(ch);
        }
    }
    let mut asset = json!({ "version": "2.0", "generator": "Lara 3D engine (VDiT Labs)" });
    if !all_decals.is_empty() {
        asset["extras"] = json!({ "lara_decals": all_decals });
    }
    let mut doc = json!({
        "asset": asset,
        "scene": 0, "scenes": [{ "nodes": roots }],
        "nodes": nodes, "meshes": meshes_j, "materials": materials, "accessors": accessors, "bufferViews": views,
        "buffers": [{ "byteLength": bin.len() }],
    });
    if !used_ext.is_empty() {
        doc["extensionsUsed"] = json!(used_ext);
    }
    let mut js = doc.to_string().into_bytes();
    while js.len() % 4 != 0 {
        js.push(b' ');
    }
    let total = 12 + 8 + js.len() + 8 + bin.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(js.len() as u32).to_le_bytes());
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(&js);
    out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    out.extend_from_slice(b"BIN\0");
    out.extend_from_slice(&bin);
    out
}

// ---------------------------------------------------------------------------------------------
// OBJ, STL

/// Every placed part in world space: (name, positions, triangles with their material).
fn world(prep: &Prepared) -> Vec<(String, Vec<V3>, Vec<V3>, Vec<([u32; 3], usize)>)> {
    prep.nodes
        .iter()
        .map(|pl| {
            let m = &prep.meshes[pl.mesh];
            let p: Vec<V3> = m.pos.iter().map(|q| pl.world(*q)).collect();
            let n: Vec<V3> = m.nrm.iter().map(|q| pl.r.apply(*q)).collect();
            let t: Vec<([u32; 3], usize)> = m.prims.iter().flat_map(|(mat, ts)| ts.iter().map(move |t| (*t, *mat))).collect();
            (pl.name.clone(), p, n, t)
        })
        .collect()
}

fn stl(prep: &Prepared) -> Vec<u8> {
    let parts = world(prep);
    let count: usize = parts.iter().map(|p| p.3.len()).sum();
    let mut b = vec![0u8; 80];
    b[..19].copy_from_slice(b"Lara 3D engine mesh");
    b.extend_from_slice(&(count as u32).to_le_bytes());
    for (_, p, _, ts) in &parts {
        for (t, _) in ts {
            let [a, bb, c] = t.map(|i| p[i as usize]);
            let nrm = (bb - a).cross(c - a).norm();
            for v in [nrm, a, bb, c] {
                for x in [v.x, v.y, v.z] {
                    b.extend_from_slice(&(x as f32).to_le_bytes());
                }
            }
            b.extend_from_slice(&[0, 0]);
        }
    }
    b
}

fn mtl_text(scene: &Scene, prep: &Prepared) -> String {
    let mut s = String::from("# Lara 3D engine\n");
    let mut done = vec![];
    for m in &prep.meshes {
        for (mat, _) in &m.prims {
            if done.contains(mat) {
                continue;
            }
            done.push(*mat);
            let x = &scene.materials[*mat];
            s.push_str(&format!(
                "newmtl {}\nKd {:.4} {:.4} {:.4}\nKe {:.4} {:.4} {:.4}\nNs {:.1}\nd {:.3}\nPm {:.3}\nPr {:.3}\nNi {:.3}\n\n",
                x.name, x.colour.x, x.colour.y, x.colour.z, x.emissive.x, x.emissive.y, x.emissive.z, (1.0 - x.roughness) * 500.0, x.alpha, x.metallic, x.roughness, x.ior
            ));
        }
    }
    s
}

fn obj(scene: &Scene, prep: &Prepared, mtl: &str) -> String {
    let mut s = format!("# Lara 3D engine\nmtllib {mtl}\n");
    let mut base = 1;
    for (pi, (name, p, n, ts)) in world(prep).into_iter().enumerate() {
        let m = &prep.meshes[prep.nodes[pi].mesh];
        s.push_str(&format!("o {name}\n"));
        for q in &p {
            s.push_str(&format!("v {:.6} {:.6} {:.6}\n", q.x, q.y, q.z));
        }
        if let Some(uv) = &m.uv {
            for u in uv {
                s.push_str(&format!("vt {:.6} {:.6}\n", u[0], u[1]));
            }
        }
        for q in &n {
            s.push_str(&format!("vn {:.4} {:.4} {:.4}\n", q.x, q.y, q.z));
        }
        let mut cur = usize::MAX;
        for (t, mat) in ts {
            if mat != cur {
                s.push_str(&format!("usemtl {}\n", scene.materials[mat].name));
                cur = mat;
            }
            let [a, b, c] = t.map(|i| i + base);
            if m.uv.is_some() {
                s.push_str(&format!("f {a}/{a}/{a} {b}/{b}/{b} {c}/{c}/{c}\n"));
            } else {
                s.push_str(&format!("f {a}//{a} {b}//{b} {c}//{c}\n"));
            }
        }
        base += p.len() as u32;
    }
    s
}

// ---------------------------------------------------------------------------------------------
// 3MF (a zip of XML)

fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (i, t) in table.iter_mut().enumerate() {
        let mut c = i as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
        *t = c;
    }
    let mut c = 0xFFFF_FFFFu32;
    for b in data {
        c = table[((c ^ *b as u32) & 0xFF) as usize] ^ (c >> 8);
    }
    c ^ 0xFFFF_FFFF
}

/// A zip archive with the files stored as they are.
pub fn zip(files: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut out = vec![];
    let mut central = vec![];
    for (name, data) in files {
        let off = out.len() as u32;
        let crc = crc32(data);
        let head = |sig: u32, central: bool| {
            let mut h = vec![];
            h.extend_from_slice(&sig.to_le_bytes());
            if central {
                h.extend_from_slice(&20u16.to_le_bytes());
            }
            h.extend_from_slice(&20u16.to_le_bytes());
            h.extend_from_slice(&0u16.to_le_bytes());
            h.extend_from_slice(&0u16.to_le_bytes());
            h.extend_from_slice(&0u16.to_le_bytes());
            h.extend_from_slice(&0x21u16.to_le_bytes());
            h.extend_from_slice(&crc.to_le_bytes());
            h.extend_from_slice(&(data.len() as u32).to_le_bytes());
            h.extend_from_slice(&(data.len() as u32).to_le_bytes());
            h.extend_from_slice(&(name.len() as u16).to_le_bytes());
            h.extend_from_slice(&0u16.to_le_bytes());
            if central {
                h.extend_from_slice(&0u16.to_le_bytes());
                h.extend_from_slice(&0u16.to_le_bytes());
                h.extend_from_slice(&0u16.to_le_bytes());
                h.extend_from_slice(&0u32.to_le_bytes());
                h.extend_from_slice(&off.to_le_bytes());
            }
            h.extend_from_slice(name.as_bytes());
            h
        };
        out.extend(head(0x0403_4b50, false));
        out.extend_from_slice(data);
        central.extend(head(0x0201_4b50, true));
    }
    let cd_off = out.len() as u32;
    let cd_len = central.len() as u32;
    out.extend(central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&[0, 0, 0, 0]);
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_len.to_le_bytes());
    out.extend_from_slice(&cd_off.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

fn srgb_hex(c: V3, a: f64) -> String {
    let f = |x: f64| {
        let x = x.clamp(0.0, 1.0);
        let s = if x <= 0.0031308 { x * 12.92 } else { 1.055 * x.powf(1.0 / 2.4) - 0.055 };
        (s * 255.0).round() as u8
    };
    format!("#{:02X}{:02X}{:02X}{:02X}", f(c.x), f(c.y), f(c.z), (a.clamp(0.0, 1.0) * 255.0).round() as u8)
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn three_mf(scene: &Scene, prep: &Prepared) -> Vec<u8> {
    let unit = match prep.unit.0.as_str() {
        "mm" => "millimeter",
        "cm" => "centimeter",
        "um" => "micron",
        "in" => "inch",
        "ft" => "foot",
        _ => "meter",
    };
    let mut x = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<model unit=\"{unit}\" xml:lang=\"en-US\" xmlns=\"http://schemas.microsoft.com/3dmanufacturing/core/2015/02\">\n<metadata name=\"Application\">Lara 3D engine</metadata>\n<resources>\n<basematerials id=\"1\">\n");
    for m in &scene.materials {
        x.push_str(&format!("<base name=\"{}\" displaycolor=\"{}\"/>\n", xml_escape(&m.name), srgb_hex(m.colour, m.alpha)));
    }
    x.push_str("</basematerials>\n");
    let parts = world(prep);
    for (i, (name, p, _, ts)) in parts.iter().enumerate() {
        let first = ts.first().map(|t| t.1).unwrap_or(0);
        x.push_str(&format!("<object id=\"{}\" type=\"model\" name=\"{}\" pid=\"1\" pindex=\"{first}\">\n<mesh>\n<vertices>\n", i + 2, xml_escape(name)));
        for q in p {
            x.push_str(&format!("<vertex x=\"{:.6}\" y=\"{:.6}\" z=\"{:.6}\"/>\n", q.x, q.y, q.z));
        }
        x.push_str("</vertices>\n<triangles>\n");
        for (t, mat) in ts {
            if *mat == first {
                x.push_str(&format!("<triangle v1=\"{}\" v2=\"{}\" v3=\"{}\"/>\n", t[0], t[1], t[2]));
            } else {
                x.push_str(&format!("<triangle v1=\"{}\" v2=\"{}\" v3=\"{}\" pid=\"1\" p1=\"{mat}\"/>\n", t[0], t[1], t[2]));
            }
        }
        x.push_str("</triangles>\n</mesh>\n</object>\n");
    }
    x.push_str("</resources>\n<build>\n");
    for i in 0..parts.len() {
        x.push_str(&format!("<item objectid=\"{}\"/>\n", i + 2));
    }
    x.push_str("</build>\n</model>\n");
    let types = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"model\" ContentType=\"application/vnd.ms-package.3dmanufacturing-3dmodel+xml\"/></Types>";
    let rels = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Target=\"/3D/3dmodel.model\" Id=\"rel0\" Type=\"http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel\"/></Relationships>";
    zip(&[("[Content_Types].xml", types.as_bytes().to_vec()), ("_rels/.rels", rels.as_bytes().to_vec()), ("3D/3dmodel.model", x.into_bytes())])
}

// ---------------------------------------------------------------------------------------------
// STEP AP214

struct StepW {
    lines: Vec<String>,
}

impl StepW {
    fn add(&mut self, s: String) -> usize {
        self.lines.push(s);
        self.lines.len()
    }
    fn pt(&mut self, p: V3) -> usize {
        self.add(format!("CARTESIAN_POINT('',({},{},{}))", f(p.x), f(p.y), f(p.z)))
    }
    fn dir(&mut self, d: V3) -> usize {
        let d = d.norm();
        self.add(format!("DIRECTION('',({},{},{}))", f(d.x), f(d.y), f(d.z)))
    }
    fn axis(&mut self, o: V3, z: V3, x: V3) -> usize {
        let (a, b, c) = (self.pt(o), self.dir(z), self.dir(x));
        self.add(format!("AXIS2_PLACEMENT_3D('',#{a},#{b},#{c})"))
    }
}

fn f(x: f64) -> String {
    let s = format!("{:.9}", if x.abs() < 1e-12 { 0.0 } else { x });
    let s = s.trim_end_matches('0').to_string();
    if s.ends_with('.') {
        s
    } else if s.contains('.') {
        s
    } else {
        format!("{s}.")
    }
}

/// An exact solid for a plain box or cylinder (moved and turned only); None for anything else.
fn analytic(w: &mut StepW, node: &Node, name: &str) -> Option<usize> {
    let (inner, t, r, s) = split_rigid(node);
    let inner = match inner {
        Node::Paint(c, _) => *c,
        n => n,
    };
    let world = |p: V3| r.apply(p * s) + t;
    let wdir = |d: V3| r.apply(d);
    match inner {
        Node::Box(h, round) if round <= 0.0 => {
            let h = h * s;
            let c = [(-1.0, -1.0, -1.0), (1.0, -1.0, -1.0), (1.0, 1.0, -1.0), (-1.0, 1.0, -1.0), (-1.0, -1.0, 1.0), (1.0, -1.0, 1.0), (1.0, 1.0, 1.0), (-1.0, 1.0, 1.0)];
            let corners: Vec<V3> = c.iter().map(|(a, b, cc)| r.apply(v3(a * h.x, b * h.y, cc * h.z)) + t).collect();
            let vp: Vec<usize> = corners.iter().map(|p| {
                let q = w.pt(*p);
                w.add(format!("VERTEX_POINT('',#{q})"))
            }).collect();
            let mut edges: HashMap<(usize, usize), usize> = HashMap::new();
            let mut edge = |w: &mut StepW, a: usize, b: usize| -> (usize, bool) {
                let key = (a.min(b), a.max(b));
                if let Some(e) = edges.get(&key) {
                    return (*e, a == key.0);
                }
                let (p0, p1) = (corners[key.0], corners[key.1]);
                let pp = w.pt(p0);
                let dd = w.dir(p1 - p0);
                let vec = w.add(format!("VECTOR('',#{dd},{})", f((p1 - p0).len())));
                let line = w.add(format!("LINE('',#{pp},#{vec})"));
                let e = w.add(format!("EDGE_CURVE('',#{},#{},#{line},.T.)", vp[key.0], vp[key.1]));
                edges.insert(key, e);
                (e, a == key.0)
            };
            // Faces as corner loops, counter-clockwise seen from outside.
            let faces = [([0, 3, 2, 1], v3(0.0, 0.0, -1.0)), ([4, 5, 6, 7], v3(0.0, 0.0, 1.0)), ([0, 1, 5, 4], v3(0.0, -1.0, 0.0)), ([2, 3, 7, 6], v3(0.0, 1.0, 0.0)), ([1, 2, 6, 5], v3(1.0, 0.0, 0.0)), ([3, 0, 4, 7], v3(-1.0, 0.0, 0.0))];
            let mut fids = vec![];
            for (loop_, n) in faces {
                let oes: Vec<usize> = (0..4).map(|k| {
                    let (e, same) = edge(w, loop_[k], loop_[(k + 1) % 4]);
                    w.add(format!("ORIENTED_EDGE('',*,*,#{e},{})", if same { ".T." } else { ".F." }))
                }).collect();
                let el = w.add(format!("EDGE_LOOP('',({}))", oes.iter().map(|x| format!("#{x}")).collect::<Vec<_>>().join(",")));
                let b = w.add(format!("FACE_OUTER_BOUND('',#{el},.T.)"));
                let wn = wdir(n);
                let ax = w.axis(corners[loop_[0]], wn, (corners[loop_[1]] - corners[loop_[0]]).norm());
                let pl = w.add(format!("PLANE('',#{ax})"));
                fids.push(w.add(format!("ADVANCED_FACE('',(#{b}),#{pl},.T.)")));
            }
            let shell = w.add(format!("CLOSED_SHELL('',({}))", fids.iter().map(|x| format!("#{x}")).collect::<Vec<_>>().join(",")));
            Some(w.add(format!("MANIFOLD_SOLID_BREP('{}',#{shell})", name.replace('\'', ""))))
        }
        Node::Cylinder(rad, half, round) if round <= 0.0 => {
            let (rad, half) = (rad * s, half * s);
            let (zax, xax) = (wdir(v3(0.0, 0.0, 1.0)), wdir(v3(1.0, 0.0, 0.0)));
            let (cb, ct) = (world(v3(0.0, 0.0, -half / s)), world(v3(0.0, 0.0, half / s)));
            let (pb, pt) = (cb + xax * rad, ct + xax * rad);
            let (qb, qt) = (w.pt(pb), w.pt(pt));
            let (vb, vt) = (w.add(format!("VERTEX_POINT('',#{qb})")), w.add(format!("VERTEX_POINT('',#{qt})")));
            let axb = w.axis(cb, zax, xax);
            let axt = w.axis(ct, zax, xax);
            let circ_b = w.add(format!("CIRCLE('',#{axb},{})", f(rad)));
            let circ_t = w.add(format!("CIRCLE('',#{axt},{})", f(rad)));
            let eb = w.add(format!("EDGE_CURVE('',#{vb},#{vb},#{circ_b},.T.)"));
            let et = w.add(format!("EDGE_CURVE('',#{vt},#{vt},#{circ_t},.T.)"));
            let sp = w.pt(pb);
            let sd = w.dir(zax);
            let sv = w.add(format!("VECTOR('',#{sd},{})", f(2.0 * half)));
            let sl = w.add(format!("LINE('',#{sp},#{sv})"));
            let seam = w.add(format!("EDGE_CURVE('',#{vb},#{vt},#{sl},.T.)"));
            // Bottom (facing down), top (facing up), side.
            let ob = w.add(format!("ORIENTED_EDGE('',*,*,#{eb},.F.)"));
            let lb = w.add(format!("EDGE_LOOP('',(#{ob}))"));
            let bb = w.add(format!("FACE_OUTER_BOUND('',#{lb},.T.)"));
            let axd = w.axis(cb, -zax, xax);
            let plb = w.add(format!("PLANE('',#{axd})"));
            let fb = w.add(format!("ADVANCED_FACE('',(#{bb}),#{plb},.T.)"));
            let ot = w.add(format!("ORIENTED_EDGE('',*,*,#{et},.T.)"));
            let lt = w.add(format!("EDGE_LOOP('',(#{ot}))"));
            let bt = w.add(format!("FACE_OUTER_BOUND('',#{lt},.T.)"));
            let plt = w.add(format!("PLANE('',#{axt})"));
            let ft = w.add(format!("ADVANCED_FACE('',(#{bt}),#{plt},.T.)"));
            let o1 = w.add(format!("ORIENTED_EDGE('',*,*,#{eb},.T.)"));
            let o2 = w.add(format!("ORIENTED_EDGE('',*,*,#{seam},.T.)"));
            let o3 = w.add(format!("ORIENTED_EDGE('',*,*,#{et},.F.)"));
            let o4 = w.add(format!("ORIENTED_EDGE('',*,*,#{seam},.F.)"));
            let ls = w.add(format!("EDGE_LOOP('',(#{o1},#{o2},#{o3},#{o4}))"));
            let bs = w.add(format!("FACE_OUTER_BOUND('',#{ls},.T.)"));
            let cs = w.add(format!("CYLINDRICAL_SURFACE('',#{axb},{})", f(rad)));
            let fs = w.add(format!("ADVANCED_FACE('',(#{bs}),#{cs},.T.)"));
            let shell = w.add(format!("CLOSED_SHELL('',(#{fb},#{ft},#{fs}))"));
            Some(w.add(format!("MANIFOLD_SOLID_BREP('{}',#{shell})", name.replace('\'', ""))))
        }
        _ => None,
    }
}

fn step(scene: &Scene, prep: &Prepared, title: &str) -> Vec<u8> {
    let mut w = StepW { lines: vec![] };
    let app = w.add("APPLICATION_CONTEXT('automotive design')".into());
    w.add(format!("APPLICATION_PROTOCOL_DEFINITION('international standard','automotive_design',2000,#{app})"));
    let pc = w.add(format!("PRODUCT_CONTEXT('',#{app},'mechanical')"));
    let prod = w.add(format!("PRODUCT('{t}','{t}','',(#{pc}))", t = title.replace('\'', "")));
    let pdf = w.add(format!("PRODUCT_DEFINITION_FORMATION('','',#{prod})"));
    let pdc = w.add(format!("PRODUCT_DEFINITION_CONTEXT('part definition',#{app},'design')"));
    let pd = w.add(format!("PRODUCT_DEFINITION('design','',#{pdf},#{pdc})"));
    let pds = w.add(format!("PRODUCT_DEFINITION_SHAPE('','',#{pd})"));
    let len_unit = match prep.unit.0.as_str() {
        "mm" => w.add("(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.))".into()),
        "cm" => w.add("(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.CENTI.,.METRE.))".into()),
        "um" => w.add("(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MICRO.,.METRE.))".into()),
        "in" | "ft" => {
            let mm = w.add("(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.))".into());
            let factor = if prep.unit.0 == "in" { 25.4 } else { 304.8 };
            let mwu = w.add(format!("LENGTH_MEASURE_WITH_UNIT(LENGTH_MEASURE({}),#{mm})", f(factor)));
            let dim = w.add("DIMENSIONAL_EXPONENTS(1.,0.,0.,0.,0.,0.,0.)".into());
            w.add(format!("(CONVERSION_BASED_UNIT('{}',#{mwu})LENGTH_UNIT()NAMED_UNIT(#{dim}))", if prep.unit.0 == "in" { "INCH" } else { "FOOT" }))
        }
        _ => w.add("(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT($,.METRE.))".into()),
    };
    let ang = w.add("(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.))".into());
    let sol = w.add("(NAMED_UNIT(*)SI_UNIT($,.STERADIAN.)SOLID_ANGLE_UNIT())".into());
    let unc = w.add(format!("UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.E-07),#{len_unit},'distance_accuracy_value','confusion accuracy')"));
    let ctx = w.add(format!("(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#{unc}))GLOBAL_UNIT_ASSIGNED_CONTEXT((#{len_unit},#{ang},#{sol}))REPRESENTATION_CONTEXT('Context3D','3D Context'))"));
    let origin = w.axis(V3::ZERO, v3(0.0, 0.0, 1.0), v3(1.0, 0.0, 0.0));
    let mut exact = vec![];
    let mut faceted = vec![];
    let objs = scene.at(0.0);
    for (pi, (name, p, _, ts)) in world(prep).into_iter().enumerate() {
        let node = objs.iter().find(|o| scene.objects[o.0].name == prep.nodes[pi].name).map(|o| o.1.clone());
        if let Some(id) = node.as_ref().and_then(|n| analytic(&mut w, n, &name)) {
            exact.push(id);
            continue;
        }
        // Planar facets.
        let pts: Vec<usize> = p.iter().map(|q| w.pt(*q)).collect();
        let mut faces = vec![];
        for (t, _) in &ts {
            let [a, b, c] = t.map(|i| p[i as usize]);
            let n = (b - a).cross(c - a);
            if n.len() < 1e-20 {
                continue;
            }
            let lp = w.add(format!("POLY_LOOP('',(#{},#{},#{}))", pts[t[0] as usize], pts[t[1] as usize], pts[t[2] as usize]));
            let bd = w.add(format!("FACE_OUTER_BOUND('',#{lp},.T.)"));
            let ax = w.axis(a, n, (b - a).norm());
            let pl = w.add(format!("PLANE('',#{ax})"));
            faces.push(w.add(format!("FACE_SURFACE('',(#{bd}),#{pl},.T.)")));
        }
        let shell = w.add(format!("CLOSED_SHELL('',({}))", faces.iter().map(|x| format!("#{x}")).collect::<Vec<_>>().join(",")));
        faceted.push(w.add(format!("FACETED_BREP('{}',#{shell})", name.replace('\'', ""))));
    }
    let mut reps = vec![];
    if !exact.is_empty() {
        reps.push(w.add(format!("ADVANCED_BREP_SHAPE_REPRESENTATION('',({},#{origin}),#{ctx})", exact.iter().map(|x| format!("#{x}")).collect::<Vec<_>>().join(","))));
    }
    if !faceted.is_empty() {
        reps.push(w.add(format!("FACETED_BREP_SHAPE_REPRESENTATION('',({},#{origin}),#{ctx})", faceted.iter().map(|x| format!("#{x}")).collect::<Vec<_>>().join(","))));
    }
    let main = if reps.len() == 1 {
        reps[0]
    } else {
        let sr = w.add(format!("SHAPE_REPRESENTATION('',(#{origin}),#{ctx})"));
        for r in &reps {
            w.add(format!("SHAPE_REPRESENTATION_RELATIONSHIP('','',#{sr},#{r})"));
        }
        sr
    };
    w.add(format!("SHAPE_DEFINITION_REPRESENTATION(#{pds},#{main})"));
    let mut s = String::from("ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('Lara 3D engine model'),'2;1');\n");
    s.push_str(&format!("FILE_NAME('{}','',(''),(''),'Lara 3D engine','Lara 3D engine','');\n", title.replace('\'', "")));
    s.push_str("FILE_SCHEMA(('AUTOMOTIVE_DESIGN { 1 0 10303 214 1 1 1 1 }'));\nENDSEC;\nDATA;\n");
    for (i, l) in w.lines.iter().enumerate() {
        s.push_str(&format!("#{}={};\n", i + 1, l));
    }
    s.push_str("ENDSEC;\nEND-ISO-10303-21;\n");
    s.into_bytes()
}

// ---------------------------------------------------------------------------------------------
// Blender

fn blender() -> Option<std::path::PathBuf> {
    if let Some(b) = std::env::var_os("BLENDER_BIN") {
        return Some(b.into());
    }
    let names = if cfg!(windows) { vec!["blender.exe"] } else { vec!["blender"] };
    for dir in std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()) {
        for n in &names {
            let p = dir.join(n);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    let fixed = ["/Applications/Blender.app/Contents/MacOS/Blender", "C:\\Program Files\\Blender Foundation\\Blender\\blender.exe"];
    fixed.iter().map(std::path::PathBuf::from).find(|p| p.is_file())
}

fn blend(scene: &Scene, prep: &Prepared, path: &std::path::Path) -> Result<(), String> {
    let exe = blender().ok_or("A .blend file is made by Blender itself: install Blender or set BLENDER_BIN, or export .glb and open that in Blender.")?;
    let tmp = std::env::temp_dir().join(format!("lara-blend-{}.glb", std::process::id()));
    std::fs::write(&tmp, glb(scene, prep)).map_err(|e| format!("Could not write a temporary file ({e})."))?;
    let script = format!(
        "import bpy\nbpy.ops.wm.read_factory_settings(use_empty=True)\nbpy.ops.import_scene.gltf(filepath=r'{}')\nbpy.ops.wm.save_as_mainfile(filepath=r'{}')\n",
        tmp.display(),
        path.display()
    );
    let out = std::process::Command::new(exe).args(["-b", "--factory-startup", "--python-expr", &script]).output().map_err(|e| format!("Could not run Blender ({e})."))?;
    let _ = std::fs::remove_file(&tmp);
    if !path.is_file() {
        return Err(format!("Blender did not write the file: {}", String::from_utf8_lossy(&out.stderr).lines().last().unwrap_or("")));
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// PNG

/// RGBA pixels as a PNG (stored, not compressed).
pub fn png(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
    let mut raw = Vec::with_capacity((w as usize * 4 + 1) * h as usize);
    for y in 0..h as usize {
        raw.push(0);
        raw.extend_from_slice(&rgba[y * w as usize * 4..(y + 1) * w as usize * 4]);
    }
    let mut z = vec![0x78, 0x01];
    for (i, chunk) in raw.chunks(65535).enumerate() {
        let last = (i + 1) * 65535 >= raw.len();
        z.push(if last { 1 } else { 0 });
        z.extend_from_slice(&(chunk.len() as u16).to_le_bytes());
        z.extend_from_slice(&(!(chunk.len() as u16)).to_le_bytes());
        z.extend_from_slice(chunk);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for x in &raw {
        a = (a + *x as u32) % 65521;
        b = (b + a) % 65521;
    }
    z.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut chunk = |kind: &[u8], data: &[u8]| {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let mut c = kind.to_vec();
        c.extend_from_slice(data);
        out.extend_from_slice(&c);
        out.extend_from_slice(&crc32(&c).to_be_bytes());
    };
    let mut ihdr = vec![];
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(b"IHDR", &ihdr);
    chunk(b"IDAT", &z);
    chunk(b"IEND", &[]);
    out
}

// ---------------------------------------------------------------------------------------------
// SVG blueprint

/// A three-view drawing (front, top, right; third-angle layout) of the chosen parts: outlines and steps traced from
/// depth, with overall dimensions in the model's unit.
pub fn blueprint(scene: &Scene, opts: &ExportOptions) -> Result<String, String> {
    let objs = scene.at(opts.t);
    let want = if opts.scene_all { None } else { opts.part.clone().or_else(|| scene.last.clone()) };
    let nodes: Vec<Node> = objs.iter().filter(|o| want.as_ref().map(|w| &scene.objects[o.0].name == w).unwrap_or(true)).map(|o| o.1.clone().optimize()).collect();
    if nodes.is_empty() {
        return Err("Nothing to draw.".into());
    }
    let all = Node::Union(nodes, 0.0);
    let (lo, hi) = crate::lang::extent(&all);
    let size = hi - lo;
    let unit = &scene.unit.0;
    const R: usize = 360;
    // (name, right axis, up axis, view direction)
    let views = [("FRONT", 0usize, 2usize, v3(0.0, 1.0, 0.0)), ("TOP", 0, 1, v3(0.0, 0.0, -1.0)), ("RIGHT", 1, 2, v3(-1.0, 0.0, 0.0))];
    let comp = |v: V3, a: usize| [v.x, v.y, v.z][a];
    let span = size.max_c().max(1e-9);
    let scale = 300.0 / span;
    let gap = 70.0;
    let (fw, fh) = (size.x * scale, size.z * scale);
    let th = size.y * scale;
    let (rw, _rh) = (size.y * scale, size.z * scale);
    // Third-angle: top above front, right to the right of front.
    let origin = [(gap, gap + th + gap), (gap, gap), (gap + fw + gap, gap + th + gap)];
    let (width, height) = (gap * 3.0 + fw + rw + 40.0, gap * 3.0 + th + fh + 40.0);
    let mut svg = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width:.0}\" height=\"{height:.0}\" viewBox=\"0 0 {width:.1} {height:.1}\" font-family=\"Helvetica, Arial, sans-serif\">\n<rect width=\"100%\" height=\"100%\" fill=\"#ffffff\"/>\n");
    for (vi, (label, ra, ua, dir)) in views.iter().enumerate() {
        let (w_m, h_m) = (comp(size, *ra), comp(size, *ua));
        let (nx, ny) = (((w_m / span) * R as f64).ceil().max(2.0) as usize + 2, ((h_m / span) * R as f64).ceil().max(2.0) as usize + 2);
        let cell = span / R as f64;
        let depth_axis = if *ra != 0 && *ua != 0 { 0 } else if *ra != 1 && *ua != 1 { 1 } else { 2 };
        let start = if comp(*dir, depth_axis) > 0.0 { comp(lo, depth_axis) - span * 0.1 } else { comp(hi, depth_axis) + span * 0.1 };
        let mut depth = vec![f64::NAN; nx * ny];
        let rows: Vec<(usize, &mut [f64])> = depth.chunks_mut(nx).enumerate().collect();
        let threads = std::thread::available_parallelism().map(|x| x.get()).unwrap_or(4);
        let per = rows.len().div_ceil(threads).max(1);
        let mut groups: Vec<Vec<(usize, &mut [f64])>> = vec![];
        let mut it = rows.into_iter();
        loop {
            let g: Vec<_> = it.by_ref().take(per).collect();
            if g.is_empty() {
                break;
            }
            groups.push(g);
        }
        let all = &all;
        std::thread::scope(|sc| {
            for g in groups {
                sc.spawn(move || {
                    for (j, row) in g {
                        for (i, d) in row.iter_mut().enumerate() {
                            let mut p = V3::ZERO;
                            let set = |p: &mut V3, a: usize, x: f64| match a {
                                0 => p.x = x,
                                1 => p.y = x,
                                _ => p.z = x,
                            };
                            set(&mut p, *ra, comp(lo, *ra) + (i as f64 - 0.5) * cell);
                            set(&mut p, *ua, comp(hi, *ua) - (j as f64 - 0.5) * cell);
                            set(&mut p, depth_axis, start);
                            let mut t = 0.0;
                            for _ in 0..300 {
                                let q = p + *dir * t;
                                let h = all.eval(q).d;
                                if h < cell * 0.05 {
                                    *d = t;
                                    break;
                                }
                                t += h;
                                if t > span * 1.4 {
                                    break;
                                }
                            }
                        }
                    }
                });
            }
        });
        let (ox, oy) = origin[vi];
        let px = |i: f64| ox + (i - 1.0) * cell * scale;
        let py = |j: f64| oy + (j - 1.0) * cell * scale;
        // Outline and steps: an edge between two pixels when one is empty, or their depths jump.
        let hit = |i: usize, j: usize| !depth[j * nx + i].is_nan();
        // A step: the depth jumps by more than three pixels between neighbours (slopes up to about 70 degrees pass).
        let step_lim = cell * 3.0;
        let mut segs: Vec<(f64, f64, f64, f64, bool)> = vec![];
        for j in 0..ny {
            for i in 0..nx {
                if i + 1 < nx {
                    let (a, b) = (hit(i, j), hit(i + 1, j));
                    let edge = (a != b, a && b && (depth[j * nx + i] - depth[j * nx + i + 1]).abs() > step_lim);
                    if edge.0 || edge.1 {
                        segs.push((px(i as f64 + 1.0), py(j as f64), px(i as f64 + 1.0), py(j as f64 + 1.0), edge.0));
                    }
                }
                if j + 1 < ny {
                    let (a, b) = (hit(i, j), hit(i, j + 1));
                    let edge = (a != b, a && b && (depth[j * nx + i] - depth[(j + 1) * nx + i]).abs() > step_lim);
                    if edge.0 || edge.1 {
                        segs.push((px(i as f64), py(j as f64 + 1.0), px(i as f64 + 1.0), py(j as f64 + 1.0), edge.0));
                    }
                }
            }
        }
        // Join runs of pixel edges into longer lines.
        segs.sort_by(|a, b| (a.0 == a.2).cmp(&(b.0 == b.2)).then(a.0.total_cmp(&b.0)).then(a.1.total_cmp(&b.1)));
        let mut merged: Vec<(f64, f64, f64, f64, bool)> = vec![];
        for s in segs {
            if let Some(m) = merged.last_mut() {
                let vertical = s.0 == s.2 && m.0 == m.2 && (m.0 - s.0).abs() < 1e-9 && (m.3 - s.1).abs() < 1e-9 && m.4 == s.4;
                let horizontal = s.1 == s.3 && m.1 == m.3 && (m.1 - s.1).abs() < 1e-9 && (m.2 - s.0).abs() < 1e-9 && m.4 == s.4;
                if vertical {
                    m.3 = s.3;
                    continue;
                }
                if horizontal {
                    m.2 = s.2;
                    continue;
                }
            }
            merged.push(s);
        }
        svg.push_str(&format!("<g id=\"{label}\">\n"));
        let mut d_outline = String::new();
        let mut d_step = String::new();
        for (x0, y0, x1, y1, outline) in merged {
            let seg = format!("M{x0:.1} {y0:.1}L{x1:.1} {y1:.1}");
            if outline {
                d_outline.push_str(&seg);
            } else {
                d_step.push_str(&seg);
            }
        }
        svg.push_str(&format!("<path d=\"{d_outline}\" stroke=\"#111\" stroke-width=\"1.4\" fill=\"none\" stroke-linecap=\"square\"/>\n"));
        if !d_step.is_empty() {
            svg.push_str(&format!("<path d=\"{d_step}\" stroke=\"#333\" stroke-width=\"0.8\" fill=\"none\"/>\n"));
        }
        // Overall dimensions: width below, height to the left.
        let (vw, vh) = (w_m * scale, h_m * scale);
        let ax = ["X", "Y", "Z"];
        svg.push_str(&format!(
            "<g stroke=\"#1a5fb4\" stroke-width=\"0.7\" fill=\"#1a5fb4\" font-size=\"11\">\n<line x1=\"{ox:.1}\" y1=\"{y:.1}\" x2=\"{x2:.1}\" y2=\"{y:.1}\"/><line x1=\"{ox:.1}\" y1=\"{y0:.1}\" x2=\"{ox:.1}\" y2=\"{y1:.1}\"/><line x1=\"{x2:.1}\" y1=\"{y0:.1}\" x2=\"{x2:.1}\" y2=\"{y1:.1}\"/>\n<text x=\"{mx:.1}\" y=\"{ty:.1}\" text-anchor=\"middle\" stroke=\"none\">{wv:.3} {unit} ({a})</text>\n",
            y = oy + vh + 16.0,
            x2 = ox + vw,
            y0 = oy + vh + 10.0,
            y1 = oy + vh + 22.0,
            mx = ox + vw / 2.0,
            ty = oy + vh + 32.0,
            wv = w_m,
            a = ax[*ra],
        ));
        svg.push_str(&format!(
            "<line x1=\"{x:.1}\" y1=\"{oy:.1}\" x2=\"{x:.1}\" y2=\"{y2:.1}\"/><line x1=\"{xa:.1}\" y1=\"{oy:.1}\" x2=\"{xb:.1}\" y2=\"{oy:.1}\"/><line x1=\"{xa:.1}\" y1=\"{y2:.1}\" x2=\"{xb:.1}\" y2=\"{y2:.1}\"/>\n<text x=\"{tx:.1}\" y=\"{my:.1}\" text-anchor=\"middle\" stroke=\"none\" transform=\"turn(-90 {tx:.1} {my:.1})\">{hv:.3} {unit} ({b})</text>\n</g>\n",
            x = ox - 16.0,
            y2 = oy + vh,
            xa = ox - 22.0,
            xb = ox - 10.0,
            tx = ox - 26.0,
            my = oy + vh / 2.0,
            hv = h_m,
            b = ax[*ua],
        ));
        svg.push_str(&format!("<text x=\"{ox:.1}\" y=\"{:.1}\" font-size=\"12\" font-weight=\"bold\" fill=\"#111\">{label}</text>\n</g>\n", oy - 10.0));
    }
    svg.push_str(&format!(
        "<text x=\"{:.1}\" y=\"{:.1}\" font-size=\"10\" fill=\"#555\" text-anchor=\"end\">Lara 3D engine - third-angle projection - overall {:.3} x {:.3} x {:.3} {unit}</text>\n</svg>\n",
        width - 12.0,
        height - 10.0,
        size.x,
        size.y,
        size.z
    ));
    Ok(svg)
}

