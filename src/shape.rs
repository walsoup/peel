//! Turns a loop drawn on a screenshot into a sticker: a cropped picture plus a
//! signed distance field (SDF) of the cut line. The line you drew is the cut.
//!
//! The SDF is negative inside the cut and positive outside, in pixels. The
//! white border, the shadow and hit testing all read from it.

use crate::math::*;

/// Transparent space around the border, so soft shadows have room to fade.
pub const PAD: f32 = 46.0;

/// A screenshot, BGRA, top row first.
#[derive(Clone)]
pub struct Image {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
}

#[derive(Clone)]
pub struct Shape {
    pub w: usize,
    pub h: usize,
    pub border: f32,
    pub sdf: Vec<f32>,
    /// Points on the outer edge, relative to the centre of the quad.
    pub rim: Vec<V2>,
}

impl Shape {
    pub fn half(&self) -> V2 {
        v2(self.w as f32 * 0.5, self.h as f32 * 0.5)
    }

    /// Is this point (relative to the centre) on the sticker?
    pub fn hit(&self, p: V2) -> bool {
        let q = p + self.half();
        if q.x < 0.0 || q.y < 0.0 || q.x >= self.w as f32 || q.y >= self.h as f32 {
            return false;
        }
        self.sdf[q.y as usize * self.w + q.x as usize] < self.border
    }

    /// Any outline, given its distance function around the centre.
    fn from_fn(w: usize, h: usize, border: f32, f: impl Fn(V2) -> f32) -> Shape {
        let half = v2(w as f32 * 0.5, h as f32 * 0.5);
        let mut sdf = Vec::with_capacity(w * h);
        for y in 0..h {
            for x in 0..w {
                sdf.push(f(v2(x as f32 + 0.5, y as f32 + 0.5) - half));
            }
        }
        let mut rim = vec![];
        for (y, row) in sdf.chunks(w).enumerate() {
            if let (Some(a), Some(b)) = (row.iter().position(|d| *d < border), row.iter().rposition(|d| *d < border)) {
                let (a, b, y) = (a as f32, b as f32 + 1.0, y as f32);
                rim.extend([v2(a, y), v2(b, y), v2(a, y + 1.0), v2(b, y + 1.0)].map(|p| p - half));
            }
        }
        Shape { w, h, border, sdf, rim }
    }

    /// A rectangle with round corners. `size` is the printed part.
    pub fn rounded(size: V2, r: f32, border: f32) -> Shape {
        let grow = (border + PAD) * 2.0;
        let r = r.min(size.x * 0.5).min(size.y * 0.5);
        Shape::from_fn((size.x + grow) as usize, (size.y + grow) as usize, border, |p| box_sdf(p, size, r))
    }

    /// This shape with a label strip joined onto its bottom edge. Returns the
    /// new shape, where its centre is and where the strip's centre is, both
    /// measured from the old centre.
    pub fn with_strip(&self, strip: V2, r: f32) -> (Shape, V2, V2) {
        let half = self.half();
        // Where the cut line is lowest.
        let i = self.sdf.iter().rposition(|d| *d < 0.0).unwrap_or(0);
        let row = i / self.w;
        let line = &self.sdf[row * self.w..(row + 1) * self.w];
        let on: Vec<usize> = (0..self.w).filter(|x| line[*x] < 0.0).collect();
        let low = on.iter().sum::<usize>() as f32 / on.len().max(1) as f32 - half.x;
        // Under the lowest point, but not sticking out more than it has to.
        let slack = ((self.w as f32 - strip.x) * 0.5 - PAD).max(0.0);
        let at = v2(low.clamp(-slack, slack), row as f32 - half.y + strip.y * 0.5 - 4.0);
        let need = (strip.x * 0.5 + at.x.abs() + self.border + PAD) * 2.0;
        let w = (need as usize).max(self.w);
        let h = self.h.max((at.y + strip.y * 0.5 + half.y + self.border + PAD) as usize);
        let shift = v2(0.0, (h as f32 - self.h as f32) * 0.5);
        let mid = v2(w as f32 * 0.5, h as f32 * 0.5);
        // Its top corners are tucked up behind the cutout, so the sides run straight
        // into the line instead of pinching where the two meet.
        let tuck = v2(0.0, r * 1.7);
        let mut join = Vec::with_capacity(w * h);
        for y in 0..h {
            for x in 0..w {
                let p = v2(x as f32 + 0.5, y as f32 + 0.5) - mid + shift;
                let (a, b) = (self.at(p), box_sdf(p - at + tuck * 0.5, strip + tuck, r));
                // Joined with a soft corner, like one piece of vinyl.
                let k = 14.0;
                let m = (k - (a - b).abs()).max(0.0) / k;
                join.push(a.min(b) - m * m * k * 0.25);
            }
        }
        fill_gaps(&mut join, w, (at.y - strip.y * 0.5 - shift.y + mid.y) as usize);
        let shape = Shape::from_fn(w, h, self.border, |p| {
            let q = p + mid;
            join[q.y as usize * w + q.x as usize]
        });
        (shape, shift, at)
    }

