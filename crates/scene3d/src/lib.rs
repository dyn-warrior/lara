//! Lara's 3D engine (VDiT Labs). Models are written in LaraShape (or JSON scenes):
//! signed-distance shapes (primitives, lofts, sweeps, threads, sheets, imported meshes), booleans, bevels and
//! chamfers by edge, face extrude and inset, shells, deformations, patterns, instances and groups. The CPU renderer
//! draws stills and animation frames; `formats` writes glTF, OBJ, STL, 3MF, STEP, SVG drawings, PNG and Blender
//! files; `query` measures (clearance, sections, features, contacts, lint) and `observe` reports what changed.

pub mod fields;
pub mod figure;
pub mod formats;
pub mod import;
pub mod math;
pub mod mesh;
pub mod meshops;
pub mod observe;
pub mod lang;
pub mod live;
pub mod query;
pub mod render;
pub mod scene;
pub mod shape;

pub use lang::{build, build_with, Options};
pub use render::{Quality, Renderer};
pub use scene::Scene;

/// The reference an AI agent (or a person) needs to write models. Returned by Lara's `model3d_guide` tool.
pub const GUIDE: &str = r##"# LaraShape: Lara's 3D modelling language

One statement per line; Z is up; units are metres unless units("mm") etc.; angles are degrees. A part is a primitive
followed by steps, each after a dot: `name = primitive(...).step(...).step(...)`. Steps apply in order to
everything before them in the statement. A statement goes on over several lines when the next line starts with `.`, or inside brackets. `#` starts a comment. Scalars (`n = 6`) persist in the
session; `def name(a, b=1) = expr` makes a function; `[expr for i in range(n)]` makes lists (a list of shapes is
their union). Parts whose names start with `_` are helpers (usable, not exported). remove("name") removes a part.

    units("mm")
    steel = material("steel", color=(0.55, 0.6, 0.68), metallic=1, roughness=0.3)
    n = 6
    flange = cylinder(40, 8, base_z=0).soften(top_edge, 1.5, facets=3)
      .minus(cylinder(12, 20))
      .minus(cylinder(3.2, 20), place=[(28 * cos(2 * pi * i / n), 28 * sin(2 * pi * i / n), 0) for i in range(n)])
      .material(steel)
    boss = hollow_cylinder(16, 12, 10).rest_on(flange).material(steel)

## Primitives (centred on the origin; all take place=(x,y,z) or place=[(...), ...] for copies, base_z=, turn=(rx,ry,rz))
block(sx, sy, sz, round=r)              cylinder(r, h, facets=, axis=x|y|z, round=r)   cone(r0, r1, h, facets=)
ball(r, facets=, rings=)              ring(R, r, facets=, rings=)             hollow_cylinder(r_out, r_in, h, facets=)
ellipsoid(rx, ry, rz)                 pill((x,y,z), (x,y,z), r)           gear(teeth, module=1, h=1, pressure_angle=20, bore=0)
lathe([(r, z), ...], facets=)         a lathe profile around Z (closes down to the axis); facets=5 makes 5 flat sides
raise_outline([(x, y), ...], z0, z1, holes=[[(x, y), ...], ...])   an outline made solid between two heights
blend_outlines([(z, [(x, y), ...]), ...], facets=24, smooth=, t=0)         solid between outlines; t= makes an open wall
sweep_along(profile2d, path3d, scale_end=1, twist=0, closed=false)  an outline carried along a 3D path
rod([(x,y,z), ...], r=)              arc_rod(center=, rx=, rz=, start=-90, end=90, r=)
screw(r_minor, r_major, pitch, turns)                         a screw thread along Z
surface([[(x,y,z), ...], ...], t=0.02, closed=false)             a thick surface through rows of points
letters("TEXT", height=0.5, depth=0.1, font="arialbd.ttf")      upright letters facing the front (-Y)
import_mesh("file.glb" | ".obj" | ".stl", y_up=)                       a mesh from a file, as a solid
join(a, b, ..., smooth=k)            [a, b] also means their union
facets= on cylinder, cone, ball, ring, hollow_cylinder and lathe makes flat facets (cylinder(r, h, facets=6) has corners at k*60
degrees); without facets the surface is perfectly round.

## Curves (lists of points for rod, sweep_along and warp("curve"))
bezier([(x,y,z), ...], facets=24)       nurbs([(x,y,z), ...], degree=3, facets=32, weights=[...])

