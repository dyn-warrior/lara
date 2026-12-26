//! Listening to sound: how loud it is, and where someone is speaking.
//! Loudness follows the published ITU-R BS.1770 method: a fixed two-stage filter that mimics how
//! the ear weighs frequencies, mean power in 400 ms blocks, and two gates that ignore silence.

use crate::sound::{graph, Sounds, Want, RATE};
use lara_core::model::{Clip, Id, TrackKind};
use lara_core::time::to_secs;
use lara_core::Session;
use serde_json::{json, Value};

pub struct Loudness {
    /// Integrated loudness in LUFS. Very quiet or empty sound gives -70.
    pub lufs: f64,
    /// Highest sample in dB below full scale.
    pub peak_db: f64,
}

/// The weighting filter, written out for the fixed 48 kHz sample rate.
fn k_weight(buf: &mut [f32]) {
    let stages = [
        ([1.53512485958697f64, -2.69169618940638, 1.19839281085285], [-1.69065929318241f64, 0.73248077421585]),
        ([1.0f64, -2.0, 1.0], [-1.99004745483398f64, 0.99007225036621]),
    ];
    for (b, a) in stages {
        for ch in 0..2 {
            let (mut z1, mut z2) = (0.0f64, 0.0f64);
            let mut i = ch;
            while i < buf.len() {
                let x = buf[i] as f64;
                let y = b[0] * x + z1;
                z1 = b[1] * x - a[0] * y + z2;
                z2 = b[2] * x - a[1] * y;
                buf[i] = y as f32;
                i += 2;
            }
        }
    }
}

pub fn measure(data: &[i16]) -> Loudness {
    let peak = data.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0) as f64 / 32768.0;
    let peak_db = 20.0 * peak.max(1e-9).log10();
    let mut buf: Vec<f32> = data.iter().map(|s| *s as f32 / 32768.0).collect();
    k_weight(&mut buf);
    let block = (RATE as usize * 4) / 10; // 400 ms
    let hop = block / 4; // 75 % overlap
    let frames = buf.len() / 2;
    let mut powers = vec![];
    let mut start = 0;
    while start + block <= frames {
        let mut sum = 0.0f64;
        for i in start * 2..(start + block) * 2 {
            sum += (buf[i] as f64).powi(2);
        }
        powers.push(sum / block as f64); // both channels added: left power plus right power
        start += hop;
    }
    let lufs_of = |p: f64| -0.691 + 10.0 * p.max(1e-12).log10();
    let loud: Vec<f64> = powers.iter().copied().filter(|p| lufs_of(*p) > -70.0).collect();
    if loud.is_empty() {
        return Loudness { lufs: -70.0, peak_db };
    }
    let mean = loud.iter().sum::<f64>() / loud.len() as f64;
    let gate = lufs_of(mean) - 10.0;
    let kept: Vec<f64> = loud.into_iter().filter(|p| lufs_of(*p) > gate).collect();
    if kept.is_empty() {
        return Loudness { lufs: lufs_of(mean), peak_db };
    }
    Loudness { lufs: lufs_of(kept.iter().sum::<f64>() / kept.len() as f64), peak_db }
}

/// The part of a file a clip plays, before its volume and effects.
fn source_of<'a>(sounds: &'a Sounds, c: &Clip) -> Option<&'a [i16]> {
    let data = sounds.bank.get(&c.media?)?;
    let from = ((to_secs(c.src_in) * RATE as f64) as usize * 2).min(data.len());
    let len = ((to_secs(c.src_len(c.dur)) * RATE as f64) as usize * 2).min(data.len() - from);
    Some(&data[from..from + len])
}

/// Stretches of the timeline (seconds) where this clip has someone speaking.
fn speech(sounds: &Sounds, c: &Clip) -> Vec<(f64, f64)> {
    let Some(data) = source_of(sounds, c) else { return vec![] };
    let win = RATE as usize / 20; // 50 ms
    let levels: Vec<f64> = data
        .chunks(win * 2)
        .map(|w| {
            let p = w.iter().map(|s| (*s as f64 / 32768.0).powi(2)).sum::<f64>() / w.len().max(1) as f64;
            10.0 * p.max(1e-12).log10()
        })
        .collect();
    let loudest = levels.iter().cloned().fold(-120.0, f64::max);
    // Speech is loud enough to hear and not far below the loudest part.
    let threshold = (loudest - 25.0).max(-55.0);
    let step = win as f64 / RATE as f64;
    let mut out: Vec<(f64, f64)> = vec![];
    for (i, l) in levels.iter().enumerate() {
        if *l < threshold {
            continue;
        }
        let (a, b) = (i as f64 * step, (i + 1) as f64 * step);
        match out.last_mut() {
            // Join across pauses shorter than about a third of a second.
            Some(last) if a - last.1 < 0.35 => last.1 = b,
            _ => out.push((a, b)),
        }
    }
    out.into_iter()
        .filter(|(a, b)| b - a >= 0.15)
        .map(|(a, b)| (to_secs(c.start) + a / c.speed, to_secs(c.start) + b / c.speed))
        .collect()
}

