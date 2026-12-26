//! A scene: materials, objects (shapes placed in the world, optionally animated), a camera, lights and the
//! surroundings (backdrop, floor), all from one JSON document. Z is up; units are metres.

use crate::math::{colour, v3, V3};
use crate::shape::{place, vec3, Node, Parser};
use serde_json::Value;

#[derive(Clone, Debug)]
pub struct Material {
    pub name: String,
    /// Linear-light colour.
    pub colour: V3,
    pub roughness: f64,
    pub metallic: f64,
    /// Light the surface gives off (linear colour, already times its strength).
    pub emissive: V3,
    /// 1 opaque .. 0 invisible (see-through steam, tinted film).
    pub alpha: f64,
    /// 0 .. 1: light passing through, as glass or water.
    pub transmission: f64,
    pub ior: f64,
    pub double_sided: bool,
}

impl Material {
    pub fn default_named(name: &str) -> Material {
        Material { name: name.into(), colour: v3(0.6, 0.6, 0.62), roughness: 0.5, metallic: 0.0, emissive: V3::ZERO, alpha: 1.0, transmission: 0.0, ior: 1.5, double_sided: false }
    }
}

/// Where a part's own origin sits when it is exported (game engines want the base).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pivot {
    Origin,
    Center,
    Base,
    At(V3),
}

/// A frame on a part where a label or sticker goes (exported for the tools that apply it).
#[derive(Clone, Debug)]
pub struct Decal {
    pub label: String,
    pub size: V3,
    pub at: V3,
    pub normal: V3,
    pub up: V3,
    pub mode: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Tangents {
    /// From the UVs (written with the unwrap).
    Mikk,
    /// Around an axis, for brushed or spun metal: origin and axis (None: found from the part).
    Radial(Option<V3>, Option<V3>),
}

/// Colours baked onto a part's surface (exported as vertex colours and shown by the renderer).
#[derive(Clone, Debug, Default)]
pub struct VColor {
    pub color: Option<V3>,
    pub low: Option<V3>,
    pub high: Option<V3>,
    pub axis: u8,
    /// Extent of the part along the axis (filled when the part is built).
    pub range: (f64, f64),
    pub sun: Option<V3>,
    pub shadow: Option<V3>,
    pub ambient: f64,
    pub steps: u32,
    pub ao: f64,
    pub faces: Option<crate::shape::Faces>,
    pub multiply: bool,
}

impl VColor {
    /// The colour at a surface point with normal `n`, from the part's own colour `base`; `occ` is 0 (hidden) .. 1.
    pub fn colour(&self, base: V3, p: V3, n: V3, occ: f64) -> V3 {
        if let Some(f) = self.faces {
            if !f.holds(n) {
                return base;
            }
        }
        let mut c = self.color.unwrap_or(base);
        if let (Some(lo), Some(hi)) = (self.low, self.high) {
            let x = [p.x, p.y, p.z][self.axis as usize];
            let t = ((x - self.range.0) / (self.range.1 - self.range.0).max(1e-9)).clamp(0.0, 1.0);
            c = lo.lerp(hi, t);
        } else if let Some(lo) = self.low {
            c = lo;
        }
        if let Some(sun) = self.sun {
            let mut f = n.dot(sun.norm()).max(0.0);
            if self.steps > 0 {
                let k = self.steps as f64;
                f = ((f * k).floor() / (k - 1.0).max(1.0)).min(1.0);
            }
            let dark = self.shadow.unwrap_or(c * self.ambient);
            c = dark.lerp(c, self.ambient + (1.0 - self.ambient) * f);
        }
        if self.ao > 0.0 {
            c = c * (1.0 - self.ao * (1.0 - occ.clamp(0.0, 1.0)));
        }
        if self.multiply {
            c = c.mul(base);
        }
        c
    }
}

/// What a part carries for export and for the scene graph.
#[derive(Clone, Debug, Default)]
pub struct PartOpts {
    /// Path in the hierarchy, as "pavilion/drum".
    pub group: Option<String>,
    pub pivot: Option<Pivot>,
    /// Auto-smooth angle in degrees (0 = flat), None = the scene's default.
    pub smooth: Option<f64>,
    pub weighted: bool,
    /// Keep this fraction of the triangles (and only on these faces).
    pub decimate: Option<(f64, Option<crate::shape::Faces>)>,
    /// Mesh cell size (0 = automatic).
    pub remesh: Option<f64>,
    /// Unwrap angle and margin.
    pub unwrap: Option<(f64, f64)>,
    pub tangents: Option<Tangents>,
    pub vcolor: Option<VColor>,
    pub decals: Vec<Decal>,
    /// The primitives and operations it was made with.
    pub tags: Vec<String>,
    /// The prototype part this is an instance of.
    pub proto: Option<String>,
    /// A posable person (`figure(...)`): its shape follows the pose keys.
    pub figure: Option<Box<crate::figure::Figure>>,
}

/// A value at a moment, for animation.
#[derive(Clone, Debug)]
pub struct Key {
    pub t: f64,
    pub ease: Ease,
    pub fields: serde_json::Map<String, Value>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ease {
    Linear,
    In,
    Out,
    InOut,
}

impl Ease {
    fn of(v: Option<&Value>) -> Ease {
        match v.and_then(Value::as_str).unwrap_or("inout") {
            "linear" => Ease::Linear,
            "in" => Ease::In,
            "out" => Ease::Out,
            _ => Ease::InOut,
        }
    }
    pub fn apply(self, t: f64) -> f64 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Ease::Linear => t,
            Ease::In => t * t * t,
            Ease::Out => 1.0 - (1.0 - t).powi(3),
            Ease::InOut => {
                if t < 0.5 {
                    4.0 * t * t * t
                } else {
                    1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
                }
            }
        }
    }
}

