//! The small set of timeline moves every command is built from.
//!
//! One rule keeps things predictable: when the timeline closes up or opens out, every clip that
//! starts at or after that point moves together, on every unlocked track. A clip that crosses the
//! point (music under the whole film) is never cut or moved by it.

use crate::model::{Clip, Id, Sequence, Track};
use crate::time::Tick;
use std::collections::HashMap;

fn take(next_id: &mut Id) -> Id {
    let id = *next_id;
    *next_id += 1;
    id
}

impl Track {
    pub fn sort(&mut self) {
        self.clips.sort_by_key(|c| c.start);
    }

    pub fn end(&self) -> Tick {
        self.clips.iter().map(Clip::end).max().unwrap_or(0)
    }

    pub fn is_free(&self, a: Tick, b: Tick) -> bool {
        !self.clips.iter().any(|c| c.start < b && c.end() > a)
    }

    /// Empty the range `a..b`: clips inside go, clips that stick out are shortened or cut in two.
    pub fn clear(&mut self, a: Tick, b: Tick, next_id: &mut Id) {
        if b <= a {
            return;
        }
        let mut out = Vec::with_capacity(self.clips.len() + 1);
        for c in self.clips.drain(..) {
            if c.end() <= a || c.start >= b {
                out.push(c);
                continue;
            }
            let both = c.start < a && c.end() > b;
            if c.start < a {
                let mut left = c.clone();
                left.dur = a - c.start;
                left.fade_out = 0;
                out.push(left);
            }
            if c.end() > b {
                let mut right = c.clone();
                if both {
                    right.id = take(next_id);
                    right.link = None;
                }
                right.src_in = c.src_time(b);
                right.dur = c.end() - b;
                right.start = b;
                right.fade_in = 0;
                out.push(right);
            }
        }
        self.clips = out;
    }

    pub fn insert(&mut self, c: Clip) {
        self.clips.push(c);
        self.sort();
    }
}

impl Sequence {
    /// Cut clips in two at `t`. With `only`, just those clips. Returns the new right-hand clips.
    /// Linked clips that are cut together stay linked on both sides.
    pub fn split_at(&mut self, t: Tick, only: Option<&[Id]>, next_id: &mut Id) -> Vec<Id> {
        let mut new_links: HashMap<Id, Id> = HashMap::new();
        let mut made = vec![];
        for tr in &mut self.tracks {
            if tr.locked {
                continue;
            }
            let hit = tr.clips.iter().position(|c| c.start < t && t < c.end() && only.map_or(true, |o| o.contains(&c.id)));
            let Some(i) = hit else { continue };
            let c = tr.clips[i].clone();
            let mut right = c.clone();
            right.id = take(next_id);
            right.start = t;
            right.dur = c.end() - t;
            right.src_in = c.src_time(t);
            right.fade_in = 0;
            if let Some(l) = c.link {
                let fresh = *new_links.entry(l).or_insert_with(|| take(next_id));
                right.link = Some(fresh);
            }
            tr.clips[i].dur = t - c.start;
            tr.clips[i].fade_out = 0;
            made.push(right.id);
            tr.clips.insert(i + 1, right);
        }
        made
    }

    /// Open the timeline at `t`: every clip that starts at or after `t` moves later by `len`.
    pub fn open(&mut self, t: Tick, len: Tick) {
        for tr in self.tracks.iter_mut().filter(|tr| !tr.locked) {
            for c in tr.clips.iter_mut().filter(|c| c.start >= t) {
                c.start += len;
            }
        }
        if self.options.ripple_markers && len > 0 {
            for m in self.markers.iter_mut().filter(|m| m.at >= t) {
                m.at += len;
            }
        }
    }

    /// Close the range `a..b`: on every unlocked track that is empty there, later clips move
    /// earlier. Returns the names of tracks that had something in the way and stayed put.
    pub fn close(&mut self, a: Tick, b: Tick) -> Vec<String> {
        let mut kept = vec![];
        if b <= a {
            return kept;
        }
        let mut closed = false;
        for tr in self.tracks.iter_mut().filter(|tr| !tr.locked) {
            if !tr.is_free(a, b) {
                if tr.clips.iter().any(|c| c.start >= b) {
                    kept.push(tr.name.clone());
                }
                continue;
            }
            closed = true;
            for c in tr.clips.iter_mut().filter(|c| c.start >= b) {
                c.start -= b - a;
            }
        }
        if closed && self.options.ripple_markers {
            for m in self.markers.iter_mut() {
                if m.at >= b {
                    m.at -= b - a;
                } else if m.at > a {
                    m.at = a;
                }
            }
            self.markers.sort_by_key(|m| m.at);
        }
        kept
    }

    pub fn sort(&mut self) {
        for tr in &mut self.tracks {
            tr.sort();
        }
    }
}

/// Join ranges that touch or overlap. Result is sorted.
pub fn merge_ranges(mut v: Vec<(Tick, Tick)>) -> Vec<(Tick, Tick)> {
    v.sort_unstable();
    let mut out: Vec<(Tick, Tick)> = vec![];
    for (a, b) in v {
        match out.last_mut() {
            Some(last) if a <= last.1 => last.1 = last.1.max(b),
            _ => out.push((a, b)),
        }
    }
    out
}