fn clips_for(s: &Session, params: &Value) -> Vec<Id> {
    if let Some(l) = params.get("clips").and_then(Value::as_array) {
        return l.iter().filter_map(Value::as_u64).collect();
    }
    if let Some(c) = params.get("clip").and_then(Value::as_u64) {
        return vec![c];
    }
    if !s.selection.is_empty() {
        return s.selection.clone();
    }
    s.project.seq.clips().filter(|c| c.sound_type.is_some()).map(|c| c.id).collect()
}

/// For commands that need to hear the sound, listen and add the findings to the settings.
/// Other commands come back unchanged.
pub fn enrich(s: &Session, sounds: &Sounds, id: &str, params: &Value) -> Value {
    let mut p = if params.is_object() { params.clone() } else { json!({}) };
    match id {
        "sound-role.auto-match" | "audio.loudness" | "clip.audio-peak" => {
            let mut map = serde_json::Map::new();
            for c in clips_for(s, &p) {
                let Some(clip) = s.project.seq.clip(c) else { continue };
                let on_audio = s.project.seq.find(c).map_or(false, |(ti, _)| s.project.seq.tracks[ti].kind == TrackKind::Audio);
                let Some(data) = source_of(sounds, clip).filter(|_| on_audio) else { continue };
                let l = measure(data);
                map.insert(c.to_string(), if id == "audio.loudness" || id == "clip.audio-peak" { json!({"lufs": l.lufs, "peak": l.peak_db}) } else { json!(l.lufs) });
            }
            p["measured"] = Value::Object(map);
        }
        "clip.fit-music" | "clip.fit-music.settings" => {
            // Where the beats are in the part of the file the clip played before any remix.
            let cid = p.get("clip").and_then(Value::as_u64).or_else(|| s.selection.first().copied());
            if let Some(clip) = cid.and_then(|c| s.project.seq.clip(c)) {
                if let Some(data) = clip.media.and_then(|m| sounds.bank.get(&m)) {
                    let len = clip.remix.as_ref().map_or(clip.dur, |r| r.original);
                    let from = to_secs(clip.src_in);
                    p["beats"] = json!(beat_times(data, from, from + to_secs(len)));
                }
            }
        }
        "clip.generate-audio-waveform" => {
            // Every file with sound that was asked for (or is used on the timeline), drawn at the rate the timeline shows.
            let wanted: Vec<Id> = lara_core::commands::footage::list_arg(&p, "items").unwrap_or_else(|| s.project.seq.clips().filter_map(|c| c.media).filter(|m| s.project.media(*m).map_or(false, |m| m.has_audio)).collect());
            let mut map = serde_json::Map::new();
            for m in wanted {
                let points = match sounds.bank.get(&m) {
                    Some(d) => crate::sound::peaks(&d[..], 100).len(),
                    None => match s.project.media(m).filter(|x| x.has_audio) {
                        Some(x) => match crate::ffmpeg::sound(&x.path, RATE) {
                            Ok(d) if !d.is_empty() => crate::sound::peaks(&d, 100).len(),
                            _ => continue,
                        },
                        None => continue,
                    },
                };
                map.insert(m.to_string(), json!(points));
            }
            p["waveforms"] = Value::Object(map);
        }
        "sequence.normalize-mix-track" => {
            // The loudest moment of everything that is heard, after the faders and the main output.
            let total = to_secs(s.project.seq.duration());
            let (mut peak, mut at) = (0f32, 0.0f64);
            while at < total {
                let frames = (RATE as f64 * (total - at).min(10.0)) as usize;
                let buf = graph(&s.project, &sounds.bank, at, RATE, frames, Want::Output);
                peak = buf.iter().fold(peak, |m, x| m.max(x.abs()));
                at += 10.0;
            }
            p["peakDb"] = json!(if peak > 0.0 { 20.0 * (peak as f64).log10() } else { -200.0 });
        }
        "sound-role.generate-ducking" => {
            let mut ranges: Vec<(f64, f64)> = vec![];
            for clip in s.project.seq.clips().filter(|c| c.sound_type.as_deref() == Some("dialogue")) {
                ranges.extend(speech(sounds, clip));
            }
            ranges.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let mut merged: Vec<(f64, f64)> = vec![];
            for (a, b) in ranges {
                match merged.last_mut() {
                    Some(l) if a <= l.1 + 0.2 => l.1 = l.1.max(b),
                    _ => merged.push((a, b)),
                }
            }
            p["ranges"] = json!(merged.iter().map(|(a, b)| json!([a, b])).collect::<Vec<_>>());
        }
        _ => {}
    }
    p
}