    /// Distance to the cut line at a point relative to the centre.
    pub fn at(&self, p: V2) -> f32 {
        let q = p + self.half() - v2(0.5, 0.5);
        let c = v2(q.x.clamp(0.0, self.w as f32 - 1.0), q.y.clamp(0.0, self.h as f32 - 1.0));
        let (x, y) = (c.x as usize, c.y as usize);
        let (x1, y1) = ((x + 1).min(self.w - 1), (y + 1).min(self.h - 1));
        let f = |x: usize, y: usize| self.sdf[y * self.w + x];
        let (u, v) = (c.x.fract(), c.y.fract());
        lerp(lerp(f(x, y), f(x1, y), u), lerp(f(x, y1), f(x1, y1), u), v) + (q - c).len()
    }

    /// Smallest and largest position of the sticker's edge along `n`.
    pub fn extent(&self, n: V2) -> (f32, f32) {
        self.rim.iter().fold((f32::MAX, f32::MIN), |(lo, hi), p| {
            let s = p.dot(n);
            (lo.min(s), hi.max(s))
        })
    }
}

/// A hand-drawn edge is wavy and a label's is straight. Close the slivers
/// between them, so the label reaches up to the line you drew. `seam` is the row
/// where the label starts.
fn fill_gaps(f: &mut [f32], w: usize, seam: usize) {
    const R: f32 = 14.0;
    let h = f.len() / w;
    // Only the part around the seam. The extra rows on top keep it honest there.
    let (top, end) = (seam.saturating_sub(90), (seam + 60).min(h));
    if end <= top {
        return;
    }
    let mask: Vec<bool> = f[top * w..end * w].iter().map(|d| *d < R).collect();
    let rows = end - top;
    // Grow by R, then shrink by R. Whatever stays filled was a gap.
    let closed = blur(blur(distance(&mask, w, rows), w, rows), w, rows);
    for y in seam.saturating_sub(50).max(top)..end.saturating_sub(20) {
        for x in 0..w {
            let d = &mut f[y * w + x];
            *d = d.min(closed[(y - top) * w + x] + R + 0.75);
        }
    }
}

pub fn box_sdf(p: V2, size: V2, r: f32) -> f32 {
    let q = v2(p.x.abs() - size.x * 0.5 + r, p.y.abs() - size.y * 0.5 + r);
    v2(q.x.max(0.0), q.y.max(0.0)).len() + q.x.max(q.y).min(0.0) - r
}

pub fn path_len(path: &[V2]) -> f32 {
    path.windows(2).map(|w| (w[1] - w[0]).len()).sum()
}