## Steps (after a dot)
plus(shape, place=, smooth=k)   minus(shape, place=, smooth=k)   overlap(shape)
shift(x, y, z)   turn(rx, ry, rz)   resize(s) or resize(sx, sy, sz)   mirror(x|y|z) (keeps both halves)
repeat(n, (dx,dy,dz))     repeat_around(n, r=, axis=z)
hollow(t, open_top=true)               a wall inside; thicken(t, offset=-1|0|1, open_top=false) wall inside/centred/outside
soften(edges, w, facets=1)               facets=1 is a flat chamfer, 2+ rounds. edges: all, sharp, sharp:<deg>, vertical,
                                      horizontal, top_edge, bottom_edge, outer_edge, seam (joins only), boundary, between(a, b)
round(w)                              round every edge;  smooth_surface(levels=1, crease=false)  smooth the whole part
push_faces(faces, d)                     push faces out (or in when d < 0);  recess(faces, amt, depth=0) sink or raise a panel
   faces: top, bottom, front, back, left, right, sides, all
warp("bend"|"twist"|"taper", axis=z, angle=45, factor=0.5)   warp("curve", path=[...], axis=z)
warp("lattice", corners=[8 points: 000,100,010,110,001,101,011,111])
slice(normal=(0,0,1), offset=0, clear_inner=false)            cut away the side the normal points to
rest_on(base, gap=0)  rest on top of base (Z only; X/Y kept)   line_up(x|y|z, min|center|max, value)   drop_to(z)
material(name) or material("name", color=, metallic=, roughness=, alpha=, emissive=, emissive_strength=, transmission=, ior=,
    double_sided=, faces=top|...)     color("#hex") or color(r, g, b[, a])
group("a/b")   anchor("base"|"center"|"origin"|(x,y,z))   label_spot("label", size=(w,h), place=, normal=, up=, mode=)
Export dressing: smooth(angle=35, weighted=true)  flat()  unwrap(angle=45, margin=0.01)  tangents("mikk"|"radial")
   vertex_paint(color=, low=, high=, axis=z, sun=, shadow=, ambient=0.35, steps=0, ao=0, faces=, multiply=false)
   simplify(ratio=0.5, faces=)   rebuild_mesh(voxel_size=0)

## Scene graph
copies(part, place=[(x,y,z), ...], turn=[...], scale=..., group="a/b", name="bar")   copies sharing one mesh (name_0, name_1...)
group("a/b", ["part", ...])           put parts in a hierarchy (exported as glTF parents)
Bare statements set defaults: anchor("base"), smooth(50), flat(), units("mm").

## Queries (the answer is printed in the notes; also usable as values)
gap_between(a, b)   smallest gap (negative = overlap)       cross_section(part, z)   (loops, area) at height z
shape_report(part)    flat faces, holes, symmetry, wall thickness
save_point("tag")  return_to("tag")  undo()               inside a script, or as the session's tx tool

## Values and maths
Numbers, + - * / % (floored, like Python) **, (x, y, z) tuples (they add and scale), lists, comprehensions.
sin cos tan asin acos atan atan2 sqrt abs floor ceil round min max clamp pow rad deg len pi
rand(i, seed=0): a fixed number in [0, 1) for whole-number i and seed (the same on every run).

## Materials
Polished metal: metallic 1, roughness 0.15-0.3. Plastic 0.3-0.5. Clay, wood, cloth 0.6-1. Glow: emissive 2-6 on a
dark world. Glass or water: transmission 0.85-1, ior 1.45 (water 1.33). Smoke, tinted film: alpha 0.2-0.5.

## Look and motion (for pictures and video)
camera(azimuth=-30, elevation=20, distance=, fov=35, target=(x,y,z), orbit=360, position=(x,y,z), up=, ortho_height=, fisheye=0..1)
lights("studio" | "soft" | "dramatic" | "sunset")
world(background="studio" | "dark" | "transparent" | "#hex", floor="studio" | "shadow" | "none" | "#hex")
duration(seconds)   animate("part", t=0, move=(x,y,z), rotate=(rx,ry,rz), scale=s, ease="linear"|"in"|"out"|"inout")
animate("camera", t=0, azimuth=, elevation=, distance=, fov=, target=(x,y,z), position=(x,y,z), ease=)   a camera move:
  keys at times; e.g. a push-in (distance 6 -> 2.5), a crane (elevation 5 -> 45), an arc (azimuth -60 -> 20), a dolly
  past the subject (position and target keyed). Moves sell a shot: one clear move per shot, eased in and out.

