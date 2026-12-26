//! More sound effects: ones that work in the frequency domain (an equaliser drawn with points, noise and
//! reverb removal), rooms made by convolution, placing sound around the head, and ready-made chains for
//! voices, guitar and finishing a mix. Each works on a whole stereo recording (left, right, left, right...).

use crate::dsp::{compress as compress_f64, filter as filter_f64, reverb_for, Kind};
use std::f32::consts::PI;

type P<'a> = &'a dyn Fn(&str) -> f64;

fn db(v: f64) -> f32 {
    10f32.powf(v as f32 / 20.0)
}

fn filter(buf: &mut [f32], kind: Kind, freq: impl Into<f64>, q: impl Into<f64>, gain: impl Into<f64>, rate: f32) {
    filter_f64(buf, kind, freq.into(), q.into(), gain.into(), rate);
}

fn compress(buf: &mut [f32], thr: impl Into<f64>, ratio: impl Into<f64>, attack: impl Into<f64>, release: impl Into<f64>, makeup: impl Into<f64>, rate: f32) {
    compress_f64(buf, thr.into(), ratio.into(), attack.into(), release.into(), makeup.into(), rate);
}

// ---- the Fourier transform --------------------------------------------------------------------

/// In-place transform of a power-of-two length. `inverse` also divides by the length.
pub fn fft(re: &mut [f32], im: &mut [f32], inverse: bool) {
    let n = re.len();
    debug_assert!(n.is_power_of_two() && im.len() == n);
    let mut j = 0usize;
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
    let sign = if inverse { 1.0 } else { -1.0 };
    let table: Vec<(f32, f32)> = (0..n / 2).map(|k| { let a = sign * 2.0 * std::f64::consts::PI * k as f64 / n as f64; (a.cos() as f32, a.sin() as f32) }).collect();
    let mut len = 2;
    while len <= n {
        let step = n / len;
        for start in (0..n).step_by(len) {
            for k in 0..len / 2 {
                let (wr, wi) = table[k * step];
                let (a, b) = (start + k, start + k + len / 2);
                let (tr, ti) = (re[b] * wr - im[b] * wi, re[b] * wi + im[b] * wr);
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
            }
        }
        len <<= 1;
    }
    if inverse {
        let s = 1.0 / n as f32;
        re.iter_mut().for_each(|x| *x *= s);
        im.iter_mut().for_each(|x| *x *= s);
    }
}

/// Work on a signal in overlapping windows of `n` samples (a quarter step apart): `f(frame, re, im)` may change each
/// window's spectrum (bins 0..=n/2 are the ones to change; the rest are mirrored afterwards).
pub fn stft(x: &[f32], n: usize, f: &mut dyn FnMut(usize, &mut [f32], &mut [f32])) -> Vec<f32> {
    let hop = n / 4;
    let win: Vec<f32> = (0..n).map(|i| (PI * (i as f32 + 0.5) / n as f32).sin()).collect();
    let mut out = vec![0.0f32; x.len()];
    let (mut re, mut im) = (vec![0.0f32; n], vec![0.0f32; n]);
    let mut frame = 0usize;
    let mut start = -((n - hop) as isize);
    while start < x.len() as isize {
        for i in 0..n {
            let at = start + i as isize;
            re[i] = if at >= 0 && (at as usize) < x.len() { x[at as usize] * win[i] } else { 0.0 };
            im[i] = 0.0;
        }
        fft(&mut re, &mut im, false);
        f(frame, &mut re, &mut im);
        for k in 1..n / 2 {
            re[n - k] = re[k];
            im[n - k] = -im[k];
        }
        im[0] = 0.0;
        im[n / 2] = 0.0;
        fft(&mut re, &mut im, true);
        for i in 0..n {
            let at = start + i as isize;
            if at >= 0 && (at as usize) < x.len() {
                out[at as usize] += re[i] * win[i] * 0.5;
            }
        }
        start += hop as isize;
        frame += 1;
    }
    out
}

fn split(buf: &[f32]) -> [Vec<f32>; 2] {
    [buf.chunks_exact(2).map(|f| f[0]).collect(), buf.chunks_exact(2).map(|f| f[1]).collect()]
}

fn join(buf: &mut [f32], ch: [Vec<f32>; 2]) {
    for (i, f) in buf.chunks_exact_mut(2).enumerate() {
        f[0] = ch[0][i];
        f[1] = ch[1][i];
    }
}

// ---- equaliser drawn with points ----------------------------------------------------------------

fn drawn_eq(buf: &mut [f32], p: P, rate: f32) {
    const N: usize = 4096;
    let mut pts: Vec<(f32, f32)> = (1..=8).map(|i| (p(&format!("freq{i}")) as f32, p(&format!("gain{i}")) as f32)).collect();
    pts.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    let smooth = p("smooth") >= 0.5;
    let gain_at = |hz: f32| -> f32 {
        if hz <= pts[0].0 {
            return pts[0].1;
        }
        for w in pts.windows(2) {
            if hz <= w[1].0 {
                if !smooth || w[1].0 <= w[0].0 {
                    return w[0].1;
                }
                let t = (hz.ln() - w[0].0.max(1.0).ln()) / (w[1].0.max(1.0).ln() - w[0].0.max(1.0).ln());
                return w[0].1 + (w[1].1 - w[0].1) * t;
            }
        }
        pts[7].1
    };
    let curve: Vec<f32> = (0..=N / 2).map(|k| db(gain_at(k as f32 * rate / N as f32) as f64)).collect();
    let mut ch = split(buf);
    for c in ch.iter_mut() {
        *c = stft(c, N, &mut |_, re, im| {
            for k in 0..=N / 2 {
                re[k] *= curve[k];
                im[k] *= curve[k];
            }
        });
    }
    join(buf, ch);
}

// ---- noise and reverb removal -----------------------------------------------------------------

fn denoise_channel(x: &[f32], amount: f32, rate: f32) -> Vec<f32> {
    const N: usize = 2048;
    let _ = rate;
    // First look: how big is every frequency in each window, and how loud is each window.
    let mut mags: Vec<Vec<f32>> = vec![];
    stft(x, N, &mut |_, re, im| mags.push((0..=N / 2).map(|k| (re[k] * re[k] + im[k] * im[k]).sqrt()).collect()));
    if mags.len() < 8 {
        return x.to_vec();
    }
    // The windows at the very start and end hang over the edge of the sound, so they are not a fair sample of anything.
    let total = mags.len();
    let mut order: Vec<(f32, usize)> = mags.iter().enumerate().filter(|(i, _)| *i >= 4 && *i + 4 < total).map(|(i, m)| (m.iter().map(|v| v * v).sum::<f32>(), i)).filter(|(e, _)| *e > 0.0).collect();
    if order.len() < 4 {
        return x.to_vec();
    }
    order.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    let take = (order.len() / 10).max(4).min(order.len());
    let mut noise = vec![0.0f32; N / 2 + 1];
    for (_, i) in &order[..take] {
        for (k, v) in mags[*i].iter().enumerate() {
            noise[k] += v / take as f32;
        }
    }
    // Second look: take that much away from every window, never all of it.
    let (alpha, floor) = (1.0 + amount * 3.0, 0.04 + (1.0 - amount) * 0.25);
    let mut last = vec![1.0f32; N / 2 + 1];
    stft(x, N, &mut |_, re, im| {
        for k in 0..=N / 2 {
            let m = (re[k] * re[k] + im[k] * im[k]).sqrt().max(1e-9);
            let raw = ((m - alpha * noise[k]).max(floor * m)) / m;
            // Changes of gain between windows are softened so the left-overs do not twinkle.
            let g = if raw < last[k] { 0.5 * last[k] + 0.5 * raw } else { 0.8 * last[k] + 0.2 * raw };
            last[k] = g;
            re[k] *= g;
            im[k] *= g;
        }
    })
}

