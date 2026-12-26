//! Sound: each file's audio held in memory, and the mixer that turns the timeline into samples.
//! Preview and export call the same mixer.

use crate::ffmpeg;
use lara_core::model::{Effect, Id, Project, Strip, Track, TrackKind};
use lara_core::time::{secs, to_secs};
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

/// Samples per second that sound is kept at.
pub const RATE: u32 = 48_000;

pub type Bank = HashMap<Id, Arc<Vec<i16>>>;

/// Sound that has had a clip's effects applied is kept under the clip's id with this bit set.
pub const CLIP_FLAG: Id = 1 << 62;
/// Sound of a whole strip after its own effects, kept under these keys.
pub const TRACK_FLAG: Id = 1 << 61;
pub const BUS_FLAG: Id = 1 << 60;
pub const MASTER_KEY: Id = 1 << 59;

/// Work to do: apply these effects to this clip's sound.
pub struct FxJob {
    pub clip: Id,
    pub media: Id,
    pub sig: u64,
    pub effects: Vec<Effect>,
}

fn signature(media: Id, effects: &[Effect]) -> u64 {
    let mut h = DefaultHasher::new();
    media.hash(&mut h);
    for e in effects {
        e.kind.hash(&mut h);
        e.enabled.hash(&mut h);
        for (k, v) in &e.params {
            k.hash(&mut h);
            v.to_bits().hash(&mut h);
        }
    }
    h.finish()
}

/// A strip's effects to render: what part of the mix feeds it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Want {
    TrackIn(Id),
    BusIn(Id),
    MasterIn,
    Output,
}

pub struct StripJob {
    pub key: Id,
    pub want: Want,
    pub effects: Vec<Effect>,
    pub sig: u64,
}

/// Run effects over a recording.
pub fn apply_effects(data: &[i16], effects: &[Effect]) -> Vec<i16> {
    let mut buf: Vec<f32> = data.iter().map(|s| *s as f32 / 32768.0).collect();
    for e in effects.iter().filter(|e| e.enabled) {
        let get = |name: &str| e.params.get(name).copied().unwrap_or(0.0);
        crate::dsp::process(&e.kind, &get, &mut buf, RATE as f32);
    }
    buf.iter().map(|x| (x.clamp(-1.0, 1.0) * 32767.0) as i16).collect()
}

/// The sound of every file used on a sound track, loaded once.
#[derive(Default)]
pub struct Sounds {
    pub bank: Bank,
    failed: HashSet<Id>,
    fx_sig: HashMap<Id, u64>,
}

impl Sounds {
    /// Files on sound tracks that have not been loaded yet: (file id, path).
    pub fn wanted(&self, project: &Project) -> Vec<(Id, String)> {
        let mut out: Vec<(Id, String)> = vec![];
        for tr in project.all_sequences().flat_map(|q| q.tracks.iter()).filter(|t| t.kind == TrackKind::Audio) {
            for id in tr.clips.iter().filter_map(|c| c.media) {
                if self.bank.contains_key(&id) || self.failed.contains(&id) || out.iter().any(|(i, _)| *i == id) {
                    continue;
                }
                if let Some(m) = project.media(id).filter(|m| m.has_audio && !m.offline && m.seq.is_none()) {
                    out.push((id, m.path.clone()));
                }
            }
        }
        out
    }

    pub fn put(&mut self, id: Id, samples: Option<Vec<i16>>) {
        match samples {
            Some(s) if !s.is_empty() => {
                self.bank.insert(id, Arc::new(s));
            }
            _ => {
                self.failed.insert(id);
            }
        }
    }

