//! A ready-made posable person (a mannequin): `figure(pose="sit", height=1.75, top=..., bottom=..., skin=...)`.
//! A small skeleton (hips, spine, neck, shoulders, elbows, hips, knees, ankles) is posed by named poses, each joint
//! turned forward / sideways / twisted, and dressed with capsules and an egg-shaped head. Poses can be keyed over
//! time (`animate("me", t=2, pose="stand")`): the joints turn smoothly from one pose to the next.
//!
//! The figure stands on its origin and faces the front (-Y), like `letters`. Its left is +X.

use crate::math::{v3, M3, V3};
use crate::shape::Node;

/// A joint's turn in degrees: forward (the limb's end goes to the front), sideways (out from the body; for the
/// spine and neck: lean to the figure's left) and twist.
pub type Turn = [f64; 3];

/// Joints, in this order, in every pose.
pub const JOINTS: [&str; 13] = ["spine", "neck", "l_shoulder", "l_elbow", "r_shoulder", "r_elbow", "l_hip", "l_knee", "l_ankle", "r_hip", "r_knee", "r_ankle", "body"];

/// A pose: where the hips are (fractions of the height: across, front(-)/back(+), up) and every joint's turn.
/// `body` turns the whole figure about its hips (forward = lying face down, sideways = tilt, twist = face another way).
#[derive(Clone, Debug, PartialEq)]
pub struct Pose {
    pub hips: V3,
    pub joints: [Turn; 13],
}

impl Pose {
    pub fn lerp(&self, o: &Pose, u: f64) -> Pose {
        let mut joints = self.joints;
        for (j, t) in joints.iter_mut().enumerate() {
            for k in 0..3 {
                t[k] += (o.joints[j][k] - t[k]) * u;
            }
        }
        Pose { hips: self.hips.lerp(o.hips, u), joints }
    }
    fn set(mut self, j: &str, t: Turn) -> Pose {
        if let Some(i) = JOINTS.iter().position(|x| *x == j) {
            self.joints[i] = t;
        }
        self
    }
    /// The same pose with left and right swapped.
    pub fn mirrored(&self) -> Pose {
        let mut p = self.clone();
        for (l, r) in [(2, 4), (3, 5), (6, 9), (7, 10), (8, 11)] {
            p.joints.swap(l, r);
        }
        for i in [0, 1, 12] {
            p.joints[i][1] = -p.joints[i][1];
            p.joints[i][2] = -p.joints[i][2];
        }
        p.hips.x = -p.hips.x;
        p
    }
}

/// Every pose's name and what it is, for the guide and errors.
pub const POSES: &[(&str, &str)] = &[
    ("stand", "standing, arms down"),
    ("sit", "sitting on a chair (seat about 0.47 m high), hands on the thighs"),
    ("type", "sitting at a desk, hands forward on the keyboard"),
    ("relax", "sitting back, both hands behind the head"),
    ("lean", "sitting back, arms on the armrests"),
    ("think", "sitting, one hand at the chin"),
    ("wave", "standing, right hand waving"),
    ("arms_up", "standing, both arms up"),
    ("point", "standing, right arm pointing forward"),
    ("walk_a", "a walking step, left foot forward"),
    ("walk_b", "a walking step, right foot forward"),
    ("run_a", "running, left foot forward"),
    ("run_b", "running, right foot forward"),
    ("dance_a", "ballroom hold, leading: left hand up holding the partner's, right hand at their back"),
    ("dance_b", "ballroom hold, the step after"),
    ("dance_free", "dancing alone, arms up and out"),
    ("hold", "standing, both arms forward holding something"),
    ("crouch", "crouching low"),
    ("lie", "lying on the back"),
    ("t_pose", "arms straight out (for checking)"),
];