## People (posable figures)
me = figure(pose="sit", height=1.75, build=1, skin=, top=, bottom=, shoes=, hair=, color=, place=(x,y,z), turn=(0,0,deg))
  A mannequin standing on its origin, facing the front (-Y); its left is +X. Colours take a material or a colour
  ("#7a1020"); unset ones follow skin/color. Joints can be set by hand on top of the pose: spine, neck, body,
  l_shoulder, l_elbow, r_shoulder, r_elbow, l_hip, l_knee, l_ankle, r_hip, r_knee, r_ankle = (forward, sideways, twist).
  Poses: stand, sit (seat 0.47 m), type (hands on a desk 0.74 m), relax (hands behind the head), lean, think, wave,
  arms_up, point, walk_a, walk_b, run_a, run_b, dance_a, dance_b (ballroom hold), dance_free, hold, crouch, lie, t_pose.
  animate("me", t=2, pose="stand") changes pose smoothly between keys (alternate walk_a/walk_b or dance_a/dance_b
  about every 0.5 s for a cycle). Place a sitting figure so its hips are just above the chair seat, a little forward.

## Set changes
scatter("office", t=10, duration=1, mode="out" | "in", spread=, seed=0)   the parts of a set fly apart and vanish
  ("out") or fly in from all sides and come together ("in"). Takes a part, a list of parts, a group, or "prefix*".
  For a set change in one take: scatter(old set, mode="out") and scatter(new set, mode="in") at about the same time,
  with the person (a figure) staying put. camera(fisheye=0.6) gives a wide retro lens.

## Good practice
- Real sizes; build big forms first, then cuts and details; name every part and give it a material.
- Make cutters a little longer than what they cut, so no two faces lie exactly flush.
- Rest parts on each other (base_z=0, rest_on(base)); check the contact graph (lint) for floating or overlapping parts.
- Soften real edges (1-2% of the size). Look at a preview after each change.
- Advanced topics: model3d_guide with topic warp, curves, uv, rebuild, scene, query, grammar.
"##;

