//! Time in Lara. Every position and length is a whole number of ticks, so edits never drift.

use serde::{Deserialize, Serialize};

pub type Tick = i64;

/// Ticks in one second. Divides evenly by every common frame rate and sample rate.
pub const TPS: Tick = 705_600_000;

pub fn secs(s: f64) -> Tick {
    (s * TPS as f64).round() as Tick
}

pub fn to_secs(t: Tick) -> f64 {
    t as f64 / TPS as f64
}

/// Frames per second as a fraction, for example 30000/1001.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fps {
    pub num: u32,
    pub den: u32,
}

impl Fps {
    pub fn new(num: u32, den: u32) -> Fps {
        Fps { num: num.max(1), den: den.max(1) }
    }
    pub fn as_f64(self) -> f64 {
        self.num as f64 / self.den as f64
    }
    /// Start time of a frame.
    pub fn time_of(self, frame: i64) -> Tick {
        (frame as i128 * TPS as i128 * self.den as i128 / self.num as i128) as Tick
    }
    /// The frame that is showing at time `t`.
    pub fn frame_of(self, t: Tick) -> i64 {
        (t as i128 * self.num as i128).div_euclid(TPS as i128 * self.den as i128) as i64
    }
    /// Length of one frame.
    pub fn frame(self) -> Tick {
        self.time_of(1)
    }
    /// Move a time to the nearest frame boundary.
    pub fn snap(self, t: Tick) -> Tick {
        let f = self.frame_of(t);
        let (a, b) = (self.time_of(f), self.time_of(f + 1));
        if t - a <= b - t {
            a
        } else {
            b
        }
    }
}