/// A pose by name ("sit", "relax"...), or None.
pub fn pose(name: &str) -> Option<Pose> {
    let z = [0.0; 3];
    let stand = Pose { hips: v3(0.0, 0.0, 0.53), joints: [z; 13] }
        .set("l_shoulder", [0.0, 8.0, 0.0])
        .set("r_shoulder", [0.0, 8.0, 0.0])
        .set("l_elbow", [8.0, 0.0, 0.0])
        .set("r_elbow", [8.0, 0.0, 0.0]);
    let sit = Pose { hips: v3(0.0, 0.03, 0.29), joints: [z; 13] }
        .set("spine", [-4.0, 0.0, 0.0])
        .set("l_hip", [90.0, 6.0, 0.0])
        .set("r_hip", [90.0, 6.0, 0.0])
        .set("l_knee", [-90.0, 0.0, 0.0])
        .set("r_knee", [-90.0, 0.0, 0.0])
        .set("l_shoulder", [18.0, 8.0, 0.0])
        .set("r_shoulder", [18.0, 8.0, 0.0])
        .set("l_elbow", [32.0, 0.0, 0.0])
        .set("r_elbow", [32.0, 0.0, 0.0]);
    Some(match name {
        "stand" => stand,
        "sit" => sit,
        "type" => sit.clone()
            .set("spine", [6.0, 0.0, 0.0])
            .set("neck", [8.0, 0.0, 0.0])
            .set("l_shoulder", [38.0, 14.0, 0.0])
            .set("r_shoulder", [38.0, 14.0, 0.0])
            .set("l_elbow", [62.0, -12.0, 0.0])
            .set("r_elbow", [62.0, -12.0, 0.0]),
        "relax" => sit.clone()
            .set("spine", [-14.0, 0.0, 0.0])
            .set("neck", [6.0, 0.0, 0.0])
            .set("l_shoulder", [40.0, 140.0, 0.0])
            .set("r_shoulder", [40.0, 140.0, 0.0])
            .set("l_elbow", [40.0, 110.0, 0.0])
            .set("r_elbow", [40.0, 110.0, 0.0]),
        "lean" => sit.clone()
            .set("spine", [-16.0, 0.0, 0.0])
            .set("l_shoulder", [10.0, 22.0, 0.0])
            .set("r_shoulder", [10.0, 22.0, 0.0])
            .set("l_elbow", [75.0, 0.0, 0.0])
            .set("r_elbow", [75.0, 0.0, 0.0]),
        "think" => sit.clone()
            .set("spine", [10.0, 0.0, 0.0])
            .set("neck", [6.0, 0.0, 0.0])
            .set("r_shoulder", [40.0, 12.0, 0.0])
            .set("r_elbow", [140.0, -25.0, 0.0]),
        "wave" => stand.clone()
            .set("r_shoulder", [10.0, 120.0, 0.0])
            .set("r_elbow", [60.0, 10.0, 0.0])
            .set("neck", [0.0, 0.0, -10.0]),
        "arms_up" => stand.clone()
            .set("l_shoulder", [10.0, 160.0, 0.0])
            .set("r_shoulder", [10.0, 160.0, 0.0])
            .set("l_elbow", [10.0, 0.0, 0.0])
            .set("r_elbow", [10.0, 0.0, 0.0]),
        "point" => stand.clone()
            .set("r_shoulder", [85.0, 5.0, 0.0])
            .set("r_elbow", [4.0, 0.0, 0.0])
            .set("neck", [0.0, 0.0, 5.0]),
        "walk_a" => stand.clone()
            .set("l_hip", [24.0, 0.0, 0.0])
            .set("l_knee", [-10.0, 0.0, 0.0])
            .set("r_hip", [-14.0, 0.0, 0.0])
            .set("r_knee", [-22.0, 0.0, 0.0])
            .set("r_ankle", [-10.0, 0.0, 0.0])
            .set("l_shoulder", [-20.0, 8.0, 0.0])
            .set("r_shoulder", [22.0, 8.0, 0.0])
            .set("l_elbow", [14.0, 0.0, 0.0])
            .set("r_elbow", [24.0, 0.0, 0.0])
            .set("spine", [3.0, 0.0, -4.0])
            .set("body", [0.0, 0.0, 0.0]),
        "walk_b" => pose("walk_a")?.mirrored(),
        "run_a" => Pose { hips: v3(0.0, 0.0, 0.5), ..stand.clone() }
            .set("l_hip", [55.0, 0.0, 0.0])
            .set("l_knee", [-60.0, 0.0, 0.0])
            .set("r_hip", [-25.0, 0.0, 0.0])
            .set("r_knee", [-75.0, 0.0, 0.0])
            .set("l_shoulder", [-45.0, 10.0, 0.0])
            .set("r_shoulder", [50.0, 10.0, 0.0])
            .set("l_elbow", [90.0, 0.0, 0.0])
            .set("r_elbow", [90.0, 0.0, 0.0])
            .set("spine", [12.0, 0.0, -8.0]),
        "run_b" => pose("run_a")?.mirrored(),
        "dance_a" => stand.clone()
            .set("l_shoulder", [60.0, 0.0, 0.0])
            .set("l_elbow", [80.0, 100.0, 0.0])
            .set("r_shoulder", [30.0, 10.0, 0.0])
            .set("r_elbow", [50.0, -50.0, 0.0])
            .set("neck", [-4.0, 0.0, 20.0])
            .set("spine", [-4.0, 0.0, 0.0])
            .set("l_hip", [14.0, 0.0, 0.0])
            .set("r_hip", [-8.0, 0.0, 0.0])
            .set("r_knee", [-10.0, 0.0, 0.0]),
        "dance_b" => pose("dance_a")?
            .set("l_hip", [-8.0, 4.0, 0.0])
            .set("l_knee", [-12.0, 0.0, 0.0])
            .set("r_hip", [16.0, 4.0, 0.0])
            .set("r_knee", [0.0, 0.0, 0.0])
            .set("spine", [-6.0, 4.0, 10.0])
            .set("body", [0.0, 0.0, 15.0]),
        "dance_free" => stand.clone()
            .set("l_shoulder", [30.0, 130.0, 0.0])
            .set("r_shoulder", [-10.0, 60.0, 0.0])
            .set("l_elbow", [40.0, 0.0, 0.0])
            .set("r_elbow", [70.0, 0.0, 0.0])
            .set("spine", [0.0, 8.0, 10.0])
            .set("l_hip", [10.0, 8.0, 0.0])
            .set("r_knee", [-20.0, 0.0, 0.0])
            .set("neck", [-8.0, -6.0, 0.0]),
        "hold" => stand.clone()
            .set("l_shoulder", [55.0, 12.0, 0.0])
            .set("r_shoulder", [55.0, 12.0, 0.0])
            .set("l_elbow", [45.0, -30.0, 0.0])
            .set("r_elbow", [45.0, -30.0, 0.0]),
        "crouch" => Pose { hips: v3(0.0, 0.08, 0.26), ..stand.clone() }
            .set("spine", [35.0, 0.0, 0.0])
            .set("neck", [-20.0, 0.0, 0.0])
            .set("l_hip", [110.0, 10.0, 0.0])
            .set("r_hip", [110.0, 10.0, 0.0])
            .set("l_knee", [-130.0, 0.0, 0.0])
            .set("r_knee", [-130.0, 0.0, 0.0])
            .set("l_ankle", [20.0, 0.0, 0.0])
            .set("r_ankle", [20.0, 0.0, 0.0])
            .set("l_shoulder", [50.0, 10.0, 0.0])
            .set("r_shoulder", [50.0, 10.0, 0.0])
            .set("l_elbow", [40.0, 0.0, 0.0])
            .set("r_elbow", [40.0, 0.0, 0.0]),
        "lie" => Pose { hips: v3(0.0, 0.0, 0.07), ..stand.clone() }.set("body", [-90.0, 0.0, 0.0]),
        "t_pose" => Pose { hips: v3(0.0, 0.0, 0.53), joints: [z; 13] }.set("l_shoulder", [0.0, 90.0, 0.0]).set("r_shoulder", [0.0, 90.0, 0.0]),
        _ => return None,
    })
}