/// The value of `field` at time `t` from keys (vectors and numbers), or None when no key sets it.
fn at_time(keys: &[Key], field: &str, t: f64) -> Option<Value> {
    let ks: Vec<&Key> = keys.iter().filter(|k| k.fields.contains_key(field)).collect();
    let first = ks.first()?;
    if t <= first.t || ks.len() == 1 {
        return first.fields.get(field).cloned();
    }
    for w in ks.windows(2) {
        let (a, b) = (w[0], w[1]);
        if t <= b.t {
            let u = b.ease.apply((t - a.t) / (b.t - a.t).max(1e-9));
            let (va, vb) = (&a.fields[field], &b.fields[field]);
            return Some(match (va, vb) {
                (Value::Number(x), Value::Number(y)) => {
                    let (x, y) = (x.as_f64().unwrap_or(0.0), y.as_f64().unwrap_or(0.0));
                    serde_json::json!(x + (y - x) * u)
                }
                (Value::Array(x), Value::Array(y)) if x.len() == y.len() => Value::Array(
                    x.iter().zip(y).map(|(p, q)| {
                        let (p, q) = (p.as_f64().unwrap_or(0.0), q.as_f64().unwrap_or(0.0));
                        serde_json::json!(p + (q - p) * u)
                    }).collect(),
                ),
                _ => if u < 0.5 { va.clone() } else { vb.clone() },
            });
        }
    }
    ks.last().and_then(|k| k.fields.get(field).cloned())
}

fn keys_of(v: Option<&Value>, path: &str) -> Result<Vec<Key>, String> {
    let Some(v) = v else { return Ok(vec![]) };
    let a = v.as_array().ok_or_else(|| format!("{path}: \"animate\" is a list of keys such as {{\"t\": 0, \"rotate\": [0, 0, 0]}}."))?;
    let mut keys: Vec<Key> = a
        .iter()
        .enumerate()
        .map(|(i, k)| {
            let o = k.as_object().ok_or_else(|| format!("{path}.animate[{i}]: a key is an object."))?;
            let t = o.get("t").and_then(Value::as_f64).ok_or_else(|| format!("{path}.animate[{i}]: needs \"t\" (seconds)."))?;
            let mut fields = o.clone();
            fields.remove("t");
            let ease = Ease::of(fields.remove("ease").as_ref());
            Ok(Key { t, ease, fields })
        })
        .collect::<Result<_, String>>()?;
    keys.sort_by(|a, b| a.t.total_cmp(&b.t));
    Ok(keys)
}

