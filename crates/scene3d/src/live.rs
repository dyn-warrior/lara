//! The scene for Lara's live 3D view (three.js in the app): every part meshed once in its own space, with its
//! placement and animation keys (the view moves the meshes itself, so scrubbing is instant); posable figures as
//! body pieces sampled over time; the camera sampled over time exactly as the renderer places it; materials,
//! lights, backdrop and floor. Numbers in bulk are base64 little-endian f32 (u32 for triangle corners).

use crate::formats::{prepare, ExportOptions};
use crate::math::{M3, V3};
use crate::scene::{Backdrop, Ease, Floor, Key, LightKind, Scene};
use serde_json::{json, Value};

fn b64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        s.push(T[(n >> 18) as usize & 63] as char);
        s.push(T[(n >> 12) as usize & 63] as char);
        s.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        s.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    s
}

fn f32s(v: impl IntoIterator<Item = f64>) -> String {
    let bytes: Vec<u8> = v.into_iter().flat_map(|x| (x as f32).to_le_bytes()).collect();
    b64(&bytes)
}

fn v(p: V3) -> Value {
    json!([p.x, p.y, p.z])
}

fn m(r: M3) -> Value {
    json!([r.0[0][0], r.0[0][1], r.0[0][2], r.0[1][0], r.0[1][1], r.0[1][2], r.0[2][0], r.0[2][1], r.0[2][2]])
}

fn keys(ks: &[Key]) -> Value {
    Value::Array(
        ks.iter()
            .map(|k| {
                let mut o = k.fields.clone();
                o.insert("t".into(), json!(k.t));
                o.insert("ease".into(), json!(match k.ease { Ease::Linear => "linear", Ease::In => "in", Ease::Out => "out", Ease::InOut => "inout" }));
                Value::Object(o)
            })
            .collect(),
    )
}