/// Commands that call for [`enrich`].
/// Beat times (seconds in the file) of music, from the loudness of its low and full-range sound growing: a steady pulse is searched for between 60 and 180
/// beats a minute, and the beat positions are laid on it where the growth is strongest.
pub fn beat_times(data: &[i16], from: f64, to: f64) -> Vec<f64> {
    let hop = RATE as usize / 100; // 10 ms
    let first = ((from.max(0.0) * RATE as f64) as usize) * 2;
    let last = (((to * RATE as f64) as usize) * 2).min(data.len());
    if last <= first + hop * 2 * 300 {
        return vec![];
    }
    let part = &data[first..last];
    let frames = part.len() / 2 / hop;
    // Two envelopes: everything, and a low-passed copy (the thump of drums and bass).
    let (mut lp, mut full, mut low) = (0f32, vec![0f32; frames], vec![0f32; frames]);
    let a = 0.02f32;
    for f in 0..frames {
        let (mut e, mut el) = (0f32, 0f32);
        for i in 0..hop {
            let k = (f * hop + i) * 2;
            let m = (part[k] as f32 + part[k + 1] as f32) / 65536.0;
            lp += a * (m - lp);
            e += m * m;
            el += lp * lp;
        }
        full[f] = (e / hop as f32).sqrt();
        low[f] = (el / hop as f32).sqrt();
    }
    let flux = |env: &[f32]| -> Vec<f32> {
        let mut out = vec![0f32; env.len()];
        for i in 1..env.len() {
            out[i] = ((env[i] + 1e-4).ln() - (env[i - 1] + 1e-4).ln()).max(0.0);
        }
        out
    };
    let (ff, fl) = (flux(&full), flux(&low));
    let onset: Vec<f32> = ff.iter().zip(&fl).map(|(a, b)| a + 1.5 * b).collect();
    // Steady pulse: the lag (in 10 ms steps) where the onsets line up with themselves best, between 60 and 180 beats a minute.
    let n = onset.len();
    let mean = onset.iter().sum::<f32>() / n as f32;
    let o: Vec<f32> = onset.iter().map(|v| v - mean).collect();
    let (min_lag, max_lag) = (33usize, 100usize);
    let mut corr = vec![0f32; max_lag + 2];
    for lag in min_lag - 1..=max_lag + 1 {
        let mut s = 0f32;
        for i in lag..n {
            s += o[i] * o[i - lag];
        }
        // A pulse at half the speed is also a pulse; favour the middle of the range a little so that a double or half is not picked.
        let bpm = 6000.0 / lag as f32;
        let w = 1.0 - ((bpm / 120.0).ln()).abs() * 0.25;
        corr[lag] = s / (n - lag) as f32 * w;
    }
    let mut best = min_lag;
    for lag in min_lag..=max_lag {
        if corr[lag] > corr[best] {
            best = lag;
        }
    }
    // Between steps, by a parabola.
    let d = corr[best - 1] - 2.0 * corr[best] + corr[best + 1];
    let period = best as f32 + if d.abs() > 1e-9 { ((corr[best - 1] - corr[best + 1]) / (2.0 * d)).clamp(-0.5, 0.5) } else { 0.0 };
    // Where the beats fall: the offset in which the onsets add up most.
    let steps = (period.round() as usize).max(1);
    let mut best_off = (0usize, f32::MIN);
    for off in 0..steps {
        let mut s = 0f32;
        let mut k = 0usize;
        loop {
            let pos = off as f32 + k as f32 * period;
            let i = pos.round() as usize;
            if i >= n {
                break;
            }
            // Count the strongest growth within one step either side, since the growth lags the true beat a little.
            let lo = i.saturating_sub(1);
            s += o[lo..(i + 2).min(n)].iter().cloned().fold(f32::MIN, f32::max);
            k += 1;
        }
        if s > best_off.1 {
            best_off = (off, s);
        }
    }
    let mut beats = vec![];
    let mut k = 0usize;
    loop {
        let t = from + (best_off.0 as f32 + k as f32 * period) as f64 / 100.0;
        if t > to {
            break;
        }
        beats.push(t);
        k += 1;
    }
    beats
}

