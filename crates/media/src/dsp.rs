//! Sound effects. Each one works on a whole stereo recording (left, right, left, right, ...)
//! at a given sample rate. Written for Lara from the plain description of what each effect does.

use std::f32::consts::PI;

type P<'a> = &'a dyn Fn(&str) -> f64;

fn db(v: f64) -> f32 {
    10f32.powf(v as f32 / 20.0)
}
fn to_db(x: f32) -> f32 {
    20.0 * x.max(1e-9).log10()
}

// ---- filters -------------------------------------------------------------------------------

#[derive(Clone, Copy)]
pub(crate) enum Kind {
    Low,
    High,
    Band,
    Notch,
    Peak,
    LowShelf,
    HighShelf,
}

#[derive(Clone, Copy)]
struct Coef {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
}

fn coef(kind: Kind, freq: f32, q: f32, gain_db: f32, rate: f32) -> Coef {
    let f = freq.clamp(10.0, rate * 0.49);
    let w = 2.0 * PI * f / rate;
    let (s, c) = w.sin_cos();
    let q = q.max(0.05);
    let alpha = s / (2.0 * q);
    let a = 10f32.powf(gain_db / 40.0);
    let (b0, b1, b2, a0, a1, a2) = match kind {
        Kind::Low => ((1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0, 1.0 + alpha, -2.0 * c, 1.0 - alpha),
        Kind::High => ((1.0 + c) / 2.0, -(1.0 + c), (1.0 + c) / 2.0, 1.0 + alpha, -2.0 * c, 1.0 - alpha),
        Kind::Band => (alpha, 0.0, -alpha, 1.0 + alpha, -2.0 * c, 1.0 - alpha),
        Kind::Notch => (1.0, -2.0 * c, 1.0, 1.0 + alpha, -2.0 * c, 1.0 - alpha),
        Kind::Peak => (1.0 + alpha * a, -2.0 * c, 1.0 - alpha * a, 1.0 + alpha / a, -2.0 * c, 1.0 - alpha / a),
        Kind::LowShelf => {
            let t = 2.0 * a.sqrt() * alpha;
            (a * ((a + 1.0) - (a - 1.0) * c + t), 2.0 * a * ((a - 1.0) - (a + 1.0) * c), a * ((a + 1.0) - (a - 1.0) * c - t), (a + 1.0) + (a - 1.0) * c + t, -2.0 * ((a - 1.0) + (a + 1.0) * c), (a + 1.0) + (a - 1.0) * c - t)
        }
        Kind::HighShelf => {
            let t = 2.0 * a.sqrt() * alpha;
            (a * ((a + 1.0) + (a - 1.0) * c + t), -2.0 * a * ((a - 1.0) + (a + 1.0) * c), a * ((a + 1.0) + (a - 1.0) * c - t), (a + 1.0) - (a - 1.0) * c + t, 2.0 * ((a - 1.0) - (a + 1.0) * c), (a + 1.0) - (a - 1.0) * c - t)
        }
    };
    Coef { b0: b0 / a0, b1: b1 / a0, b2: b2 / a0, a1: a1 / a0, a2: a2 / a0 }
}

/// Run one filter over both channels.
fn biquad(buf: &mut [f32], c: Coef) {
    for ch in 0..2 {
        let (mut z1, mut z2) = (0.0f32, 0.0f32);
        let mut i = ch;
        while i < buf.len() {
            let x = buf[i];
            let y = c.b0 * x + z1;
            z1 = c.b1 * x - c.a1 * y + z2;
            z2 = c.b2 * x - c.a2 * y;
            buf[i] = y;
            i += 2;
        }
    }
}

pub(crate) fn filter(buf: &mut [f32], kind: Kind, freq: f64, q: f64, gain: f64, rate: f32) {
    biquad(buf, coef(kind, freq as f32, q as f32, gain as f32, rate));
}

// ---- helpers for time-based effects --------------------------------------------------------

fn ms(rate: f32, t: f64) -> usize {
    ((t as f32 / 1000.0) * rate).round().max(1.0) as usize
}

fn one_pole(cutoff: f32, rate: f32) -> f32 {
    (-2.0 * PI * cutoff / rate).exp()
}

/// Smooth level of the louder channel, with separate attack and release times.
fn follow(buf: &[f32], attack_ms: f64, release_ms: f64, rate: f32) -> Vec<f32> {
    let (a, r) = ((-1.0 / (attack_ms.max(0.01) as f32 * 0.001 * rate)).exp(), (-1.0 / (release_ms.max(0.1) as f32 * 0.001 * rate)).exp());
    let mut env = 0.0f32;
    buf.chunks_exact(2)
        .map(|f| {
            let x = f[0].abs().max(f[1].abs());
            env = if x > env { a * env + (1.0 - a) * x } else { r * env + (1.0 - r) * x };
            env
        })
        .collect()
}

fn apply_gain(buf: &mut [f32], gains: &[f32]) {
    for (f, g) in buf.chunks_exact_mut(2).zip(gains) {
        f[0] *= g;
        f[1] *= g;
    }
}

pub(crate) fn compress(buf: &mut [f32], thr: f64, ratio: f64, attack: f64, release: f64, makeup: f64, rate: f32) {
    let env = follow(buf, attack, release, rate);
    let ratio = ratio.max(1.0) as f32;
    let m = db(makeup);
    let g: Vec<f32> = env
        .iter()
        .map(|e| {
            let over = to_db(*e) - thr as f32;
            (if over > 0.0 { db(-(over * (1.0 - 1.0 / ratio)) as f64) } else { 1.0 }) * m
        })
        .collect();
    apply_gain(buf, &g);
}

/// A feedback delay line. `taps` are (delay, level) pairs read at each sample.
fn delay_line(buf: &mut [f32], delay: usize, feedback: f32, wet: f32, tone: Option<f32>, rate: f32) {
    let n = buf.len() / 2;
    let k = tone.map(|f| one_pole(f, rate));
    for ch in 0..2 {
        let mut line = vec![0.0f32; delay];
        let (mut pos, mut lp) = (0usize, 0.0f32);
        for i in 0..n {
            let x = buf[i * 2 + ch];
            let mut echo = line[pos];
            if let Some(k) = k {
                lp = echo * (1.0 - k) + lp * k;
                echo = lp;
            }
            line[pos] = x + echo * feedback;
            pos = (pos + 1) % delay;
            buf[i * 2 + ch] = x + line_out(echo, wet);
        }
    }
}

fn line_out(echo: f32, wet: f32) -> f32 {
    echo * wet
}

/// Read a delay buffer at a fractional distance behind the write position.
fn tap(line: &[f32], write: usize, back: f32) -> f32 {
    let n = line.len() as f32;
    let pos = (write as f32 - back).rem_euclid(n);
    let (i, f) = (pos as usize, pos.fract());
    let (a, b) = (line[i % line.len()], line[(i + 1) % line.len()]);
    a + (b - a) * f
}

fn lfo(i: usize, rate: f32, hz: f32, phase: f32) -> f32 {
    (2.0 * PI * (i as f32 * hz / rate + phase)).sin()
}

// ---- reverb --------------------------------------------------------------------------------

struct Comb {
    line: Vec<f32>,
    pos: usize,
    store: f32,
}

struct AllPass {
    line: Vec<f32>,
    pos: usize,
}

pub(crate) fn reverb_for(buf: &mut [f32], size: f64, damping: f64, wet_pct: f64, pre_ms: f64, width: f64, rate: f32) {
    reverb(buf, size, damping, wet_pct, pre_ms, width, rate)
}

fn reverb(buf: &mut [f32], size: f64, damping: f64, wet_pct: f64, pre_ms: f64, width: f64, rate: f32) {
    let scale = rate / 44100.0;
    let feedback = 0.7 + 0.28 * (size as f32 / 100.0);
    let damp = 0.05 + 0.4 * (damping as f32 / 100.0);
    let wet = wet_pct as f32 / 100.0;
    let n = buf.len() / 2;
    let pre = ms(rate, pre_ms.max(0.0)).min(rate as usize);
    let dry = buf.to_vec();
    let mut outs = [vec![0.0f32; n], vec![0.0f32; n]];
    for ch in 0..2 {
        let spread = if ch == 0 { 0 } else { 23 };
        let mut combs: Vec<Comb> = [1116usize, 1188, 1277, 1356, 1422, 1491, 1557, 1617].iter().map(|d| Comb { line: vec![0.0; ((d + spread) as f32 * scale) as usize + 1], pos: 0, store: 0.0 }).collect();
        let mut aps: Vec<AllPass> = [556usize, 441, 341, 225].iter().map(|d| AllPass { line: vec![0.0; ((d + spread) as f32 * scale) as usize + 1], pos: 0 }).collect();
        let mut predelay = vec![0.0f32; pre + 1];
        let mut pp = 0;
        for i in 0..n {
            // Both channels feed the reverb, so a mono source fills the room evenly.
            let input = (dry[i * 2] + dry[i * 2 + 1]) * 0.5 * 0.015;
            let delayed = predelay[pp];
            predelay[pp] = input;
            pp = (pp + 1) % predelay.len();
            let mut sum = 0.0;
            for c in combs.iter_mut() {
                let o = c.line[c.pos];
                c.store = o * (1.0 - damp) + c.store * damp;
                c.line[c.pos] = delayed + c.store * feedback;
                c.pos = (c.pos + 1) % c.line.len();
                sum += o;
            }
            for a in aps.iter_mut() {
                let b = a.line[a.pos];
                let out = -sum + b;
                a.line[a.pos] = sum + b * 0.5;
                a.pos = (a.pos + 1) % a.line.len();
                sum = out;
            }
            outs[ch][i] = sum;
        }
    }
    let w = (width as f32 / 100.0).clamp(0.0, 1.0);
    for i in 0..n {
        let (l, r) = (outs[0][i] * 3.0, outs[1][i] * 3.0);
        let (wl, wr) = (l * (0.5 + 0.5 * w) + r * (0.5 - 0.5 * w), r * (0.5 + 0.5 * w) + l * (0.5 - 0.5 * w));
        buf[i * 2] = dry[i * 2] * (1.0 - wet * 0.5) + wl * wet;
        buf[i * 2 + 1] = dry[i * 2 + 1] * (1.0 - wet * 0.5) + wr * wet;
    }
}

// ---- the effects ---------------------------------------------------------------------------

fn graphic(buf: &mut [f32], bands: usize, p: P, rate: f32) {
    let octaves = (16000.0f32 / 31.25).log2() / (bands as f32 - 1.0);
    let q = 1.0 / (2.0 * (0.34657 * octaves).sinh());
    for i in 0..bands {
        let gain = p(&format!("b{}", i + 1));
        if gain.abs() < 0.05 {
            continue;
        }
        let f = 31.25 * (16000.0f32 / 31.25).powf(i as f32 / (bands as f32 - 1.0));
        filter(buf, Kind::Peak, f as f64, q as f64, gain, rate);
    }
}

fn scientific(buf: &mut [f32], p: P, rate: f32) {
    let sections = ((p("order").round() as usize).clamp(2, 8) / 2).max(1);
    let (freq, kind) = (p("freq"), p("type").round() as i32);
    let bw = p("bandwidth").max(0.05);
    for k in 1..=sections {
        let q = 1.0 / (2.0 * ((2 * k - 1) as f32 * PI / (4.0 * sections as f32)).cos());
        match kind {
            0 => filter(buf, Kind::Low, freq, q as f64, 0.0, rate),
            1 => filter(buf, Kind::High, freq, q as f64, 0.0, rate),
            2 => filter(buf, Kind::Band, freq, 1.0 / bw, 0.0, rate),
            _ => filter(buf, Kind::Notch, freq, 1.0 / bw, 0.0, rate),
        }
    }
}

fn multiband(buf: &mut [f32], p: P, rate: f32) {
    let (f1, f2) = (p("low_cross"), p("high_cross").max(p("low_cross") + 10.0));
    let mut low = buf.to_vec();
    filter(&mut low, Kind::Low, f1, 0.707, 0.0, rate);
    let mut rest: Vec<f32> = buf.iter().zip(&low).map(|(x, l)| x - l).collect();
    let mut mid = rest.clone();
    filter(&mut mid, Kind::Low, f2, 0.707, 0.0, rate);
    let mut high: Vec<f32> = rest.iter().zip(&mid).map(|(r, m)| r - m).collect();
    rest.clear();
    for band in [&mut low, &mut mid, &mut high] {
        compress(band, p("threshold"), p("ratio"), 10.0, 120.0, 0.0, rate);
    }
    let m = db(p("makeup"));
    for i in 0..buf.len() {
        buf[i] = (low[i] + mid[i] + high[i]) * m;
    }
}

fn de_ess(buf: &mut [f32], p: P, rate: f32) {
    let mut band = buf.to_vec();
    filter(&mut band, Kind::Band, p("freq"), 1.5, 0.0, rate);
    let env = follow(&band, 1.0, 40.0, rate);
    let amount = (p("amount") / 100.0) as f32;
    let thr = p("threshold") as f32;
    for (i, e) in env.iter().enumerate() {
        let over = to_db(*e) - thr;
        if over > 0.0 {
            let g = 1.0 - amount * (1.0 - db(-over as f64));
            buf[i * 2] -= band[i * 2] * (1.0 - g);
            buf[i * 2 + 1] -= band[i * 2 + 1] * (1.0 - g);
        }
    }
}

fn modulated_delay(buf: &mut [f32], rate: f32, base_ms: f32, depth_ms: f32, hz: f32, feedback: f32, mix: f32, voices: usize) {
    let n = buf.len() / 2;
    let size = (rate * 0.1) as usize + 8;
    for ch in 0..2 {
        let mut line = vec![0.0f32; size];
        let mut w = 0;
        for i in 0..n {
            let x = buf[i * 2 + ch];
            let mut wet = 0.0;
            for v in 0..voices {
                let phase = v as f32 / voices as f32 + if ch == 1 { 0.25 } else { 0.0 };
                let d = (base_ms + depth_ms * (0.5 + 0.5 * lfo(i, rate, hz, phase))) * 0.001 * rate;
                wet += tap(&line, w, d.max(1.0));
            }
            wet /= voices as f32;
            line[w] = x + wet * feedback;
            w = (w + 1) % size;
            buf[i * 2 + ch] = x * (1.0 - mix * 0.5) + wet * mix;
        }
    }
}

fn phaser(buf: &mut [f32], p: P, rate: f32) {
    let (stages, hz, depth, fb, mix) = (p("stages").round().clamp(2.0, 12.0) as usize, p("rate") as f32, p("depth") as f32 / 100.0, p("feedback") as f32 / 100.0, p("mix") as f32 / 100.0);
    let n = buf.len() / 2;
    for ch in 0..2 {
        let mut z = vec![0.0f32; stages];
        let mut last = 0.0f32;
        for i in 0..n {
            let x = buf[i * 2 + ch];
            let sweep = 0.5 + 0.5 * lfo(i, rate, hz, if ch == 1 { 0.2 } else { 0.0 });
            let f = 200.0 * (2000.0f32 / 200.0).powf(sweep * depth + (1.0 - depth) * 0.5);
            let t = (PI * f / rate).tan();
            let a = (t - 1.0) / (t + 1.0);
            let mut y = x + last * fb;
            for s in z.iter_mut() {
                let out = a * y + *s;
                *s = y - a * out;
                y = out;
            }
            last = y;
            buf[i * 2 + ch] = x * (1.0 - mix * 0.5) + y * mix * 0.5 + 0.0;
        }
    }
}

fn pitch(buf: &mut [f32], semis: f64, rate: f32) {
    let ratio = 2f32.powf(semis as f32 / 12.0);
    if (ratio - 1.0).abs() < 1e-4 {
        return;
    }
    let win = (rate * 0.06) as usize;
    let size = win * 2 + 8;
    let n = buf.len() / 2;
    for ch in 0..2 {
        let mut line = vec![0.0f32; size];
        let mut w = 0;
        let mut phase = 0.0f32;
        for i in 0..n {
            line[w] = buf[i * 2 + ch];
            // Two read points, half a window apart, each moving through the delay at a different speed to the input.
            let d1 = phase * win as f32;
            let d2 = ((phase + 0.5) % 1.0) * win as f32;
            let g1 = 1.0 - (2.0 * phase - 1.0).abs();
            let g2 = 1.0 - (2.0 * ((phase + 0.5) % 1.0) - 1.0).abs();
            buf[i * 2 + ch] = tap(&line, w, d1 + 1.0) * g1 + tap(&line, w, d2 + 1.0) * g2;
            w = (w + 1) % size;
            phase += (1.0 - ratio) / win as f32;
            phase = phase.rem_euclid(1.0);
        }
    }
}

fn declick(buf: &mut [f32], sensitivity: f64) {
    let thr = 0.6 - 0.55 * (sensitivity as f32 / 100.0);
    let n = buf.len() / 2;
    for ch in 0..2 {
        for i in 2..n.saturating_sub(2) {
            let (a, x, b) = (buf[(i - 1) * 2 + ch], buf[i * 2 + ch], buf[(i + 1) * 2 + ch]);
            let pred = (a + b) / 2.0;
            let next = buf[(i + 2) * 2 + ch];
            if (x - pred).abs() > thr && (x - a).abs() > thr && (x - b).abs() > thr && (next - a).abs() < thr {
                buf[i * 2 + ch] = pred;
            }
        }
    }
}

fn distort(buf: &mut [f32], p: P, rate: f32) {
    let drive = db(p("drive"));
    let (kind, mix) = (p("type").round() as i32, p("mix") as f32 / 100.0);
    let wet: Vec<f32> = buf
        .iter()
        .map(|x| {
            let v = x * drive;
            match kind {
                0 => v.tanh(),
                1 => v.clamp(-1.0, 1.0),
                _ => {
                    // Fold the wave back on itself when it goes past full scale.
                    let mut f = v;
                    while f.abs() > 1.0 {
                        f = if f > 1.0 { 2.0 - f } else { -2.0 - f };
                    }
                    f
                }
            }
        })
        .collect();
    let mut wet = wet;
    filter(&mut wet, Kind::Low, p("tone"), 0.707, 0.0, rate);
    let comp = 1.0 / drive.sqrt().max(1.0);
    for i in 0..buf.len() {
        buf[i] = buf[i] * (1.0 - mix) + wet[i] * comp * mix;
    }
}

fn stereo_mid_side(buf: &mut [f32], mid: f32, side: f32) {
    for f in buf.chunks_exact_mut(2) {
        let (m, s) = ((f[0] + f[1]) * 0.5, (f[0] - f[1]) * 0.5);
        let (m, s) = (m * mid, s * side);
        f[0] = m + s;
        f[1] = m - s;
    }
}

/// Apply one effect to a whole recording. Unknown names do nothing.
pub fn process(kind: &str, p: P, buf: &mut Vec<f32>, rate: f32) {
    let n = buf.len() / 2;
    if n < 4 {
        return;
    }
    match kind {
        "amplify" => {
            let g = db(p("gain"));
            buf.iter_mut().for_each(|x| *x *= g);
        }
        "side_levels" => {
            let (l, r) = (db(p("left")), db(p("right")));
            for f in buf.chunks_exact_mut(2) {
                f[0] *= l;
                f[1] *= r;
            }
        }
        "panner" => {
            let a = ((p("pan") as f32 / 100.0) * 0.5 + 0.5) * PI / 2.0;
            let (l, r) = (a.cos() * 2f32.sqrt(), a.sin() * 2f32.sqrt());
            for f in buf.chunks_exact_mut(2) {
                let m = (f[0] + f[1]) * 0.5;
                f[0] = m * l;
                f[1] = m * r;
            }
        }
        "balance" => {
            let b = p("balance") as f32 / 100.0;
            let (l, r) = ((1.0 - b).min(1.0), (1.0 + b).min(1.0));
            for f in buf.chunks_exact_mut(2) {
                f[0] *= l;
                f[1] *= r;
            }
        }
        "mute" => buf.iter_mut().for_each(|x| *x = 0.0),
        "channel_mixer" => {
            let g = |n: &str| p(n) as f32 / 100.0;
            let (ll, lr, rl, rr) = (g("ll"), g("lr"), g("rl"), g("rr"));
            for f in buf.chunks_exact_mut(2) {
                let (l, r) = (f[0], f[1]);
                f[0] = l * ll + r * lr;
                f[1] = l * rl + r * rr;
            }
        }
        "peak_limiter" => {
            let ceil = db(p("ceiling"));
            let rel = (-1.0 / (p("release").max(1.0) as f32 * 0.001 * rate)).exp();
            let mut gain = 1.0f32;
            for f in buf.chunks_exact_mut(2) {
                let peak = f[0].abs().max(f[1].abs());
                let need = if peak > ceil { ceil / peak } else { 1.0 };
                gain = if need < gain { need } else { 1.0 - (1.0 - gain) * rel };
                f[0] *= gain;
                f[1] *= gain;
            }
        }
        "compressor" => compress(buf, p("threshold"), p("ratio"), p("attack"), p("release"), p("makeup"), rate),
        "tube_compressor" => {
            compress(buf, p("threshold"), p("ratio"), 10.0, 150.0, 0.0, rate);
            let drive = 1.0 + p("drive") as f32 / 25.0;
            buf.iter_mut().for_each(|x| *x = (*x * drive).tanh() / drive.tanh().max(0.5) * 0.9);
        }
        "dynamics" => {
            // Quiet parts are pushed down (a gate), loud parts are held back (a compressor).
            let env = follow(buf, 2.0, 80.0, rate);
            let (gt, gr) = (p("gate_threshold") as f32, p("gate_ratio").max(1.0) as f32);
            let g: Vec<f32> = env.iter().map(|e| { let d = to_db(*e) - gt; if d < 0.0 { db((d * (gr - 1.0)) as f64) } else { 1.0 } }).collect();
            apply_gain(buf, &g);
            compress(buf, p("comp_threshold"), p("comp_ratio"), 10.0, 120.0, p("makeup"), rate);
        }
        "de_esser" => de_ess(buf, p, rate),
        "three_band_compressor" => multiband(buf, p, rate),
        "delay" => delay_line(buf, ms(rate, p("time")), p("feedback") as f32 / 100.0, p("mix") as f32 / 100.0, None, rate),
        "tape_echo" => delay_line(buf, ms(rate, p("time")), p("feedback") as f32 / 100.0, p("mix") as f32 / 100.0, Some(p("tone") as f32), rate),
        "multi_echo" => {
            let (spacing, taps, decay, mix) = (ms(rate, p("spacing")), p("taps").round().clamp(1.0, 8.0) as usize, p("decay") as f32 / 100.0, p("mix") as f32 / 100.0);
            let dry = buf.clone();
            for i in 0..n {
                for ch in 0..2 {
                    let mut wet = 0.0;
                    for t in 1..=taps {
                        if let Some(j) = i.checked_sub(spacing * t) {
                            wet += dry[j * 2 + ch] * decay.powi(t as i32 - 1);
                        }
                    }
                    buf[i * 2 + ch] = dry[i * 2 + ch] + wet * mix;
                }
            }
        }
        "lowpass" => filter(buf, Kind::Low, p("freq"), p("q"), 0.0, rate),
        "highpass" => filter(buf, Kind::High, p("freq"), p("q"), 0.0, rate),
        "bandpass" => filter(buf, Kind::Band, p("freq"), p("q"), 0.0, rate),
        "notch" => filter(buf, Kind::Notch, p("freq"), p("q"), 0.0, rate),
        "bass" => filter(buf, Kind::LowShelf, p("freq"), 0.707, p("boost"), rate),
        "treble" => filter(buf, Kind::HighShelf, p("freq"), 0.707, p("boost"), rate),
        "parametric_eq" => {
            for b in 1..=3 {
                if p(&format!("gain{b}")).abs() > 0.05 {
                    filter(buf, Kind::Peak, p(&format!("freq{b}")), p(&format!("q{b}")), p(&format!("gain{b}")), rate);
                }
            }
        }
        "tone_band" => filter(buf, Kind::Peak, p("freq"), p("q"), p("gain"), rate),
        "graphic_eq_10" => graphic(buf, 10, p, rate),
        "graphic_eq_20" => graphic(buf, 20, p, rate),
        "graphic_eq_30" => graphic(buf, 30, p, rate),
        "steep_filter" => scientific(buf, p, rate),
        "chorus" => modulated_delay(buf, rate, 18.0, p("depth") as f32, p("rate") as f32, 0.0, p("mix") as f32 / 100.0, p("voices").round().clamp(1.0, 4.0) as usize),
        "flanger" => modulated_delay(buf, rate, 1.0, p("depth") as f32, p("rate") as f32, p("feedback") as f32 / 100.0, p("mix") as f32 / 100.0, 1),
        "phaser" => phaser(buf, p, rate),
        "hum_remover" => {
            for k in 1..=(p("harmonics").round().clamp(1.0, 8.0) as i32) {
                filter(buf, Kind::Notch, p("freq") * k as f64, 30.0, 0.0, rate);
            }
        }
        "declicker" => declick(buf, p("sensitivity")),
        "room_reverb" => reverb(buf, p("size"), p("damping"), p("mix"), p("pre_delay"), p("width"), rate),
        "distortion" => distort(buf, p, rate),
        "copy_right_to_left" => buf.chunks_exact_mut(2).for_each(|f| f[0] = f[1]),
        "copy_left_to_right" => buf.chunks_exact_mut(2).for_each(|f| f[1] = f[0]),
        "swap_channels" => buf.chunks_exact_mut(2).for_each(|f| f.swap(0, 1)),
        "phase_invert" => {
            for f in buf.chunks_exact_mut(2) {
                if p("left") > 0.5 {
                    f[0] = -f[0];
                }
                if p("right") > 0.5 {
                    f[1] = -f[1];
                }
            }
        }
        "stereo_width" => stereo_mid_side(buf, 1.0, p("width") as f32 / 100.0),
        "stereo_expander" => stereo_mid_side(buf, db(p("center")), 1.0 + p("amount") as f32 / 50.0),
        "pitch_shift" => pitch(buf, p("semitones") + p("cents") / 100.0, rate),
        other => {
            crate::dsp2::process(other, p, buf, rate);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const R: f32 = 48000.0;

    fn sine(hz: f32, secs: f32, amp: f32) -> Vec<f32> {
        (0..(R * secs) as usize).flat_map(|i| { let v = (2.0 * PI * hz * i as f32 / R).sin() * amp; [v, v] }).collect()
    }
    fn rms(b: &[f32]) -> f32 {
        (b.iter().map(|x| x * x).sum::<f32>() / b.len() as f32).sqrt()
    }
    fn run(kind: &str, params: &[(&str, f64)], b: &mut Vec<f32>) {
        let p = |n: &str| params.iter().find(|(k, _)| *k == n).map_or(0.0, |(_, v)| *v);
        process(kind, &p, b, R);
    }
    fn tail(b: &[f32]) -> &[f32] {
        &b[b.len() / 2..]
    }

    #[test]
    fn amplify_doubles_at_six_db() {
        let mut b = sine(440.0, 0.2, 0.2);
        run("amplify", &[("gain", 6.0206)], &mut b);
        assert!((rms(&b) / (0.2 / 2f32.sqrt()) - 2.0).abs() < 0.02);
    }

    #[test]
    fn filters_pass_and_stop_the_right_frequencies() {
        let (mut low, mut high) = (sine(100.0, 0.5, 0.5), sine(10000.0, 0.5, 0.5));
        run("lowpass", &[("freq", 1000.0), ("q", 0.707)], &mut low);
        run("lowpass", &[("freq", 1000.0), ("q", 0.707)], &mut high);
        assert!(rms(tail(&low)) > 0.3 && rms(tail(&high)) < 0.01);
        let (mut low, mut high) = (sine(100.0, 0.5, 0.5), sine(10000.0, 0.5, 0.5));
        run("highpass", &[("freq", 1000.0), ("q", 0.707)], &mut low);
        run("highpass", &[("freq", 1000.0), ("q", 0.707)], &mut high);
        assert!(rms(tail(&high)) > 0.3 && rms(tail(&low)) < 0.01);
        let mut b = sine(1000.0, 0.5, 0.5);
        run("notch", &[("freq", 1000.0), ("q", 10.0)], &mut b);
        assert!(rms(tail(&b)) < 0.02);
    }

    #[test]
    fn shelves_and_graphic_eq_change_level() {
        let mut b = sine(60.0, 0.5, 0.2);
        run("bass", &[("freq", 150.0), ("boost", 12.0)], &mut b);
        assert!(rms(tail(&b)) > 0.2 / 2f32.sqrt() * 3.0);
        let mut b = sine(1000.0, 0.5, 0.2);
        run("graphic_eq_10", &[("b6", 12.0)], &mut b);
        assert!(rms(tail(&b)) > 0.2 / 2f32.sqrt() * 3.0);
    }

    #[test]
    fn delay_puts_an_echo_at_the_right_time() {
        let mut b = vec![0.0f32; 48000 * 2];
        b[0] = 1.0;
        b[1] = 1.0;
        run("delay", &[("time", 100.0), ("feedback", 0.0), ("mix", 50.0)], &mut b);
        assert!((b[4800 * 2] - 0.5).abs() < 1e-4 && b[4799 * 2].abs() < 1e-6);
    }

    #[test]
    fn compressor_and_limiter_hold_back_loud_sound() {
        let mut b = sine(440.0, 1.0, 0.8);
        run("compressor", &[("threshold", -20.0), ("ratio", 8.0), ("attack", 1.0), ("release", 50.0), ("makeup", 0.0)], &mut b);
        assert!(rms(tail(&b)) < 0.8 / 2f32.sqrt() * 0.5);
        let mut b = sine(440.0, 0.5, 1.5);
        run("peak_limiter", &[("ceiling", -6.0), ("release", 50.0)], &mut b);
        assert!(b.iter().all(|x| x.abs() <= 0.502));
    }

    #[test]
    fn channel_tools() {
        let mut b = vec![0.5, -0.25, 0.5, -0.25, 0.5, -0.25, 0.5, -0.25];
        run("swap_channels", &[], &mut b);
        assert_eq!((b[0], b[1]), (-0.25, 0.5));
        run("copy_right_to_left", &[], &mut b);
        assert_eq!((b[0], b[1]), (0.5, 0.5));
        run("phase_invert", &[("left", 1.0), ("right", 0.0)], &mut b);
        assert_eq!((b[0], b[1]), (-0.5, 0.5));
        let mut b = sine(440.0, 0.1, 0.5);
        run("panner", &[("pan", 100.0)], &mut b);
        assert!(b.chunks_exact(2).all(|f| f[0].abs() < 1e-4) && rms(&b) > 0.1);
        let mut b = sine(440.0, 0.1, 0.5);
        run("stereo_width", &[("width", 0.0)], &mut b);
        assert!(b.chunks_exact(2).all(|f| f[0] == f[1]));
    }

    #[test]
    fn reverb_rings_on_after_the_sound_stops() {
        let mut b = vec![0.0f32; 48000 * 2];
        b[0] = 1.0;
        b[1] = 1.0;
        run("room_reverb", &[("size", 70.0), ("damping", 30.0), ("mix", 40.0), ("pre_delay", 0.0), ("width", 100.0)], &mut b);
        assert!(rms(&b[20000..30000]) > 1e-4);
    }

    #[test]
    fn pitch_shifter_doubles_the_frequency() {
        let crossings = |b: &[f32]| b.chunks_exact(2).map(|f| f[0]).collect::<Vec<_>>().windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
        let mut b = sine(440.0, 1.0, 0.5);
        run("pitch_shift", &[("semitones", 12.0), ("cents", 0.0)], &mut b);
        let c = crossings(&b[b.len() / 4..]) as f32 / 0.75;
        assert!((c - 880.0).abs() < 60.0, "{c}");
    }

    #[test]
    fn dehummer_removes_the_mains_hum() {
        let mut b = sine(50.0, 1.0, 0.3);
        run("hum_remover", &[("freq", 50.0), ("harmonics", 3.0)], &mut b);
        assert!(rms(tail(&b)) < 0.02);
    }

    #[test]
    fn every_sound_effect_runs_and_keeps_the_length() {
        let kinds = [
            "amplify", "side_levels", "panner", "balance", "mute", "channel_mixer", "peak_limiter", "compressor", "tube_compressor", "dynamics", "de_esser",
            "three_band_compressor", "delay", "tape_echo", "multi_echo", "lowpass", "highpass", "bandpass", "notch", "bass", "treble", "parametric_eq",
            "tone_band", "graphic_eq_10", "graphic_eq_20", "graphic_eq_30", "steep_filter", "chorus", "flanger", "phaser", "hum_remover", "declicker",
            "room_reverb", "distortion", "copy_right_to_left", "copy_left_to_right", "swap_channels", "phase_invert", "stereo_width", "stereo_expander", "pitch_shift",
        ];
        let params = [("gain", 3.0), ("time", 120.0), ("freq", 1000.0), ("q", 1.0), ("ratio", 4.0), ("threshold", -20.0), ("ceiling", -3.0), ("release", 50.0), ("attack", 5.0), ("feedback", 30.0), ("mix", 30.0),
            ("depth", 5.0), ("rate", 1.0), ("size", 50.0), ("damping", 50.0), ("pre_delay", 5.0), ("width", 100.0), ("drive", 12.0), ("tone", 5000.0), ("order", 4.0), ("harmonics", 3.0), ("taps", 4.0),
            ("spacing", 100.0), ("decay", 60.0), ("voices", 2.0), ("stages", 6.0), ("sensitivity", 50.0), ("semitones", 3.0), ("left", 1.0), ("right", 1.0), ("ll", 100.0), ("rr", 100.0),
            ("low_cross", 200.0), ("high_cross", 3000.0), ("makeup", 2.0), ("gate_threshold", -50.0), ("gate_ratio", 3.0), ("comp_threshold", -15.0), ("comp_ratio", 3.0), ("amount", 50.0), ("center", 0.0)];
        for k in kinds {
            let mut b = sine(300.0, 0.3, 0.4);
            let len = b.len();
            run(k, &params, &mut b);
            assert_eq!(b.len(), len, "{k}");
            assert!(b.iter().all(|x| x.is_finite()), "{k} made a bad number");
        }
    }
}