/// The scene for the live view. `detail`: mesh cells along a part's longest side; `fps`: samples a second for the
/// camera and moving figures.
pub fn live(scene: &Scene, detail: usize, fps: f64) -> Result<Value, String> {
    let fps = fps.clamp(1.0, 60.0);
    let n = (scene.duration * fps).ceil().max(1.0) as usize + 1;
    let times: Vec<f64> = (0..n).map(|i| (i as f64 / fps).min(scene.duration)).collect();

    // Every part (figures aside) at rest, meshed once in its own space.
    let mut rest = scene.clone();
    for o in rest.objects.iter_mut() {
        o.moved = V3::ZERO;
        o.rotated = V3::ZERO;
        o.scaled = None;
        o.keys.clear();
        o.visible = o.opts.figure.is_none();
    }
    rest.floor_cache = Default::default();
    let any_mesh = rest.objects.iter().any(|o| o.visible);
    let prep = if any_mesh { Some(prepare(&rest, &ExportOptions { scene_all: true, detail, simplify: 6e-4, ..Default::default() })?) } else { None };
    let meshes: Vec<Value> = prep
        .as_ref()
        .map(|p| {
            p.meshes
                .iter()
                .map(|pm| {
                    json!({
                        "pos": f32s(pm.pos.iter().flat_map(|p| [p.x, p.y, p.z])),
                        "nrm": f32s(pm.nrm.iter().flat_map(|p| [p.x, p.y, p.z])),
                        "col": pm.col.as_ref().filter(|_| pm.white).map(|c| f32s(c.iter().flat_map(|x| [x[0], x[1], x[2]]))),
                        "groups": pm.prims.iter().map(|(mat, tris)| json!({
                            "material": mat,
                            "idx": b64(&tris.iter().flat_map(|t| t.iter().flat_map(|i| i.to_le_bytes())).collect::<Vec<u8>>()),
                        })).collect::<Vec<_>>(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let mut objects = vec![];
    for ob in &scene.objects {
        let node = prep.as_ref().and_then(|p| p.nodes.iter().find(|nd| nd.name == ob.name));
        let mut o = json!({
            "name": ob.name,
            "group": ob.opts.group,
            "mesh": node.map(|nd| nd.mesh),
            "local": node.map(|nd| json!({ "t": v(nd.t), "r": m(nd.r), "s": nd.s })),
            "moved": v(ob.moved),
            "rotated": v(ob.rotated),
            "scaled": ob.scaled.map(v),
            "visible": ob.visible,
            "keys": keys(&ob.keys),
        });
        if let Some(fig) = &ob.opts.figure {
            let posed = ob.keys.iter().any(|k| k.fields.contains_key("pose"));
            let samples: Vec<f64> = if posed { times.clone() } else { vec![0.0] };
            let place = |p: V3| M3::euler(fig.turn).apply(p) + fig.place;
            let turn = M3::euler(fig.turn);
            let mut shape = vec![];
            let mut frames = vec![];
            for (si, t) in samples.iter().enumerate() {
                let pose = crate::figure::pose_at(&ob.keys, *t).unwrap_or_else(|| fig.pose.clone());
                for p in fig.pieces(&pose) {
                    match p {
                        crate::figure::Piece::Capsule(a, b, r, mat) => {
                            if si == 0 {
                                shape.push(json!({ "kind": "capsule", "r": r, "material": mat }));
                            }
                            let (a, b) = (place(a), place(b));
                            frames.extend([a.x, a.y, a.z, b.x, b.y, b.z, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
                        }
                        crate::figure::Piece::Egg(c, radii, r, mat) => {
                            if si == 0 {
                                shape.push(json!({ "kind": "egg", "radii": v(radii), "material": mat }));
                            }
                            let c = place(c);
                            let r = turn.mul(r);
                            frames.extend([c.x, c.y, c.z, r.0[0][0], r.0[0][1], r.0[0][2], r.0[1][0], r.0[1][1], r.0[1][2], r.0[2][0], r.0[2][1], r.0[2][2]]);
                        }
                    }
                }
            }
            o["figure"] = json!({ "pieces": shape, "times": samples, "frames": f32s(frames) });
        }
        objects.push(o);
    }

    let mut cam = vec![];
    for t in &times {
        let c = scene.camera_at(*t);
        cam.extend([c.eye.x, c.eye.y, c.eye.z, c.target.x, c.target.y, c.target.z, c.up.x, c.up.y, c.up.z, c.fov, c.fisheye]);
    }
    let mut key_times: Vec<f64> = scene.camera.keys.iter().map(|k| k.t).chain(scene.objects.iter().flat_map(|o| o.keys.iter().map(|k| k.t))).collect();
    key_times.sort_by(f64::total_cmp);
    key_times.dedup_by(|a, b| (*a - *b).abs() < 1e-3);

    let materials: Vec<Value> = scene
        .materials
        .iter()
        .map(|mt| json!({ "name": mt.name, "color": v(mt.colour), "roughness": mt.roughness, "metallic": mt.metallic, "emissive": v(mt.emissive), "alpha": mt.alpha, "transmission": mt.transmission }))
        .collect();
    let lights: Vec<Value> = scene
        .lights
        .iter()
        .map(|l| match l.kind {
            LightKind::Sun(d) => json!({ "kind": "sun", "dir": v(d), "color": v(l.colour), "intensity": l.intensity, "shadows": l.shadows }),
            LightKind::Point(p) => json!({ "kind": "point", "pos": v(p), "color": v(l.colour), "intensity": l.intensity, "shadows": l.shadows }),
        })
        .collect();
    let backdrop = match &scene.backdrop {
        Backdrop::Gradient(top, bottom) => json!({ "top": v(*top), "bottom": v(*bottom) }),
        Backdrop::Transparent => json!("transparent"),
    };
    let floor = match &scene.floor {
        Floor::None => Value::Null,
        Floor::Shadow => json!({ "z": scene.floor_height(), "shadow": true }),
        Floor::Solid(c, r) => json!({ "z": scene.floor_height(), "color": v(*c), "roughness": r }),
    };
    let (bc, br) = scene.bounds(0.0);
    Ok(json!({
        "duration": scene.duration,
        "fps": fps,
        "unit": scene.unit.0,
        "materials": materials,
        "meshes": meshes,
        "objects": objects,
        "camera": { "times": n, "samples": f32s(cam), "keys": keys(&scene.camera.keys), "base": Value::Object(scene.camera.base.clone()) },
        "key_times": key_times,
        "lights": lights,
        "ambient": v(scene.ambient),
        "backdrop": backdrop,
        "floor": floor,
        "bounds": { "center": v(bc), "radius": br },
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_the_standard() {
        assert_eq!(b64(b"Man"), "TWFu");
        assert_eq!(b64(b"Ma"), "TWE=");
        assert_eq!(b64(b"M"), "TQ==");
        assert_eq!(b64(b""), "");
    }

    #[test]
    fn a_scene_with_a_figure_and_a_camera_move_is_ready_for_the_live_view() {
        let src = r##"
desk = block(1.4, 0.7, 0.04, place=(0, 0.6, 0.74)).color("#ddd")
me = figure(pose="sit", place=(0, 0, 0), top="#7a1424")
duration(2)
animate("me", t=0, pose="sit")
animate("me", t=2, pose="relax")
animate("desk", t=1, move=(0, 0, 0))
animate("desk", t=2, move=(0, 0, 1))
camera(position=(2, -3, 1.6), target=(0, 0.3, 0.9), fov=50, fisheye=0.4)
"##;
        let b = crate::build(src).unwrap();
        let l = live(&b.scene, 40, 10.0).unwrap();
        assert_eq!(l["camera"]["times"], 21);
        let objs = l["objects"].as_array().unwrap();
        let desk = objs.iter().find(|o| o["name"] == "desk").unwrap();
        assert!(desk["mesh"].is_number());
        assert_eq!(desk["keys"].as_array().unwrap().len(), 2);
        let me = objs.iter().find(|o| o["name"] == "me").unwrap();
        assert!(me["mesh"].is_null());
        assert_eq!(me["figure"]["times"].as_array().unwrap().len(), 21);
        let pieces = me["figure"]["pieces"].as_array().unwrap().len();
        // 12 numbers a piece a sample, 4 bytes each, in base64.
        let bytes = me["figure"]["frames"].as_str().unwrap().len() / 4 * 3;
        assert!(bytes >= pieces * 12 * 21 * 4 && bytes <= pieces * 12 * 21 * 4 + 2);
        assert_eq!(l["key_times"], json!([0.0, 1.0, 2.0]));
    }

    #[test]
    fn scatter_sends_a_set_out_and_brings_another_in() {
        let src = r##"
a = block(1, 1, 1, place=(2, 0, 0.5)).group("old")
b = block(1, 1, 1, place=(-2, 0, 0.5)).group("old")
c = ball(0.5, place=(0, 3, 0.5)).group("new")
me = figure(pose="stand")
duration(4)
scatter("old", t=1, duration=1)
scatter("new", t=1.5, duration=1, mode="in")
"##;
        let s = crate::build(src).unwrap().scene;
        let visible = |t: f64| s.at(t).iter().map(|o| s.objects[o.0].name.clone()).collect::<Vec<_>>();
        assert_eq!(visible(0.0), vec!["a", "b", "me"]);
        assert_eq!(visible(4.0), vec!["c", "me"]);
        // Mid-flight the old parts have left their places.
        let (ca, _) = s.at(1.6).iter().find(|o| s.objects[o.0].name == "a").map(|o| (o.2, o.3)).unwrap();
        assert!((ca - crate::math::v3(2.0, 0.0, 0.5)).len() > 0.3, "{ca:?}");
        // And the new set ends exactly where it was built.
        let (cc, _) = s.at(4.0).iter().find(|o| s.objects[o.0].name == "c").map(|o| (o.2, o.3)).unwrap();
        assert!((cc - crate::math::v3(0.0, 3.0, 0.5)).len() < 1e-6, "{cc:?}");
        assert!(crate::build("x = block(1,1,1)\nanimate(\"x\", t=1, pose=\"sit\")").is_err());
        assert!(crate::build("me = figure(pose=\"moonwalk\")").unwrap_err().contains("relax"));
    }
}