#[derive(Clone, Debug)]
pub struct Object {
    pub name: String,
    /// The shape before its own placement.
    pub shape: Node,
    pub material: usize,
    pub moved: V3,
    pub rotated: V3,
    pub scaled: Option<V3>,
    pub keys: Vec<Key>,
    pub visible: bool,
    pub opts: PartOpts,
}

#[derive(Clone, Debug)]
pub enum LightKind {
    /// From a direction (towards the light).
    Sun(V3),
    Point(V3),
}

#[derive(Clone, Debug)]
pub struct Light {
    pub kind: LightKind,
    pub colour: V3,
    pub intensity: f64,
    pub shadows: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Backdrop {
    /// Top and bottom colours.
    Gradient(V3, V3),
    /// See-through, for overlays.
    Transparent,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Floor {
    None,
    /// A floor that is only its shadows (with a transparent backdrop it gives see-through shadows).
    Shadow,
    Solid(V3, f64),
}

#[derive(Clone, Debug)]
pub struct CameraSpec {
    pub keys: Vec<Key>,
    /// Extra turn around the target over the whole duration, in degrees.
    pub orbit: f64,
    pub base: serde_json::Map<String, Value>,
}

#[derive(Clone, Debug)]
pub struct Scene {
    pub materials: Vec<Material>,
    pub objects: Vec<Object>,
    pub camera: CameraSpec,
    pub lights: Vec<Light>,
    pub ambient: V3,
    pub backdrop: Backdrop,
    pub floor: Floor,
    /// Height of the floor (None: just under the lowest object).
    pub floor_z: Option<f64>,
    pub duration: f64,
    /// The floor height once found (finding it measures every object).
    pub floor_cache: std::sync::OnceLock<f64>,
    /// The model's unit and how many metres it is.
    pub unit: (String, f64),
    /// Auto-smooth angle for parts that set none (0 = flat).
    pub smooth: f64,
    pub pivot: Pivot,
    /// The part changed last (exports without `scene` take only it).
    pub last: Option<String>,
}

/// Unit names and their size in metres.
pub fn unit_named(s: &str) -> Option<(&'static str, f64)> {
    Some(match s.to_lowercase().as_str() {
        "m" | "meter" | "meters" | "metre" | "metres" => ("m", 1.0),
        "cm" | "centimeter" | "centimeters" | "centimetre" | "centimetres" => ("cm", 0.01),
        "mm" | "millimeter" | "millimeters" | "millimetre" | "millimetres" => ("mm", 0.001),
        "um" | "micron" | "microns" | "micrometer" | "micrometers" | "micrometre" | "micrometres" => ("um", 1e-6),
        "in" | "inch" | "inches" => ("in", 0.0254),
        "ft" | "foot" | "feet" => ("ft", 0.3048),
        _ => return None,
    })
}

/// The camera at one moment.
#[derive(Clone, Copy, Debug)]
pub struct Camera {
    pub eye: V3,
    pub target: V3,
    pub fov: f64,
    /// Orthographic: the height the picture shows (None: perspective).
    pub ortho: Option<f64>,
    pub up: V3,
    /// 0: a normal lens; 1: a full fish-eye (straight lines bow out from the middle).
    pub fisheye: f64,
}

fn sun_from(az: f64, el: f64) -> V3 {
    let (a, e) = (az.to_radians(), el.to_radians());
    v3(a.sin() * e.cos(), -a.cos() * e.cos(), e.sin()).norm()
}

fn studio_lights() -> Vec<Light> {
    vec![
        Light { kind: LightKind::Sun(sun_from(-40.0, 50.0)), colour: v3(1.0, 0.96, 0.9), intensity: 2.6, shadows: true },
        Light { kind: LightKind::Sun(sun_from(60.0, 20.0)), colour: v3(0.8, 0.88, 1.0), intensity: 0.7, shadows: false },
        Light { kind: LightKind::Sun(sun_from(170.0, 35.0)), colour: v3(1.0, 1.0, 1.0), intensity: 1.3, shadows: false },
    ]
}

impl Scene {
    pub fn parse(text: &str) -> Result<Scene, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| format!("The scene is not valid JSON: {e}."))?;
        Scene::from_json(&v)
    }

