//! Every capability of the engine, exercised end to end: primitives, edges, faces, deformations, queries, the
//! solid checks, mesh dressing, every export format and reading meshes back.

use lara_scene3d::math::{v3, V3};
use lara_scene3d::meshops::{decimate, invariants, unwrap, TriMesh};
use lara_scene3d::{build, formats, lang, mesh, observe, query, Quality, Scene};
use std::collections::HashMap;

fn part<'a>(s: &'a Scene, name: &str) -> &'a lara_scene3d::shape::Node {
    &s.objects.iter().find(|o| o.name == name).unwrap_or_else(|| panic!("no part {name}")).shape
}

fn ext(s: &Scene, name: &str) -> (V3, V3) {
    lang::extent(&part(s, name).clone().optimize())
}

fn mesh_of(n: &lara_scene3d::shape::Node, res: usize) -> TriMesh {
    let (p, _, t) = mesh::mesh_node(&n.clone().optimize(), res);
    TriMesh { p, t }
}

fn near(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

fn tmp(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("lara3d-parity-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d.join(name)
}

#[test]
fn every_primitive_makes_a_closed_solid() {
    let src = r#"
a = block(1, 1, 1)
b = cylinder(0.5, 1, facets=6, place=(2, 0, 0))
c = cone(0.5, 0.1, 1, place=(4, 0, 0))
d = ball(0.5, facets=8, rings=6, place=(6, 0, 0))
e = ring(0.5, 0.15, facets=12, rings=8, place=(8, 0, 0))
f = hollow_cylinder(0.5, 0.3, 1, place=(10, 0, 0))
g = lathe([(0.3, 0), (0.4, 0.5), (0.2, 1)], facets=5, place=(12, 0, 0))
h = raise_outline([(0, 0), (1, 0), (1, 1), (0, 1)], 0, 0.3, holes=[[(0.4, 0.4), (0.6, 0.4), (0.6, 0.6), (0.4, 0.6)]], place=(14, 0, 0))
i = blend_outlines([(0, [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)]), (1, [(0.3 * cos(2 * pi * k / 12), 0.3 * sin(2 * pi * k / 12)) for k in range(12)])], place=(16, 0, 0))
j = screw(0.2, 0.25, 0.1, 5, place=(18, 0, 0))
k = sweep_along([(-0.05, -0.05), (0.05, -0.05), (0.05, 0.05), (-0.05, 0.05)], bezier([(0, 0, 0), (0.5, 0, 1), (1, 0, 0)]), twist=90, place=(20, 0, 0))
l = surface([[(0, 0, 0), (1, 0, 0.2), (2, 0, 0)], [(0, 1, 0.2), (1, 1, 0.5), (2, 1, 0.2)]], t=0.05, place=(22, 0, 0))
m = gear(12, module=0.1, h=0.2, bore=0.2, place=(26, 0, 0))
n = rod(nurbs([(0, 0, 0), (0.5, 1, 0), (1, 0, 0.5), (1.5, 1, 1)], degree=3), r=0.05, place=(28, 0, 0))
o = pill((0, 0, 0), (0, 0, 1), 0.2, place=(30, 0, 0))
p = ellipsoid(0.5, 0.3, 0.2, place=(32, 0, 0))
q = arc_rod(center=(0, 0, 0), rx=0.4, rz=0.3, r=0.05, place=(34, 0, 0))
"#;
    let b = build(src).unwrap();
    assert_eq!(b.parts.len(), 17);
    for o in &b.scene.objects {
        let m = mesh_of(&o.shape, 56);
        let inv = invariants(&m);
        assert!(inv.ok(), "{}: {}", o.name, inv.line());
        assert!(inv.volume > 0.0, "{}", o.name);
    }
    // Faceting: a 6-sided cylinder reaches its full radius at a corner (0 degrees) but not between corners.
    let cylb = part(&b.scene, "b");
    assert!(cylb.eval(v3(2.49, 0.0, 0.0)).d < 0.0 && cylb.eval(v3(2.0 + 0.49 * 30f64.to_radians().cos() * 0.0, 0.0, 0.0)).d < 0.0);
    assert!(cylb.eval(v3(2.0 + 0.45 * 30f64.to_radians().cos(), 0.45 * 30f64.to_radians().sin(), 0.0)).d > 0.0, "a flat side between corners");
    // The holed extrusion has a hole.
    assert!(part(&b.scene, "h").eval(v3(14.5, 0.5, 0.15)).d > 0.0);
    // The gear's tips reach the addendum circle (pitch radius 0.6 + module 0.1).
    let (lo, hi) = ext(&b.scene, "m");
    assert!(near(hi.x - 26.0, 0.7, 0.02) && near(lo.z, -0.1, 0.01), "gear {lo:?} {hi:?}");
    // The thread is 0.5 tall and reaches the major radius.
    let (lo, hi) = ext(&b.scene, "j");
    assert!(near(hi.z - lo.z, 0.5, 0.02) && near(hi.y, 0.25, 0.02), "thread {lo:?} {hi:?}");
}

#[test]
fn edges_and_faces() {
    let b = build(
        r#"
cham = block(1, 1, 1).soften(all, 0.1)
rnd = block(1, 1, 1, place=(2, 0, 0)).soften(all, 0.1, facets=3)
vert = block(1, 1, 1, place=(4, 0, 0)).soften(vertical, 0.2, facets=4)
rim = block(1, 1, 1, place=(6, 0, 0)).soften(top_edge, 0.2)
up = block(1, 1, 1, place=(8, 0, 0)).push_faces(top, 0.5)
down = block(1, 1, 1, place=(10, 0, 0)).push_faces(top, -0.25)
pocket = block(1, 1, 1, place=(12, 0, 0)).recess(top, 0.2, 0.3)
boss = block(1, 1, 1, place=(14, 0, 0)).recess(top, 0.3, -0.2)
side = block(1, 1, 1, place=(16, 0, 0)).push_faces(sides, 0.1)
"#,
    )
    .unwrap();
    let s = &b.scene;
    // A chamfer cuts the corner flat: the point just inside the old corner is now outside.
    assert!(part(s, "cham").eval(v3(0.48, 0.48, 0.48)).d > 0.0 && part(s, "cham").eval(v3(0.3, 0.3, 0.3)).d < 0.0);
    assert!(part(s, "rnd").eval(v3(2.48, 0.48, 0.48)).d > 0.0);
    // Vertical edges rounded, the top rim still sharp in the middle of a side.
    let v = part(s, "vert");
    assert!(v.eval(v3(4.48, 0.48, 0.0)).d > 0.0 && v.eval(v3(4.0, 0.49, 0.49)).d < 0.0);
    // Top rim chamfered: a point near the top edge is cut; one near the bottom edge is not.
    let r = part(s, "rim");
    assert!(r.eval(v3(6.0, 0.47, 0.47)).d > 0.0 && r.eval(v3(6.0, 0.47, -0.47)).d < 0.0);
    // A rim bevel keeps the part's height and its top face.
    let (lo, hi) = ext(s, "rim");
    assert!(near(hi.z - lo.z, 1.0, 0.002) && r.eval(v3(6.0, 0.0, 0.499)).d < 0.0, "{lo:?} {hi:?}");
    let g = build("g = gear(14, module=0.07, h=0.15).soften(outer_edge, 0.01)").unwrap();
    let (lo, hi) = ext(&g.scene, "g");
    assert!(near(hi.z - lo.z, 0.15, 0.002), "gear height {}", hi.z - lo.z);
    assert!(near(ext(s, "up").1.z, 1.0, 0.01), "extruded top at {}", ext(s, "up").1.z);
    assert!(near(ext(s, "down").1.z, 0.25, 0.01));
    let p = part(s, "pocket");
    assert!(p.eval(v3(12.0, 0.0, 0.4)).d > 0.0 && p.eval(v3(12.0, 0.0, 0.1)).d < 0.0 && p.eval(v3(12.45, 0.0, 0.45)).d < 0.0, "a pocket 0.3 deep inside a 0.2 rim");
    assert!(near(ext(s, "boss").1.z, 0.7, 0.01) && part(s, "boss").eval(v3(14.45, 0.0, 0.6)).d > 0.0);
    let (lo, hi) = ext(s, "side");
    assert!(near(hi.x - lo.x, 1.2, 0.02) && near(hi.z - lo.z, 1.0, 0.01));
}

#[test]
fn deformations_shells_and_cuts() {
    let b = build(
        r#"
bar = block(0.2, 0.2, 2, base_z=0).warp("bend", axis=z, angle=90)
tw = block(1, 0.2, 2, base_z=0, place=(3, 0, 0)).warp("twist", angle=90)
tp = block(1, 1, 2, base_z=0, place=(6, 0, 0)).warp("taper", factor=0.5)
cv = cylinder(0.1, 2, base_z=0, place=(9, 0, 0)).warp("curve", path=[(9, 0, 0), (9, 0, 1), (10, 0, 2)])
lt = block(1, 1, 1, place=(12, 0, 0)).warp("lattice", corners=[(11.5, -0.5, -0.5), (12.5, -0.5, -0.5), (11.5, 0.5, -0.5), (12.5, 0.5, -0.5), (11.5, -0.5, 0.5), (12.5, -0.5, 0.5), (11.0, 1.0, 1.0), (13.0, 1.0, 1.0)])
sd = ball(0.5, place=(15, 0, 0)).thicken(0.05, offset=0)
bs = ball(0.5, place=(18, 0, 0)).slice(normal=(0, 0, 1), offset=0)
cup = cylinder(0.4, 0.9, base_z=0, place=(21, 0, 0)).hollow(0.04)
"#,
    )
    .unwrap();
    let s = &b.scene;
    // Bent a quarter turn: the far end now lies sideways, low.
    let (lo, hi) = ext(s, "bar");
    assert!(hi.x > 0.9 && hi.z < 1.45, "bent bar {lo:?} {hi:?}");
    // Twisted a quarter turn: at the top the long side points along Y.
    let tw = part(s, "tw");
    assert!(tw.eval(v3(3.0, 0.45, 1.98)).d < 0.0 && tw.eval(v3(3.45, 0.0, 1.98)).d > 0.0);
    assert!(tw.eval(v3(3.45, 0.0, 0.02)).d < 0.0);
    // Tapered: the top is half as wide.
    let tp = part(s, "tp");
    assert!(tp.eval(v3(6.45, 0.0, 0.05)).d < 0.0 && tp.eval(v3(6.45, 0.0, 1.95)).d > 0.0 && tp.eval(v3(6.2, 0.0, 1.95)).d < 0.0);
    // Along a curve: the rod ends near the path's end.
    assert!(part(s, "cv").eval(v3(9.0 + 0.707, 0.0, 1.707)).d < 0.02 && part(s, "cv").eval(v3(9.0, 0.0, 1.9)).d > 0.0, "the rod follows the bend");
    // The lattice spreads the top of the box.
    let (_, hi) = ext(s, "lt");
    assert!(hi.z > 0.9 && hi.y > 0.9, "lattice top {hi:?}");
    // A wall centred on the sphere's surface; a sphere cut in half keeps the bottom.
    let sd = part(s, "sd");
    assert!(sd.eval(v3(15.5, 0.0, 0.0)).d < 0.0 && sd.eval(v3(15.0, 0.0, 0.0)).d > 0.0);
    let (_, hi) = ext(s, "bs");
    assert!(near(hi.z, 0.0, 0.01));
    let cup = part(s, "cup");
    assert!(cup.eval(v3(21.0, 0.0, 0.5)).d > 0.0 && cup.eval(v3(21.38, 0.0, 0.5)).d < 0.0 && cup.eval(v3(21.0, 0.0, 0.88)).d > 0.0);
    for o in &s.objects {
        let inv = invariants(&mesh_of(&o.shape, 64));
        assert!(inv.ok(), "{}: {}", o.name, inv.line());
    }
}

#[test]
fn genus_volume_and_measurements() {
    let b = build(
        r#"
ring = ring(1, 0.25)
plate = block(4, 2, 0.2, place=(0, 5, 0)).minus(cylinder(0.3, 1), place=[(-1, 5, 0), (1, 5, 0)])
a = block(1, 1, 1, place=(0, 10, 0))
c = block(1, 1, 1, place=(1.1, 10, 0))
"#,
    )
    .unwrap();
    let s = &b.scene;
    assert_eq!(invariants(&mesh_of(part(s, "ring"), 64)).genus, 1);
    let plate = invariants(&mesh_of(part(s, "plate"), 96));
    assert_eq!(plate.genus, 2, "{}", plate.line());
    let expect = 4.0 * 2.0 * 0.2 - 2.0 * std::f64::consts::PI * 0.09 * 0.2;
    assert!(near(plate.volume, expect, expect * 0.03), "{} vs {expect}", plate.volume);
    let gap = query::clearance(&part(s, "a").clone().optimize(), &part(s, "c").clone().optimize());
    assert!(near(gap, 0.1, 0.005), "gap {gap}");
    let (loops, area) = query::section(&part(s, "plate").clone().optimize(), 0.0);
    assert_eq!(loops, 3);
    assert!(near(area, 8.0 - 2.0 * std::f64::consts::PI * 0.09, 0.05), "area {area}");
    let f = query::features(&part(s, "plate").clone().optimize(), "m");
    assert!(f.contains("bore") && f.contains("symmetric about: x"), "{f}");
    // In a script the queries give values and notes.
    let b = build("a = block(1, 1, 1)\nc = block(1, 1, 1, place=(1.2, 0, 0))\ng = gap_between(a, c)\nh = block(g, g, g, place=(0, 3, 0))").unwrap();
    assert!(b.notes.iter().any(|n| n.starts_with("gap_between(a, c) = 0.2")), "{:?}", b.notes);
}

#[test]
fn mesh_dressing() {
    let s = build("b = ball(1)").unwrap().scene;
    let m = mesh_of(part(&s, "b"), 64);
    let before = m.t.len();
    let d = decimate(&m, 0.25, &|_| true);
    let inv = invariants(&d);
    assert!(inv.ok() && d.t.len() < before / 3, "{} -> {} ({})", before, d.t.len(), inv.line());
    assert!(near(inv.volume, 4.0 / 3.0 * std::f64::consts::PI, 0.15));
    let uv = unwrap(&d, 45.0, 0.01);
    assert!(uv.iter().flatten().all(|p| (0.0..=1.0).contains(&p[0]) && (0.0..=1.0).contains(&p[1])));
    // A chart is flattened without folding: every UV triangle keeps one orientation.
    let flipped = uv.iter().filter(|c| (c[1][0] - c[0][0]) * (c[2][1] - c[0][1]) - (c[2][0] - c[0][0]) * (c[1][1] - c[0][1]) < -1e-12).count();
    assert!(flipped * 20 < uv.len(), "{flipped} of {} folded", uv.len());
}

#[test]
fn every_export_format_and_reading_back() {
    let src = r##"
units("mm")
steel = material("steel", color=(0.6, 0.62, 0.66), metallic=1, roughness=0.3)
glass = material("glass", color="#cfe8ff", transmission=0.9, ior=1.45, roughness=0.05)
base = block(40, 30, 10, base_z=0).material(steel).group("kit/base").label_spot("logo", size=(10, 5), place=(0, -15, 5), normal=(0, -1, 0))
peg = cylinder(3, 10).rest_on(base).material(steel).smooth(30).unwrap().vertex_paint(low="#202020", high="#ffffff")
copies(peg, place=[(10, 0, 0), (-10, 0, 0)], name="pin", group="kit/pins")
dome = ball(6, place=(0, 8, 16)).material(glass).simplify(0.5).tangents("radial")
"##;
    let b = build(src).unwrap();
    let s = &b.scene;
    assert_eq!(s.unit.0, "mm");
    let opts = formats::ExportOptions { detail: 64, ..Default::default() };
    for ext in ["glb", "obj", "stl", "3mf", "step", "svg", "png"] {
        let p = tmp(&format!("kit.{ext}"));
        let (parts, _, _) = formats::export(s, &p, &opts).unwrap_or_else(|e| panic!("{ext}: {e}"));
        assert!(parts >= 4, "{ext}: {parts} parts");
        assert!(std::fs::metadata(&p).unwrap().len() > 300, "{ext}");
    }
    let glb = std::fs::read(tmp("kit.glb")).unwrap();
    assert_eq!(&glb[..4], b"glTF");
    let jlen = u32::from_le_bytes([glb[12], glb[13], glb[14], glb[15]]) as usize;
    let doc: serde_json::Value = serde_json::from_slice(&glb[20..20 + jlen]).unwrap();
    let names: Vec<&str> = doc["nodes"].as_array().unwrap().iter().filter_map(|n| n["name"].as_str()).collect();
    for n in ["kit", "base", "pins", "pin_0", "pin_1", "dome"] {
        assert!(names.contains(&n), "node {n} in {names:?}");
    }
    // The two pins share one mesh; the glass uses transmission; vertex colours, UVs and tangents are written.
    let mesh_of_node = |n: &str| doc["nodes"].as_array().unwrap().iter().find(|x| x["name"] == n).unwrap()["mesh"].as_u64();
    assert_eq!(mesh_of_node("pin_0"), mesh_of_node("pin_1"));
    assert!(doc["extensionsUsed"].as_array().unwrap().iter().any(|e| e == "KHR_materials_transmission"));
    let attrs: Vec<String> = doc["meshes"].as_array().unwrap().iter().flat_map(|m| m["primitives"].as_array().unwrap().iter().flat_map(|p| p["attributes"].as_object().unwrap().keys().cloned())).collect();
    for a in ["COLOR_0", "TEXCOORD_0", "TANGENT"] {
        assert!(attrs.iter().any(|x| x == a), "{a}");
    }
    assert!(doc["asset"]["extras"]["lara_decals"].as_array().map(|a| !a.is_empty()).unwrap_or(false));
    // Millimetres become metres in glTF: the base is 0.04 m wide.
    let pos_max = doc["accessors"].as_array().unwrap().iter().filter_map(|a| a["max"].as_array()).map(|m| m[0].as_f64().unwrap()).fold(0.0, f64::max);
    assert!(pos_max < 0.05 && pos_max > 0.01, "{pos_max}");
    let step = std::fs::read_to_string(tmp("kit.step")).unwrap();
    assert!(step.contains("ISO-10303-21") && step.contains("SI_UNIT(.MILLI.,.METRE.)") && step.contains("FACETED_BREP"));
    let mf = std::fs::read(tmp("kit.3mf")).unwrap();
    assert_eq!(&mf[..2], b"PK");
    assert!(String::from_utf8_lossy(&mf).contains("unit=\"millimeter\""));
    let svg = std::fs::read_to_string(tmp("kit.svg")).unwrap();
    assert!(svg.contains("FRONT") && svg.contains("TOP") && svg.contains("RIGHT") && svg.contains("40.000 mm"));
    assert_eq!(&std::fs::read(tmp("kit.png")).unwrap()[1..4], b"PNG");
    // An exact solid for a plain box.
    let only = build("block = block(2, 1, 1)").unwrap().scene;
    formats::export(&only, &tmp("block.step"), &opts).unwrap();
    let step = std::fs::read_to_string(tmp("block.step")).unwrap();
    assert!(step.contains("MANIFOLD_SOLID_BREP") && step.matches("ADVANCED_FACE").count() == 6);
    // Reading meshes back: the same size and volume (glb in metres, read in mm).
    for ext in ["glb", "stl", "obj"] {
        let script = format!("units(\"mm\")\nback = import_mesh(\"{}\")", tmp(&format!("kit.{ext}")).display().to_string().replace('\\', "/"));
        let rb = build(&script).unwrap_or_else(|e| panic!("{ext}: {e}"));
        let (lo, hi) = lang::extent(&rb.scene.objects[0].shape.clone().optimize());
        assert!(near(hi.x - lo.x, 40.0, 2.0), "{ext}: width {}", hi.x - lo.x);
        let (_, json) = lara_scene3d::import::inspect_file(&tmp(&format!("kit.{ext}")), "mm", None).unwrap();
        assert!(json["faces"].as_u64().unwrap() > 100, "{ext}");
    }
    // Only the part changed last, without scene.
    let one = formats::ExportOptions { scene_all: false, detail: 48, ..Default::default() };
    let (parts, _, notes) = formats::export(s, &tmp("last.glb"), &one).unwrap();
    assert!(parts == 1 && notes[0].contains("dome"), "{notes:?}");
    let _ = std::fs::remove_dir_all(tmp("x").parent().unwrap());
}

#[test]
fn scripts_keep_state_and_go_back() {
    let b = build("a = block(1, 1, 1)\nsave_point(\"one\")\nc = ball(1)\nreturn_to(\"one\")\nd = cylinder(1, 1)\nundo()\ne = cone(1, 0, 1)").unwrap();
    assert_eq!(b.parts, vec!["a", "e"]);
    let b = build("p = block(1, 1, 1)\ncopies(p, place=[(0, 0, 0), (2, 0, 0), (4, 0, 0)], name=\"row\")\nremove(\"row\")").unwrap();
    assert_eq!(b.parts, vec!["p"]);
    // Maths as specified.
    let b = build("x = -1 % 3\ny = round(2.5)\nz = round(-2.5)\nr1 = rand(4, 7)\nr2 = rand(4, 7)\nq = block(x, y, -z)").unwrap();
    let (lo, hi) = lang::extent(&b.scene.objects[0].shape.clone().optimize());
    assert!(near(hi.x - lo.x, 2.0, 1e-3) && near(hi.y - lo.y, 3.0, 1e-3) && near(hi.z - lo.z, 3.0, 1e-3));
    assert!(build("a = block(1, 1, 1)\nq = rand(0.5)").unwrap_err().contains("whole numbers"));
    assert!(build("a = block(1, 1, 1).soften(nope, 0.1)").unwrap_err().contains("not defined"));
}

#[test]
fn lint_contacts_and_observations() {
    let b = build("table = block(1, 1, 0.1, base_z=0)\ncup = cylinder(0.1, 0.2).rest_on(table)\nlamp = ball(0.1, place=(2, 0, 1))\nbook = block(0.3, 0.2, 0.05).rest_on(table).shift(0.3, 0.3, 0.002)").unwrap();
    let r = query::lint(&b.scene, "general", None);
    let text = r.text(false, "m");
    assert!(text.contains("FLOATING lamp"), "{text}");
    assert!(text.contains("table - cup: CONTACT"), "{text}");
    assert!(text.contains("NEAR_GAP") || text.contains("table - book: CONTACT"), "{text}");
    let mut cache = HashMap::new();
    let obs = observe::observe(&b.scene, 40, &mut cache);
    assert!(obs.iter().all(|o| o.inv.ok()));
    let first = observe::text(&obs, &HashMap::new(), "m", &[], &[]);
    assert!(first.lines().filter(|l| l.starts_with('+')).count() == 4, "{first}");
    let before: HashMap<String, u64> = obs.iter().map(|o| (o.name.clone(), o.sig)).collect();
    let b2 = build("table = block(1, 1, 0.1, base_z=0)\ncup = cylinder(0.12, 0.2).rest_on(table)\nlamp = ball(0.1, place=(2, 0, 1))\nbook = block(0.3, 0.2, 0.05).rest_on(table).shift(0.3, 0.3, 0.002)").unwrap();
    let obs2 = observe::observe(&b2.scene, 40, &mut cache);
    let second = observe::text(&obs2, &before, "m", &["preview.png".into()], &[]);
    assert!(second.contains("~cup") && second.contains("sync: out of date") && second.contains("=table"), "{second}");
}

#[test]
fn camera_frames_and_see_through_materials() {
    let b = build("glass = material(\"g\", color=\"#88ccff\", transmission=0.9)\nwall = block(2, 0.1, 2, place=(0, 1, 0)).material(\"red\", color=\"#ff0000\")\npane = block(1, 0.05, 1).material(glass)").unwrap();
    let frame = serde_json::json!({ "eye": [0, -5, 0], "target": [0, 0, 0], "up": [0, 0, 1], "width": 64, "height": 64, "ortho_height": 3 });
    let (px, w, h) = lara_scene3d::render_camera(&b.scene, &frame, 0.0, Quality::Draft).unwrap();
    assert_eq!((w, h, px.len()), (64, 64, 64 * 64 * 4));
    let c = &px[(32 * 64 + 32) * 4..(32 * 64 + 32) * 4 + 4];
    assert!(c[0] > c[1], "the red wall shows through the glass: {c:?}");
    assert!(lara_scene3d::render_camera(&b.scene, &serde_json::json!({ "eye": [0, -5, 0], "target": [0, 0, 0] }), 0.0, Quality::Draft).is_err());
}

#[test]
fn the_camera_can_be_keyed() {
    let b = build("duration(4)
box1 = block(1, 1, 1)
animate(\"camera\", t=0, distance=6, azimuth=-60, elevation=5)
animate(\"camera\", t=4, distance=2.5, azimuth=20, elevation=40, ease=\"inout\")").unwrap();
    let (a, z) = (b.scene.camera_at(0.0), b.scene.camera_at(4.0));
    assert!(((a.eye - a.target).len() - 6.0).abs() < 1e-6, "{a:?}");
    assert!(((z.eye - z.target).len() - 2.5).abs() < 1e-6, "{z:?}");
    assert!(z.eye.z > a.eye.z, "the camera rises (crane)");
}