/// How a figure looks: its height and the materials of its parts (None: the part's own material).
#[derive(Clone, Debug, PartialEq)]
pub struct Figure {
    pub height: f64,
    pub pose: Pose,
    /// The pose's name (for reports).
    pub pose_name: String,
    pub skin: Option<usize>,
    pub top: Option<usize>,
    pub bottom: Option<usize>,
    pub shoes: Option<usize>,
    pub hair: Option<usize>,
    /// Where it stands and which way it faces (degrees).
    pub place: V3,
    pub turn: V3,
    /// Thicker (above 1) or slimmer (below 1).
    pub build: f64,
    /// The material of every piece not given its own (None: the part's own).
    pub default: Option<usize>,
    /// Joints set by hand, kept on top of every pose (joint index, turn).
    pub overrides: Vec<(usize, Turn)>,
}

/// One body piece, in the figure's own space (before `place`/`turn`).
#[derive(Clone, Debug)]
pub enum Piece {
    /// From, to, radius, material.
    Capsule(V3, V3, f64, Option<usize>),
    /// Centre, half sizes, rotation (world from local), material.
    Egg(V3, V3, M3, Option<usize>),
}

/// A turn about a unit axis by `deg` degrees (Rodrigues).
fn axis_angle(axis: V3, deg: f64) -> M3 {
    let (x, y, z) = (axis.x, axis.y, axis.z);
    let (sn, c) = deg.to_radians().sin_cos();
    let t = 1.0 - c;
    M3([[t * x * x + c, t * x * y - sn * z, t * x * z + sn * y], [t * x * y + sn * z, t * y * y + c, t * y * z - sn * x], [t * x * z - sn * y, t * y * z + sn * x, t * z * z + c]])
}