/// Even spacing, then round the corners off, so mouse jitter disappears.
fn smooth(path: &[V2]) -> Vec<V2> {
    let mut pts = vec![path[0]];
    let mut carry = 0.0;
    let n = path.len();
    const STEP: f32 = 7.0;
    for i in 0..n {
        let (a, b) = (path[i], path[(i + 1) % n]);
        let l = (b - a).len();
        let mut at = STEP - carry;
        while at < l {
            pts.push(a + (b - a) * (at / l));
            at += STEP;
        }
        carry = l - (at - STEP);
    }
    for _ in 0..3 {
        let m = pts.len();
        pts = (0..m)
            .map(|i| (pts[(i + m - 1) % m] + pts[i] * 2.0 + pts[(i + 1) % m]) * 0.25)
            .collect();
    }
    pts
}

/// The loop is filled in on a small grid. Cells are `s` pixels wide, so the time this takes doesn't grow with the circle.
struct Grid {
    s: usize,
    w: usize,
    h: usize,
    o: V2,
}

fn signed(mask: &[bool], w: usize, h: usize, s: usize) -> Vec<f32> {
    let mut f = distance(mask, w, h);
    f.iter_mut().for_each(|d| *d *= s as f32);
    f
}

/// Near the line, measure to the line itself. Measuring to filled cells leaves
/// little steps along edges that are almost level.
fn follow(field: &mut [f32], line: &[V2], g: &Grid) {
    const REACH: f32 = 12.0;
    let mut near = vec![f32::MAX; field.len()];
    for (i, a) in line.iter().enumerate() {
        let b = line[(i + 1) % line.len()];
        let (lo, hi) = bounds(&[*a, b]);
        let from = |x: f32| (x - REACH).max(0.0) as usize;
        let d = b - *a;
        let l2 = d.dot(d).max(1e-6);
        for y in from(lo.y)..((hi.y + REACH) as usize).min(g.h) {
            for x in from(lo.x)..((hi.x + REACH) as usize).min(g.w) {
                let p = v2(x as f32 + 0.5, y as f32 + 0.5) - *a;
                let off = p - d * (p.dot(d) / l2).clamp(0.0, 1.0);
                let n = &mut near[y * g.w + x];
                *n = n.min(off.dot(off));
            }
        }
    }
    for (f, n) in field.iter_mut().zip(near) {
        let n = n.sqrt();
        let cells = f.abs() / g.s as f32;
        // Lines that cross the inside of the shape aren't an edge.
        if n < REACH - 1.0 && (cells - n).abs() < 1.5 {
            *f = f.signum() * n * g.s as f32;
        }
    }
}

/// Turn a loop (in image coordinates) into a sticker of exactly that shape.
/// Returns the shape, its picture and where its centre sits. `None` when it's
/// too small to be on purpose.
pub fn cut(img: &Image, path: &[V2], border: f32) -> Option<(Shape, Image, V2)> {
    if path.len() < 3 || path_len(path) < 60.0 {
        return None;
    }
    let line = smooth(path);
    let (lo, hi) = bounds(&line);
    // Enough empty space for the edge and the shadow's distances to be right.
    let m = v2(1.0, 1.0) * (PAD + border + 12.0);
    let span = hi - lo + m * 2.0;
    let s = (span.x.max(span.y) / 700.0).ceil().max(1.0) as usize;
    let o = v2((lo.x - m.x).floor(), (lo.y - m.y).floor());
    let g = Grid { s, w: (span.x / s as f32).ceil() as usize, h: (span.y / s as f32).ceil() as usize, o };

    let k = 1.0 / s as f32;
    let small: Vec<V2> = line.iter().map(|p| (*p - o) * k).collect();
    let inside = fill(&small, 0.0, 0.0, g.w, g.h);
    if inside.iter().filter(|m| **m).count() * s * s < 500 {
        return None;
    }
    let mut field = signed(&inside, g.w, g.h, s);
    follow(&mut field, &small, &g);
    let field = blur(blur(field, g.w, g.h), g.w, g.h);
    build(img, &field, &g, border)
}

pub fn bounds(path: &[V2]) -> (V2, V2) {
    path.iter().fold((path[0], path[0]), |(lo, hi), p| {
        (v2(lo.x.min(p.x), lo.y.min(p.y)), v2(hi.x.max(p.x), hi.y.max(p.y)))
    })
}