    /// Clips whose sound needs its effects (re)applied, now that the file's own sound is loaded.
    pub fn pending_fx(&mut self, project: &Project) -> Vec<FxJob> {
        let mut jobs = vec![];
        let mut live = HashSet::new();
        for tr in project.all_sequences().flat_map(|q| q.tracks.iter()).filter(|t| t.kind == TrackKind::Audio) {
            for c in &tr.clips {
                let Some(media) = c.media else { continue };
                if !c.effects.iter().any(|e| e.enabled) {
                    continue;
                }
                live.insert(c.id);
                let sig = signature(media, &c.effects);
                if self.bank.contains_key(&media) && self.fx_sig.get(&c.id) != Some(&sig) {
                    jobs.push(FxJob { clip: c.id, media, sig, effects: c.effects.clone() });
                }
            }
        }
        // Forget results for clips that no longer have effects.
        let gone: Vec<Id> = self.fx_sig.keys().copied().filter(|c| !live.contains(c)).collect();
        for c in gone {
            self.fx_sig.remove(&c);
            self.bank.remove(&(CLIP_FLAG | c));
        }
        jobs
    }

    pub fn put_fx(&mut self, job: &FxJob, data: Vec<i16>) {
        self.bank.insert(CLIP_FLAG | job.clip, Arc::new(data));
        self.fx_sig.insert(job.clip, job.sig);
    }

    /// Strips (tracks, submixes, the main output) whose effects need rendering, in the order they must be done.
    pub fn pending_strips(&mut self, project: &Project) -> Vec<StripJob> {
        let seq = &project.seq;
        let sig = {
            let mut h = DefaultHasher::new();
            let audio: Vec<&Track> = seq.tracks.iter().filter(|t| t.kind == TrackKind::Audio).collect();
            serde_json::to_string(&(audio, &seq.buses, &seq.master)).unwrap_or_default().hash(&mut h);
            h.finish()
        };
        let mut want: Vec<(Id, Want, Vec<Effect>)> = vec![];
        let on = |st: &Strip| st.effects.iter().any(|e| e.enabled);
        for t in seq.tracks.iter().filter(|t| t.kind == TrackKind::Audio && on(&t.strip)) {
            want.push((TRACK_FLAG | t.id, Want::TrackIn(t.id), t.strip.effects.clone()));
        }
        for b in seq.buses.iter().filter(|b| on(&b.strip)) {
            want.push((BUS_FLAG | b.id, Want::BusIn(b.id), b.strip.effects.clone()));
        }
        if on(&seq.master) {
            want.push((MASTER_KEY, Want::MasterIn, seq.master.effects.clone()));
        }
        let live: HashSet<Id> = want.iter().map(|w| w.0).collect();
        let stale: Vec<Id> = self.fx_sig.keys().copied().filter(|k| *k & (TRACK_FLAG | BUS_FLAG | MASTER_KEY) != 0 && !live.contains(k)).collect();
        for k in stale {
            self.fx_sig.remove(&k);
            self.bank.remove(&k);
        }
        want.into_iter()
            .filter(|(key, ..)| self.fx_sig.get(key) != Some(&sig))
            .map(|(key, want, effects)| StripJob { key, want, effects, sig })
            .collect()
    }

    /// Render one strip's effects over the whole timeline.
    pub fn render_strip(project: &Project, bank: &Bank, job: &StripJob) -> Vec<i16> {
        let frames = ((to_secs(project.seq.duration()) + 3.0) * RATE as f64).ceil() as usize;
        let mut buf = graph(project, bank, 0.0, RATE, frames, job.want);
        for e in job.effects.iter().filter(|e| e.enabled) {
            let get = |name: &str| e.params.get(name).copied().unwrap_or(0.0);
            crate::dsp::process(&e.kind, &get, &mut buf, RATE as f32);
        }
        buf.iter().map(|x| (x.clamp(-1.0, 1.0) * 32767.0) as i16).collect()
    }

    pub fn put_strip(&mut self, job: &StripJob, data: Vec<i16>) {
        self.bank.insert(job.key, Arc::new(data));
        self.fx_sig.insert(job.key, job.sig);
    }

    /// Load everything the project needs and apply effects. Slow for long files; call it off the main thread.
    pub fn load_all(&mut self, project: &Project) {
        for (id, path) in self.wanted(project) {
            self.put(id, ffmpeg::sound(&path, RATE).ok());
        }
        for job in self.pending_fx(project) {
            let dry = self.bank[&job.media].clone();
            let wet = apply_effects(&dry, &job.effects);
            self.put_fx(&job, wet);
        }
        for job in self.pending_strips(project) {
            let wet = Sounds::render_strip(project, &self.bank, &job);
            self.put_strip(&job, wet);
        }
    }
}