/// Short references on one subject at a time.
pub fn topic(name: &str) -> Option<&'static str> {
    Some(match name {
        "warp" => "LaraShape // Warp & Thicken:\n- thicken(t, offset=-1, open_top=false): a wall of thickness t around the surface; offset -1 inside, 0 centred, 1 outside. Safe on curved and concave shapes.\n- warp(\"bend\"|\"twist\"|\"taper\", axis=x|y|z, angle=45, factor=0.5): bend turns the part's length along the axis through `angle` degrees (towards +X for axis z, towards +Y... the first other axis); twist turns it `angle` degrees end to end; taper shrinks the far end to (1 - factor). About the part's own centre line.\n- warp(\"curve\", path=[(x,y,z), ...], axis=z): the part's length laid along the path (bezier()/nurbs() work), turning as little as possible.\n- warp(\"lattice\", corners=[8 points in x, y, z bit order 000,100,010,110,001,101,011,111]): the part's box moved to the eight corners (free-form cage).",
        "curves" => "LaraShape // Curves & Holes:\n- bezier([(x,y,z), ...], facets=24): points along a Bezier curve, for rod(), sweep_along(), warp(\"curve\").\n- nurbs([(x,y,z), ...], degree=3, facets=32, weights=[...]): a clamped NURBS curve (Cox-de Boor).\n- raise_outline(outer, z0, z1, holes=[[(x,y), ...], ...]): an outline with holes made solid.\n- sweep_along(profile2d, path3d, scale_end=1, twist=0, closed=false): an outline carried along a path, growing to scale_end and turning `twist` degrees; closed joins the ends.\n- blend_outlines([(z, outline), ...], facets=24, smooth=, t=0): through outlines at heights.",
        "uv" | "normals" => "LaraShape // Normals, Tangents, UVs, Colours, Detail (all written into the exported mesh):\n- smooth(angle=35, weighted=true) / flat(): normals averaged across edges flatter than `angle`; bare smooth(50) or flat() sets the default for every part that sets none.\n- unwrap(angle=45, margin=0.01): conformal (LSCM) UV charts packed into [0,1]^2 (also writes tangents).\n- tangents(\"mikk\"|\"radial\", origin=, axis=): glTF TANGENT; radial runs around an axis (spun metal).\n- vertex_paint(color=, low=, high=, axis=z, sun=, shadow=, ambient=0.35, steps=0, ao=0, faces=, multiply=false): baked vertex colours (gradients, toon ramps, occlusion) as glTF COLOR_0; the renderer shows them too.\n- simplify(ratio=0.5, faces=): fewer triangles (quadric edge collapse), still closed.",
        "rebuild" => "LaraShape // Rebuild, Slice & Import:\n- rebuild_mesh(voxel_size=0): the mesh is made at this cell size (0 = the part's diagonal / 28).\n- slice(normal=(0,0,1), offset=0, clear_inner=false): cut by a plane and close the cut; the side the normal points to goes (clear_inner removes the other side).\n- import_mesh(\"file.glb|obj|stl\", y_up=): a mesh from a file as a solid (glTF is Y-up and in metres; obj/stl as they are).\n- shape_report(part): flat faces, holes and bosses, symmetry, wall thickness.",
        "scene" => "LaraShape // Scene graph, hierarchy & instances:\n- part.group(\"pavilion/drum\") or group(\"pavilion/drum\", [\"a\", \"b\"]): glTF parent nodes, no booleans.\n- copies(part, place=[(x,y,z), ...], turn=[(rx,ry,rz), ...], scale=..., group=, name=\"bar\"): copies named bar_0, bar_1... sharing one mesh.\n- part.label_spot(\"label\", size=(w,h[,d]), place=, normal=, up=, mode=\"foil_sticker\"): a frame for a label, in glTF extras.\n- Equal parts, also moved or turned, share one mesh in the .glb automatically.\n- anchor(\"base\"|\"center\"|\"origin\") bare sets every part's node origin; part.anchor(\"base\") or anchor((x,y,z)) one part (no mesh sharing when pivots are used).\n- Export with scene=true for every part (.glb/.blend hierarchy, .obj groups, .3mf objects, .step solids, combined .stl, .png/.svg of all); otherwise only the part changed last.\n- _name parts are helpers; remove(\"name\") removes a part or an instance set.",
        "query" => "LaraShape // Measuring:\n- gap_between(a, b): the smallest gap between two parts (negative: they overlap by that much).\n- cross_section(part, z): (loops, area) of the cut at height z.\n- shape_report(part): flat faces, holes, islands, symmetry, wall thickness.\n- lint (inspect with lint=true, profile general|mechanical|print): floating parts, overlaps, near gaps, razor edges, thin walls, overhangs, and the contact graph (INTERSECTING, CONTACT, NEAR_GAP, DISJOINT).",
        "grammar" | "gbnf" => GBNF,
        _ => return None,
    })
}

pub const TOPICS: &[&str] = &["warp", "curves", "uv", "rebuild", "scene", "query", "grammar"];