/// A joint's turn as a matrix. The bone, resting along `dir`, swings by forward and sideways together (forward: its
/// end goes to the front, -Y; sideways: out from the body on `side`, +1 left / -1 right; for the spine and neck,
/// side 0: towards the figure's left, +X), then twists about itself.
fn rot(t: Turn, dir: V3, side: f64) -> M3 {
    let out = v3(if side == 0.0 { 1.0 } else { side }, 0.0, 0.0);
    let front = v3(0.0, -1.0, 0.0);
    let theta = t[0].hypot(t[1]);
    let twist = axis_angle(dir, t[2] * if side < 0.0 { -1.0 } else { 1.0 });
    if theta < 1e-9 {
        return twist;
    }
    let phi = t[0].atan2(t[1]);
    let (st, ct) = theta.to_radians().sin_cos();
    let d = dir * ct + (out * phi.cos() + front * phi.sin()) * st;
    let axis = dir.cross(d);
    let swing = if axis.len() < 1e-9 { axis_angle(out, theta) } else { axis_angle(axis.norm(), theta) };
    swing.mul(twist)
}

impl Figure {
    /// `pose` with the joints set by hand.
    pub fn posed(&self, pose: &Pose) -> Pose {
        let mut p = pose.clone();
        for (j, t) in &self.overrides {
            p.joints[*j] = *t;
        }
        p
    }

