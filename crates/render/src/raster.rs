//! Filled shapes, outlines and masks: outlines in, a "how much is covered" value per pixel out.

pub type Poly = Vec<[f32; 2]>;

/// Fill polygons (same-direction pieces add up, so overlapping pieces make a union). 0 to 255 per pixel.
pub fn fill(polys: &[Poly], w: usize, h: usize) -> Vec<u8> {
    const SUB: usize = 4;
    let mut out = vec![0u8; w * h];
    if w == 0 || h == 0 {
        return out;
    }
    // Where each little scanline is crossed by an edge, and which way the edge goes.
    let mut crossings: Vec<Vec<(f32, i32)>> = vec![vec![]; h * SUB];
    for poly in polys {
        let n = poly.len();
        if n < 3 {
            continue;
        }
        for i in 0..n {
            let (a, b) = (poly[i], poly[(i + 1) % n]);
            if a[1] == b[1] {
                continue;
            }
            let (dir, p, q) = if b[1] > a[1] { (1, a, b) } else { (-1, b, a) };
            let first = (((p[1] * SUB as f32) - 0.5).ceil().max(0.0)) as usize;
            let last = ((q[1] * SUB as f32) - 0.5).ceil().min((h * SUB) as f32) as usize;
            for s in first..last {
                let yc = (s as f32 + 0.5) / SUB as f32;
                let x = p[0] + (yc - p[1]) * (q[0] - p[0]) / (q[1] - p[1]);
                crossings[s].push((x, dir));
            }
        }
    }
    let mut acc = vec![0f32; w + 1];
    for y in 0..h {
        acc.iter_mut().for_each(|v| *v = 0.0);
        let mut any = false;
        for s in 0..SUB {
            let xs = &mut crossings[y * SUB + s];
            if xs.is_empty() {
                continue;
            }
            xs.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
            let mut wind = 0;
            for k in 0..xs.len() {
                let was = wind;
                wind += xs[k].1;
                if was == 0 && wind != 0 {
                    // A span opens here and runs until the winding returns to zero.
                    let mut end = k + 1;
                    let mut w2 = wind;
                    while end < xs.len() {
                        w2 += xs[end].1;
                        if w2 == 0 {
                            break;
                        }
                        end += 1;
                    }
                    let xb = xs[end.min(xs.len() - 1)].0;
                    span(&mut acc, xs[k].0, xb, w);
                    any = true;
                }
            }
        }
        if any {
            for x in 0..w {
                out[y * w + x] = (acc[x] * 255.0 / SUB as f32 + 0.5).clamp(0.0, 255.0) as u8;
            }
        }
    }
    out
}

fn span(acc: &mut [f32], xa: f32, xb: f32, w: usize) {
    let (xa, xb) = (xa.clamp(0.0, w as f32), xb.clamp(0.0, w as f32));
    if xb <= xa {
        return;
    }
    let (i0, i1) = (xa.floor() as usize, xb.floor() as usize);
    if i0 == i1 {
        acc[i0] += xb - xa;
        return;
    }
    acc[i0] += (i0 + 1) as f32 - xa;
    for v in &mut acc[i0 + 1..i1] {
        *v += 1.0;
    }
    if i1 < w {
        acc[i1] += xb - i1 as f32;
    }
}

pub fn area(p: &[[f32; 2]]) -> f32 {
    let n = p.len();
    (0..n).map(|i| p[i][0] * p[(i + 1) % n][1] - p[(i + 1) % n][0] * p[i][1]).sum::<f32>() / 2.0
}

/// The same outline running the other way when needed, so every piece has a positive area.
pub fn positive(mut p: Poly) -> Poly {
    if area(&p) < 0.0 {
        p.reverse();
    }
    p
}

pub fn ellipse(cx: f32, cy: f32, rx: f32, ry: f32) -> Poly {
    let n = ((rx.max(ry) * 1.5).ceil() as usize).clamp(24, 360);
    (0..n).map(|i| { let a = std::f32::consts::TAU * i as f32 / n as f32; [cx + a.cos() * rx, cy + a.sin() * ry] }).collect()
}