    pub fn from_json(v: &Value) -> Result<Scene, String> {
        let o = v.as_object().ok_or("A scene is a JSON object with \"objects\" (and optional \"materials\", \"camera\", \"lights\", \"world\", \"duration\").")?;
        let known = ["objects", "materials", "camera", "lights", "world", "duration", "title", "notes"];
        if let Some(k) = o.keys().find(|k| !known.contains(&k.as_str())) {
            return Err(format!("Unknown scene setting \"{k}\" (scene settings: {}).", known.join(", ")));
        }
        // Materials first, so shapes can name them.
        let mut materials = vec![Material::default_named("default")];
        if let Some(m) = o.get("materials") {
            let m = m.as_object().ok_or("\"materials\" is an object: {\"name\": {\"color\": \"#d33\", \"roughness\": 0.4, \"metallic\": 0}}.")?;
            for (name, spec) in m {
                let p = format!("materials.{name}");
                let mut mat = Material::default_named(name);
                if let Some(c) = spec.get("color").or_else(|| spec.get("colour")) {
                    mat.colour = colour(c).ok_or_else(|| format!("{p}: color is \"#rrggbb\", a name or [r, g, b] (got {c})."))?;
                }
                mat.roughness = spec.get("roughness").and_then(Value::as_f64).unwrap_or(0.5).clamp(0.02, 1.0);
                mat.metallic = spec.get("metallic").and_then(Value::as_f64).unwrap_or(0.0).clamp(0.0, 1.0);
                let colour_alpha = spec.get("color").and_then(|c| c.as_array()).and_then(|a| a.get(3)).and_then(Value::as_f64);
                mat.alpha = spec.get("alpha").or_else(|| spec.get("opacity")).and_then(Value::as_f64).or(colour_alpha).unwrap_or(1.0).clamp(0.0, 1.0);
                mat.transmission = spec.get("transmission").and_then(Value::as_f64).unwrap_or(0.0).clamp(0.0, 1.0);
                mat.ior = spec.get("ior").and_then(Value::as_f64).unwrap_or(1.5).clamp(1.0, 3.0);
                mat.double_sided = spec.get("double_sided").and_then(|v| v.as_bool().or(v.as_f64().map(|x| x != 0.0))).unwrap_or(false);
                if let Some(e) = spec.get("emissive") {
                    let c = if e.is_number() { mat.colour } else { colour(e).ok_or_else(|| format!("{p}: emissive is a colour or a strength."))? };
                    let s = spec.get("emissive_strength").and_then(Value::as_f64).unwrap_or(if e.is_number() { e.as_f64().unwrap_or(0.0) } else { 1.0 });
                    mat.emissive = c * s;
                }
                let allowed = ["color", "colour", "roughness", "metallic", "emissive", "emissive_strength", "alpha", "opacity", "transmission", "ior", "double_sided"];
                if let Some(k) = spec.as_object().and_then(|s| s.keys().find(|k| !allowed.contains(&k.as_str()))) {
                    return Err(format!("{p}: unknown setting \"{k}\" (material settings: {}).", allowed.join(", ")));
                }
                materials.push(mat);
            }
        }
        let names: Vec<String> = materials.iter().map(|m| m.name.clone()).collect();
        let parser = Parser { materials: &names };
        let list = o.get("objects").and_then(Value::as_array).ok_or("The scene needs \"objects\": a list of {\"name\", \"shape\", \"material\"}.")?;
        if list.is_empty() {
            return Err("\"objects\" is empty: add at least one object.".into());
        }
        let mut objects = vec![];
        for (i, ob) in list.iter().enumerate() {
            let name = ob.get("name").and_then(Value::as_str).map(str::to_string).unwrap_or_else(|| format!("object{}", i + 1));
            let p = format!("objects[{i}] ({name})");
            let allowed = ["name", "shape", "material", "move", "rotate", "scale", "animate", "visible"];
            if let Some(k) = ob.as_object().and_then(|s| s.keys().find(|k| !allowed.contains(&k.as_str()))) {
                return Err(format!("{p}: unknown setting \"{k}\" (object settings: {}).", allowed.join(", ")));
            }
            let shape = parser.node(ob.get("shape").ok_or_else(|| format!("{p}: needs a \"shape\"."))?, &format!("{p}.shape"))?;
            let material = match ob.get("material").and_then(Value::as_str) {
                None => 0,
                Some(m) => names.iter().position(|x| x == m).ok_or_else(|| format!("{p}: no material called \"{m}\" (materials: {}).", names.join(", ")))?,
            };
            let moved = ob.get("move").map(|x| vec3(x, &format!("{p}.move"))).transpose()?.unwrap_or(V3::ZERO);
            let rotated = ob.get("rotate").map(|x| vec3(x, &format!("{p}.rotate"))).transpose()?.unwrap_or(V3::ZERO);
            let scaled = ob.get("scale").map(|x| vec3(x, &format!("{p}.scale"))).transpose()?;
            let keys = keys_of(ob.get("animate"), &p)?;
            for k in &keys {
                if let Some(f) = k.fields.keys().find(|f| !["move", "rotate", "scale", "visible", "pose"].contains(&f.as_str())) {
                    return Err(format!("{p}.animate: an object's keys set move, rotate, scale, visible or pose (not \"{f}\")."));
                }
            }
            objects.push(Object { name, shape, material, moved, rotated, scaled, keys, visible: ob.get("visible").and_then(Value::as_bool).unwrap_or(true), opts: PartOpts { weighted: true, ..Default::default() } });
        }
        // Camera.
        let cam = o.get("camera").cloned().unwrap_or(Value::Object(Default::default()));
        let cam = cam.as_object().ok_or("\"camera\" is an object (target, distance, azimuth, elevation, fov, orbit, animate).")?.clone();
        let allowed = ["target", "distance", "azimuth", "elevation", "fov", "orbit", "animate", "position", "up", "ortho_height", "fisheye"];
        if let Some(k) = cam.keys().find(|k| !allowed.contains(&k.as_str())) {
            return Err(format!("camera: unknown setting \"{k}\" (camera settings: {}).", allowed.join(", ")));
        }
        let ckeys = keys_of(cam.get("animate"), "camera")?;
        let camera = CameraSpec { orbit: cam.get("orbit").and_then(Value::as_f64).unwrap_or(0.0), keys: ckeys, base: cam };
        // Lights.
        let (lights, ambient) = match o.get("lights") {
            None => (studio_lights(), v3(0.30, 0.32, 0.36)),
            Some(Value::String(s)) => match s.as_str() {
                "studio" => (studio_lights(), v3(0.30, 0.32, 0.36)),
                "soft" => (vec![Light { kind: LightKind::Sun(sun_from(-30.0, 60.0)), colour: V3::splat(1.0), intensity: 1.6, shadows: true }], v3(0.55, 0.57, 0.6)),
                "dramatic" => (vec![Light { kind: LightKind::Sun(sun_from(-70.0, 25.0)), colour: v3(1.0, 0.85, 0.7), intensity: 3.2, shadows: true }, Light { kind: LightKind::Sun(sun_from(150.0, 30.0)), colour: v3(0.5, 0.7, 1.0), intensity: 1.6, shadows: false }], v3(0.06, 0.07, 0.09)),
                "sunset" => (vec![Light { kind: LightKind::Sun(sun_from(-60.0, 12.0)), colour: v3(1.0, 0.6, 0.35), intensity: 3.0, shadows: true }], v3(0.25, 0.22, 0.3)),
                other => return Err(format!("lights: \"{other}\" is not a preset (studio, soft, dramatic, sunset) - or give a list of lights.")),
            },
            Some(Value::Array(a)) => {
                let mut out = vec![];
                let mut amb = v3(0.2, 0.21, 0.24);
                for (i, l) in a.iter().enumerate() {
                    let p = format!("lights[{i}]");
                    let ty = l.get("type").and_then(Value::as_str).unwrap_or("sun");
                    let col = l.get("color").map(|c| colour(c).ok_or_else(|| format!("{p}: bad color."))).transpose()?.unwrap_or(V3::splat(1.0));
                    let intensity = l.get("intensity").and_then(Value::as_f64).unwrap_or(1.0).max(0.0);
                    let shadows = l.get("shadows").and_then(Value::as_bool).unwrap_or(true);
                    let kind = match ty {
                        "sun" => LightKind::Sun(match l.get("direction") {
                            Some(d) => vec3(d, &p)?.norm(),
                            None => sun_from(l.get("azimuth").and_then(Value::as_f64).unwrap_or(-40.0), l.get("elevation").and_then(Value::as_f64).unwrap_or(45.0)),
                        }),
                        "point" => LightKind::Point(vec3(l.get("position").ok_or_else(|| format!("{p}: a point light needs \"position\"."))?, &p)?),
                        "ambient" => {
                            amb = col * intensity;
                            continue;
                        }
                        other => return Err(format!("{p}: light type is sun, point or ambient (got {other}).")),
                    };
                    out.push(Light { kind, colour: col, intensity, shadows });
                }
                (out, amb)
            }
            Some(other) => return Err(format!("lights: a preset name (studio, soft, dramatic, sunset) or a list of lights (got {other}).")),
        };
        // World.
        let world = o.get("world").cloned().unwrap_or(Value::Object(Default::default()));
        let allowed = ["background", "floor", "floor_height"];
        if let Some(k) = world.as_object().and_then(|w| w.keys().find(|k| !allowed.contains(&k.as_str()))) {
            return Err(format!("world: unknown setting \"{k}\" (world settings: {}).", allowed.join(", ")));
        }
        let backdrop = match world.get("background") {
            None => Backdrop::Gradient(colour(&"#eef1f5".into()).unwrap_or(V3::splat(0.85)), colour(&"#c9ced6".into()).unwrap_or(V3::splat(0.6))),
            Some(Value::String(s)) if s == "transparent" => Backdrop::Transparent,
            Some(Value::String(s)) if s == "studio" => Backdrop::Gradient(colour(&"#eef1f5".into()).unwrap_or_default(), colour(&"#c9ced6".into()).unwrap_or_default()),
            Some(Value::String(s)) if s == "dark" => Backdrop::Gradient(colour(&"#2a2d35".into()).unwrap_or_default(), colour(&"#0b0c10".into()).unwrap_or_default()),
            Some(Value::Array(a)) if a.len() == 2 && !a[0].is_number() => Backdrop::Gradient(colour(&a[0]).ok_or("world.background: bad colour.")?, colour(&a[1]).ok_or("world.background: bad colour.")?),
            Some(c) => {
                let c = colour(c).ok_or("world.background is \"studio\", \"dark\", \"transparent\", a colour, or [top, bottom] colours.")?;
                Backdrop::Gradient(c, c)
            }
        };
        // The default floor takes the backdrop's lower colour, so it blends into it like a studio cyclorama.
        let backdrop_floor = match &backdrop {
            Backdrop::Gradient(_, bottom) => *bottom * 1.08,
            Backdrop::Transparent => colour(&"#d9dde3".into()).unwrap_or_default(),
        };
        let floor = match world.get("floor") {
            None if backdrop == Backdrop::Transparent => Floor::Shadow,
            None => Floor::Solid(backdrop_floor, 0.7),
            Some(Value::String(s)) if s == "none" => Floor::None,
            Some(Value::String(s)) if s == "shadow" => Floor::Shadow,
            Some(Value::String(s)) if s == "studio" => Floor::Solid(backdrop_floor, 0.7),
            Some(Value::Bool(false)) => Floor::None,
            Some(f) => {
                let c = f.get("color").map(|c| colour(c).ok_or("world.floor.color: bad colour.")).transpose()?.or_else(|| colour(f)).ok_or("world.floor is \"studio\", \"shadow\", \"none\", a colour or {\"color\", \"roughness\"}.")?;
                Floor::Solid(c, f.get("roughness").and_then(Value::as_f64).unwrap_or(0.7))
            }
        };
        let duration = o.get("duration").and_then(Value::as_f64).unwrap_or(5.0).clamp(0.1, 600.0);
        Ok(Scene { materials, objects, camera, lights, ambient, backdrop, floor, floor_z: world.get("floor_height").and_then(Value::as_f64), duration, floor_cache: Default::default(), unit: ("m".into(), 1.0), smooth: 35.0, pivot: Pivot::Origin, last: None })
    }