    /// The body pieces in `pose`.
    pub fn pieces(&self, pose: &Pose) -> Vec<Piece> {
        let pose = &self.posed(pose);
        let h = self.height;
        let b = self.build.clamp(0.6, 1.8);
        let j = |n: &str| pose.joints[JOINTS.iter().position(|x| *x == n).unwrap()];
        let up = v3(0.0, 0.0, 1.0);
        let down = v3(0.0, 0.0, -1.0);
        let body = rot(j("body"), up, 0.0);
        let hips = pose.hips * h;
        let at = |p: V3| body.apply(p - hips) + hips;
        let skin = self.skin.or(self.default);
        let top = self.top.or(skin);
        let bottom = self.bottom.or(self.top).or(skin);
        let shoes = self.shoes.or(bottom);
        let hair = self.hair;
        let mut out = vec![];
        let cap = |a: V3, z: V3, r: f64, m: Option<usize>| Piece::Capsule(at(a), at(z), r, m);
        // Spine and head.
        let spine = rot(j("spine"), up, 0.0);
        let chest = hips + spine.apply(up * (0.29 * h));
        let neck_r = spine.mul(rot(j("neck"), up, 0.0));
        let neck_top = chest + neck_r.apply(up * (0.055 * h));
        let side = spine.apply(v3(1.0, 0.0, 0.0));
        let hip_side = v3(1.0, 0.0, 0.0);
        out.push(cap(hips - hip_side * (0.055 * h), hips + hip_side * (0.055 * h), 0.07 * h * b, bottom));
        out.push(cap(hips + spine.apply(up * (0.03 * h)), chest - spine.apply(up * (0.04 * h)), 0.078 * h * b, top));
        out.push(cap(chest - side * (0.085 * h) - spine.apply(up * (0.035 * h)), chest + side * (0.085 * h) - spine.apply(up * (0.035 * h)), 0.058 * h * b, top));
        out.push(cap(chest, neck_top, 0.028 * h * b, skin));
        let head_c = neck_top + neck_r.apply(v3(0.0, -0.008 * h, 0.06 * h));
        let world_rot = body.mul(neck_r);
        out.push(Piece::Egg(at(head_c), v3(0.05, 0.058, 0.068) * h, world_rot, skin));
        if hair.is_some() {
            out.push(Piece::Egg(at(head_c + neck_r.apply(v3(0.0, 0.006 * h, 0.012 * h))), v3(0.054, 0.06, 0.062) * h, world_rot, hair));
        }
        // Arms.
        for (s, sh, el) in [(1.0, "l_shoulder", "l_elbow"), (-1.0, "r_shoulder", "r_elbow")] {
            let shoulder = chest + side * (s * 0.115 * h) - spine.apply(up * (0.025 * h));
            let r1 = spine.mul(rot(j(sh), down, s));
            let elbow = shoulder + r1.apply(down * (0.165 * h));
            let r2 = r1.mul(rot(j(el), down, s));
            let wrist = elbow + r2.apply(down * (0.145 * h));
            let hand = wrist + r2.apply(down * (0.045 * h));
            out.push(cap(shoulder, elbow, 0.033 * h * b, top));
            out.push(cap(elbow, wrist, 0.027 * h * b, top));
            out.push(cap(wrist, hand, 0.024 * h * b, skin));
        }
        // Legs.
        for (s, hp, kn, an) in [(1.0, "l_hip", "l_knee", "l_ankle"), (-1.0, "r_hip", "r_knee", "r_ankle")] {
            let hip = hips + hip_side * (s * 0.055 * h);
            let r1 = rot(j(hp), down, s);
            let knee = hip + r1.apply(down * (0.245 * h));
            let r2 = r1.mul(rot(j(kn), down, s));
            let ankle = knee + r2.apply(down * (0.245 * h));
            let r3 = r2.mul(rot(j(an), down, s));
            let toe = ankle + r3.apply(v3(0.0, -0.085 * h, -0.012 * h));
            out.push(cap(hip, knee, 0.052 * h * b, bottom));
            out.push(cap(knee, ankle, 0.04 * h * b, bottom));
            out.push(cap(ankle - r3.apply(v3(0.0, -0.02 * h, 0.0)), toe, 0.03 * h * b, shoes));
        }
        out
    }

    /// The figure in `pose` as one shape, placed and turned.
    pub fn node(&self, pose: &Pose) -> Node {
        let k = 0.03 * self.height;
        let parts: Vec<Node> = self
            .pieces(pose)
            .into_iter()
            .map(|p| {
                let (n, m) = match p {
                    Piece::Capsule(a, b, r, m) => (Node::Capsule(a, b, r), m),
                    Piece::Egg(c, r, rot, m) => (Node::Transform(Box::new(Node::Ellipsoid(r)), rot.transpose(), c, 1.0), m),
                };
                match m {
                    Some(i) => Node::Paint(Box::new(n), i),
                    None => n,
                }
            })
            .collect();
        let n = Node::Union(parts, k);
        if self.turn == V3::ZERO && self.place == V3::ZERO {
            n
        } else {
            Node::Transform(Box::new(n), M3::euler(self.turn).transpose(), self.place, 1.0)
        }
    }
}

