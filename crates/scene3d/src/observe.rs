//! What an agent reads after each change: per part, the mesh counts and the solid checks (closed, manifold, genus,
//! volume), its box and size, what it was made with. Parts that did not change are folded into one line, so the
//! answer stays short; files written before the change are named as out of date.

use crate::meshops::{invariants, Invariants, TriMesh};
use crate::scene::Scene;
use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

#[derive(Clone, Debug)]
pub struct PartObs {
    pub name: String,
    /// Changes whenever the part's shape or settings change.
    pub sig: u64,
    pub inv: Invariants,
    pub tags: Vec<String>,
    pub material: String,
    pub group: Option<String>,
    pub instance_of: Option<String>,
}

/// A fingerprint of each part (shape, placement, material and export settings).
pub fn signatures(scene: &Scene) -> Vec<(String, u64)> {
    scene
        .objects
        .iter()
        .map(|o| {
            let mut h = DefaultHasher::new();
            format!("{:?}|{}|{:?}|{:?}|{:?}|{:?}|{:?}", o.shape, o.material, o.moved, o.rotated, o.scaled, o.opts, o.visible).hash(&mut h);
            (o.name.clone(), h.finish())
        })
        .collect()
}

/// Measure every part; `cache` keeps the measurements of unchanged parts between calls.
pub fn observe(scene: &Scene, detail: usize, cache: &mut HashMap<u64, Invariants>) -> Vec<PartObs> {
    let sigs = signatures(scene);
    let objs = scene.at(0.0);
    let mut out = vec![];
    for (i, ob) in scene.objects.iter().enumerate() {
        let sig = sigs[i].1;
        let inv = match cache.get(&sig) {
            Some(c) => c.clone(),
            None => {
                // A part hidden at the start (it appears later) is measured as it is at rest.
                let rest = || crate::shape::place(ob.shape.clone(), ob.scaled, ob.rotated, ob.moved).ok();
                let node = objs.iter().find(|o| o.0 == i).map(|o| o.1.clone()).or_else(rest);
                let inv = match node {
                    Some(n) => {
                        let n = n.optimize();
                        let (p, _, t) = crate::mesh::mesh_node(&n, detail);
                        let mut inv = invariants(&TriMesh { p, t });
                        // The box from the shape itself (the mesh sits slightly inside sharp edges).
                        let (lo, hi) = crate::lang::extent(&n);
                        inv.lo = lo;
                        inv.hi = hi;
                        inv
                    }
                    None => Invariants::default(),
                };
                cache.insert(sig, inv.clone());
                inv
            }
        };
        out.push(PartObs {
            name: ob.name.clone(),
            sig,
            inv,
            tags: ob.opts.tags.clone(),
            material: {
                // The paint the part's surface carries, else the part's own material.
                let m = objs.iter().find(|o| o.0 == i).map(|(_, n, _, _)| n.eval(n.bounds().0).mat).filter(|m| *m != usize::MAX).unwrap_or(ob.material);
                scene.materials.get(m).map(|m| m.name.clone()).unwrap_or_default()
            },
            group: ob.opts.group.clone(),
            instance_of: ob.opts.proto.clone(),
        });
    }
    out
}

fn line(o: &PartObs, unit: &str) -> String {
    let i = &o.inv;
    let size = i.hi - i.lo;
    format!(
        "{}: {} bbox=[{:.4},{:.4},{:.4}]..[{:.4},{:.4},{:.4}] size={:.4}x{:.4}x{:.4} {unit} mat={}{}{} tags=[{}]",
        o.name,
        i.line(),
        i.lo.x,
        i.lo.y,
        i.lo.z,
        i.hi.x,
        i.hi.y,
        i.hi.z,
        size.x,
        size.y,
        size.z,
        o.material,
        o.group.as_ref().map(|g| format!(" group={g}")).unwrap_or_default(),
        o.instance_of.as_ref().map(|p| format!(" inst_of={p}")).unwrap_or_default(),
        o.tags.join(",")
    )
}

/// The observation as text: changed parts first and in full; unchanged healthy parts folded when more than two
/// parts changed or many are unchanged; `stale` names files that are now out of date.
pub fn text(obs: &[PartObs], before: &HashMap<String, u64>, unit: &str, stale: &[String], removed: &[String]) -> String {
    let mut lines = vec![];
    let ok = obs.iter().all(|o| o.inv.ok());
    lines.push(format!("{} part(s), unit {unit}, {}", obs.len(), if ok { "all solids ok (WT=ok NM=0)" } else { "PROBLEMS: see parts marked !" }));
    let changed: Vec<&PartObs> = obs.iter().filter(|o| before.get(&o.name) != Some(&o.sig)).collect();
    let same: Vec<&PartObs> = obs.iter().filter(|o| before.get(&o.name) == Some(&o.sig)).collect();
    for o in &changed {
        let tag = if before.contains_key(&o.name) { "~" } else { "+" };
        lines.push(format!("{tag}{}{}", if o.inv.ok() { "" } else { "! " }, line(o, unit)));
    }
    for r in removed {
        lines.push(format!("-{r}"));
    }
    let fold = same.len() > 3 || (changed.len() > 2 && !same.is_empty());
    let healthy: Vec<&&PartObs> = same.iter().filter(|o| o.inv.ok()).collect();
    if fold && !healthy.is_empty() {
        lines.push(format!("= {} unchanged part(s) ok: {}", healthy.len(), healthy.iter().map(|o| o.name.as_str()).collect::<Vec<_>>().join(", ")));
        for o in same.iter().filter(|o| !o.inv.ok()) {
            lines.push(format!("=! {}", line(o, unit)));
        }
    } else {
        for o in &same {
            lines.push(format!("={}{}", if o.inv.ok() { "" } else { "! " }, line(o, unit)));
        }
    }
    if !stale.is_empty() {
        lines.push(format!("sync: out of date since this change: {}", stale.join(", ")));
    }
    lines.join("\n")
}

pub fn json(obs: &[PartObs], unit: &str) -> serde_json::Value {
    serde_json::json!({
        "unit": unit,
        "ok": obs.iter().all(|o| o.inv.ok()),
        "parts": obs.iter().map(|o| {
            let i = &o.inv;
            serde_json::json!({
                "name": o.name, "verts": i.verts, "faces": i.faces, "watertight": i.watertight, "non_manifold_edges": i.non_manifold_edges,
                "boundary_edges": i.boundary_edges, "genus": i.genus, "volume": i.volume, "area": i.area, "components": i.components,
                "ok": i.ok(), "bbox": [[i.lo.x, i.lo.y, i.lo.z], [i.hi.x, i.hi.y, i.hi.z]], "size": [i.hi.x - i.lo.x, i.hi.y - i.lo.y, i.hi.z - i.lo.z],
                "tags": o.tags, "material": o.material, "group": o.group, "instance_of": o.instance_of,
            })
        }).collect::<Vec<_>>(),
    })
}