    /// The objects as they are at time `t`: each placed (scale, turn, move) and painted, plus its bounding sphere.
    pub fn at(&self, t: f64) -> Vec<(usize, Node, V3, f64)> {
        let mut out = vec![];
        for (i, ob) in self.objects.iter().enumerate() {
            let get = |f: &str, d: Option<V3>| at_time(&ob.keys, f, t).and_then(|v| vec3(&v, "").ok()).or(d);
            if !at_time(&ob.keys, "visible", t).and_then(|v| v.as_bool()).unwrap_or(ob.visible) {
                continue;
            }
            let mv = get("move", Some(ob.moved)).unwrap_or_default();
            let rot = get("rotate", Some(ob.rotated)).unwrap_or_default();
            let sc = get("scale", ob.scaled);
            let shape = match ob.opts.figure.as_ref().and_then(|f| crate::figure::pose_at(&ob.keys, t).map(|p| f.node(&p))) {
                Some(n) => n,
                None => ob.shape.clone(),
            };
            let Ok(n) = place(shape, sc, rot, mv) else { continue };
            let (c, r) = n.bounds();
            out.push((i, n, c, r));
        }
        out
    }

    /// A sphere around everything at time `t`.
    pub fn bounds(&self, t: f64) -> (V3, f64) {
        let objs = self.at(t);
        let (mut lo, mut hi) = (V3::splat(f64::MAX), V3::splat(f64::MIN));
        for (_, _, c, r) in &objs {
            lo = lo.min(*c - V3::splat(*r));
            hi = hi.max(*c + V3::splat(*r));
        }
        if objs.is_empty() {
            return (V3::ZERO, 1.0);
        }
        let c = (lo + hi) / 2.0;
        let r = objs.iter().map(|(_, _, oc, or)| (*oc - c).len() + or).fold(0.0, f64::max);
        (c, r)
    }

