//! Small vector and matrix maths for the engine.

use std::ops::{Add, Div, Mul, Neg, Sub};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct V3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

pub const fn v3(x: f64, y: f64, z: f64) -> V3 {
    V3 { x, y, z }
}

impl V3 {
    pub const ZERO: V3 = v3(0.0, 0.0, 0.0);
    pub fn dot(self, o: V3) -> f64 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }
    pub fn cross(self, o: V3) -> V3 {
        v3(self.y * o.z - self.z * o.y, self.z * o.x - self.x * o.z, self.x * o.y - self.y * o.x)
    }
    pub fn len(self) -> f64 {
        self.dot(self).sqrt()
    }
    pub fn norm(self) -> V3 {
        let l = self.len();
        if l > 1e-12 {
            self / l
        } else {
            self
        }
    }
    pub fn abs(self) -> V3 {
        v3(self.x.abs(), self.y.abs(), self.z.abs())
    }
    pub fn max(self, o: V3) -> V3 {
        v3(self.x.max(o.x), self.y.max(o.y), self.z.max(o.z))
    }
    pub fn min(self, o: V3) -> V3 {
        v3(self.x.min(o.x), self.y.min(o.y), self.z.min(o.z))
    }
    pub fn max_c(self) -> f64 {
        self.x.max(self.y).max(self.z)
    }
    pub fn mul(self, o: V3) -> V3 {
        v3(self.x * o.x, self.y * o.y, self.z * o.z)
    }
    pub fn lerp(self, o: V3, t: f64) -> V3 {
        self + (o - self) * t
    }
    pub fn splat(a: f64) -> V3 {
        v3(a, a, a)
    }
}

impl Add for V3 {
    type Output = V3;
    fn add(self, o: V3) -> V3 {
        v3(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}
impl Sub for V3 {
    type Output = V3;
    fn sub(self, o: V3) -> V3 {
        v3(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}
impl Mul<f64> for V3 {
    type Output = V3;
    fn mul(self, s: f64) -> V3 {
        v3(self.x * s, self.y * s, self.z * s)
    }
}
impl Div<f64> for V3 {
    type Output = V3;
    fn div(self, s: f64) -> V3 {
        v3(self.x / s, self.y / s, self.z / s)
    }
}
impl Neg for V3 {
    type Output = V3;
    fn neg(self) -> V3 {
        v3(-self.x, -self.y, -self.z)
    }
}

/// A rotation (3x3, rows).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct M3(pub [[f64; 3]; 3]);

impl M3 {
    pub const ID: M3 = M3([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]);
    /// Rotation by angles in degrees about X, then Y, then Z (applied in that order to a point).
    pub fn euler(deg: V3) -> M3 {
        let (a, b, c) = (deg.x.to_radians(), deg.y.to_radians(), deg.z.to_radians());
        let rx = M3([[1.0, 0.0, 0.0], [0.0, a.cos(), -a.sin()], [0.0, a.sin(), a.cos()]]);
        let ry = M3([[b.cos(), 0.0, b.sin()], [0.0, 1.0, 0.0], [-b.sin(), 0.0, b.cos()]]);
        let rz = M3([[c.cos(), -c.sin(), 0.0], [c.sin(), c.cos(), 0.0], [0.0, 0.0, 1.0]]);
        rz.mul(ry).mul(rx)
    }
    pub fn mul(self, o: M3) -> M3 {
        let mut r = [[0.0; 3]; 3];
        for (i, row) in r.iter_mut().enumerate() {
            for (j, cell) in row.iter_mut().enumerate() {
                *cell = (0..3).map(|k| self.0[i][k] * o.0[k][j]).sum();
            }
        }
        M3(r)
    }
    pub fn apply(self, p: V3) -> V3 {
        let m = self.0;
        v3(m[0][0] * p.x + m[0][1] * p.y + m[0][2] * p.z, m[1][0] * p.x + m[1][1] * p.y + m[1][2] * p.z, m[2][0] * p.x + m[2][1] * p.y + m[2][2] * p.z)
    }
    pub fn transpose(self) -> M3 {
        let m = self.0;
        M3([[m[0][0], m[1][0], m[2][0]], [m[0][1], m[1][1], m[2][1]], [m[0][2], m[1][2], m[2][2]]])
    }
}

pub fn clamp01(x: f64) -> f64 {
    x.clamp(0.0, 1.0)
}

pub fn smoothstep(a: f64, b: f64, x: f64) -> f64 {
    let t = clamp01((x - a) / (b - a));
    t * t * (3.0 - 2.0 * t)
}

/// A colour from "#rrggbb", "#rgb", [r, g, b] (0-1 or 0-255) or a few names; in linear light.
pub fn colour(v: &serde_json::Value) -> Option<V3> {
    let srgb = |c: f64| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
    let rgb = match v {
        serde_json::Value::String(s) => {
            let s = s.trim().trim_start_matches('#');
            let named = match s.to_lowercase().as_str() {
                "white" => Some("ffffff"),
                "black" => Some("000000"),
                "red" => Some("d93a2b"),
                "green" => Some("3aa655"),
                "blue" => Some("2f6fd6"),
                "yellow" => Some("f2c12e"),
                "orange" => Some("f08a24"),
                "purple" => Some("7a4fd6"),
                "pink" => Some("ee7ab1"),
                "grey" | "gray" => Some("8a8f98"),
                "gold" => Some("d4a640"),
                "silver" => Some("c9ced6"),
                _ => None,
            };
            let h = named.map(str::to_string).unwrap_or_else(|| s.to_string());
            let h = if h.len() == 3 { h.chars().flat_map(|c| [c, c]).collect() } else { h };
            if h.len() != 6 {
                return None;
            }
            let n = u32::from_str_radix(&h, 16).ok()?;
            v3(((n >> 16) & 255) as f64 / 255.0, ((n >> 8) & 255) as f64 / 255.0, (n & 255) as f64 / 255.0)
        }
        serde_json::Value::Array(a) if a.len() >= 3 => {
            let c: Vec<f64> = a.iter().take(3).filter_map(serde_json::Value::as_f64).collect();
            if c.len() < 3 {
                return None;
            }
            let k = if c.iter().any(|x| *x > 1.0) { 255.0 } else { 1.0 };
            v3(c[0] / k, c[1] / k, c[2] / k)
        }
        _ => return None,
    };
    Some(v3(srgb(rgb.x), srgb(rgb.y), srgb(rgb.z)))
}