pub fn needs_listening(id: &str) -> bool {
    matches!(id, "sound-role.auto-match" | "audio.loudness" | "clip.fit-music" | "clip.fit-music.settings" | "sound-role.generate-ducking" | "sequence.normalize-mix-track" | "clip.audio-peak" | "clip.generate-audio-waveform")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::PI;

    fn tone(amp: f32, secs: f32) -> Vec<i16> {
        (0..(RATE as f32 * secs) as usize).flat_map(|i| { let v = ((2.0 * PI * 1000.0 * i as f32 / RATE as f32).sin() * amp * 32767.0) as i16; [v, v] }).collect()
    }

    #[test]
    fn a_full_scale_1khz_tone_reads_about_zero_lufs() {
        // The standard says a 0 dBFS 1 kHz sine in one channel measures -3.01 LUFS, so the same in both channels reads about 0.
        let l = measure(&tone(1.0, 4.0));
        assert!(l.lufs.abs() < 0.3, "{}", l.lufs);
        assert!(l.peak_db > -0.1);
    }

    #[test]
    fn halving_the_amplitude_lowers_it_by_six_db_and_silence_is_ignored() {
        let (a, b) = (measure(&tone(0.5, 4.0)).lufs, measure(&tone(0.25, 4.0)).lufs);
        assert!((a - b - 6.02).abs() < 0.1, "{a} {b}");
        let mut with_gap = tone(0.5, 3.0);
        with_gap.extend(vec![0i16; RATE as usize * 2 * 6]);
        assert!((measure(&with_gap).lufs - a).abs() < 0.5, "silence must not drag the reading down");
        assert_eq!(measure(&vec![0i16; RATE as usize * 4]).lufs, -70.0);
    }

    #[test]
    fn matching_and_ducking_work_end_to_end() {
        let mut s = Session::new("t");
        let m = s.run("media.add", &json!({"path": "x.wav", "kind": "audio", "duration": 10.0})).unwrap()["media"].as_u64().unwrap();
        let sound = s.project.seq.tracks.iter().find(|t| t.name == "Sound").unwrap().id;
        let music = s.project.seq.tracks.iter().find(|t| t.name == "Music").unwrap().id;
        s.run("clip.add", &json!({"media": m, "track": sound, "mode": "overwrite", "at": 0.0})).unwrap();
        s.run("clip.add", &json!({"media": m, "track": music, "mode": "overwrite", "at": 0.0})).unwrap();
        let mut sounds = Sounds::default();
        // Dialogue: speech between 2 and 4 seconds, quiet noise elsewhere. Music: steady.
        let mut speechy = vec![0i16; RATE as usize * 2 * 10];
        let loud = tone(0.5, 2.0);
        speechy[RATE as usize * 4..RATE as usize * 4 + loud.len()].copy_from_slice(&loud);
        sounds.put(m, Some(speechy));
        let (d, mu) = (s.project.seq.tracks.iter().find(|t| t.id == sound).unwrap().clips[0].id, s.project.seq.tracks.iter().find(|t| t.id == music).unwrap().clips[0].id);
        s.run("sound-role.set-type", &json!({"clips": [d], "type": "dialogue"})).unwrap();
        s.run("sound-role.set-type", &json!({"clips": [mu], "type": "music"})).unwrap();

        let p = enrich(&s, &sounds, "sound-role.auto-match", &json!({"clips": [d]}));
        s.run("sound-role.auto-match", &p).unwrap();
        let vol = s.project.seq.clip(d).unwrap().volume;
        // The half-scale stereo tone reads about -6 LUFS; to reach -23 it must come down by about 17 dB.
        assert!(vol < -15.0 && vol > -19.0, "{vol}");

        let p = enrich(&s, &sounds, "sound-role.generate-ducking", &json!({}));
        let r = p["ranges"].as_array().unwrap();
        assert_eq!(r.len(), 1, "{r:?}");
        assert!((r[0][0].as_f64().unwrap() - 2.0).abs() < 0.15 && (r[0][1].as_f64().unwrap() - 4.0).abs() < 0.15);
        s.run("sound-role.generate-ducking", &p).unwrap();
        let c = s.project.seq.clip(mu).unwrap();
        assert!((c.at("volume", lara_core::time::secs(3.0)) + 12.0).abs() < 0.01, "ducked under speech");
        assert!(c.at("volume", lara_core::time::secs(0.5)).abs() < 0.01 && c.at("volume", lara_core::time::secs(8.0)).abs() < 0.01, "normal elsewhere");

        let p = enrich(&s, &sounds, "audio.loudness", &json!({"clip": d}));
        assert!(s.run("audio.loudness", &p).unwrap()["lufs"].as_f64().unwrap() > -20.0);
    }
}