/// Loudest point of each slice of a sound, 0 to 255, `per_second` slices for every second.
pub fn peaks(samples: &[i16], per_second: u32) -> Vec<u8> {
    let step = (RATE / per_second.max(1)) as usize * 2;
    samples.chunks(step.max(2)).map(|c| (c.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0) >> 7).min(255) as u8).collect()
}

/// Left and right gains for a pan from -100 to 100. 0 leaves both as they are.
fn pan_gains(p: f64) -> (f32, f32) {
    let a = ((p / 100.0).clamp(-1.0, 1.0) * 0.5 + 0.5) * std::f64::consts::FRAC_PI_2;
    ((a.cos() * 2f64.sqrt()) as f32, (a.sin() * 2f64.sqrt()) as f32)
}

/// The sound of a clip recording, or a rendered strip, from `start` seconds, at `rate`.
fn read_block(data: &[i16], start: f64, rate: u32, frames: usize) -> Vec<f32> {
    let mut out = vec![0f32; frames * 2];
    let have = data.len() / 2;
    let step = RATE as f64 / rate as f64;
    for i in 0..frames {
        let pos = start * RATE as f64 + i as f64 * step;
        if pos < 0.0 {
            continue;
        }
        let a = pos as usize;
        if a + 1 >= have {
            break;
        }
        let k = (pos - a as f64) as f32;
        for ch in 0..2 {
            let (x, y) = (data[a * 2 + ch] as f32, data[a * 2 + 2 + ch] as f32);
            out[i * 2 + ch] = (x + (y - x) * k) / 32768.0;
        }
    }
    out
}

/// Fade, pan and level a strip's sound, following its automation.
fn apply_strip(buf: &mut [f32], st: &Strip, start: f64, rate: u32, send: Option<(&str, f64)>) {
    let animated = |p: &str| st.keys.get(p).map_or(false, |k| !k.is_empty());
    let (vol_a, pan_a) = (animated("volume"), animated("pan"));
    let send_a = send.map_or(false, |(p, _)| animated(p));
    if !vol_a && !pan_a && !send_a && st.volume == 0.0 && st.pan == 0.0 && send.is_none() {
        return;
    }
    let (const_gain, (const_l, const_r)) = (10f64.powf(st.volume / 20.0) as f32, pan_gains(st.pan));
    for (i, f) in buf.chunks_exact_mut(2).enumerate() {
        let t = secs(start + i as f64 / rate as f64);
        let g = if vol_a { 10f64.powf(st.at("volume", t, 0.0) / 20.0) as f32 } else { const_gain };
        let (l, r) = if pan_a { pan_gains(st.at("pan", t, 0.0)) } else { (const_l, const_r) };
        let sg = match send {
            Some((p, level)) => 10f64.powf(st.at(p, t, level) / 20.0) as f32,
            None => 1.0,
        };
        f[0] *= g * l * sg;
        f[1] *= g * r * sg;
    }
}

/// How loud the sound going out and the sound coming in are, 0 to 1, a fraction `p` of the way through a crossfade.
fn crossfade(kind: &str, p: f64) -> (f64, f64) {
    let p = p.clamp(0.0, 1.0);
    match kind {
        "straight_crossfade" => (1.0 - p, p),
        "curved_crossfade" => ((1.0 - p).powi(3), p * p),
        _ => ((p * std::f64::consts::FRAC_PI_2).cos(), (p * std::f64::consts::FRAC_PI_2).sin()),
    }
}