fn denoise(buf: &mut [f32], p: P, rate: f32) {
    let amount = (p("amount") as f32 / 100.0).clamp(0.0, 1.0);
    if amount <= 0.0 {
        return;
    }
    let mut ch = split(buf);
    for c in ch.iter_mut() {
        *c = denoise_channel(c, amount, rate);
    }
    join(buf, ch);
}

fn dereverb_channel(x: &[f32], amount: f32, rt60: f32, rate: f32) -> Vec<f32> {
    const N: usize = 2048;
    let hop = N as f32 / 4.0;
    // What a room does: each moment leaves a tail that fades by 60 dB in `rt60` seconds. A window that is
    // exactly as loud as the sound a short while before it, faded that much, is made of tail.
    let back = 5usize;
    let fade = (-6.91 * (back as f32 * hop / rate) / rt60.max(0.05)).exp();
    let smooth = |m: &[f32]| -> Vec<f32> {
        (0..m.len()).map(|k| { let (a, b) = (k.saturating_sub(8), (k + 9).min(m.len())); m[a..b].iter().sum::<f32>() / (b - a) as f32 }).collect()
    };
    let mut history: Vec<Vec<f32>> = vec![];
    stft(x, N, &mut |_, re, im| {
        let raw: Vec<f32> = (0..=N / 2).map(|k| (re[k] * re[k] + im[k] * im[k]).sqrt()).collect();
        let m = smooth(&raw);
        if history.len() >= back {
            let past = &history[history.len() - back];
            for k in 0..=N / 2 {
                // How much like a tail: 1 when it is just what the room would have left, 0 when it is louder or much quieter.
                let ratio = fade * past[k] / m[k].max(1e-9);
                let tail = ((ratio - 0.45) / 0.35).clamp(0.0, 1.0) * ((1.8 - ratio) / 0.5).clamp(0.0, 1.0);
                let s = (amount * 1.3 * tail).min(1.0);
                let g = (1.0 - s * s).max(0.0).sqrt().max(0.1);
                re[k] *= g;
                im[k] *= g;
            }
        }
        history.push(m);
    })
}

fn dereverb(buf: &mut [f32], p: P, rate: f32) {
    let amount = (p("amount") as f32 / 100.0).clamp(0.0, 1.0);
    if amount <= 0.0 {
        return;
    }
    let mut ch = split(buf);
    for c in ch.iter_mut() {
        *c = dereverb_channel(c, amount, p("decay") as f32, rate);
    }
    join(buf, ch);
}

// ---- rooms made by convolution ----------------------------------------------------------------

struct Noise(u64);

impl Noise {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 23) as f32 - 1.0
    }
}

/// The sound of a clap in a room: early bounces, then a dense tail that fades by 60 dB in `rt60` seconds.
fn make_ir(rate: f32, rt60: f32, early: f32, damp_hf: f32, damp_lf: f32, seed: u64) -> Vec<f32> {
    let len = ((rt60 * 1.1 + 0.05) * rate) as usize;
    let mut n = Noise(seed | 1);
    let mut ir = vec![0.0f32; len.max(64)];
    let (mut lp, mut slow) = (0.0f32, 0.0f32);
    for (i, out) in ir.iter_mut().enumerate() {
        let t = i as f32 / rate;
        let env = (-6.91 * t / rt60).exp();
        // The highs die faster than the lows as the sound travels: a filter that closes over time.
        let k = (damp_hf * (1.0 - env) * 0.97).clamp(0.0, 0.97);
        let x = n.next();
        lp = x * (1.0 - k) + lp * k;
        slow = slow * 0.995 + lp * 0.005;
        *out = (lp - slow * damp_lf) * env;
    }
    // Early bounces off the walls.
    for j in 0..14 {
        let at = ((0.004 + n.next().abs() * 0.075) * rate) as usize;
        if at < ir.len() {
            ir[at] += early * n.next() * (-(j as f32) * 0.12).exp() * 2.5;
        }
    }
    let energy: f32 = ir.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-6);
    ir.iter_mut().for_each(|v| *v /= energy);
    ir
}

/// Convolve a signal with an impulse response by multiplying their spectra.
fn convolve(x: &[f32], ir: &[f32]) -> Vec<f32> {
    let n = (x.len() + ir.len()).next_power_of_two();
    let (mut ar, mut ai) = (vec![0.0f32; n], vec![0.0f32; n]);
    let (mut br, mut bi) = (vec![0.0f32; n], vec![0.0f32; n]);
    ar[..x.len()].copy_from_slice(x);
    br[..ir.len()].copy_from_slice(ir);
    fft(&mut ar, &mut ai, false);
    fft(&mut br, &mut bi, false);
    for k in 0..n {
        let (r, i) = (ar[k] * br[k] - ai[k] * bi[k], ar[k] * bi[k] + ai[k] * br[k]);
        ar[k] = r;
        ai[k] = i;
    }
    fft(&mut ar, &mut ai, true);
    ar.truncate(x.len());
    ar
}

fn delayed(x: &[f32], samples: usize) -> Vec<f32> {
    let mut out = vec![0.0f32; x.len()];
    if samples < x.len() {
        out[samples..].copy_from_slice(&x[..x.len() - samples]);
    }
    out
}

/// A reverb tail added to the sound: left and right get different rooms, so it spreads.
fn wet_room(ch: &[Vec<f32>; 2], rate: f32, rt60: f32, early: f32, hf: f32, lf: f32, pre_ms: f32, width: f32) -> [Vec<f32>; 2] {
    let pre = (pre_ms * 0.001 * rate) as usize;
    let (irl, irr) = (make_ir(rate, rt60, early, hf, lf, 0x9E37_79B9), make_ir(rate, rt60, early, hf, lf, 0x7F4A_7C15));
    let (l, r) = (delayed(&convolve(&ch[0], &irl), pre), delayed(&convolve(&ch[1], &irr), pre));
    // With less width, the two sides lean on each other.
    let w = (width / 100.0).clamp(0.0, 1.0);
    let (lo, ro): (Vec<f32>, Vec<f32>) = l.iter().zip(&r).map(|(a, b)| (a * (0.5 + 0.5 * w) + b * (0.5 - 0.5 * w), b * (0.5 + 0.5 * w) + a * (0.5 - 0.5 * w))).unzip();
    [lo, ro]
}