/// Crop the field and the picture down to one sticker.
fn build(img: &Image, field: &[f32], g: &Grid, border: f32) -> Option<(Shape, Image, V2)> {
    let (mut x0, mut y0, mut x1, mut y1) = (g.w, g.h, 0, 0);
    let mut rim = vec![];
    for y in 0..g.h {
        let row = &field[y * g.w..(y + 1) * g.w];
        if let (Some(a), Some(b)) = (row.iter().position(|d| *d < border), row.iter().rposition(|d| *d < border)) {
            (x0, x1) = (x0.min(a), x1.max(b + 1));
            (y0, y1) = (y0.min(y), y1.max(y + 1));
            rim.extend([(a, y), (b + 1, y), (a, y + 1), (b + 1, y + 1)]);
        }
    }
    if x0 >= x1 {
        return None;
    }
    let s = g.s as f32;
    let (ox, oy) = (g.o.x + x0 as f32 * s - PAD, g.o.y + y0 as f32 * s - PAD);
    let w = ((x1 - x0) as f32 * s + PAD * 2.0) as usize;
    let h = ((y1 - y0) as f32 * s + PAD * 2.0) as usize;
    let half = v2(w as f32 * 0.5, h as f32 * 0.5);
    let origin = v2(ox, oy);

    let cols: Vec<(usize, f32)> = (0..w)
        .map(|x| {
            let c = ((ox - g.o.x + x as f32 + 0.5) / s - 0.5).clamp(0.0, g.w as f32 - 1.001);
            (c as usize, c.fract())
        })
        .collect();
    let mut sdf = vec![0f32; w * h];
    let mut color = vec![255u8; w * h * 4];
    for y in 0..h {
        let c = ((oy - g.o.y + y as f32 + 0.5) / s - 0.5).clamp(0.0, g.h as f32 - 1.001);
        let (r, t) = (c as usize * g.w, c.fract());
        let sy = (oy as i32 + y as i32).clamp(0, img.h as i32 - 1) as usize;
        for (x, &(c, u)) in cols.iter().enumerate() {
            let top = lerp(field[r + c], field[r + c + 1], u);
            let low = lerp(field[r + g.w + c], field[r + g.w + c + 1], u);
            sdf[y * w + x] = lerp(top, low, t);
            let sx = (ox as i32 + x as i32).clamp(0, img.w as i32 - 1) as usize;
            let (a, b) = ((sy * img.w + sx) * 4, (y * w + x) * 4);
            color[b..b + 3].copy_from_slice(&img.px[a..a + 3]);
        }
    }
    let rim = rim.into_iter().map(|(x, y)| g.o + v2(x as f32, y as f32) * s - origin - half).collect();
    Some((Shape { w, h, border, sdf, rim }, Image { w, h, px: color }, origin + half))
}

/// Scanline fill with the nonzero rule, so crossing your own line is fine.
fn fill(path: &[V2], ox: f32, oy: f32, w: usize, h: usize) -> Vec<bool> {
    let mut mask = vec![false; w * h];
    let n = path.len();
    let mut hits: Vec<(f32, i32)> = Vec::new();
    for y in 0..h {
        let sy = oy + y as f32 + 0.5;
        hits.clear();
        for i in 0..n {
            let (a, b) = (path[i], path[(i + 1) % n]);
            if (a.y <= sy) != (b.y <= sy) {
                let x = a.x + (sy - a.y) / (b.y - a.y) * (b.x - a.x) - ox;
                hits.push((x, if b.y > a.y { 1 } else { -1 }));
            }
        }
        hits.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut wind = 0;
        for k in 0..hits.len() {
            wind += hits[k].1;
            if wind != 0 && k + 1 < hits.len() {
                let x0 = (hits[k].0 - 0.5).ceil().max(0.0) as usize;
                let x1 = ((hits[k + 1].0 - 0.5).ceil().max(0.0) as usize).min(w);
                for x in x0..x1 {
                    mask[y * w + x] = true;
                }
            }
        }
    }
    mask
}