/// The sound of one track's clips alone, before its strip.
fn track_dry(project: &Project, bank: &Bank, tr: &Track, start: f64, rate: u32, frames: usize) -> Vec<f32> {
    let mut out = vec![0f32; frames * 2];
    let step = 1.0 / rate as f64;
    let end = start + frames as f64 * step;
    for (ci, c) in tr.clips.iter().enumerate().filter(|(_, c)| c.enabled) {
        // A file that was set aside is silent.
        if c.media.and_then(|m| project.media(m)).map_or(false, |m| m.offline) {
            continue;
        }
        let (cs, ce) = (to_secs(c.start), to_secs(c.end()));
        // A crossfade into this clip, and one out of it into the next.
        let prev = ci.checked_sub(1).map(|j| &tr.clips[j]).filter(|a| a.end() == c.start && a.enabled);
        let next = tr.clips.get(ci + 1).filter(|n| n.start == c.end() && n.enabled && n.transition.is_some());
        let into = c.transition.as_ref().map(|x| {
            let d = to_secs(x.dur);
            let (w0, w1) = if prev.is_some() { (cs - d / 2.0, cs + d / 2.0) } else { (cs, cs + d) };
            (x.kind.as_str(), w0, w1)
        });
        let outof = next.and_then(|n| n.transition.as_ref()).map(|x| {
            let d = to_secs(x.dur);
            (x.kind.as_str(), ce - d / 2.0, ce + d / 2.0)
        });
        let lo = into.map_or(cs, |(_, w0, _)| w0.min(cs));
        let hi = outof.map_or(ce, |(_, _, w1)| w1.max(ce));
        if hi <= start || lo >= end {
            continue;
        }
        // A nested sequence is mixed from its own tracks, for just the stretch needed here.
        let nested = c.media.and_then(|m| project.media(m)).and_then(|m| m.seq).and_then(|sid| project.sequence(sid));
        let none: Vec<i16> = vec![];
        let data: &[i16] = if nested.is_some() { &none } else {
            match bank.get(&(CLIP_FLAG | c.id)).or_else(|| c.media.and_then(|m| bank.get(&m))) { Some(d) => d.as_slice(), None => continue }
        };
        let have = data.len() / 2;
        let vol_a = c.keys.get("volume").map_or(false, |k| !k.is_empty());
        let pan_a = c.keys.get("pan").map_or(false, |k| !k.is_empty());
        let gain = 10f64.powf(c.volume / 20.0) / 32768.0;
        let (pl, pr) = pan_gains(c.pan);
        let fades = c.fade_in > 0 || c.fade_out > 0;
        let src_in = to_secs(c.src_in);
        let first = (((lo - start) / step).ceil().max(0.0)) as usize;
        let last = ((((hi - start) / step).ceil()).max(0.0) as usize).min(frames);
        let block: Option<Vec<f32>> = nested.filter(|_| (c.speed - 1.0).abs() < 1e-9 && last > first).map(|inner| {
            let t0 = start + first as f64 * step;
            graph_in(project, inner, bank, to_secs(c.src_in) + (t0 - cs), rate, last - first, Want::Output)
        });
        if nested.is_some() && block.is_none() {
            continue;
        }
        for i in first..last {
            let t = start + i as f64 * step;
            // Where in the file this moment is: one place, or two while remixed music crossfades from one stretch to the next.
            let taps = match c.remix_taps(t - cs) {
                Some(v) => v,
                None => vec![(src_in + (t - cs) * c.speed, 1.0)],
            };
            let (mut l, mut r) = (0f32, 0f32);
            if let Some(b) = &block {
                let k = i - first;
                l = b[k * 2] * 32768.0;
                r = b[k * 2 + 1] * 32768.0;
            }
            for (at, w) in taps.into_iter().filter(|_| block.is_none()) {
                let pos = at * RATE as f64;
                if pos < 0.0 {
                    continue;
                }
                let a = pos as usize;
                if a + 1 >= have {
                    continue;
                }
                let k = (pos - a as f64) as f32;
                l += (data[a * 2] as f32 + (data[a * 2 + 2] as f32 - data[a * 2] as f32) * k) * w;
                r += (data[a * 2 + 1] as f32 + (data[a * 2 + 3] as f32 - data[a * 2 + 1] as f32) * k) * w;
            }
            if let Some([ml, mr]) = c.audio_map {
                let pick = |m: i8| match m { 0 => l, 1 => r, _ => (l + r) / 2.0 };
                let (nl, nr) = (pick(ml), pick(mr));
                l = nl;
                r = nr;
            }
            let mut g = if vol_a { 10f64.powf(c.at("volume", secs(t)) / 20.0) / 32768.0 } else { gain };
            if fades && t >= cs && t < ce {
                g *= c.fade_at(secs(t));
            }
            if let Some((kind, w0, w1)) = into {
                if t >= w0 && t < w1 {
                    g *= crossfade(kind, (t - w0) / (w1 - w0)).1;
                }
            }
            if let Some((kind, w0, w1)) = outof {
                if t >= w0 && t < w1 {
                    g *= crossfade(kind, (t - w0) / (w1 - w0)).0;
                }
            }
            let (l_g, r_g) = if pan_a { pan_gains(c.at("pan", secs(t))) } else { (pl, pr) };
            let g = g as f32;
            out[i * 2] += l * g * l_g;
            out[i * 2 + 1] += r * g * r_g;
        }
    }
    out
}