fn space_reverb(buf: &mut [f32], p: P, rate: f32) {
    // The kind of room: small room, hall, plate or cathedral: how long it rings, how many early bounces, how bright.
    let (base, early, bright) = match p("room").round() as i32 {
        0 => (0.45, 1.0, 0.45),
        1 => (1.9, 0.7, 0.55),
        2 => (1.3, 0.0, 0.25),
        _ => (4.2, 0.5, 0.65),
    };
    let rt60 = base * (0.5 + p("room_size") as f32 / 100.0);
    let hf = (bright + p("damping_hf") as f32 / 100.0 * 0.45).min(0.95);
    let lf = p("damping_lf") as f32 / 100.0;
    let dry = split(buf);
    let wet = wet_room(&dry, rate, rt60, early, hf, lf, p("predelay") as f32, p("width") as f32);
    let (mix, gain) = (p("mix") as f32 / 100.0, db(p("gain")));
    for (i, f) in buf.chunks_exact_mut(2).enumerate() {
        f[0] = dry[0][i] * (1.0 - mix * 0.5) + wet[0][i] * gain * mix * 3.0;
        f[1] = dry[1][i] * (1.0 - mix * 0.5) + wet[1][i] * gain * mix * 3.0;
    }
}

fn wide_reverb(buf: &mut [f32], p: P, rate: f32) {
    let dry = split(buf);
    // The middle of the picture can be sent into the room harder than the sides.
    let centre = p("center_input") as f32 / 100.0;
    let fed: [Vec<f32>; 2] = {
        let mid: Vec<f32> = dry[0].iter().zip(&dry[1]).map(|(a, b)| (a + b) * 0.5).collect();
        [dry[0].iter().zip(&mid).map(|(s, m)| s + m * centre).collect(), dry[1].iter().zip(&mid).map(|(s, m)| s + m * centre).collect()]
    };
    let rt60 = p("decay") as f32 * (0.5 + p("room_size") as f32 / 100.0);
    let damp = p("damping") as f32 / 100.0 * 0.9;
    let mut wet = wet_room(&fed, rate, rt60.max(0.1), p("early") as f32 / 100.0 * 1.5, damp, 0.0, p("predelay") as f32, p("width") as f32);
    // Keep the room out of the very low and very high sounds.
    let mut inter: Vec<f32> = wet[0].iter().zip(&wet[1]).flat_map(|(a, b)| [*a, *b]).collect();
    filter(&mut inter, Kind::High, p("low_cut"), 0.707, 0.0, rate);
    filter(&mut inter, Kind::Low, p("high_cut"), 0.707, 0.0, rate);
    wet = split(&inter);
    let (d, w) = (db(p("dry")), db(p("wet")) * 3.0);
    for (i, f) in buf.chunks_exact_mut(2).enumerate() {
        f[0] = dry[0][i] * d + wet[0][i] * w;
        f[1] = dry[1][i] * d + wet[1][i] * w;
    }
}

// ---- placing sound around the head --------------------------------------------------------------

/// Put the sound at an angle (0 straight ahead, 90 to the right, 180 behind) using what a head does to it: the far ear
/// hears it a little later, quieter and duller, and sound from behind loses some of its highs.
fn around_head(buf: &mut [f32], azimuth: f32, elevation: f32, head: f32, mix: f32, rate: f32) {
    let n = buf.len() / 2;
    let mid: Vec<f32> = buf.chunks_exact(2).map(|f| (f[0] + f[1]) * 0.5).collect();
    let az = azimuth.to_radians();
    let side = az.sin();
    // The path round the head: Woodworth's formula, for a head about 17.5 cm across at 100%.
    let theta = side.abs().asin();
    let itd = (0.0875 * head / 343.0) * (theta + theta.sin());
    let shift = itd * rate;
    let (near, mut far) = (mid.clone(), delayed_fractional(&mid, shift));
    let shadow = side.abs();
    if shadow > 0.001 {
        let mut far_buf: Vec<f32> = far.iter().flat_map(|v| [*v, *v]).collect();
        filter(&mut far_buf, Kind::Low, 16000.0 - 13500.0 * shadow, 0.707, 0.0, rate);
        far = far_buf.chunks_exact(2).map(|f| f[0]).collect();
    }
    let far_gain = db(-7.0 * shadow as f64);
    far.iter_mut().for_each(|v| *v *= far_gain);
    // Behind, or high up, the folds of the ear change the highs.
    let behind = (-az.cos()).max(0.0);
    let up = elevation.to_radians().sin();
    let mut both: Vec<f32> = near.iter().zip(&far).flat_map(|(a, b)| [*a, *b]).collect();
    if behind > 0.01 {
        filter(&mut both, Kind::HighShelf, 4500.0, 0.7, -6.0 * behind, rate);
    }
    if up.abs() > 0.01 {
        filter(&mut both, Kind::Peak, 7500.0, 1.2, 5.0 * up, rate);
    }
    // Right is the near ear for positive angles.
    for (i, f) in buf.chunks_exact_mut(2).enumerate().take(n) {
        let (a, b) = (both[i * 2], both[i * 2 + 1]);
        let (l, r) = if side >= 0.0 { (b, a) } else { (a, b) };
        f[0] = f[0] * (1.0 - mix) + l * mix;
        f[1] = f[1] * (1.0 - mix) + r * mix;
    }
}

fn delayed_fractional(x: &[f32], samples: f32) -> Vec<f32> {
    let whole = samples.floor() as usize;
    let frac = samples - whole as f32;
    let a = delayed(x, whole);
    let b = delayed(x, whole + 1);
    a.iter().zip(&b).map(|(p, q)| p * (1.0 - frac) + q * frac).collect()
}

fn binauralizer(buf: &mut [f32], p: P, rate: f32) {
    around_head(buf, p("angle") as f32, 0.0, p("head_size") as f32 / 100.0, (p("mix") as f32 / 100.0).clamp(0.0, 1.0), rate);
}

fn space_panner(buf: &mut [f32], p: P, rate: f32) {
    // Turn the direction about the line it points along by `roll`, then place the sound.
    let (az, el, roll) = (p("pan") as f32, p("tilt") as f32, (p("roll") as f32).to_radians());
    let (a, e) = (az * roll.cos() - el * roll.sin(), az * roll.sin() + el * roll.cos());
    around_head(buf, a.clamp(-180.0, 180.0), e.clamp(-90.0, 90.0), 1.0, 1.0, rate);
}

// ---- ready-made chains ---------------------------------------------------------------------------

fn mono_to_stereo_dry(buf: &[f32]) -> Vec<f32> {
    buf.to_vec()
}