/// The pose at time `t` from keys that set `pose` (names), blending from one to the next; None when no key sets it.
pub fn pose_at(keys: &[crate::scene::Key], t: f64) -> Option<Pose> {
    let ks: Vec<(&crate::scene::Key, Pose)> = keys.iter().filter_map(|k| k.fields.get("pose").and_then(|v| v.as_str()).and_then(pose).map(|p| (k, p))).collect();
    let first = ks.first()?;
    if t <= first.0.t || ks.len() == 1 {
        return Some(first.1.clone());
    }
    for w in ks.windows(2) {
        let (a, b) = (&w[0], &w[1]);
        if t <= b.0.t {
            let u = b.0.ease.apply((t - a.0.t) / (b.0.t - a.0.t).max(1e-9));
            return Some(a.1.lerp(&b.1, u));
        }
    }
    ks.last().map(|k| k.1.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fig() -> Figure {
        Figure { height: 1.75, pose: pose("stand").unwrap(), pose_name: "stand".into(), skin: None, top: None, bottom: None, shoes: None, hair: None, place: V3::ZERO, turn: V3::ZERO, build: 1.0, default: None, overrides: vec![] }
    }

    fn lowest_and_highest(pieces: &[Piece]) -> (f64, f64) {
        let mut lo = f64::MAX;
        let mut hi = f64::MIN;
        for p in pieces {
            match p {
                Piece::Capsule(a, b, r, _) => {
                    lo = lo.min(a.z.min(b.z) - r);
                    hi = hi.max(a.z.max(b.z) + r);
                }
                Piece::Egg(c, r, _, _) => {
                    lo = lo.min(c.z - r.z);
                    hi = hi.max(c.z + r.z);
                }
            }
        }
        (lo, hi)
    }

    #[test]
    fn every_pose_exists_and_a_standing_figure_is_its_height_on_the_floor() {
        for (name, _) in POSES {
            assert!(pose(name).is_some(), "{name}");
        }
        let f = fig();
        let (lo, hi) = lowest_and_highest(&f.pieces(&f.pose));
        assert!(lo.abs() < 0.04, "feet at {lo}");
        assert!((hi - 1.75).abs() < 0.08, "top of the head at {hi}");
    }

    #[test]
    fn sitting_puts_the_seat_at_chair_height_and_the_feet_on_the_floor() {
        let f = fig();
        let p = f.pieces(&pose("sit").unwrap());
        let (lo, hi) = lowest_and_highest(&p);
        assert!(lo.abs() < 0.05, "feet at {lo}");
        assert!(hi > 1.15 && hi < 1.4, "head top at {hi}");
        // Knees are forward (-Y) of the hips.
        if let (Piece::Capsule(hip, knee, _, _), _) = (&p[p.len() - 6], ()) {
            assert!(knee.y < hip.y - 0.3, "hip {hip:?} knee {knee:?}");
        }
    }

    #[test]
    fn hands_behind_the_head_are_up_and_behind_it() {
        let f = fig();
        let p = f.pieces(&pose("relax").unwrap());
        let head = p.iter().find_map(|x| if let Piece::Egg(c, ..) = x { Some(*c) } else { None }).unwrap();
        // The hand capsules are the 3rd of each arm's three (pieces 5..11).
        for i in [7, 10] {
            if let Piece::Capsule(_, hand, _, _) = &p[i] {
                assert!(hand.z > head.z - 0.1, "hand {hand:?} head {head:?}");
                assert!(hand.y > head.y - 0.02, "hand should be behind the head: {hand:?} {head:?}");
                assert!((hand.x - head.x).abs() < 0.2, "hand near the head: {hand:?} {head:?}");
            } else {
                panic!("piece {i} is not a capsule");
            }
        }
    }

    #[test]
    fn poses_blend_and_mirror() {
        let a = pose("walk_a").unwrap();
        let b = pose("walk_b").unwrap();
        assert_eq!(b.mirrored(), a);
        let m = a.lerp(&b, 0.5);
        assert!((m.joints[6][0] - (a.joints[6][0] + b.joints[6][0]) / 2.0).abs() < 1e-9);
    }
}

#[cfg(test)]
mod tune {
    use super::*;
    #[test]
    #[ignore]
    fn search_relax() {
        let f = Figure { height: 1.75, pose: pose("sit").unwrap(), pose_name: "sit".into(), skin: None, top: None, bottom: None, shoes: None, hair: None, place: V3::ZERO, turn: V3::ZERO, build: 1.0, default: None, overrides: vec![] };
        let base = pose("relax").unwrap();
        let mut best = (f64::MAX, [0.0; 6]);
        for sf in (-60..=40).step_by(10) {
            for ss in (90..=170).step_by(10) {
                for ef in (-170..=170).step_by(10) {
                    for es in (-170..=170).step_by(10) {
                        let mut p = base.clone();
                        p.joints[2] = [sf as f64, ss as f64, 0.0];
                        p.joints[3] = [ef as f64, es as f64, 0.0];
                        let pcs = f.pieces(&p);
                        let head = match &pcs[4] { Piece::Egg(c, ..) => *c, _ => panic!() };
                        let (elbow, hand) = match (&pcs[5], &pcs[7]) { (Piece::Capsule(_, e, _, _), Piece::Capsule(_, h, _, _)) => (*e, *h), _ => panic!() };
                        let target = head + v3(0.03, 0.07, 0.01);
                        let mut cost = (hand - target).len();
                        // Elbows out to the side and a little back.
                        cost += 0.3 * ((elbow.x - (head.x + 0.28)).abs() + (elbow.y - head.y).abs().max(0.0));
                        if cost < best.0 {
                            best = (cost, [sf as f64, ss as f64, 0.0, ef as f64, es as f64, 0.0]);
                        }
                    }
                }
            }
        }
        eprintln!("best {:?}", best);
    }

    #[test]
    #[ignore]
    fn search_arm() {
        // LARA_TUNE="pose,arm(l|r),tx,ty,tz" (hand target in metres for a 1.75 m figure).
        let spec = std::env::var("LARA_TUNE").unwrap();
        let v: Vec<&str> = spec.split(',').collect();
        let f = Figure { height: 1.75, pose: pose("stand").unwrap(), pose_name: "stand".into(), skin: None, top: None, bottom: None, shoes: None, hair: None, place: V3::ZERO, turn: V3::ZERO, build: 1.0, default: None, overrides: vec![] };
        let base = pose(v[0]).unwrap();
        let (sj, hand_i) = if v[1] == "l" { (2, 7) } else { (4, 10) };
        let target = v3(v[2].parse().unwrap(), v[3].parse().unwrap(), v[4].parse().unwrap());
        let mut best = (f64::MAX, [0.0; 4]);
        for sf in (-60..=120).step_by(10) {
            for ss in (-20..=170).step_by(10) {
                for ef in (-40..=160).step_by(10) {
                    for es in (-150..=150).step_by(10) {
                        let mut p = base.clone();
                        p.joints[sj] = [sf as f64, ss as f64, 0.0];
                        p.joints[sj + 1] = [ef as f64, es as f64, 0.0];
                        let pcs = f.pieces(&p);
                        let hand = match &pcs[hand_i] { Piece::Capsule(_, h, _, _) => *h, _ => panic!() };
                        // Prefer natural bends: small elbow sideways turns.
                        let cost = (hand - target).len() + 0.0004 * (es as f64).abs() + 0.0002 * (ss as f64).abs();
                        if cost < best.0 {
                            best = (cost, [sf as f64, ss as f64, ef as f64, es as f64]);
                        }
                    }
                }
            }
        }
        eprintln!("best {:?}", best);
    }
}
