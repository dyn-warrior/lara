//! Meshes from the scene, for other 3D tools and 3D printing: each object's distance field is sampled on a grid and
//! turned into a closed triangle mesh (one vertex in each grid cell the surface passes through, placed at the average
//! of where the surface crosses the cell's edges; faces across every grid edge the surface cuts). Written as GLB
//! (glTF 2.0, one node and material per object), OBJ (+ MTL) or STL.

use crate::math::{v3, V3};
use crate::scene::Scene;
use crate::shape::Node;
use std::collections::HashMap;

pub struct Mesh {
    pub name: String,
    pub material: usize,
    pub positions: Vec<V3>,
    pub normals: Vec<V3>,
    pub triangles: Vec<[u32; 3]>,
}

/// Mesh one shape inside a box around its bounding sphere, with about `res` cells along the longest side.
pub fn mesh_node(node: &Node, res: usize) -> (Vec<V3>, Vec<V3>, Vec<[u32; 3]>) {
    let (c, r) = node.bounds();
    let n = res.clamp(16, 400);
    // Two empty cells of margin on every side, so the surface never reaches the outer layer of the grid.
    let r = r * 1.01 / (1.0 - 4.0 / n as f64) + 1e-3;
    let cell = 2.0 * r / n as f64;
    let origin = c - V3::splat(r);
    let at = |i: usize, j: usize, k: usize| origin + v3(i as f64, j as f64, k as f64) * cell;
    let m = n + 1;
    // Distances at the grid corners.
    let mut d = vec![0f64; m * m * m];
    let idx = |i: usize, j: usize, k: usize| (k * m + j) * m + i;
    let threads = std::thread::available_parallelism().map(|x| x.get()).unwrap_or(4);
    // Slabs of constant k, shared out between threads.
    let mut slabs = d.chunks_mut(m * m).enumerate();
    let per = m.div_ceil(threads);
    let mut groups: Vec<Vec<(usize, &mut [f64])>> = vec![];
    loop {
        let g: Vec<(usize, &mut [f64])> = slabs.by_ref().take(per).collect();
        if g.is_empty() {
            break;
        }
        groups.push(g);
    }
    std::thread::scope(|sc| {
        for g in groups {
            sc.spawn(move || {
                for (k, slab) in g {
                    for j in 0..m {
                        for i in 0..m {
                            slab[j * m + i] = node.eval(at(i, j, k)).d;
                        }
                    }
                }
            });
        }
    });
    // A vertex in every cell with a sign change.
    let mut vert_of: HashMap<(usize, usize, usize), u32> = HashMap::new();
    let mut positions = vec![];
    let corners = [(0, 0, 0), (1, 0, 0), (0, 1, 0), (1, 1, 0), (0, 0, 1), (1, 0, 1), (0, 1, 1), (1, 1, 1)];
    let edges = [(0, 1), (2, 3), (4, 5), (6, 7), (0, 2), (1, 3), (4, 6), (5, 7), (0, 4), (1, 5), (2, 6), (3, 7)];
    for k in 0..n {
        for j in 0..n {
            for i in 0..n {
                let vals: Vec<f64> = corners.iter().map(|(a, b, c)| d[idx(i + a, j + b, k + c)]).collect();
                let inside = vals.iter().filter(|v| **v < 0.0).count();
                if inside == 0 || inside == 8 {
                    continue;
                }
                let mut sum = V3::ZERO;
                let mut cnt = 0.0;
                for (a, b) in edges {
                    let (va, vb) = (vals[a], vals[b]);
                    if (va < 0.0) != (vb < 0.0) {
                        let t = va / (va - vb);
                        let pa = at(i + corners[a].0, j + corners[a].1, k + corners[a].2);
                        let pb = at(i + corners[b].0, j + corners[b].1, k + corners[b].2);
                        sum = sum + pa.lerp(pb, t);
                        cnt += 1.0;
                    }
                }
                vert_of.insert((i, j, k), positions.len() as u32);
                positions.push(sum / cnt);
            }
        }
    }
    // A quad across every grid edge the surface cuts, from the four cells around that edge.
    let mut triangles = vec![];
    for k in 1..n {
        for j in 1..n {
            for i in 1..n {
                let here = d[idx(i, j, k)] < 0.0;
                // Edges to the +x, +y and +z neighbours.
                for (axis, (di, dj, dk)) in [(0, (1, 0, 0)), (1, (0, 1, 0)), (2, (0, 0, 1))] {
                    if i + di > n || j + dj > n || k + dk > n {
                        continue;
                    }
                    let there = d[idx(i + di, j + dj, k + dk)] < 0.0;
                    if here == there {
                        continue;
                    }
                    let cells = match axis {
                        0 => [(i, j - 1, k - 1), (i, j, k - 1), (i, j, k), (i, j - 1, k)],
                        1 => [(i - 1, j, k - 1), (i - 1, j, k), (i, j, k), (i, j, k - 1)],
                        _ => [(i - 1, j - 1, k), (i, j - 1, k), (i, j, k), (i - 1, j, k)],
                    };
                    let Some(q) = cells.iter().map(|c| vert_of.get(c).copied()).collect::<Option<Vec<u32>>>() else { continue };
                    // Faces point out of the solid.
                    if here {
                        triangles.push([q[0], q[1], q[2]]);
                        triangles.push([q[0], q[2], q[3]]);
                    } else {
                        triangles.push([q[0], q[2], q[1]]);
                        triangles.push([q[0], q[3], q[2]]);
                    }
                }
            }
        }
    }
    // Where two sheets touch (thin walls, sharp facets), keep the surface manifold.
    let mut tm = crate::meshops::TriMesh { p: positions, t: triangles };
    crate::meshops::make_manifold(&mut tm);
    let (positions, triangles) = (tm.p, tm.t);
    let e = cell * 0.25;
    let normals = positions
        .iter()
        .map(|p| {
            let g = |o: V3| node.eval(*p + o).d - node.eval(*p - o).d;
            v3(g(v3(e, 0.0, 0.0)), g(v3(0.0, e, 0.0)), g(v3(0.0, 0.0, e))).norm()
        })
        .collect();
    (positions, normals, triangles)
}

/// Every visible object at time `t` as a mesh.
pub fn meshes(scene: &Scene, t: f64, res: usize) -> Vec<Mesh> {
    scene
        .at(t)
        .into_iter()
        .map(|(i, node, _, _)| {
            let (positions, normals, triangles) = mesh_node(&node.optimize(), res);
            Mesh { name: scene.objects[i].name.clone(), material: scene.objects[i].material, positions, normals, triangles }
        })
        .filter(|m| !m.triangles.is_empty())
        .collect()
}

/// Write every part of the scene to `path` (.glb, .obj, .stl, .3mf, .step, .svg, .png, .blend) with about `res`
/// mesh cells along each part. Answers with (parts, triangles).
pub fn export(scene: &Scene, path: &std::path::Path, res: usize) -> Result<(usize, usize), String> {
    let opts = crate::formats::ExportOptions { detail: res, ..Default::default() };
    crate::formats::export(scene, path, &opts).map(|(p, t, _)| (p, t))
}