fn has_inserts(st: &Strip) -> bool {
    st.effects.iter().any(|e| e.enabled)
}

/// Build the mixed sound, or stop at one strip's input (to render that strip's effects).
pub fn graph(project: &Project, bank: &Bank, start: f64, rate: u32, frames: usize, want: Want) -> Vec<f32> {
    graph_in(project, &project.seq, bank, start, rate, frames, want)
}

/// The same for any one sequence of the project (the open one, or one nested in another).
pub fn graph_in(project: &Project, seq: &lara_core::model::Sequence, bank: &Bank, start: f64, rate: u32, frames: usize, want: Want) -> Vec<f32> {
    let tracks: Vec<&Track> = seq.tracks.iter().filter(|t| t.kind == TrackKind::Audio).collect();
    let any_solo = tracks.iter().any(|t| t.solo);
    let mut main = vec![0f32; frames * 2];
    let mut sums: Vec<Vec<f32>> = seq.buses.iter().map(|_| vec![0f32; frames * 2]).collect();
    let bus_at = |id: Id| seq.buses.iter().position(|b| b.id == id);
    for tr in &tracks {
        if let Want::TrackIn(id) = want {
            if tr.id == id {
                return track_dry(project, bank, tr, start, rate, frames);
            }
        }
        if tr.muted || (any_solo && !tr.solo) {
            continue;
        }
        let mut out = match bank.get(&(TRACK_FLAG | tr.id)).filter(|_| has_inserts(&tr.strip)) {
            Some(data) => read_block(data, start, rate, frames),
            None => track_dry(project, bank, tr, start, rate, frames),
        };
        apply_strip(&mut out, &tr.strip, start, rate, None);
        for send in &tr.sends {
            if let Some(bi) = bus_at(send.bus) {
                let mut copy = out.clone();
                // The send is taken after the fader, so scale by its level only.
                let flat = Strip { keys: tr.strip.keys.iter().filter(|(k, _)| k.starts_with("send.")).map(|(k, v)| (k.clone(), v.clone())).collect(), ..Strip::default() };
                let _ = &flat;
                apply_strip(&mut copy, &Strip { keys: flat.keys, ..Strip::default() }, start, rate, Some((&format!("send.{}", send.id), send.level)));
                for (d, x) in sums[bi].iter_mut().zip(&copy) {
                    *d += x;
                }
            }
        }
        match tr.output.and_then(bus_at) {
            Some(bi) => sums[bi].iter_mut().zip(&out).for_each(|(d, x)| *d += x),
            None => main.iter_mut().zip(&out).for_each(|(d, x)| *d += x),
        }
    }
    for (bi, b) in seq.buses.iter().enumerate() {
        if want == Want::BusIn(b.id) {
            return std::mem::take(&mut sums[bi]);
        }
        let mut buf = std::mem::take(&mut sums[bi]);
        if let Some(data) = bank.get(&(BUS_FLAG | b.id)).filter(|_| has_inserts(&b.strip)) {
            buf = read_block(data, start, rate, frames);
        }
        apply_strip(&mut buf, &b.strip, start, rate, None);
        main.iter_mut().zip(&buf).for_each(|(d, x)| *d += x);
    }
    if want == Want::MasterIn {
        return main;
    }
    if let Some(data) = bank.get(&MASTER_KEY).filter(|_| has_inserts(&seq.master)) {
        main = read_block(data, start, rate, frames);
    }
    apply_strip(&mut main, &seq.master, start, rate, None);
    main
}

