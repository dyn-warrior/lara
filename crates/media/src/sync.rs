//! Lining recordings up by sound: where the same sound turns up in two files.

use crate::ffmpeg::tool;

const RATE: usize = 8000;
/// The envelope has one value for every 10 ms.
const FRAME: usize = RATE / 100;
/// Only the first minutes of each file are listened to.
const SECONDS: usize = 300;

fn decode(path: &str) -> Result<Vec<f32>, String> {
    let out = tool("ffmpeg")
        .args(["-v", "error", "-i", path, "-vn", "-t", &SECONDS.to_string(), "-ac", "1", "-ar", &RATE.to_string(), "-f", "s16le", "-"])
        .output()
        .map_err(|e| format!("Lara could not start FFmpeg to listen to the files ({e})."))?;
    let v: Vec<f32> = out.stdout.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0).collect();
    if v.len() < RATE {
        return Err(format!("There is too little sound in {path} to line it up."));
    }
    Ok(v)
}

/// How loud each 10 ms is, with slow changes in volume taken out.
fn envelope(x: &[f32]) -> Vec<f32> {
    let e: Vec<f32> = x.chunks(FRAME).map(|c| (1.0 + 50.0 * c.iter().map(|v| v.abs()).sum::<f32>() / c.len() as f32).ln()).collect();
    // Subtract a 2 s running average.
    let w = 100usize;
    let mut out = vec![0f32; e.len()];
    let mut sum: f32 = e.iter().take(w).sum();
    for i in 0..e.len() {
        let (lo, hi) = (i.saturating_sub(w), (i + w).min(e.len() - 1));
        // Sliding window sum kept by hand: add the entering value, drop the leaving one.
        if i > 0 {
            if i + w < e.len() { sum += e[i + w]; }
            if i > w { sum -= e[i - w - 1]; }
        }
        out[i] = e[i] - sum / (hi - lo + 1) as f32;
    }
    let sd = (out.iter().map(|v| v * v).sum::<f32>() / out.len() as f32).sqrt().max(1e-6);
    out.iter_mut().for_each(|v| *v /= sd);
    out
}

fn fft(re: &mut [f64], im: &mut [f64], inverse: bool) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = 2.0 * std::f64::consts::PI / len as f64 * if inverse { 1.0 } else { -1.0 };
        let (wr, wi) = (ang.cos(), ang.sin());
        for start in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1.0, 0.0);
            for k in 0..len / 2 {
                let (a, b) = (start + k, start + k + len / 2);
                let (tr, ti) = (re[b] * cr - im[b] * ci, re[b] * ci + im[b] * cr);
                (re[b], im[b]) = (re[a] - tr, im[a] - ti);
                (re[a], im[a]) = (re[a] + tr, im[a] + ti);
                (cr, ci) = (cr * wr - ci * wi, cr * wi + ci * wr);
            }
        }
        len <<= 1;
    }
    if inverse {
        re.iter_mut().for_each(|v| *v /= n as f64);
        im.iter_mut().for_each(|v| *v /= n as f64);
    }
}

/// Frames by which `other` begins after `reference` begins (negative: before), and how sure that is.
fn coarse(reference: &[f32], other: &[f32]) -> (i64, f64) {
    let n = (reference.len() + other.len()).next_power_of_two();
    let (mut ar, mut ai) = (vec![0f64; n], vec![0f64; n]);
    let (mut br, mut bi) = (vec![0f64; n], vec![0f64; n]);
    reference.iter().enumerate().for_each(|(i, v)| ar[i] = *v as f64);
    other.iter().enumerate().for_each(|(i, v)| br[i] = *v as f64);
    fft(&mut ar, &mut ai, false);
    fft(&mut br, &mut bi, false);
    // reference times the conjugate of other
    for i in 0..n {
        let (r, m) = (ar[i] * br[i] + ai[i] * bi[i], ai[i] * br[i] - ar[i] * bi[i]);
        ar[i] = r;
        ai[i] = m;
    }
    fft(&mut ar, &mut ai, true);
    // How surprising the match is: the sum over the overlap, scaled so that unrelated sound gives about 1 and a
    // long overlap counts for more than a short one. (The loudness changes slowly, so about 1 frame in 20 is new.)
    let (nr, no) = (reference.len() as i64, other.len() as i64);
    let mut best = (0i64, f64::MIN);
    for lag in -(no - 1)..nr {
        let overlap = (nr - lag).min(no) - (-lag).max(0);
        if overlap < 300 {
            continue;
        }
        let idx = if lag >= 0 { lag as usize } else { (n as i64 + lag) as usize };
        let surprise = ar[idx] / (20.0 * overlap as f64).sqrt();
        if surprise > best.1 {
            best = (lag, surprise);
        }
    }
    best
}