/// The grammar of LaraShape for constrained decoding (GBNF).
pub const GBNF: &str = r###"root      ::= (line "\n")* line?
line      ::= ws (stmt)? ws comment?
comment   ::= "#" [^\n]*
stmt      ::= def | assign | expr
def       ::= "def" ws1 ident ws "(" ws params? ws ")" ws "=" ws expr
params    ::= param (ws "," ws param)*
param     ::= ident (ws "=" ws expr)?
assign    ::= ident ws "=" ws expr
expr      ::= sum (wsn "." ws call)*
sum       ::= product (ws ("+" | "-") ws product)*
product   ::= unary (ws ("*" | "/" | "%" | "**") ws unary)*
unary     ::= ("-" | "+")? atom
atom      ::= number | string | call | selector | ident | tuple | list | comp
call      ::= ident ws "(" ws args? ws ")"
args      ::= arg (ws "," ws arg)* (ws ",")?
arg       ::= (ident ws "=" ws)? expr
tuple     ::= "(" ws expr (ws "," ws expr)* (ws ",")? ws ")"
list      ::= "[" ws (expr (ws "," ws expr)* (ws ",")?)? ws "]"
comp      ::= "[" ws expr ws1 "for" ws1 ident ws1 "in" ws1 expr ws "]"
selector  ::= "sharp:" number
ident     ::= [A-Za-z_] [A-Za-z0-9_]*
number    ::= [0-9]+ ("." [0-9]*)? ([eE] [-+]? [0-9]+)? | "." [0-9]+
string    ::= "\"" [^"\n]* "\"" | "'" [^'\n]* "'"
ws        ::= [ \t]*
ws1       ::= [ \t]+
wsn       ::= [ \t\n]*
"###;

/// Render one frame from an explicit camera: {"eye": [x,y,z], "target": [x,y,z], "up": [x,y,z], "width": w,
/// "height": h, "ortho_height": s | "fov_y_degrees": d}. RGBA pixels and the size.
pub fn render_camera(scene: &Scene, frame: &serde_json::Value, t: f64, q: Quality) -> Result<(Vec<u8>, u32, u32), String> {
    let v3of = |k: &str| -> Result<math::V3, String> {
        let a = frame.get(k).and_then(|v| v.as_array()).filter(|a| a.len() == 3).ok_or(format!("camera frame: {k} is [x, y, z]."))?;
        let n: Vec<f64> = a.iter().filter_map(|x| x.as_f64()).collect();
        if n.len() != 3 {
            return Err(format!("camera frame: {k} is [x, y, z]."));
        }
        Ok(math::v3(n[0], n[1], n[2]))
    };
    let (eye, target) = (v3of("eye")?, v3of("target")?);
    let up = if frame.get("up").is_some() { v3of("up")? } else { math::v3(0.0, 0.0, 1.0) };
    let w = frame.get("width").and_then(|v| v.as_u64()).unwrap_or(800);
    let h = frame.get("height").and_then(|v| v.as_u64()).unwrap_or(600);
    if !(1..=2048).contains(&w) || !(1..=2048).contains(&h) {
        return Err("camera frame: width and height are 1 to 2048 pixels.".into());
    }
    let ortho = frame.get("ortho_height").and_then(|v| v.as_f64());
    let fov = frame.get("fov_y_degrees").and_then(|v| v.as_f64());
    match (ortho, fov) {
        (Some(_), Some(_)) | (None, None) => return Err("camera frame: give exactly one of ortho_height or fov_y_degrees.".into()),
        (Some(o), None) if o <= 0.0 => return Err("camera frame: ortho_height must be above 0.".into()),
        (None, Some(f)) if !(f > 0.0 && f < 180.0) => return Err("camera frame: fov_y_degrees is between 0 and 180.".into()),
        _ => {}
    }
    let mut s = scene.clone();
    s.camera.keys.clear();
    s.camera.orbit = 0.0;
    let b = &mut s.camera.base;
    b.insert("position".into(), serde_json::json!([eye.x, eye.y, eye.z]));
    b.insert("target".into(), serde_json::json!([target.x, target.y, target.z]));
    b.insert("up".into(), serde_json::json!([up.x, up.y, up.z]));
    match ortho {
        Some(o) => {
            b.insert("ortho_height".into(), serde_json::json!(o));
        }
        None => {
            b.remove("ortho_height");
            b.insert("fov".into(), serde_json::json!(fov.unwrap_or(35.0)));
        }
    }
    Ok((Renderer::new(&s).render(w as u32, h as u32, t, q), w as u32, h as u32))
}

/// The named views: (label, azimuth, elevation). "quad" puts front, right, top and iso in one picture.
pub const VIEWS: &[(&str, f64, f64)] = &[("iso", -45.0, 32.0), ("front", 0.0, 0.0), ("back", 180.0, 0.0), ("right", 90.0, 0.0), ("left", -90.0, 0.0), ("top", 0.0, 89.0)];

/// Render one picture from a named view ("camera" keeps the scene's own camera, "quad" makes a 2x2 sheet of
/// front, right, top and iso). RGBA pixels.
pub fn render_view(scene: &Scene, view: &str, w: u32, h: u32, t: f64, q: Quality) -> Result<Vec<u8>, String> {
    let with_view = |az: f64, el: f64| {
        let mut s = scene.clone();
        s.camera.base.insert("azimuth".into(), serde_json::json!(az));
        s.camera.base.insert("elevation".into(), serde_json::json!(el));
        s.camera.base.remove("position");
        s.camera.keys.clear();
        s.camera.orbit = 0.0;
        s
    };
    match view {
        "camera" | "" => Ok(Renderer::new(scene).render(w, h, t, q)),
        "quad" => {
            let (hw, hh) = ((w / 2).max(1), (h / 2).max(1));
            let mut out = vec![0u8; (w * h * 4) as usize];
            for (k, name) in ["front", "right", "top", "iso"].iter().enumerate() {
                let (_, az, el) = VIEWS.iter().find(|v| v.0 == *name).copied().unwrap_or(("iso", -45.0, 32.0));
                let px = Renderer::new(&with_view(az, el)).render(hw, hh, t, q);
                let (ox, oy) = ((k as u32 % 2) * hw, (k as u32 / 2) * hh);
                for y in 0..hh {
                    for x in 0..hw {
                        let (dx, dy) = (ox + x, oy + y);
                        if dx < w && dy < h {
                            let s = ((y * hw + x) * 4) as usize;
                            let d = ((dy * w + dx) * 4) as usize;
                            out[d..d + 4].copy_from_slice(&px[s..s + 4]);
                        }
                    }
                }
            }
            Ok(out)
        }
        name => {
            let (_, az, el) = VIEWS.iter().find(|v| v.0 == name).copied().ok_or_else(|| format!("No view called {name} (views: camera, quad, {}).", VIEWS.iter().map(|v| v.0).collect::<Vec<_>>().join(", ")))?;
            Ok(Renderer::new(&with_view(az, el)).render(w, h, t, q))
        }
    }
}

/// A short report of a scene: each object's size and where it sits, for checking before rendering.
pub fn check(scene: &Scene) -> String {
    let mut lines = vec![format!("{} objects, {} materials, {} s long.", scene.objects.len(), scene.materials.len() - 1, scene.duration)];
    for (i, n, c, r) in scene.at(0.0) {
        let ob = &scene.objects[i];
        let _ = r;
        // The paint the part's surface carries, else the part's own material.
        let m = match n.eval(c).mat {
            usize::MAX => ob.material,
            m => m,
        };
        let mat = &scene.materials[m.min(scene.materials.len() - 1)].name;
        let (lo, hi) = lang::extent(&n.clone().optimize());
        let u = &scene.unit.0;
        lines.push(format!(
            "- {}: size {:.2} x {:.2} x {:.2} {u}, from z {:.2} to {:.2}, centre ({:.2}, {:.2}), material {}{}",
            ob.name,
            hi.x - lo.x,
            hi.y - lo.y,
            hi.z - lo.z,
            lo.z,
            hi.z,
            (lo.x + hi.x) / 2.0,
            (lo.y + hi.y) / 2.0,
            mat,
            if ob.keys.is_empty() { "" } else { ", animated" }
        ));
    }
    let cam = scene.camera_at(0.0);
    lines.push(format!("Camera at ({:.2}, {:.2}, {:.2}) looking at ({:.2}, {:.2}, {:.2}), fov {:.0}.", cam.eye.x, cam.eye.y, cam.eye.z, cam.target.x, cam.target.y, cam.target.z, cam.fov));
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use math::v3;

    fn scene(json: &str) -> Scene {
        Scene::parse(json).unwrap()
    }

    #[test]
    fn primitives_measure_the_right_distances() {
        let p = shape::Parser { materials: &["default".to_string()] };
        let s = |j: &str| p.node(&serde_json::from_str(j).unwrap(), "t").unwrap();
        assert!((s(r#"{"sphere": 1}"#).eval(v3(2.0, 0.0, 0.0)).d - 1.0).abs() < 1e-9);
        assert!((s(r#"{"box": [2, 2, 2]}"#).eval(v3(0.0, 0.0, 3.0)).d - 2.0).abs() < 1e-9);
        assert!(s(r#"{"box": [2, 2, 2]}"#).eval(V3Zero()).d < 0.0);
        assert!((s(r#"{"cylinder": {"r": 1, "h": 2}}"#).eval(v3(3.0, 0.0, 0.0)).d - 2.0).abs() < 1e-9);
        assert!((s(r#"{"torus": {"R": 1, "r": 0.25}}"#).eval(v3(1.0, 0.0, 0.0)).d + 0.25).abs() < 1e-9);
        // A hole cut through a box: the centre is outside, the wall inside.
        let ring = s(r#"{"subtract": [{"box": [2, 2, 0.2]}, {"cylinder": {"r": 0.5, "h": 1}}]}"#);
        assert!(ring.eval(V3Zero()).d > 0.0 && ring.eval(v3(0.8, 0.0, 0.0)).d < 0.0);
        // Moved and turned.
        let moved = s(r#"{"box": [2, 0.2, 0.2], "rotate": [0, 0, 90], "move": [5, 0, 0]}"#);
        assert!(moved.eval(v3(5.0, 0.9, 0.0)).d < 0.0 && moved.eval(v3(5.9, 0.0, 0.0)).d > 0.0);
        // A turned outline.
        let cup = s(r#"{"revolve": {"profile": [[0, 0], [0.5, 0], [0.5, 1], [0, 1]]}}"#);
        assert!(cup.eval(v3(0.2, 0.2, 0.5)).d < 0.0 && cup.eval(v3(0.6, 0.0, 0.5)).d > 0.0);
    }

    #[allow(non_snake_case)]
    fn V3Zero() -> math::V3 {
        math::V3::ZERO
    }

    #[test]
    fn mistakes_are_explained() {
        let e = Scene::parse(r#"{"objects": [{"shape": {"sphear": 1}}]}"#).unwrap_err();
        assert!(e.contains("name one shape") && e.contains("sphear"), "{e}");
        let e = Scene::parse(r#"{"objects": [{"shape": {"sphere": 1}, "material": "gold"}]}"#).unwrap_err();
        assert!(e.contains("no material called \"gold\""), "{e}");
        let e = Scene::parse(r#"{"objects": [{"shape": {"box": [1, 0, 1]}}]}"#).unwrap_err();
        assert!(e.contains("above 0"), "{e}");
        let e = Scene::parse(r#"{"objects": [{"shape": {"sphere": 1, "colour": "red"}}]}"#).unwrap_err();
        assert!(e.contains("unknown setting \"colour\""), "{e}");
        assert!(Scene::parse("{nope").unwrap_err().contains("not valid JSON"));
    }

    #[test]
    fn animation_and_camera_follow_their_keys() {
        let s = scene(r#"{"duration": 4, "objects": [{"name": "b", "shape": {"sphere": 0.5},
            "animate": [{"t": 0, "move": [0, 0, 0]}, {"t": 4, "move": [4, 0, 0], "ease": "linear"}]}],
            "camera": {"orbit": 360, "distance": 5, "elevation": 0, "azimuth": 0}}"#);
        let (_, _, c, _) = &s.at(2.0)[0];
        assert!((c.x - 2.0).abs() < 1e-9, "{c:?}");
        let (a, b) = (s.camera_at(0.0).eye, s.camera_at(2.0).eye);
        // Half an orbit later the camera is on the other side.
        assert!(a.y < 0.0 && b.y > 0.0, "{a:?} {b:?}");
    }

    #[test]
    fn a_scene_renders_with_the_object_in_the_middle() {
        let s = scene(r##"{"materials": {"red": {"color": "#d33"}}, "objects": [{"name": "ball", "shape": {"sphere": 0.5}, "material": "red", "move": [0, 0, 0.5]}]}"##);
        let px = Renderer::new(&s).render(64, 48, 0.0, Quality::Draft);
        assert_eq!(px.len(), 64 * 48 * 4);
        let at = |x: usize, y: usize| &px[(y * 64 + x) * 4..(y * 64 + x) * 4 + 4];
        let centre = at(32, 24);
        assert!(centre[0] > centre[2] + 30, "the middle is the red ball: {centre:?}");
        let corner = at(1, 1);
        assert!(corner[3] == 255 && (corner[0] as i32 - corner[2] as i32).abs() < 30, "the corner is the grey studio: {corner:?}");
        // A transparent backdrop leaves the corners clear for compositing.
        let s = scene(r##"{"objects": [{"shape": {"sphere": 0.5}}], "world": {"background": "transparent", "floor": "none"}}"##);
        let px = Renderer::new(&s).render(32, 32, 0.0, Quality::Draft);
        assert_eq!(px[3], 0, "a clear corner");
        assert_eq!(px[(16 * 32 + 16) * 4 + 3], 255, "a solid middle");
    }

    #[test]
    fn meshes_are_closed_and_point_outwards() {
        let s = scene(r#"{"objects": [{"name": "b", "shape": {"box": {"size": [1, 1, 1], "round": 0.1}}}, {"name": "s", "shape": {"sphere": 0.4}, "move": [2, 0, 0]}]}"#);
        let ms = mesh::meshes(&s, 0.0, 48);
        assert_eq!(ms.len(), 2);
        for m in &ms {
            // Signed volume from the triangles: positive when faces point out; near the true volume.
            let vol: f64 = m.triangles.iter().map(|t| {
                let [a, b, c] = t.map(|i| m.positions[i as usize]);
                a.dot(b.cross(c)) / 6.0
            }).sum();
            let expect = if m.name == "b" { 1.0 - 0.1 } else { 4.0 / 3.0 * std::f64::consts::PI * 0.064 };
            assert!(vol > 0.0 && (vol - expect).abs() / expect < 0.15, "{}: volume {vol}, expected about {expect}", m.name);
            // Closed: every edge is shared by exactly two triangles.
            let mut edges = std::collections::HashMap::new();
            for t in &m.triangles {
                for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                    *edges.entry((a.min(b), a.max(b))).or_insert(0) += 1;
                }
            }
            let bad: Vec<_> = edges.iter().filter(|(_, &n)| n != 2).collect();
            assert!(bad.is_empty(), "{} is not closed: {} of {} edges, e.g. {:?}", m.name, bad.len(), edges.len(), &bad[..bad.len().min(4)]);
        }
        let dir = std::env::temp_dir().join(format!("lara3d-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for ext in ["glb", "obj", "stl"] {
            let p = dir.join(format!("t.{ext}"));
            let (objs, tris) = mesh::export(&s, &p, 32).unwrap();
            assert!(objs == 2 && tris > 100 && std::fs::metadata(&p).unwrap().len() > 1000, "{ext}");
        }
        let glb = std::fs::read(dir.join("t.glb")).unwrap();
        assert_eq!(&glb[..4], b"glTF");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_shape_language_builds_parts() {
        let src = r#"
w = 4
steel = material("steel", color=(0.6, 0.65, 0.72), metallic=0.9, roughness=0.3)
plate = block(w, 2, 0.4)
  .soften(all, 0.05)
  .minus(cylinder(0.5, 1))
  .minus(cylinder(0.2, 1), place=[(r * cos(2 * pi * i / 4), r * sin(2 * pi * i / 4), 0) for i in range(4)])
  .material(steel)
r = 1.4
_helper = ball(0.1)
pin = cylinder(0.15, 1.2).rest_on(plate)
cup = cylinder(0.4, 0.9, base_z=0).hollow(0.04).shift(3, 0, 0)
camera(azimuth=-20, elevation=25)
animate("pin", t=0, rotate=(0, 0, 0))
animate("pin", t=2, rotate=(0, 0, 90))
"#;
        let err = build(src).unwrap_err();
        assert!(err.contains("'r' is not defined"), "a value used before it is set: {err}");
        let src = src.replace("r = 1.4
", "").replace("w = 4
", "w = 4
r = 1.4
");
        let b = build(&src).unwrap();
        assert_eq!(b.parts, vec!["plate", "pin", "cup"], "helpers (_name) are not parts");
        let plate = &b.scene.objects[0].shape;
        assert!(plate.eval(v3(1.0, 0.6, 0.0)).d < 0.0, "solid plate");
        assert!(plate.eval(v3(0.0, 0.0, 0.0)).d > 0.0, "centre hole");
        assert!(plate.eval(v3(1.4, 0.0, 0.0)).d > 0.0, "a hole of the circle of four");
        assert_eq!(b.scene.materials[plate_mat(plate)].name, "steel");
        // The pin stands on the plate's top (0.2).
        let (lo, _) = lang::extent(&b.scene.objects[1].shape);
        assert!((lo.z - 0.2).abs() < 0.01, "pin bottom at {}", lo.z);
        // The cup is hollow and open at the top, with a wall.
        let cup = &b.scene.objects[2].shape;
        assert!(cup.eval(v3(3.0, 0.0, 0.5)).d > 0.0 && cup.eval(v3(3.38, 0.0, 0.5)).d < 0.0, "a hollow cup");
        assert!(!b.scene.objects[1].keys.is_empty(), "the pin is animated");
        // Mistakes point at the line.
        assert!(build("a = block(1, 1, 1).frobnicate(2)").unwrap_err().contains("line 1: unknown operation 'frobnicate'"));
        assert!(build("a = minus(block(1,1,1))").unwrap_err().contains("is an operation"));
        assert!(build("x = 3").unwrap_err().contains("makes no parts"));
    }

    fn plate_mat(n: &shape::Node) -> usize {
        n.eval(v3(1.0, 0.6, 0.0)).mat
    }

    #[test]
    fn text_is_made_from_a_font() {
        let s = Scene::parse(r#"{"objects": [{"name": "t", "shape": {"text": {"text": "HI", "size": 0.5, "depth": 0.1}}}]}"#);
        let Ok(s) = s else { return }; // no font on this machine
        let (_, n, _, _) = &s.at(0.0)[0];
        assert!(n.eval(v3(0.0, 0.0, 0.0)).d.abs() < 0.3);
        assert!(n.eval(v3(0.0, 2.0, 0.0)).d > 1.5, "far in front is outside");
        println!("{}", check(&s));
    }
}