/// Fill `out` (stereo, left then right) with the timeline's sound starting at `start` seconds.
pub fn mix(project: &Project, bank: &Bank, start: f64, rate: u32, out: &mut [f32]) {
    let frames = out.len() / 2;
    let buf = graph(project, bank, start, rate, frames, Want::Output);
    for (o, x) in out.iter_mut().zip(buf) {
        *o = x.clamp(-1.0, 1.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lara_core::Session;
    use serde_json::json;

    #[test]
    fn a_clip_is_heard_where_it_sits_and_at_its_volume() {
        let mut s = Session::new("t");
        let m = s.run("media.add", &json!({"path": "tone.wav", "kind": "audio", "duration": 2.0})).unwrap()["media"].as_u64().unwrap();
        s.run("clip.add", &json!({"media": m, "at": 1.0, "mode": "overwrite"})).unwrap();
        let mut bank = Bank::new();
        bank.insert(m, Arc::new(vec![16384i16; RATE as usize * 4]));

        let mut out = vec![0f32; 2000];
        mix(&s.project, &bank, 0.0, RATE, &mut out);
        assert!(out.iter().all(|v| *v == 0.0), "silent before the clip starts");
        mix(&s.project, &bank, 1.5, RATE, &mut out);
        assert!(out.iter().all(|v| (*v - 0.5).abs() < 1e-3));

        s.run("clip.set", &json!({"volume": -6.0206})).unwrap();
        mix(&s.project, &bank, 1.5, RATE, &mut out);
        assert!(out.iter().all(|v| (*v - 0.25).abs() < 1e-3));

        let track = s.project.seq.tracks.iter().find(|t| t.name == "Sound").unwrap().id;
        s.run("track.set", &json!({"track": track, "muted": true})).unwrap();
        mix(&s.project, &bank, 1.5, RATE, &mut out);
        assert!(out.iter().all(|v| *v == 0.0));
    }

    #[test]
    fn a_crossfade_keeps_the_loudness_even_and_overlaps_the_clips() {
        let mut s = Session::new("t");
        let m = s.run("media.add", &json!({"path": "tone.wav", "kind": "audio", "duration": 10.0})).unwrap()["media"].as_u64().unwrap();
        s.run("clip.add", &json!({"media": m, "sourceIn": 0.0, "sourceOut": 4.0})).unwrap();
        s.run("clip.add", &json!({"media": m, "sourceIn": 4.0, "sourceOut": 8.0})).unwrap();
        let second = s.project.seq.tracks.iter().find(|t| t.name == "Sound").unwrap().clips[1].id;
        s.run("transition.add", &json!({"clips": [second], "kind": "smooth_crossfade", "duration": 2.0})).unwrap();
        let mut bank = Bank::new();
        bank.insert(m, Arc::new(vec![16384i16; RATE as usize * 24]));
        let level = |t: f64, s: &Session| {
            let mut out = vec![0f32; 2];
            mix(&s.project, &bank, t, RATE, &mut out);
            out[0]
        };
        assert!((level(2.0, &s) - 0.5).abs() < 0.01, "before the fade");
        assert!(level(3.5, &s) > 0.5 && level(3.5, &s) < 0.72, "both clips are heard, with equal total power");
        // Two uncorrelated halves of equal power add up to more than one half: the middle of the fade is about 0.7.
        assert!((level(4.0, &s) - 0.5 * 2f32.sqrt()).abs() < 0.02, "{}", level(4.0, &s));
        assert!((level(6.0, &s) - 0.5).abs() < 0.01, "after the fade");
    }

    #[test]
    fn effects_on_a_clip_change_what_is_heard() {
        let mut s = Session::new("t");
        let m = s.run("media.add", &json!({"path": "tone.wav", "kind": "audio", "duration": 2.0})).unwrap()["media"].as_u64().unwrap();
        s.run("clip.add", &json!({"media": m})).unwrap();
        let clip = s.project.seq.tracks.iter().find(|t| t.name == "Sound").unwrap().clips[0].id;
        s.run("effect.add", &json!({"clips": [clip], "kind": "amplify"})).unwrap();
        let e = s.project.seq.clips().next().unwrap().effects[0].id;
        s.run("effect.set", &json!({"clip": clip, "effect": e, "param": "gain", "value": -6.0206})).unwrap();
        let mut sounds = Sounds::default();
        sounds.put(m, Some(vec![16384i16; RATE as usize * 4]));
        for job in sounds.pending_fx(&s.project) {
            let wet = apply_effects(&sounds.bank[&job.media].clone(), &job.effects);
            sounds.put_fx(&job, wet);
        }
        let mut out = vec![0f32; 200];
        mix(&s.project, &sounds.bank, 0.5, RATE, &mut out);
        assert!(out.iter().all(|v| (*v - 0.25).abs() < 0.01), "half as loud: {}", out[0]);
        // Nothing left to do until the settings change.
        assert!(sounds.pending_fx(&s.project).is_empty());
        s.run("effect.toggle", &json!({"clip": clip, "effect": e})).unwrap();
        sounds.pending_fx(&s.project);
        mix(&s.project, &sounds.bank, 0.5, RATE, &mut out);
        assert!(out.iter().all(|v| (*v - 0.5).abs() < 0.01), "back to the original: {}", out[0]);
    }

    /// A session with a constant half-scale tone on the Sound and Music tracks.
    fn two_tracks() -> (Session, Bank, u64, u64) {
        let mut s = Session::new("t");
        let m = s.run("media.add", &json!({"path": "tone.wav", "kind": "audio", "duration": 4.0})).unwrap()["media"].as_u64().unwrap();
        let sound = s.project.seq.tracks.iter().find(|t| t.name == "Sound").unwrap().id;
        let music = s.project.seq.tracks.iter().find(|t| t.name == "Music").unwrap().id;
        for t in [sound, music] {
            s.run("clip.add", &json!({"media": m, "track": t, "mode": "overwrite", "at": 0.0})).unwrap();
        }
        let mut bank = Bank::new();
        bank.insert(m, Arc::new(vec![16384i16; RATE as usize * 8]));
        (s, bank, sound, music)
    }
    fn level(s: &Session, bank: &Bank, t: f64) -> (f32, f32) {
        let mut out = vec![0f32; 2];
        mix(&s.project, bank, t, RATE, &mut out);
        (out[0], out[1])
    }

    #[test]
    fn faders_pan_and_the_main_output_shape_the_mix() {
        let (mut s, bank, sound, music) = two_tracks();
        // Two tracks of 0.5 add up to 1.0.
        assert!((level(&s, &bank, 1.0).0 - 1.0).abs() < 1e-3);
        s.run("mix.set-strip", &json!({"strip": format!("track:{music}"), "muted": true})).unwrap();
        s.run("mix.set-strip", &json!({"strip": format!("track:{sound}"), "volume": -6.0206})).unwrap();
        assert!((level(&s, &bank, 1.0).0 - 0.25).abs() < 1e-3);
        s.run("mix.set-strip", &json!({"strip": format!("track:{sound}"), "pan": 100.0})).unwrap();
        let (l, r) = level(&s, &bank, 1.0);
        assert!(l.abs() < 1e-3 && r > 0.3);
        s.run("mix.set-strip", &json!({"strip": format!("track:{sound}"), "pan": 0.0})).unwrap();
        s.run("mix.set-value", &json!({"strip": "master", "param": "volume", "value": -6.0206})).unwrap();
        assert!((level(&s, &bank, 1.0).0 - 0.125).abs() < 1e-3);
    }

    #[test]
    fn a_submix_carries_its_tracks_and_a_send_adds_to_it() {
        let (mut s, bank, sound, music) = two_tracks();
        s.run("mix.set-strip", &json!({"strip": format!("track:{music}"), "muted": true})).unwrap();
        let bus = s.run("mix.add-submix", &json!({"name": "Reverb bus"})).unwrap()["bus"].as_u64().unwrap();
        s.run("mix.set-strip", &json!({"strip": format!("track:{sound}"), "output": bus})).unwrap();
        s.run("mix.set-strip", &json!({"strip": format!("bus:{bus}"), "volume": -6.0206})).unwrap();
        assert!((level(&s, &bank, 1.0).0 - 0.25).abs() < 1e-3, "through the submix");
        s.run("mix.set-strip", &json!({"strip": format!("track:{sound}"), "output": 0})).unwrap();
        let send = s.run("mix.add-send", &json!({"strip": format!("track:{sound}"), "bus": bus, "level": 0.0})).unwrap()["send"].as_u64().unwrap();
        // Direct 0.5 plus the send through the submix at half: 0.5 + 0.25.
        assert!((level(&s, &bank, 1.0).0 - 0.75).abs() < 1e-3);
        s.run("mix.set-send", &json!({"strip": format!("track:{sound}"), "send": send, "level": -200.0})).unwrap();
        assert!((level(&s, &bank, 1.0).0 - 0.5).abs() < 1e-3);
        s.run("mix.delete-submix", &json!({"bus": bus})).unwrap();
        assert!(s.project.seq.tracks.iter().all(|t| t.sends.is_empty() && t.output.is_none()));
    }

    #[test]
    fn automation_moves_a_fader_over_time() {
        let (mut s, bank, sound, music) = two_tracks();
        s.run("mix.set-strip", &json!({"strip": format!("track:{music}"), "muted": true})).unwrap();
        let strip = format!("track:{sound}");
        s.run("mix.set-keyframe", &json!({"strip": strip, "param": "volume", "at": 0.0, "value": -60.0})).unwrap();
        s.run("mix.set-keyframe", &json!({"strip": strip, "param": "volume", "at": 2.0, "value": 0.0})).unwrap();
        let (quiet, loud) = (level(&s, &bank, 0.1).0, level(&s, &bank, 2.5).0);
        assert!(quiet < 0.01 && (loud - 0.5).abs() < 1e-3, "{quiet} {loud}");
        let mid = level(&s, &bank, 1.0).0;
        assert!(mid > quiet && mid < loud);
    }

    #[test]
    fn effects_on_strips_are_rendered_and_heard() {
        let (mut s, bank, sound, music) = two_tracks();
        s.run("mix.set-strip", &json!({"strip": format!("track:{music}"), "muted": true})).unwrap();
        let e = s.run("mix.add-insert", &json!({"strip": format!("track:{sound}"), "kind": "amplify"})).unwrap()["effect"].as_u64().unwrap();
        s.run("mix.set-insert", &json!({"strip": format!("track:{sound}"), "effect": e, "param": "gain", "value": -6.0206})).unwrap();
        let mut sounds = Sounds::default();
        sounds.bank = bank.clone();
        for job in sounds.pending_strips(&s.project) {
            let wet = Sounds::render_strip(&s.project, &sounds.bank, &job);
            sounds.put_strip(&job, wet);
        }
        assert!((level(&s, &sounds.bank, 1.0).0 - 0.25).abs() < 0.01, "{}", level(&s, &sounds.bank, 1.0).0);
        assert!(sounds.pending_strips(&s.project).is_empty(), "nothing more to do");
        // A reverb on the main output keeps ringing after the sound has ended (the timeline is 4 s long).
        s.run("mix.remove-insert", &json!({"strip": format!("track:{sound}"), "effect": e})).unwrap();
        s.run("mix.add-insert", &json!({"strip": "master", "kind": "room_reverb"})).unwrap();
        for job in sounds.pending_strips(&s.project) {
            let wet = Sounds::render_strip(&s.project, &sounds.bank, &job);
            sounds.put_strip(&job, wet);
        }
        assert!(level(&s, &sounds.bank, 4.5).0.abs() > 1e-4, "reverb tail");
    }
}