/// A finer look at the raw sound around a coarse answer, in samples.
fn refine(reference: &[f32], other: &[f32], lag: i64) -> i64 {
    let diff = |x: &[f32]| -> Vec<f32> { x.windows(2).map(|w| w[1] - w[0]).collect() };
    let (r, o) = (diff(reference), diff(other));
    let spread = (FRAME as i64) * 2;
    let mut best = (f64::MIN, lag);
    for d in -spread..=spread {
        let l = lag + d;
        // other[n] pairs with reference[n + l]
        let n0 = (-l).max(0) as usize;
        let n1 = (r.len() as i64 - l).min(o.len() as i64).max(0) as usize;
        if n1 <= n0 + RATE {
            continue;
        }
        let end = n1.min(n0 + 20 * RATE);
        let mut sum = 0f64;
        for n in n0..end {
            sum += r[(n as i64 + l) as usize] as f64 * o[n] as f64;
        }
        let sum = sum / (end - n0) as f64;
        if sum > best.0 {
            best = (sum, l);
        }
    }
    best.1
}

/// Where each file begins, in seconds, on one shared line: the first file's start is the reference, and the
/// answer is moved so the earliest file is at 0.
pub fn offsets_from_sound(sounds: &[Vec<f32>], names: &[String]) -> Result<Vec<f64>, String> {
    let env: Vec<Vec<f32>> = sounds.iter().map(|s| envelope(s)).collect();
    let mut out = vec![0.0f64];
    for i in 1..sounds.len() {
        let (lag, score) = coarse(&env[0], &env[i]);
        if score < 5.0 {
            return Err(format!("Lara could not find the same sound in \"{}\" and \"{}\". They may not have been recording the same thing, or the sound is too quiet.", names[0], names[i]));
        }
        let samples = refine(&sounds[0], &sounds[i], lag * FRAME as i64);
        out.push(samples as f64 / RATE as f64);
    }
    let lo = out.iter().copied().fold(f64::MAX, f64::min);
    out.iter_mut().for_each(|v| *v -= lo);
    Ok(out)
}

/// Listen to the files and find where each begins relative to the others.
pub fn offsets(paths: &[String], names: &[String]) -> Result<Vec<f64>, String> {
    let sounds: Result<Vec<Vec<f32>>, String> = paths.iter().map(|p| decode(p)).collect();
    offsets_from_sound(&sounds?, names)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Noise whose loudness comes and goes, like a room.
    pub(crate) fn room(seconds: usize, seed: u64) -> Vec<f32> {
        let mut x = seed;
        let mut next = move || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x % 20001) as f32 / 10000.0 - 1.0
        };
        let n = seconds * RATE;
        // Loudness that changes every quarter of a second, like speech: nothing repeats.
        let levels: Vec<f32> = (0..seconds * 4 + 1).map(|_| { let v = next(); if v > 0.2 { 1.0 } else if v > -0.4 { 0.4 } else { 0.1 } }).collect();
        (0..n).map(|i| levels[i * 4 / RATE] * next() * 0.5).collect()
    }

    fn noisy(x: &[f32], gain: f32, seed: u64) -> Vec<f32> {
        let n = room(x.len() / RATE + 1, seed);
        x.iter().zip(&n).map(|(a, b)| a * gain + b * 0.05).collect()
    }

    #[test]
    fn the_same_sound_in_two_recordings_gives_how_far_apart_they_start() {
        let ours = room(60, 7);
        // The second recorder started 3.25 s after the first, hears it quieter and adds its own hiss.
        let a = (3.25 * RATE as f32) as usize;
        let other = noisy(&ours[a..a + 30 * RATE], 0.3, 99);
        let got = offsets_from_sound(&[ours.clone(), other], &["a".into(), "b".into()]).unwrap();
        assert_eq!(got[0], 0.0);
        assert!((got[1] - 3.25).abs() < 0.002, "{got:?}");
        // One that started before the first one makes the first the later one.
        let early = noisy(&ours[..40 * RATE], 1.0, 5);
        let mut late = ours[(2.0 * RATE as f32) as usize..(2.0 * RATE as f32) as usize + 30 * RATE].to_vec();
        late.iter_mut().for_each(|v| *v *= 0.5);
        let got = offsets_from_sound(&[late, early], &["late".into(), "early".into()]).unwrap();
        assert!((got[0] - 2.0).abs() < 0.002 && got[1] == 0.0, "{got:?}");
    }

    #[test]
    fn short_overlaps_are_found_too() {
        let ours = room(30, 7);
        let at = |sec: f32| (sec * RATE as f32) as usize;
        let a = ours[at(1.5)..at(13.5)].to_vec();
        let b = ours[at(4.75)..at(14.75)].to_vec();
        let env: Vec<Vec<f32>> = [&a, &b].iter().map(|s| envelope(s)).collect();
        let (lag, score) = coarse(&env[0], &env[1]);
        eprintln!("lag {lag} score {score}");
        let got = offsets_from_sound(&[a, b], &["a".into(), "b".into()]).unwrap();
        assert!((got[1] - 3.25).abs() < 0.005, "{got:?}");
    }

    #[test]
    fn unrelated_sound_is_refused() {
        let a = room(40, 1);
        let b = room(40, 2);
        let e = offsets_from_sound(&[a, b], &["a".into(), "b".into()]).unwrap_err();
        assert!(e.contains("could not find the same sound"), "{e}");
    }
}
