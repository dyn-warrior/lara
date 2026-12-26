//! Rearranging music to fit a new length. Given where the beats are, the music is cut into stretches that start on a bar line and are played
//! one after another: the beginning and the ending stay, and the middle is made longer by playing stretches again or shorter by leaving some out.
//! Written for Lara; it does not understand the music beyond its beats.

/// How long the crossfade at each join is, in seconds.
pub const JOIN: f64 = 0.05;

/// A small steady random number source, so the same settings give the same result.
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 33) as f64) / (1u64 << 31) as f64
    }
}

/// The stretches of the file (from, to, in seconds) to play, one after another, to fill about `target` seconds.
/// `beats` are the beat times in the file; `from`..`to` is the part of the file the clip plays.
/// `segments` (0 to 100) sets how finely the music is cut up (more segments, shorter stretches) and `variations` (0 to 100) how much the order is shuffled.
pub fn plan(beats: &[f64], from: f64, to: f64, target: f64, segments: f64, variations: f64) -> Result<Vec<(f64, f64)>, String> {
    let beats: Vec<f64> = beats.iter().copied().filter(|b| *b >= from && *b <= to).collect();
    if beats.len() < 9 {
        return Err("Lara could not find a steady beat in this music, so it cannot rearrange it.".into());
    }
    if target < 1.0 {
        return Err("The new length is too short.".into());
    }
    // Bar lines: every fourth beat, the first one a bar line.
    let mut bars: Vec<f64> = beats.iter().step_by(4).copied().collect();
    bars.push(to);
    let bars_per = (8.0 - segments.clamp(0.0, 100.0) / 100.0 * 7.0).round().clamp(1.0, 8.0) as usize;
    // Stretches of `bars_per` bars. The first one begins where the clip does and the last runs to its end.
    let mut seg: Vec<(f64, f64)> = vec![];
    let mut i = 0;
    while i + 1 < bars.len() {
        let j = (i + bars_per).min(bars.len() - 1);
        seg.push((bars[i], bars[j]));
        i = j;
    }
    if seg.len() < 3 {
        return Err("This music is too short to rearrange; it needs a few bars at least.".into());
    }
    seg[0].0 = from;
    let (intro, outro) = (seg[0], *seg.last().unwrap());
    let len = |s: (f64, f64)| s.1 - s.0;
    let mut out = vec![intro];
    let mut total = len(intro);
    let tail = len(outro);
    let mid: Vec<(f64, f64)> = seg[1..seg.len() - 1].to_vec();
    let mut dice = Dice(0x9E3779B97F4A7C15 ^ (variations as u64) << 8 ^ (segments as u64));
    if total + tail >= target {
        // Shorter than the beginning and the ending together: keep the ending and as much of the beginning as fits, on a bar line.
        out.clear();
        let want = (target - tail).max(0.0);
        let mut got = 0.0;
        let mut end = intro.0;
        for w in bars.windows(2) {
            if w[0] < intro.0 {
                continue;
            }
            if w[1] > intro.1 || got + (w[1] - end) > want + 0.5 * (w[1] - w[0]) {
                break;
            }
            got += w[1] - end;
            end = w[1];
        }
        if end > intro.0 {
            out.push((intro.0, end));
        }
        out.push(outro);
        return Ok(out);
    }
    let want_mid = target - total - tail;
    let mut at = 0usize;
    let mut filled = 0.0;
    let mut guard = 0;
    while filled < want_mid - 0.25 * len(mid[0]).max(1.0) && guard < 400 {
        guard += 1;
        let s = mid[at % mid.len()];
        let left = want_mid - filled;
        // Does the whole stretch overshoot by more than half of it? Then use only whole bars of it.
        if len(s) > left + 0.5 * len(s) {
            let mut end = s.0;
            for b in bars.iter().copied().filter(|b| *b > s.0 && *b <= s.1) {
                if (b - s.0) <= left + 0.5 * (b - end).max(0.1) {
                    end = b;
                }
            }
            if end > s.0 {
                out.push((s.0, end));
                filled += end - s.0;
            }
            break;
        }
        out.push(s);
        filled += len(s);
        // Next: usually the one after, sometimes a shuffle.
        at = if dice.next() < variations / 100.0 { (dice.next() * mid.len() as f64) as usize } else { at + 1 };
    }
    total += filled;
    let _ = total;
    out.push(outro);
    Ok(out)
}

/// How long a plan plays, in seconds.
pub fn length(pieces: &[(f64, f64)]) -> f64 {
    pieces.iter().map(|p| p.1 - p.0).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A beat every half second for 60 seconds.
    fn beats() -> Vec<f64> {
        (0..120).map(|i| i as f64 * 0.5).collect()
    }

    #[test]
    fn music_is_made_longer_by_playing_middle_parts_again() {
        let p = plan(&beats(), 0.0, 60.0, 90.0, 50.0, 0.0).unwrap();
        // Still starts at the start and ends at the end.
        assert_eq!(p[0].0, 0.0);
        assert_eq!(p.last().unwrap().1, 60.0);
        let l = length(&p);
        assert!((l - 90.0).abs() < 4.0, "{l}");
        // Every join is on a bar line (every 2 seconds here), except the clip's own start and end.
        for w in p.windows(2) {
            assert!((w[0].1 % 2.0).abs() < 1e-9 || w[0].1 == 60.0, "{w:?}");
            assert!((w[1].0 % 2.0).abs() < 1e-9, "{w:?}");
        }
    }

    #[test]
    fn music_is_made_shorter_by_leaving_parts_out() {
        let p = plan(&beats(), 0.0, 60.0, 30.0, 50.0, 0.0).unwrap();
        let l = length(&p);
        assert!((l - 30.0).abs() < 4.0, "{l}");
        assert_eq!(p.last().unwrap().1, 60.0, "the ending is kept");
        assert_eq!(p[0].0, 0.0, "and the beginning");
    }

    #[test]
    fn shuffling_changes_the_order_but_not_the_length_and_is_repeatable() {
        let a = plan(&beats(), 0.0, 60.0, 120.0, 80.0, 90.0).unwrap();
        let b = plan(&beats(), 0.0, 60.0, 120.0, 80.0, 90.0).unwrap();
        assert_eq!(a, b);
        let c = plan(&beats(), 0.0, 60.0, 120.0, 80.0, 0.0).unwrap();
        assert_ne!(a, c);
        assert!((length(&a) - 120.0).abs() < 4.0 && (length(&c) - 120.0).abs() < 4.0);
    }

    #[test]
    fn no_beat_no_remix() {
        assert!(plan(&[0.0, 1.0, 2.0], 0.0, 10.0, 20.0, 50.0, 0.0).is_err());
        assert!(plan(&beats(), 0.0, 60.0, 0.2, 50.0, 0.0).is_err());
    }
}