/// Exact euclidean distance transform (Felzenszwalb & Huttenlocher), signed.
fn distance(mask: &[bool], w: usize, h: usize) -> Vec<f32> {
    let run = |want: bool| -> Vec<f32> {
        let mut g: Vec<f32> = mask.iter().map(|&m| if m == want { 0.0 } else { 1e12 }).collect();
        let n = w.max(h);
        let (mut f, mut d) = (vec![0f32; n], vec![0f32; n]);
        let (mut v, mut z) = (vec![0usize; n], vec![0f32; n + 1]);
        for x in 0..w {
            for y in 0..h {
                f[y] = g[y * w + x];
            }
            edt(&f[..h], &mut d, &mut v, &mut z);
            for y in 0..h {
                g[y * w + x] = d[y];
            }
        }
        for y in 0..h {
            f[..w].copy_from_slice(&g[y * w..(y + 1) * w]);
            edt(&f[..w], &mut d, &mut v, &mut z);
            g[y * w..(y + 1) * w].copy_from_slice(&d[..w]);
        }
        g
    };
    let (outside, inside) = (run(true), run(false));
    outside
        .iter()
        .zip(&inside)
        .map(|(o, i)| if *o > 0.0 { o.sqrt() - 0.5 } else { 0.5 - i.sqrt() })
        .collect()
}

fn edt(f: &[f32], d: &mut [f32], v: &mut [usize], z: &mut [f32]) {
    let sq = |a: usize| (a * a) as f64;
    let meet = |q: usize, p: usize| {
        (((f[q] as f64 + sq(q)) - (f[p] as f64 + sq(p))) / (2.0 * (q as f64 - p as f64))) as f32
    };
    let mut k = 0;
    v[0] = 0;
    z[0] = f32::MIN;
    z[1] = f32::MAX;
    for q in 1..f.len() {
        let mut s = meet(q, v[k]);
        while k > 0 && s <= z[k] {
            k -= 1;
            s = meet(q, v[k]);
        }
        if s > z[k] {
            k += 1;
        }
        v[k] = q;
        z[k] = if k == 0 { f32::MIN } else { s };
        z[k + 1] = f32::MAX;
    }
    k = 0;
    for q in 0..f.len() {
        while z[k + 1] < q as f32 {
            k += 1;
        }
        let dx = q as f32 - v[k] as f32;
        d[q] = dx * dx + f[v[k]];
    }
}