    /// The camera at time `t`. Unset values frame the whole scene from the front-left, a little above.
    pub fn camera_at(&self, t: f64) -> Camera {
        let get = |f: &str| at_time(&self.camera.keys, f, t).or_else(|| self.camera.base.get(f).cloned());
        let fov = get("fov").and_then(|v| v.as_f64()).unwrap_or(35.0).clamp(5.0, 120.0);
        // Framing from the scene's size at the start, so an orbit does not breathe.
        let (bc, br) = self.bounds(0.0);
        let target = get("target").and_then(|v| vec3(&v, "").ok()).unwrap_or(bc);
        let up = get("up").and_then(|v| vec3(&v, "").ok()).unwrap_or(v3(0.0, 0.0, 1.0));
        let ortho = get("ortho_height").and_then(|v| v.as_f64()).filter(|h| *h > 0.0);
        let fisheye = get("fisheye").and_then(|v| v.as_f64()).unwrap_or(0.0).clamp(0.0, 1.0);
        if let Some(p) = get("position").and_then(|v| vec3(&v, "").ok()) {
            return Camera { eye: p, target, fov, ortho, up, fisheye };
        }
        let distance = get("distance").and_then(|v| v.as_f64()).unwrap_or_else(|| br / (fov.to_radians() / 2.0).sin() * 1.12).max(0.01);
        let orbit = self.camera.orbit * (t / self.duration).clamp(0.0, 1.0);
        let az = get("azimuth").and_then(|v| v.as_f64()).unwrap_or(-30.0) + orbit;
        let el = get("elevation").and_then(|v| v.as_f64()).unwrap_or(18.0).clamp(-89.0, 89.0);
        let dir = sun_from(az, el);
        Camera { eye: target + dir * distance, target, fov, ortho, up, fisheye }
    }

    /// The height of the floor: as set, or the lowest point of the objects at the start (measured once).
    pub fn floor_height(&self) -> f64 {
        if let Some(z) = self.floor_z {
            return z;
        }
        *self.floor_cache.get_or_init(|| {
            let lowest = self.at(0.0).iter().map(|(_, n, _, _)| crate::lang::extent(&n.clone().optimize()).0.z).fold(f64::MAX, f64::min);
            if lowest == f64::MAX {
                0.0
            } else {
                lowest
            }
        })
    }
}