/// A rectangle with corners rounded by `r` (kept below half of the shorter side).
pub fn round_rect(cx: f32, cy: f32, w: f32, h: f32, r: f32) -> Poly {
    let (l, t, rt, b) = (cx - w / 2.0, cy - h / 2.0, cx + w / 2.0, cy + h / 2.0);
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    if r < 0.5 {
        return vec![[l, t], [rt, t], [rt, b], [l, b]];
    }
    let steps = ((r * 0.8).ceil() as usize).clamp(4, 48);
    let mut out = vec![];
    for (ccx, ccy, a0) in [(rt - r, t + r, -90.0f32), (rt - r, b - r, 0.0), (l + r, b - r, 90.0), (l + r, t + r, 180.0)] {
        for s in 0..=steps {
            let a = (a0 + 90.0 * s as f32 / steps as f32).to_radians();
            out.push([ccx + a.cos() * r, ccy + a.sin() * r]);
        }
    }
    out
}

/// A thick line along an outline: every piece becomes a bar, every corner a disc.
pub fn stroke(points: &[[f32; 2]], closed: bool, width: f32) -> Vec<Poly> {
    let r = (width / 2.0).max(0.25);
    let n = points.len();
    let mut out = vec![];
    let segs = if closed { n } else { n.saturating_sub(1) };
    for i in 0..segs {
        let (a, b) = (points[i], points[(i + 1) % n]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len = (dx * dx + dy * dy).sqrt();
        if len < 1e-6 {
            continue;
        }
        let (nx, ny) = (-dy / len * r, dx / len * r);
        out.push(positive(vec![[a[0] + nx, a[1] + ny], [b[0] + nx, b[1] + ny], [b[0] - nx, b[1] - ny], [a[0] - nx, a[1] - ny]]));
    }
    for p in points {
        out.push(ellipse(p[0], p[1], r, r));
    }
    out.into_iter().map(positive).collect()
}

/// Soft edges: three passes of a box blur make a smooth, round fall-off. `radius` is the soft edge in pixels.
pub fn blur(a: &mut [u8], w: usize, h: usize, radius: f32) {
    let r = (radius / 2.0).round() as usize;
    if r == 0 || w == 0 || h == 0 {
        return;
    }
    let mut buf: Vec<f32> = a.iter().map(|v| *v as f32).collect();
    let mut tmp = vec![0f32; buf.len()];
    for _ in 0..3 {
        pass(&buf, &mut tmp, w, h, r, true);
        pass(&tmp, &mut buf, w, h, r, false);
    }
    for (o, v) in a.iter_mut().zip(&buf) {
        *o = (v + 0.5).clamp(0.0, 255.0) as u8;
    }
}

fn pass(src: &[f32], dst: &mut [f32], w: usize, h: usize, r: usize, horizontal: bool) {
    let (len, lines, stride, step) = if horizontal { (w, h, 1, w) } else { (h, w, w, 1) };
    let norm = 1.0 / (2 * r + 1) as f32;
    for line in 0..lines {
        let base = line * step;
        let at = |i: isize| -> f32 { src[base + i.clamp(0, len as isize - 1) as usize * stride] };
        let mut sum: f32 = (-(r as isize)..=r as isize).map(at).sum();
        for i in 0..len {
            dst[base + i * stride] = sum * norm;
            sum += at(i as isize + r as isize + 1) - at(i as isize - r as isize);
        }
    }
}

/// Move every edge of an outline outwards by `d` pixels (inwards when negative).
pub fn offset(poly: &[[f32; 2]], d: f32) -> Poly {
    let n = poly.len();
    if n < 3 || d == 0.0 {
        return poly.to_vec();
    }
    let sign = if area(poly) >= 0.0 { 1.0 } else { -1.0 };
    (0..n).map(|i| {
        let (p, c, q) = (poly[(i + n - 1) % n], poly[i], poly[(i + 1) % n]);
        let norm = |a: [f32; 2], b: [f32; 2]| {
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let l = (dx * dx + dy * dy).sqrt().max(1e-6);
            [dy / l * sign, -dx / l * sign]
        };
        let (n1, n2) = (norm(p, c), norm(c, q));
        let m = [n1[0] + n2[0], n1[1] + n2[1]];
        let ml = (m[0] * m[0] + m[1] * m[1]).sqrt().max(1e-6);
        // Along the middle direction, long enough that both edges move by d (limited at sharp corners).
        let cos_half = ((n1[0] * n2[0] + n1[1] * n2[1] + 1.0) / 2.0).max(0.0).sqrt().max(0.25);
        [c[0] + m[0] / ml * d / cos_half, c[1] + m[1] / ml * d / cos_half]
    }).collect()
}

/// One mask as the combiner sees it.
pub struct MaskIn {
    pub poly: Poly,
    pub inverted: bool,
    /// add, subtract, intersect, lighten, darken, difference or none.
    pub mode: String,
    pub feather: f32,
    /// 0 to 1.
    pub opacity: f32,
}

/// All the masks together: 255 where the picture shows fully, 0 where it is hidden.
pub fn combine(masks: &[MaskIn], w: usize, h: usize) -> Vec<u8> {
    let mut acc: Option<Vec<f32>> = None;
    for m in masks.iter().filter(|m| m.mode != "none") {
        let mut cov = fill(&[positive(m.poly.clone())], w, h);
        blur(&mut cov, w, h, m.feather);
        let v: Vec<f32> = cov.iter().map(|c| { let x = *c as f32 / 255.0; (if m.inverted { 1.0 - x } else { x }) * m.opacity }).collect();
        acc = Some(match acc.take() {
            None => match m.mode.as_str() {
                "subtract" => v.iter().map(|x| 1.0 - x).collect(),
                _ => v,
            },
            Some(a) => a.iter().zip(&v).map(|(a, b)| match m.mode.as_str() {
                "subtract" => a * (1.0 - b),
                "intersect" => a * b,
                "lighten" => a.max(*b),
                "darken" => a.min(*b),
                "difference" => (a - b).abs(),
                _ => a + b - a * b,
            }).collect(),
        });
    }
    match acc {
        Some(a) => a.iter().map(|x| (x.clamp(0.0, 1.0) * 255.0 + 0.5) as u8).collect(),
        None => vec![255; w * h],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sum(a: &[u8]) -> f64 {
        a.iter().map(|v| *v as f64 / 255.0).sum()
    }

    #[test]
    fn rectangles_ellipses_and_pixel_edges_are_covered_exactly_enough() {
        let r = fill(&[vec![[10.0, 10.0], [30.0, 10.0], [30.0, 20.0], [10.0, 20.0]]], 40, 40);
        assert_eq!(r[15 * 40 + 20], 255);
        assert_eq!(r[5 * 40 + 5], 0);
        assert!((sum(&r) - 200.0).abs() < 0.5, "{}", sum(&r));
        // Half a pixel in from the edge covers half of it.
        let half = fill(&[vec![[10.5, 10.0], [30.0, 10.0], [30.0, 20.0], [10.5, 20.0]]], 40, 40);
        assert!((half[15 * 40 + 10] as i32 - 128).abs() < 4);
        let e = fill(&[ellipse(50.0, 50.0, 30.0, 20.0)], 100, 100);
        let want = std::f64::consts::PI * 30.0 * 20.0;
        assert!((sum(&e) - want).abs() / want < 0.01, "{} vs {want}", sum(&e));
        let rr = fill(&[round_rect(50.0, 50.0, 60.0, 40.0, 10.0)], 100, 100);
        let want = 60.0 * 40.0 - (4.0 - std::f64::consts::PI) * 100.0;
        assert!((sum(&rr) - want).abs() / want < 0.01, "{} vs {want}", sum(&rr));
        assert_eq!(rr[30 * 100 + 20], 0, "the corner is cut away");
    }

    #[test]
    fn overlapping_pieces_make_a_union_and_nothing_is_painted_outside() {
        let a = positive(vec![[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0]]);
        let b = positive(vec![[10.0, 10.0], [30.0, 10.0], [30.0, 30.0], [10.0, 30.0]]);
        let u = fill(&[a, b], 40, 40);
        assert!((sum(&u) - 700.0).abs() < 1.0, "{}", sum(&u));
        let off = fill(&[vec![[-50.0, -50.0], [200.0, -50.0], [200.0, 200.0], [-50.0, 200.0]]], 10, 10);
        assert!(off.iter().all(|v| *v == 255));
    }

    #[test]
    fn strokes_have_the_asked_width() {
        let line = fill(&stroke(&[[10.0, 20.0], [50.0, 20.0]], false, 6.0), 60, 40);
        assert_eq!(line[20 * 60 + 30], 255);
        assert_eq!(line[16 * 60 + 30], 0);
        assert_eq!((line[17 * 60 + 30], line[22 * 60 + 30], line[23 * 60 + 30]), (255, 255, 0));
        let ring = fill(&stroke(&ellipse(30.0, 30.0, 20.0, 20.0), true, 4.0), 60, 60);
        assert_eq!(ring[30 * 60 + 30], 0);
        assert_eq!(ring[30 * 60 + 10], 255);
    }

    #[test]
    fn blur_softens_without_adding_or_losing_much() {
        let mut a = fill(&[vec![[20.0, 20.0], [40.0, 20.0], [40.0, 40.0], [20.0, 40.0]]], 60, 60);
        let before = sum(&a);
        blur(&mut a, 60, 60, 10.0);
        assert!((sum(&a) - before).abs() / before < 0.02);
        assert!(a[30 * 60 + 20] > 60 && a[30 * 60 + 20] < 200, "edge is half way: {}", a[30 * 60 + 20]);
        assert!(a[30 * 60 + 30] > 200);
    }

    #[test]
    fn offsets_grow_and_shrink_outlines() {
        let sq = vec![[20.0, 20.0], [40.0, 20.0], [40.0, 40.0], [20.0, 40.0]];
        assert!((area(&offset(&sq, 5.0)).abs() - 900.0).abs() < 5.0);
        assert!((area(&offset(&sq, -5.0)).abs() - 100.0).abs() < 5.0);
        let rev: Poly = sq.iter().rev().copied().collect();
        assert!(area(&offset(&rev, 5.0)).abs() > area(&rev).abs(), "either direction grows outwards");
    }

    #[test]
    fn masks_combine_by_their_modes() {
        let sq = |x0: f32, x1: f32| vec![[x0, 0.0], [x1, 0.0], [x1, 10.0], [x0, 10.0]];
        let mk = |poly, mode: &str, inv| MaskIn { poly, inverted: inv, mode: mode.into(), feather: 0.0, opacity: 1.0 };
        let at = |v: &[u8], x: usize| v[5 * 20 + x];
        let add = combine(&[mk(sq(0.0, 10.0), "add", false), mk(sq(10.0, 20.0), "add", false)], 20, 10);
        assert!(at(&add, 3) == 255 && at(&add, 15) == 255);
        let sub = combine(&[mk(sq(0.0, 20.0), "add", false), mk(sq(5.0, 10.0), "subtract", false)], 20, 10);
        assert!(at(&sub, 2) == 255 && at(&sub, 7) == 0 && at(&sub, 15) == 255);
        let int = combine(&[mk(sq(0.0, 12.0), "add", false), mk(sq(8.0, 20.0), "intersect", false)], 20, 10);
        assert!(at(&int, 2) == 0 && at(&int, 10) == 255 && at(&int, 15) == 0);
        let inv = combine(&[mk(sq(0.0, 10.0), "add", true)], 20, 10);
        assert!(at(&inv, 3) == 0 && at(&inv, 15) == 255);
        let first_sub = combine(&[mk(sq(0.0, 10.0), "subtract", false)], 20, 10);
        assert!(at(&first_sub, 3) == 0 && at(&first_sub, 15) == 255);
        let half = combine(&[MaskIn { opacity: 0.5, ..mk(sq(0.0, 20.0), "add", false) }], 20, 10);
        assert!((at(&half, 3) as i32 - 128).abs() <= 1);
        assert!(combine(&[], 20, 10).iter().all(|v| *v == 255));
    }
}