fn blur(src: Vec<f32>, w: usize, h: usize) -> Vec<f32> {
    let mut tmp = src.clone();
    for y in 0..h {
        for x in 1..w - 1 {
            let i = y * w + x;
            tmp[i] = (src[i - 1] + 2.0 * src[i] + src[i + 1]) * 0.25;
        }
    }
    let mut out = tmp.clone();
    for y in 1..h - 1 {
        for x in 0..w {
            let i = y * w + x;
            out[i] = (tmp[i - w] + 2.0 * tmp[i] + tmp[i + w]) * 0.25;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn circle(c: V2, r: f32, turns: f32) -> Vec<V2> {
        let n = (turns * 90.0) as usize;
        (0..=n).map(|i| c + v2(r, 0.0).rot(i as f32 / 90.0 * std::f32::consts::TAU)).collect()
    }
    fn blank() -> Image {
        Image { w: 400, h: 300, px: vec![200; 400 * 300 * 4] }
    }

    #[test]
    fn sdf_matches_a_circle() {
        let (s, _, c) = cut(&blank(), &circle(v2(200.0, 150.0), 60.0, 1.0), 8.0).unwrap();
        assert!((c - v2(200.0, 150.0)).len() < 1.5);
        let at = |x: f32| {
            let q = s.half() + v2(x, 0.0);
            s.sdf[q.y as usize * s.w + q.x as usize]
        };
        assert!(at(60.0).abs() < 2.0, "{}", at(60.0));
        assert!((at(30.0) + 30.0).abs() < 2.0, "{}", at(30.0));
        assert!((at(80.0) - 20.0).abs() < 2.0, "{}", at(80.0));
        assert!(s.hit(v2(64.0, 0.0)) && !s.hit(v2(74.0, 0.0)));
    }

    fn oval(c: V2, r: V2) -> Vec<V2> {
        (0..90).map(|i| i as f32 / 90.0 * 6.0).map(|a| c + v2(a.cos() * r.x, a.sin() * r.y)).collect()
    }

    /// Dark words under a shape that clips them. The words don't get a say.
    #[test]
    fn the_line_you_drew_is_the_cut() {
        let mut img = blank();
        for i in (0..img.px.len()).step_by(28) {
            img.px[i] = 10;
        }
        // An L, so nothing that only works for round things passes.
        let l = [v2(100.0, 60.0), v2(180.0, 60.0), v2(180.0, 160.0), v2(300.0, 160.0), v2(300.0, 240.0), v2(100.0, 240.0)];
        let (s, _, c) = cut(&img, &l, 7.0).unwrap();
        let mut path = l.to_vec();
        path.push(l[0]);
        for w in path.windows(2) {
            let (mid, along) = ((w[0] + w[1]) * 0.5, (w[1] - w[0]).norm());
            let out = v2(along.y, -along.x);
            assert!(s.at(mid - c).abs() < 1.5, "cut is {} off at {mid:?}", s.at(mid - c));
            assert!((s.at(mid + out * 5.0 - c) - 5.0).abs() < 1.5 && (s.at(mid - out * 5.0 - c) + 5.0).abs() < 1.5);
        }
        assert!(!s.hit(v2(240.0, 110.0) - c), "filled in the corner");
    }

    #[test]
    fn strips_join_on() {
        for (r, strip) in [(60.0, v2(260.0, 44.0)), (100.0, v2(120.0, 60.0))] {
            let (s, _, _) = cut(&blank(), &circle(v2(200.0, 150.0), r, 1.0), 7.0).unwrap();
            let (t, shift, at) = s.with_strip(strip, 12.0);
            assert!((t.at(-shift) - s.at(v2(0.0, 0.0))).abs() < 2.0, "the cutout moved");
            assert!(t.hit(at - shift) && t.hit(at - shift + v2(strip.x * 0.5 - 4.0, 0.0)));
            let (lo, hi) = t.extent(v2(0.0, 1.0));
            assert!(lo > -t.half().y + PAD * 0.7 && hi < t.half().y - PAD * 0.7, "no room for the shadow");
        }
    }

    #[test]
    fn a_big_circle_is_still_instant() {
        let img = Image { w: 1920, h: 1080, px: vec![200; 1920 * 1080 * 4] };
        let t = std::time::Instant::now();
        cut(&img, &oval(v2(960.0, 540.0), v2(850.0, 480.0)), 7.0).unwrap();
        println!("big cut: {:?}", t.elapsed());
    }

    #[test]
    fn tiny_and_off_screen_loops_are_safe() {
        assert!(cut(&blank(), &circle(v2(50.0, 50.0), 6.0, 1.0), 8.0).is_none());
        assert!(cut(&blank(), &[v2(1.0, 1.0); 40], 8.0).is_none());
        assert!(cut(&blank(), &circle(v2(0.0, 0.0), 60.0, 1.0), 8.0).is_some());
    }

    #[test]
    fn figure_eight_keeps_both_halves() {
        let p: Vec<V2> = (0..180)
            .map(|i| {
                let t = i as f32 / 180.0 * std::f32::consts::TAU;
                v2(200.0 + 90.0 * t.sin(), 150.0 + 60.0 * (2.0 * t).sin())
            })
            .collect();
        // Signed area cancels out here, which must not look like "too small".
        let s = cut(&blank(), &p, 8.0);
        if let Some((s, _, _)) = s {
            assert!(s.hit(v2(-60.0, 0.0)) && s.hit(v2(60.0, 0.0)));
        } else {
            panic!("figure eight was rejected");
        }
    }
}