fn speech_enhance(buf: &mut [f32], p: P, rate: f32) {
    let dry = mono_to_stereo_dry(buf);
    let tone = p("tone") as f32 / 100.0;
    let mut wet = dry.clone();
    filter(&mut wet, Kind::High, 80.0, 0.707, 0.0, rate);
    denoise(&mut wet, &|k| if k == "amount" { 35.0 } else { 0.0 }, rate);
    filter(&mut wet, Kind::Peak, 3200.0, 0.9, 2.5, rate);
    filter(&mut wet, Kind::HighShelf, 5000.0, 0.7, 4.0 * tone, rate);
    filter(&mut wet, Kind::LowShelf, 220.0, 0.7, -3.0 * tone, rate);
    compress(&mut wet, -26.0, 2.0, 8.0, 120.0, 2.0, rate);
    let mix = (p("mix") as f32 / 100.0).clamp(0.0, 1.0);
    for (o, (d, w)) in buf.iter_mut().zip(dry.iter().zip(&wet)) {
        *o = d * (1.0 - mix) + w * mix;
    }
}

fn voice_polish(buf: &mut [f32], p: P, rate: f32) {
    match p("mode").round() as i32 {
        // A deeper voice: more body kept, presence where the words live.
        0 => {
            filter(buf, Kind::High, 80.0, 0.707, 0.0, rate);
            filter(buf, Kind::Peak, 250.0, 1.0, -2.0, rate);
            filter(buf, Kind::Peak, 3000.0, 0.9, 3.0, rate);
            filter(buf, Kind::HighShelf, 9000.0, 0.7, 2.0, rate);
            compress(buf, -24.0, 2.5, 8.0, 120.0, 2.0, rate);
        }
        // A higher voice: the rumble goes higher, the presence moves up.
        1 => {
            filter(buf, Kind::High, 120.0, 0.707, 0.0, rate);
            filter(buf, Kind::Peak, 400.0, 1.0, -2.0, rate);
            filter(buf, Kind::Peak, 4500.0, 0.9, 3.0, rate);
            filter(buf, Kind::HighShelf, 10000.0, 0.7, 2.0, rate);
            compress(buf, -24.0, 2.5, 6.0, 110.0, 2.0, rate);
        }
        // Words over music: only the part of the sound words need.
        2 => {
            filter(buf, Kind::High, 150.0, 0.707, 0.0, rate);
            filter(buf, Kind::Low, 6000.0, 0.707, 0.0, rate);
            filter(buf, Kind::Peak, 2500.0, 0.9, 4.0, rate);
            compress(buf, -28.0, 3.5, 5.0, 100.0, 3.0, rate);
        }
        // A gentle lift for singing or a mixed recording.
        _ => {
            filter(buf, Kind::LowShelf, 120.0, 0.7, 1.5, rate);
            filter(buf, Kind::HighShelf, 8000.0, 0.7, 2.5, rate);
            compress(buf, -20.0, 1.8, 15.0, 160.0, 1.0, rate);
        }
    }
}

fn soft(x: f32, kind: i32, drive: f32) -> f32 {
    let v = x * drive;
    match kind {
        // Overdrive: round and even.
        0 => v.tanh(),
        // Fuzz: hard on one side, so the notes get edgy.
        1 => {
            // Pushed off centre first, so the up and down halves are cut at different places.
            let b = v + 0.35;
            if b > 0.0 { (b * 2.0).min(1.0) } else { (b * 0.6).max(-0.7) }
        }
        // Tube: a little uneven, which adds warmth.
        _ => (v + 0.15 * v * v).tanh() - 0.0,
    }
}

fn guitar_suite(buf: &mut [f32], p: P, rate: f32) {
    let dry = buf.to_vec();
    let comp = p("compressor") as f32 / 100.0;
    if comp > 0.0 {
        compress(buf, -10.0 - comp * 22.0, 1.5 + comp * 8.0, 6.0, 150.0, comp * 8.0, rate);
    }
    // The amp: how it shapes the sound going in, then the speaker cabinet cutting the highs.
    let amp = p("amp").round() as i32;
    match amp {
        0 => {}
        1 => {
            filter(buf, Kind::High, 90.0, 0.707, 0.0, rate);
            filter(buf, Kind::Peak, 800.0, 0.8, 4.0, rate);
        }
        2 => {
            filter(buf, Kind::High, 110.0, 0.707, 0.0, rate);
            filter(buf, Kind::Peak, 1200.0, 0.8, 6.0, rate);
        }
        _ => {
            filter(buf, Kind::Low, 3500.0, 0.707, 0.0, rate);
            filter(buf, Kind::LowShelf, 100.0, 0.7, 5.0, rate);
        }
    }
    let drive = db(p("distortion") * 0.4);
    if p("distortion") > 0.0 {
        let kind = p("dist_type").round() as i32;
        buf.iter_mut().for_each(|x| *x = soft(*x, kind, drive) / drive.sqrt().max(1.0));
        // The lopsided kinds leave a steady push to one side; take it out.
        filter(buf, Kind::High, 30.0, 0.707, 0.0, rate);
    }
    if amp != 0 {
        filter(buf, Kind::Low, 5200.0, 0.6, 0.0, rate);
    }
    let res = 0.5 + p("filter_res") as f32 / 10.0;
    match p("filter").round() as i32 {
        1 => filter(buf, Kind::Low, p("filter_freq"), res as f64, 0.0, rate),
        2 => filter(buf, Kind::Band, p("filter_freq"), res as f64 * 2.0, 0.0, rate),
        3 => filter(buf, Kind::High, p("filter_freq"), res as f64, 0.0, rate),
        _ => {}
    }
    let (mix, out) = ((p("mix") as f32 / 100.0).clamp(0.0, 1.0), db(p("output")));
    for (o, d) in buf.iter_mut().zip(&dry) {
        *o = (*d * (1.0 - mix) + *o * mix) * out;
    }
}

fn mastering(buf: &mut [f32], p: P, rate: f32) {
    filter(buf, Kind::LowShelf, 100.0, 0.7, p("eq_low"), rate);
    if p("eq_mid").abs() > 0.01 {
        filter(buf, Kind::Peak, p("eq_mid_freq"), 0.8, p("eq_mid"), rate);
    }
    filter(buf, Kind::HighShelf, 8000.0, 0.7, p("eq_high"), rate);
    // A little room, so the mix sits together.
    let room = p("reverb");
    if room > 0.0 {
        reverb_for(buf, 35.0, 60.0, room * 0.25, 8.0, 80.0, rate);
    }
    // Harmonics added to the highs: soft-clipped (tube) or lightly squashed and added back (tape).
    let amount = p("exciter") as f32 / 100.0;
    if amount > 0.0 {
        let mut band = buf.to_vec();
        filter(&mut band, Kind::High, 3500.0, 0.707, 0.0, rate);
        let mode = p("exciter_mode").round() as i32;
        for (o, b) in buf.iter_mut().zip(&band) {
            let harmonics = if mode == 0 { (b * 3.0).tanh() / 3.0 } else { b.abs() * b.signum() * b.abs() * 1.5 };
            *o += harmonics * amount * 0.6;
        }
    }
    // Wider sides.
    let w = 1.0 + p("widener") as f32 / 100.0;
    for f in buf.chunks_exact_mut(2) {
        let (m, s) = ((f[0] + f[1]) * 0.5, (f[0] - f[1]) * 0.5);
        f[0] = m + s * w;
        f[1] = m - s * w;
    }
    // Louder and even: three bands squeezed together, then held under a ceiling.
    let loud = p("loudness") as f32 / 100.0;
    if loud > 0.0 {
        let mut low = buf.to_vec();
        filter(&mut low, Kind::Low, 250.0, 0.707, 0.0, rate);
        let rest: Vec<f32> = buf.iter().zip(&low).map(|(x, l)| x - l).collect();
        let mut mid = rest.clone();
        filter(&mut mid, Kind::Low, 3000.0, 0.707, 0.0, rate);
        let mut high: Vec<f32> = rest.iter().zip(&mid).map(|(r, m)| r - m).collect();
        for band in [&mut low, &mut mid, &mut high] {
            compress(band, -26.0 + (1.0 - loud) * 12.0, 1.0 + 3.0 * loud, 12.0, 140.0, loud * 4.0, rate);
        }
        for i in 0..buf.len() {
            buf[i] = low[i] + mid[i] + high[i];
        }
    }
    let ceiling = db(p("output").min(0.0));
    let release = (-1.0 / (0.05 * rate)).exp();
    let mut gain = 1.0f32;
    for f in buf.chunks_exact_mut(2) {
        let peak = f[0].abs().max(f[1].abs());
        let need = if peak > ceiling { ceiling / peak } else { 1.0 };
        gain = if need < gain { need } else { 1.0 - (1.0 - gain) * release };
        f[0] *= gain;
        f[1] *= gain;
    }
}

/// Run one of these effects. Names that are not here do nothing.
pub fn process(kind: &str, p: P, buf: &mut Vec<f32>, rate: f32) -> bool {
    match kind {
        "drawn_eq" => drawn_eq(buf, p, rate),
        "denoise" => denoise(buf, p, rate),
        "dereverb" => dereverb(buf, p, rate),
        "speech_enhance" => speech_enhance(buf, p, rate),
        "space_reverb" => space_reverb(buf, p, rate),
        "wide_reverb" => wide_reverb(buf, p, rate),
        "binauralizer" => binauralizer(buf, p, rate),
        "space_panner" => space_panner(buf, p, rate),
        "voice_polish" => voice_polish(buf, p, rate),
        "guitar_suite" => guitar_suite(buf, p, rate),
        "mastering" => mastering(buf, p, rate),
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    const R: f32 = 48000.0;

    fn run(kind: &str, params: &[(&str, f64)], b: &mut Vec<f32>) {
        let p = |n: &str| params.iter().find(|(k, _)| *k == n).map_or(0.0, |(_, v)| *v);
        assert!(process(kind, &p, b, R), "{kind} is known");
    }

    fn sine(hz: f32, secs: f32, amp: f32) -> Vec<f32> {
        (0..(R * secs) as usize).flat_map(|i| { let v = (2.0 * PI * hz * i as f32 / R).sin() * amp; [v, v] }).collect()
    }

    fn noise(secs: f32, amp: f32, seed: u64) -> Vec<f32> {
        let mut n = Noise(seed);
        (0..(R * secs) as usize).flat_map(|_| { let v = n.next() * amp; [v, n.next() * amp * 0.0 + v] }).collect()
    }

    fn add(a: &mut [f32], b: &[f32]) {
        for (x, y) in a.iter_mut().zip(b) {
            *x += y;
        }
    }

    fn rms(b: &[f32]) -> f32 {
        (b.iter().map(|x| x * x).sum::<f32>() / b.len().max(1) as f32).sqrt()
    }

    fn left(b: &[f32]) -> Vec<f32> {
        b.chunks_exact(2).map(|f| f[0]).collect()
    }
    fn right(b: &[f32]) -> Vec<f32> {
        b.chunks_exact(2).map(|f| f[1]).collect()
    }

    /// The size of the part of the left side that is a tone of this pitch.
    fn tone(b: &[f32], hz: f32) -> f32 {
        let l = left(b);
        let (mut s, mut c) = (0.0f64, 0.0f64);
        for (i, x) in l.iter().enumerate() {
            let a = 2.0 * std::f64::consts::PI * hz as f64 * i as f64 / R as f64;
            s += *x as f64 * a.sin();
            c += *x as f64 * a.cos();
        }
        (2.0 * (s * s + c * c).sqrt() / l.len() as f64) as f32
    }

    fn db_of(x: f32) -> f32 {
        20.0 * x.max(1e-9).log10()
    }

    fn seconds(b: &[f32], from: f32, to: f32) -> &[f32] {
        &b[(from * R) as usize * 2..(to * R) as usize * 2]
    }

    #[test]
    fn the_transform_finds_a_tone_and_comes_back() {
        let n = 1024;
        let mut re: Vec<f32> = (0..n).map(|i| (2.0 * PI * 8.0 * i as f32 / n as f32).sin()).collect();
        let orig = re.clone();
        let mut im = vec![0.0f32; n];
        fft(&mut re, &mut im, false);
        let mags: Vec<f32> = (0..n / 2).map(|k| (re[k] * re[k] + im[k] * im[k]).sqrt()).collect();
        let peak = mags.iter().enumerate().max_by(|a, b| a.1.partial_cmp(b.1).unwrap()).unwrap().0;
        assert_eq!(peak, 8);
        assert!((mags[8] - n as f32 / 2.0).abs() < 1.0);
        fft(&mut re, &mut im, true);
        assert!(re.iter().zip(&orig).all(|(a, b)| (a - b).abs() < 1e-4));
        // Working in windows and putting them back changes nothing.
        let x = sine(440.0, 0.5, 0.5);
        let y = stft(&left(&x), 2048, &mut |_, _, _| {});
        assert!(left(&x).iter().zip(&y).skip(3000).take(10000).all(|(a, b)| (a - b).abs() < 1e-3));
    }

    #[test]
    fn the_drawn_equaliser_lowers_and_raises_where_the_points_say() {
        let curve = [("freq1", 50.0), ("gain1", 0.0), ("freq2", 150.0), ("gain2", 0.0), ("freq3", 400.0), ("gain3", 0.0), ("freq4", 1000.0), ("gain4", 0.0), ("freq5", 3000.0), ("gain5", -30.0), ("freq6", 6000.0), ("gain6", -30.0), ("freq7", 12000.0), ("gain7", -30.0), ("freq8", 18000.0), ("gain8", 12.0), ("smooth", 1.0)];
        let (mut low, mut high, mut top) = (sine(200.0, 0.6, 0.3), sine(5000.0, 0.6, 0.3), sine(18000.0, 0.6, 0.1));
        run("drawn_eq", &curve, &mut low);
        run("drawn_eq", &curve, &mut high);
        run("drawn_eq", &curve, &mut top);
        assert!((db_of(tone(&low, 200.0)) - db_of(0.3)).abs() < 1.0, "{}", db_of(tone(&low, 200.0)));
        assert!(db_of(0.3) - db_of(tone(&high, 5000.0)) > 25.0);
        assert!(db_of(tone(&top, 18000.0)) - db_of(0.1) > 9.0, "{}", db_of(tone(&top, 18000.0)) - db_of(0.1));
        // In steps instead of joined: the part between two points keeps the lower point's change.
        let mut mid = sine(2000.0, 0.6, 0.3);
        let mut stepped: Vec<(&str, f64)> = curve.to_vec();
        stepped.last_mut().unwrap().1 = 0.0;
        run("drawn_eq", &stepped, &mut mid);
        assert!((db_of(tone(&mid, 2000.0)) - db_of(0.3)).abs() < 1.5, "steps hold the point before: {}", db_of(tone(&mid, 2000.0)));
    }

    #[test]
    fn steady_noise_is_learned_from_the_quiet_parts_and_taken_out_while_a_voice_stays() {
        // One second of hiss alone, then a tone with the same hiss under it.
        let mut x = noise(3.0, 0.05, 11);
        let t = sine(1000.0, 2.0, 0.3);
        add(&mut x[(R * 1.0) as usize * 2..], &t);
        let before_noise = rms(seconds(&x, 0.2, 0.9));
        let mut y = x.clone();
        run("denoise", &[("amount", 80.0)], &mut y);
        let after_noise = rms(seconds(&y, 0.2, 0.9));
        assert!(db_of(before_noise) - db_of(after_noise) > 8.0, "noise went {:.1} dB down", db_of(before_noise) - db_of(after_noise));
        let (a, b) = (tone(seconds(&x, 1.5, 2.5), 1000.0), tone(seconds(&y, 1.5, 2.5), 1000.0));
        assert!((db_of(a) - db_of(b)).abs() < 1.5, "the tone kept: {:.2} dB change", db_of(a) - db_of(b));
        // Nothing asked for: nothing changes.
        let mut z = x.clone();
        run("denoise", &[("amount", 0.0)], &mut z);
        assert_eq!(z, x);
    }

    #[test]
    fn noise_that_is_only_heard_at_the_end_is_learned_too() {
        // The sound ends with a stretch of hiss alone: the learning must not mistake the edge of the sound for quiet.
        let mut x = noise(3.0, 0.05, 77);
        add(&mut x[..(R * 2.0) as usize * 2], &sine(800.0, 2.0, 0.3));
        let mut y = x.clone();
        run("denoise", &[("amount", 80.0)], &mut y);
        assert!(db_of(rms(seconds(&x, 2.3, 2.9))) - db_of(rms(seconds(&y, 2.3, 2.9))) > 10.0);
        assert!((db_of(tone(seconds(&x, 0.5, 1.8), 800.0)) - db_of(tone(seconds(&y, 0.5, 1.8), 800.0))).abs() < 1.5);
    }

    #[test]
    fn a_room_s_trailing_echo_is_taken_down_and_the_direct_sound_is_not() {
        // A burst of noise, then a tail that fades by 60 dB over 0.6 s, as a room would leave.
        let mut x = vec![0.0f32; (R * 2.0) as usize * 2];
        let mut n = Noise(5);
        for i in 0..(R * 1.8) as usize {
            let t = i as f32 / R;
            let a = if t < 0.3 { 0.3 } else { 0.3 * (-6.91 * (t - 0.3) / 0.6).exp() };
            let v = n.next() * a;
            x[i * 2] = v;
            x[i * 2 + 1] = v;
        }
        let (burst_before, tail_before) = (rms(seconds(&x, 0.1, 0.28)), rms(seconds(&x, 0.55, 0.8)));
        let mut y = x.clone();
        run("dereverb", &[("amount", 90.0), ("decay", 0.6)], &mut y);
        let (burst_after, tail_after) = (rms(seconds(&y, 0.1, 0.28)), rms(seconds(&y, 0.55, 0.8)));
        assert!(db_of(tail_before) - db_of(tail_after) > 4.0, "tail down {:.1} dB", db_of(tail_before) - db_of(tail_after));
        assert!((db_of(burst_before) - db_of(burst_after)).abs() < 2.0, "direct sound down {:.1} dB", db_of(burst_before) - db_of(burst_after));
    }

    #[test]
    fn rooms_made_by_convolution_ring_for_the_time_of_the_room() {
        let click = || { let mut b = vec![0.0f32; (R * 6.0) as usize * 2]; b[0] = 1.0; b[1] = 1.0; b };
        let level = |room: f64| { let mut b = click(); run("space_reverb", &[("room", room), ("mix", 100.0), ("room_size", 50.0), ("damping_lf", 20.0), ("damping_hf", 40.0), ("predelay", 0.0), ("width", 100.0), ("gain", 0.0)], &mut b); (rms(seconds(&b, 0.3, 0.6)), rms(seconds(&b, 2.0, 3.0))) };
        let (small_early, small_late) = level(0.0);
        let (cath_early, cath_late) = level(3.0);
        assert!(small_early > 1e-5 && cath_early > 1e-5);
        assert!(db_of(cath_late) - db_of(small_late) > 25.0, "a cathedral still rings at 2 s, a small room does not ({:.1} dB)", db_of(cath_late) - db_of(small_late));
        assert!(small_late < small_early * 0.05);
        // Left and right differ, so it spreads; with no width they are the same.
        let mut b = click();
        run("space_reverb", &[("room", 1.0), ("mix", 100.0), ("room_size", 50.0), ("predelay", 0.0), ("width", 100.0), ("gain", 0.0)], &mut b);
        assert!(left(seconds(&b, 0.2, 0.6)).iter().zip(right(seconds(&b, 0.2, 0.6))).any(|(a, c)| (a - c).abs() > 1e-6));
        let mut b = click();
        run("space_reverb", &[("room", 1.0), ("mix", 100.0), ("room_size", 50.0), ("predelay", 0.0), ("width", 0.0), ("gain", 0.0)], &mut b);
        assert!(left(seconds(&b, 0.2, 0.6)).iter().zip(right(seconds(&b, 0.2, 0.6))).all(|(a, c)| (a - c).abs() < 1e-6));
        // No mix: the sound as it was.
        let x = sine(440.0, 0.3, 0.4);
        let mut y = x.clone();
        run("space_reverb", &[("room", 1.0), ("mix", 0.0), ("room_size", 50.0)], &mut y);
        assert!(x.iter().zip(&y).all(|(a, c)| (a - c).abs() < 1e-5));
        // The delay before it starts.
        let mut b = click();
        run("space_reverb", &[("room", 0.0), ("mix", 100.0), ("room_size", 50.0), ("predelay", 100.0), ("width", 100.0), ("gain", 0.0)], &mut b);
        assert!(rms(seconds(&b, 0.01, 0.09)) < 1e-6 && rms(seconds(&b, 0.1, 0.2)) > 1e-5);
    }

    #[test]
    fn the_wide_room_has_separate_dry_and_reverb_levels_and_fades_away() {
        let mut b = vec![0.0f32; (R * 6.0) as usize * 2];
        b[0] = 1.0;
        b[1] = 1.0;
        let params = [("center_input", 0.0), ("room_size", 50.0), ("decay", 1.5), ("predelay", 0.0), ("damping", 40.0), ("early", 50.0), ("low_cut", 100.0), ("high_cut", 9000.0), ("width", 100.0), ("dry", -60.0), ("wet", 0.0)];
        let mut x = b.clone();
        run("wide_reverb", &params, &mut x);
        let (a, c) = (rms(seconds(&x, 0.1, 0.5)), rms(seconds(&x, 3.5, 4.5)));
        assert!(a > 1e-5 && db_of(a) - db_of(c) > 20.0, "rings then fades: {:.1} dB", db_of(a) - db_of(c));
        // The original at full level and the room switched off.
        let mut y = sine(440.0, 0.3, 0.4);
        let orig = y.clone();
        let mut quiet = params.to_vec();
        quiet.iter_mut().for_each(|(k, v)| { if *k == "dry" { *v = 0.0 } else if *k == "wet" { *v = -60.0 } });
        run("wide_reverb", &quiet, &mut y);
        assert!(orig.iter().zip(&y).all(|(a, b)| (a - b).abs() < 0.02));
        // Longer decay rings longer.
        let mut long = params.to_vec();
        long.iter_mut().for_each(|(k, v)| if *k == "decay" { *v = 5.0 });
        let mut z = b.clone();
        run("wide_reverb", &long, &mut z);
        assert!(rms(seconds(&z, 3.5, 4.5)) > c * 5.0);
    }

    #[test]
    fn sound_placed_to_the_right_is_louder_earlier_and_brighter_in_the_right_ear() {
        let mut click = vec![0.0f32; 4800 * 2];
        click[1000 * 2] = 1.0;
        click[1000 * 2 + 1] = 1.0;
        let mut c = click.clone();
        run("binauralizer", &[("angle", 90.0), ("head_size", 100.0), ("mix", 100.0)], &mut c);
        let peak_at = |ch: Vec<f32>| ch.iter().enumerate().max_by(|a, b| a.1.abs().partial_cmp(&b.1.abs()).unwrap()).unwrap().0;
        let lag = peak_at(left(&c)) as i32 - peak_at(right(&c)) as i32;
        assert!((26..=36).contains(&lag), "the left ear hears it {lag} samples later (about 0.66 ms)");
        let mut n = noise(1.0, 0.3, 3);
        run("binauralizer", &[("angle", 90.0), ("head_size", 100.0), ("mix", 100.0)], &mut n);
        assert!(db_of(rms(&right(&n))) - db_of(rms(&left(&n))) > 4.0);
        // Left mirrors it.
        let mut m = noise(1.0, 0.3, 3);
        run("binauralizer", &[("angle", -90.0), ("head_size", 100.0), ("mix", 100.0)], &mut m);
        assert!(db_of(rms(&left(&m))) - db_of(rms(&right(&m))) > 4.0);
        // Straight ahead the two ears agree; a bigger head means a longer wait; no amount means no change.
        let mut f = noise(0.5, 0.3, 3);
        run("binauralizer", &[("angle", 0.0), ("head_size", 100.0), ("mix", 100.0)], &mut f);
        assert!(left(&f).iter().zip(right(&f)).all(|(a, b)| (a - b).abs() < 1e-4));
        let mut big = click.clone();
        run("binauralizer", &[("angle", 90.0), ("head_size", 150.0), ("mix", 100.0)], &mut big);
        assert!(peak_at(left(&big)) as i32 - peak_at(right(&big)) as i32 > lag + 8);
        let orig = noise(0.3, 0.3, 9);
        let mut same = orig.clone();
        run("binauralizer", &[("angle", 90.0), ("head_size", 100.0), ("mix", 0.0)], &mut same);
        assert_eq!(orig, same);
    }

    #[test]
    fn space_placement_follows_direction_height_and_turning_the_direction() {
        let loud = |hz: f32, pan: f64, tilt: f64, roll: f64| { let mut b = sine(hz, 0.5, 0.3); run("space_panner", &[("pan", pan), ("tilt", tilt), ("roll", roll)], &mut b); b };
        let r = loud(500.0, 90.0, 0.0, 0.0);
        assert!(db_of(rms(&right(&r))) - db_of(rms(&left(&r))) > 4.0);
        // Behind the head the highs are duller than in front.
        let (front, behind) = (tone(&loud(8000.0, 0.0, 0.0, 0.0), 8000.0), tone(&loud(8000.0, 180.0, 0.0, 0.0), 8000.0));
        assert!(db_of(front) - db_of(behind) > 3.0, "{:.1} dB", db_of(front) - db_of(behind));
        // Turning a hard-right direction a quarter turn leaves it above, which is centred.
        let up = loud(500.0, 90.0, 0.0, 90.0);
        assert!((db_of(rms(&right(&up))) - db_of(rms(&left(&up)))).abs() < 0.5);
        // Height lifts the highs.
        let (flat, high) = (tone(&loud(7500.0, 0.0, 0.0, 0.0), 7500.0), tone(&loud(7500.0, 0.0, 60.0, 0.0), 7500.0));
        assert!(db_of(high) - db_of(flat) > 2.0);
    }

    #[test]
    fn the_voice_polish_cuts_rumble_and_lifts_the_words_and_each_kind_differs() {
        let level = |mode: f64, hz: f32| { let mut b = sine(hz, 0.8, 0.02); run("voice_polish", &[("mode", mode)], &mut b); db_of(tone(seconds(&b, 0.4, 0.8), hz)) - db_of(0.02) };
        assert!(level(0.0, 40.0) < level(0.0, 3000.0) - 8.0, "rumble is lower than words: {:.1} vs {:.1}", level(0.0, 40.0), level(0.0, 3000.0));
        assert!(level(0.0, 3000.0) > 3.0, "words lifted: {:.1}", level(0.0, 3000.0));
        // A higher voice moves its presence up, and the words-over-music kind shuts out the very high sounds.
        assert!(level(1.0, 4500.0) > level(0.0, 4500.0) - 0.1);
        assert!(level(2.0, 12000.0) < level(2.0, 2500.0) - 12.0);
        // Every kind changes the sound.
        let x = noise(0.3, 0.2, 21);
        for m in 0..4 {
            let mut y = x.clone();
            run("voice_polish", &[("mode", m as f64)], &mut y);
            assert_ne!(x, y);
        }
    }

    #[test]
    fn clearer_speech_quietens_the_noise_and_a_zero_amount_is_untouched() {
        let mut x = noise(3.0, 0.04, 31);
        add(&mut x[(R * 1.0) as usize * 2..], &sine(1200.0, 2.0, 0.25));
        let mut y = x.clone();
        run("speech_enhance", &[("mix", 100.0), ("tone", 0.0)], &mut y);
        assert!(db_of(rms(seconds(&x, 0.2, 0.9))) - db_of(rms(seconds(&y, 0.2, 0.9))) > 5.0);
        assert!(tone(seconds(&y, 1.5, 2.5), 1200.0) > 0.12, "the voice stays (a little evened out): {}", tone(seconds(&y, 1.5, 2.5), 1200.0));
        let mut z = x.clone();
        run("speech_enhance", &[("mix", 0.0), ("tone", 0.0)], &mut z);
        assert!(x.iter().zip(&z).all(|(a, b)| (a - b).abs() < 1e-6));
        // Brighter lifts the highs.
        let (mut dark, mut bright) = (sine(7000.0, 0.8, 0.05), sine(7000.0, 0.8, 0.05));
        run("speech_enhance", &[("mix", 100.0), ("tone", -100.0)], &mut dark);
        run("speech_enhance", &[("mix", 100.0), ("tone", 100.0)], &mut bright);
        assert!(db_of(tone(seconds(&bright, 0.4, 0.8), 7000.0)) - db_of(tone(seconds(&dark, 0.4, 0.8), 7000.0)) > 5.0);
    }

    #[test]
    fn the_guitar_chain_is_clean_until_driven_and_each_drive_adds_different_harmonics() {
        let clean = [("compressor", 0.0), ("distortion", 0.0), ("dist_type", 0.0), ("amp", 0.0), ("filter", 0.0), ("filter_freq", 1500.0), ("filter_res", 2.0), ("mix", 100.0), ("output", 0.0)];
        let x = sine(220.0, 0.8, 0.3);
        let mut y = x.clone();
        run("guitar_suite", &clean, &mut y);
        assert!(x.iter().zip(&y).all(|(a, b)| (a - b).abs() < 1e-5), "nothing switched on, nothing changes");
        let driven = |kind: f64, amp: f64| { let mut p = clean.to_vec(); p.iter_mut().for_each(|(k, v)| match *k { "distortion" => *v = 70.0, "dist_type" => *v = kind, "amp" => *v = amp, _ => {} }); let mut b = x.clone(); run("guitar_suite", &p, &mut b); b };
        let over = driven(0.0, 0.0);
        let (h1, h3) = (tone(seconds(&over, 0.3, 0.8), 220.0), tone(seconds(&over, 0.3, 0.8), 660.0));
        assert!(h3 > h1 * 0.08, "overdrive adds odd harmonics: {h3} vs {h1}");
        let fuzz = driven(1.0, 0.0);
        let (f1, f2) = (tone(seconds(&fuzz, 0.3, 0.8), 220.0), tone(seconds(&fuzz, 0.3, 0.8), 440.0));
        assert!(f2 > f1 * 0.05, "fuzz is lopsided, so it adds even harmonics: {f2} vs {f1}");
        assert_ne!(driven(0.0, 1.0), driven(0.0, 2.0), "amps differ");
        // The mix and output levels.
        let mut p = clean.to_vec();
        p.iter_mut().for_each(|(k, v)| if *k == "output" { *v = -6.0206 });
        let mut half = x.clone();
        run("guitar_suite", &p, &mut half);
        assert!((rms(&half) / rms(&x) - 0.5).abs() < 0.01);
        // A cut-the-highs filter.
        let mut f = clean.to_vec();
        f.iter_mut().for_each(|(k, v)| if *k == "filter" { *v = 1.0 } else if *k == "filter_freq" { *v = 500.0 });
        let mut hi = sine(5000.0, 0.5, 0.3);
        run("guitar_suite", &f, &mut hi);
        assert!(rms(seconds(&hi, 0.2, 0.5)) < 0.02);
    }

    #[test]
    fn finishing_a_mix_makes_it_louder_wider_and_brighter_and_holds_a_ceiling() {
        let base = [("eq_low", 0.0), ("eq_mid_freq", 1000.0), ("eq_mid", 0.0), ("eq_high", 0.0), ("reverb", 0.0), ("exciter", 0.0), ("exciter_mode", 0.0), ("widener", 0.0), ("loudness", 0.0), ("output", -1.0)];
        let x = noise(2.0, 0.05, 41);
        let mut same = x.clone();
        run("mastering", &base, &mut same);
        assert!(x.iter().zip(&same).all(|(a, b)| (a - b).abs() < 1e-5), "all off: the same");
        let with = |name: &str, v: f64| { let mut p = base.to_vec(); p.iter_mut().for_each(|(k, x)| if *k == name { *x = v }); p };
        // Louder and even, never past the ceiling.
        let mut loud = x.clone();
        run("mastering", &with("loudness", 100.0), &mut loud);
        assert!(db_of(rms(seconds(&loud, 0.5, 2.0))) - db_of(rms(seconds(&x, 0.5, 2.0))) > 2.0, "{:.1} dB louder", db_of(rms(seconds(&loud, 0.5, 2.0))) - db_of(rms(seconds(&x, 0.5, 2.0))));
        let mut hot = noise(1.0, 0.9, 7);
        let mut p = with("loudness", 100.0);
        p.iter_mut().for_each(|(k, v)| if *k == "eq_low" { *v = 12.0 });
        run("mastering", &p, &mut hot);
        assert!(hot.iter().all(|v| v.abs() <= db(-1.0) + 1e-3), "held under -1 dB");
        // Highs.
        let (mut flat, mut high) = (sine(10000.0, 0.5, 0.1), sine(10000.0, 0.5, 0.1));
        run("mastering", &base, &mut flat);
        run("mastering", &with("eq_high", 12.0), &mut high);
        assert!(db_of(tone(seconds(&high, 0.2, 0.5), 10000.0)) - db_of(tone(seconds(&flat, 0.2, 0.5), 10000.0)) > 8.0);
        // Wider: what is different between the sides grows.
        let mut side: Vec<f32> = sine(500.0, 0.3, 0.2).chunks_exact(2).flat_map(|f| [f[0], -f[1]]).collect();
        let before = rms(&side);
        run("mastering", &with("widener", 100.0), &mut side);
        assert!((rms(&side) / before - 2.0).abs() < 0.1);
        // Sparkle adds highs to a signal that has them.
        let (mut plain, mut sparkly) = (noise(0.5, 0.1, 5), noise(0.5, 0.1, 5));
        run("mastering", &base, &mut plain);
        run("mastering", &with("exciter", 100.0), &mut sparkly);
        assert!(rms(&sparkly) > rms(&plain) * 1.02);
        // A little room puts a tail after a click.
        let mut click = vec![0.0f32; (R * 1.0) as usize * 2];
        click[0] = 0.5;
        click[1] = 0.5;
        run("mastering", &with("reverb", 100.0), &mut click);
        assert!(rms(seconds(&click, 0.2, 0.6)) > 1e-5);
    }

    /// Reads a real recording named by LARA_FX_FILE (run with --ignored).
    #[test]
    #[ignore]
    fn real_recording_denoise() {
        let Ok(path) = std::env::var("LARA_FX_FILE") else { return };
        let pcm = crate::ffmpeg::sound(&path, 48000).unwrap();
        let mut b: Vec<f32> = pcm.iter().map(|v| *v as f32 / 32768.0).collect();
        let before = rms(seconds(&b, 5.0, 6.5));
        run("denoise", &[("amount", 80.0)], &mut b);
        eprintln!("tail before {before} after {}; speech {}", rms(seconds(&b, 5.0, 6.5)), rms(seconds(&b, 0.3, 3.5)));
    }
}
