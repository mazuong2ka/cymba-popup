//! The models behind `pod_turn.png`, `case_turn.png` and their stills: a
//! wireless earbud and its open charging case as signed distance fields, ray
//! marched in a white studio. No part of the build. It writes FRAMES RGBA
//! images, one below the other, for one turn; for the pod, and with `case`,
//! 280 and 256 for the case:
//!
//!     rustc -O -C target-cpu=native --edition 2021 render.rs
//!     THREADS=8 ./render pod 224 224 120 3 turn.rgba
//!     magick -size 224x26880 -depth 8 rgba:turn.rgba -crop 224x224 +repage view_%03d.png
//!     magick montage view_*.png -tile 12x10 -geometry +0+0 -background none -depth 8 \
//!         -define png:color-type=6 -define png:compression-level=9 pod_turn.png
//!     magick view_000.png -define png:color-type=6 pod_still.png
use std::io::Write;
use std::ops::*;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
static CASE: AtomicBool = AtomicBool::new(false);
#[derive(Clone, Copy)]
struct V(f32, f32, f32);
impl Add for V {
    type Output = V;
    fn add(self, o: V) -> V {
        V(self.0 + o.0, self.1 + o.1, self.2 + o.2)
    }
}
impl Sub for V {
    type Output = V;
    fn sub(self, o: V) -> V {
        V(self.0 - o.0, self.1 - o.1, self.2 - o.2)
    }
}
impl Mul<f32> for V {
    type Output = V;
    fn mul(self, o: f32) -> V {
        V(self.0 * o, self.1 * o, self.2 * o)
    }
}
impl V {
    fn dot(self, o: V) -> f32 {
        self.0 * o.0 + self.1 * o.1 + self.2 * o.2
    }
    fn len(self) -> f32 {
        self.dot(self).sqrt()
    }
    fn norm(self) -> V {
        self * (1.0 / self.len().max(1e-9))
    }
    fn cross(self, o: V) -> V {
        V(
            self.1 * o.2 - self.2 * o.1,
            self.2 * o.0 - self.0 * o.2,
            self.0 * o.1 - self.1 * o.0,
        )
    }
}
fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}
fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
fn smin(a: f32, b: f32, k: f32) -> f32 {
    let h = (0.5 + 0.5 * (b - a) / k).clamp(0., 1.);
    mix(b, a, h) - k * h * (1. - h)
}
fn ell(p: V, r: V) -> f32 {
    let k = V(p.0 / r.0, p.1 / r.1, p.2 / r.2).len();
    let g = V(p.0 / (r.0 * r.0), p.1 / (r.1 * r.1), p.2 / (r.2 * r.2)).len();
    if g < 1e-6 {
        -r.0.min(r.1).min(r.2)
    } else {
        k * (k - 1.) / g
    }
}
const HEAD: V = V(4.5, 0., -4.6);
fn axis() -> V {
    V(0.80, -0.40, -0.44).norm()
}
/// along the ear tip's axis, and distance from it
fn tipc(p: V) -> (f32, f32) {
    let q = p - HEAD;
    let a = axis();
    let h = q.dot(a);
    (h, (q - a * h).len())
}
fn cone(h: f32, r: f32, h0: f32, h1: f32, r0: f32, r1: f32, round: f32) -> f32 {
    let t = ((h - h0) / (h1 - h0)).clamp(0., 1.);
    let rr = mix(r0, r1, t) - round;
    let dx = r - rr;
    let dy = (h0 + round - h).max(h - h1 + round);
    (dx.max(dy)).min(0.) + V(dx.max(0.), dy.max(0.), 0.).len() - round
}
fn pill(x: f32, y: f32, ang: f32, w: f32, l: f32) -> f32 {
    let (s, c) = ang.sin_cos();
    let u = x * c + y * s;
    let v = -x * s + y * c;
    V(u, (v.abs() - (l - w)).max(0.), 0.).len() - w
}
fn mesh(p: V) -> f32 {
    pill(p.0 - 0.15, p.1 - 4.5, -0.20, 1.95, 3.3)
}
fn vent(p: V) -> f32 {
    let q = p - HEAD;
    let c = V(7.6, -4.5, 3.3).norm();
    if q.dot(c) < 2. {
        return 9.;
    }
    let t = c.cross(axis()).norm();
    let b = c.cross(t);
    pill(q.dot(b), q.dot(t), 0., 0.95, 2.9)
}
fn sensor(p: V) -> f32 {
    let q = p - HEAD;
    pill(q.0 - 1.5, q.1 - 1.2, 0.9, 1.5, 2.5)
}
fn slot(p: V) -> f32 {
    if p.2 < 0. {
        return 9.;
    }
    pill(p.0, p.1 + 19.55, 1.5708, 0.92, 2.45)
}
fn front(p: V) -> f32 {
    smooth(-0.5, 0.5, p.2 - HEAD.2)
}
fn shell(p: V) -> f32 {
    // egg shaped head, fuller at the stem's side
    let head = ell(p - HEAD, V(9.7, 9.0, 8.4));
    let (h, r) = tipc(p);
    let neck = cone(h, r, -1., 10.2, 8.4, 5.2, 2.6);
    let body = smin(head, neck, 3.6);
    // the stem reaches up into the outside of the head
    let top = 2.0;
    let bot = -21.9;
    let rd = 2.3;
    let q = V(p.0, 0., p.2 - 0.0);
    let rr = (q.0.abs().powf(2.35) + (q.2 * 1.03).abs().powf(2.35)).powf(1. / 2.35);
    let lean = 0.02 * (p.1 - top).min(0.);
    let dx = rr + lean * 0. - (3.62 - rd);
    let dy = (p.1 - top).max(bot - p.1) + rd;
    let stem = dx.max(dy).min(0.) + V(dx.max(0.), dy.max(0.), 0.).len() - rd;
    let crown = ell(p - V(0.2, 2.6, -1.2), V(4.6, 5.9, 4.9));
    smin(smin(body, crown, 2.4), stem, 1.15)
}
// ---- the charging case, open: 60.6 x 45.2 x 21.7 mm ----
const SEAM: f32 = 8.4;
const HINGE: V = V(0., SEAM, -9.6);
const OPEN: f32 = 1.72;
fn slab(x: f32, y: f32, hx: f32, hy: f32, r: f32) -> f32 {
    let a = x.abs() - hx + r;
    let b = y.abs() - hy + r;
    a.max(b).min(0.) + V(a.max(0.), b.max(0.), 0.).len() - r
}
fn closed(p: V, inset: f32) -> f32 {
    // the shut case, from the front and rounded in depth
    let r = 9.6 - inset * 0.8;
    let d = slab(p.0, p.1, 30.3 - inset, 22.6 - inset, 19.5 - inset) + r;
    let e = p.2.abs() - (10.85 - inset) + r;
    d.max(e).min(0.) + V(d.max(0.), e.max(0.), 0.).len() - r
}
fn lidp(p: V) -> V {
    let q = p - HINGE;
    let (s, c) = OPEN.sin_cos();
    V(q.0, q.1 * c - q.2 * s, q.1 * s + q.2 * c) + HINGE
}
fn smax(a: f32, b: f32, k: f32) -> f32 {
    -smin(-a, -b, k)
}
fn casemap(p: V) -> (f32, u8) {
    let ax = V(p.0.abs(), p.1, p.2);
    // body: a rim round a sunk deck with a well for each pod
    let mut body = smax(closed(p, 0.), p.1 - SEAM, 0.5);
    let tray = closed(p, 1.5).max(SEAM - 1.3 - p.1);
    body = smax(body, -tray, 0.3);
    let head = ell(ax - V(14.6, SEAM - 1.0, 0.6), V(9.6, 7.2, 7.6));
    let stem = V(ax.0 - 7.4, 0., p.2 - 0.6).len() - 4.2;
    let stem = stem.max(-8. - p.1);
    let wells = smin(head, stem, 1.5);
    body = smax(body, -wells, 0.9);
    // lid: the same shape above the seam, turned back round the hinge
    let l = lidp(p);
    let al = V(l.0.abs(), l.1, l.2);
    let mut lid = smax(closed(l, 0.), SEAM + 0.05 - l.1, 0.5);
    let pocket = smax(closed(l, 1.7), -(al.0 - 0.9), 1.6).max(SEAM - 1. - l.1);
    lid = smax(lid, -pocket, 0.7);
    let mut d = body;
    let mut m = 10u8;
    if lid < d {
        d = lid;
        m = if pocket < 0.35 { 11 } else { 10 }
    } else if tray < 0.25 || wells < 0.35 {
        m = 11
    }
    let hx = (p.0.abs() - 13.2).max(V(0., p.1 - HINGE.1, p.2 - HINGE.2 - 0.2).len() - 1.45);
    if hx < d {
        d = hx;
        m = 12
    }
    if m == 10 && p.2 > 0. && V(p.0, p.1 - 1.9, 0.).len() < 0.72 {
        m = 13
    }
    if m == 10 && p.2 < 0. {
        let r = V(p.0, p.1 + 3.0, 0.).len();
        if p.1 < SEAM {
            d += 0.07 * smooth(0.16, 0., (r - 3.3).abs())
        }
    }
    (d * 0.92, m)
}
fn map(p: V) -> (f32, u8) {
    if CASE.load(Ordering::Relaxed) {
        return casemap(p);
    }
    let mut d = shell(p);
    let mut m = 0u8;
    let f = front(p);
    if f > 0. {
        // openings are let in a little, with a soft edge
        let cut = smooth(0.10, -0.12, mesh(p)).max(smooth(0.12, -0.12, slot(p)));
        d += 0.22 * cut * f
    } else {
        d += 0.10 * smooth(0.08, -0.08, sensor(p))
    }
    d += 0.22 * smooth(0.08, -0.10, vent(p));
    let seam = (p.2 - HEAD.2 + 0.9 + 0.10 * (p.0 - HEAD.0)).abs();
    if p.1 > -9.5 && p.0 > 3.0 {
        d += 0.05 * smooth(0.09, 0.0, seam)
    }
    let (h, r) = tipc(p);
    // the silicone tip: a thin cup, open towards the head, round a nozzle
    let outer = cone(h, r, 9.7, 16.6, 7.5, 4.6, 2.7);
    let hollow = cone(h, r, 8., 14.9, 6.95, 3.9, 2.0);
    let bore = cone(h, r, 14., 19., 2.75, 3.0, 0.4);
    let cup = outer.max(-hollow).max(-bore) * 0.9;
    if cup < d {
        d = cup;
        m = 1
    }
    let noz = cone(h, r, 7., 15.6, 4.2, 3.0, 0.5);
    if noz < d {
        d = noz;
        m = 5
    }
    let gr = cone(h, r, 14., 15.75, 2.6, 2.6, 0.1);
    if gr < d {
        d = gr;
        m = 2
    }
    (d, m)
}
fn matl(p: V, m: u8, _n: V) -> u8 {
    if m != 0 {
        return m;
    }
    if vent(p) < 0. {
        return 6;
    }
    if front(p) > 0.5 {
        if mesh(p) < 0. {
            return 2;
        }
        if slot(p) < 0. {
            return if pill(p.0 - 0.1, p.1 + 19.6, 1.5708, 0.40, 1.30) < 0. {
                6
            } else {
                3
            };
        }
    } else if sensor(p) < 0. {
        return 4;
    }
    0
}
fn boxl(d: V, c: V, u: V, hw: f32, hh: f32, soft: f32) -> f32 {
    // a rectangular soft box seen in direction d
    let c = c.norm();
    let k = d.dot(c);
    if k <= 0.05 {
        return 0.;
    }
    let u = (u - c * u.dot(c)).norm();
    let v = c.cross(u);
    let x = (d.dot(u) / k).abs();
    let y = (d.dot(v) / k).abs();
    smooth(hw + soft, hw - soft, x) * smooth(hh + soft, hh - soft, y)
}
/// what the plastic mirrors: a dim room with soft boxes
fn mirror(d: V) -> f32 {
    0.34 + 0.22 * d.1.max(0.) - 0.10 * smooth(0., -1., d.1)
        + 1.55 * boxl(d, V(-0.95, 0.35, 0.75), V(1., 0., 0.), 0.34, 1.5, 0.10)
        + 0.95 * boxl(d, V(0.9, 0.55, 0.8), V(1., 0., 0.), 0.22, 1.1, 0.08)
        + 1.3 * boxl(d, V(0., 1., 0.25), V(1., 0., 0.), 0.9, 0.55, 0.16)
        + 0.7 * boxl(d, V(0.2, 0.1, -1.), V(1., 0., 0.), 0.5, 1.2, 0.2)
}
/// what lights it: broad, from above and the left, falling off to the lower right
fn env(d: V) -> f32 {
    let k = 0.5 + 0.5 * d.dot(V(-0.50, 0.66, 0.56).norm());
    0.30 + 0.95 * k * k + 0.22 * smooth(0.3, 1., d.1) + 0.10 * smooth(0.4, 1., d.0)
}
fn march(o: V, d: V, mut t: f32, max: f32, n: usize) -> Option<f32> {
    for _ in 0..n {
        let h = map(o + d * t).0;
        if h < 0.004 {
            return Some(t);
        }
        t += h * 0.9;
        if t > max {
            return None;
        }
    }
    None
}
fn normal(p: V) -> V {
    let e = 0.02;
    let f = |a: f32, b: f32, c: f32| map(p + V(a, b, c) * e).0;
    let (a, b, c, d) = (
        f(1., -1., -1.),
        f(-1., -1., 1.),
        f(-1., 1., -1.),
        f(1., 1., 1.),
    );
    V(a - b - c + d, -a - b + c + d, -a + b - c + d).norm()
}
fn roty(p: V, s: f32, c: f32) -> V {
    V(p.0 * c + p.2 * s, p.1, -p.0 * s + p.2 * c)
}
fn hash(mut x: u32) -> f32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846ca68b);
    x ^= x >> 16;
    (x as f32) / 4294967296.
}
fn shade(p: V, rd: V, m0: u8, ang: (f32, f32), seed: u32) -> V {
    let n = normal(p);
    let m = matl(p, m0, n);
    let (s, c) = ang;
    let w = |d: V| roty(d, s, c); // object to world
    let up = if n.1.abs() < 0.9 {
        V(0., 1., 0.)
    } else {
        V(1., 0., 0.)
    };
    let t = up.cross(n).norm();
    let b = n.cross(t);
    const N: usize = 56;
    let off = hash(seed) * 6.283;
    let mut dif = 0.;
    for i in 0..N {
        let u = (i as f32 + 0.5) / N as f32;
        let r = u.sqrt();
        let a = i as f32 * 2.399963 + off;
        let d = t * (r * a.cos()) + b * (r * a.sin()) + n * (1. - u).sqrt();
        let o = p + n * 0.06;
        let mut q = 0.08;
        let mut occ = 1f32;
        for _ in 0..7 {
            let h = map(o + d * q).0;
            occ = occ.min(6. * h / q);
            if h < 0.01 {
                occ = 0.;
                break;
            }
            q += h.max(0.25);
            if q > 9. {
                break;
            }
        }
        let l = env(w(d));
        dif += mix(0.42 * l, l, occ.clamp(0., 1.));
    }
    dif /= N as f32;
    let refl = rd - n * (2. * rd.dot(n));
    let cosv = (-rd.dot(n)).clamp(0., 1.);
    let f = 0.042 + 0.958 * (1. - cosv).powi(5);
    let vis = if m == 1 || m == 13 {
        1.
    } else if march(p + n * 0.05, refl, 0.1, 14., 40).is_some() {
        0.30
    } else {
        1.
    };
    let wr = w(refl);
    let e = mirror(wr) * vis;
    let rim = (1. - cosv).powi(3);
    match m {
        0 => {
            let v = dif * (1.02 - 0.20 * rim) + e * (f * 0.60 + 0.016);
            V(v * 0.984, v * 0.990, v * 1.006)
        }
        1 => {
            let v = dif * (0.97 + 0.03 * rim) + 0.05 + e * f * 0.10;
            V(v * 0.985, v * 0.988, v * 0.998)
        }
        5 => {
            let v = dif * 0.80;
            V(v, v, v * 1.01)
        }
        2 => {
            let k = 12.5;
            let a = (p.0 + p.1 * 0.5) * k;
            let b = (p.1 * 0.9 + p.2 * 0.6) * k;
            let g = (a.sin() * b.sin()).max(0.);
            let v = 0.05 + 0.15 * dif * (0.25 + g) + 0.05 * e * f * 4. * g;
            V(v, v, v * 1.03)
        }
        3 => {
            let v = (0.16 + 0.52 * e * 0.72 + 0.16 * dif).clamp(0.08, 0.97);
            V(v, v * 1.003, v * 1.02)
        }
        6 => {
            let v = 0.022 + 0.03 * dif + e * f * 0.45;
            V(v, v, v * 1.04)
        }
        10 => {
            let v = dif * (1.13 - 0.22 * rim) + e * (f * 0.60 + 0.016);
            V(v * 0.984, v * 0.990, v * 1.006)
        }
        11 => {
            let v = dif * 0.93 + e * f * 0.25;
            V(v * 0.980, v * 0.985, v * 1.0)
        }
        12 => {
            let v = (0.10 + 0.42 * e + 0.22 * dif).clamp(0.08, 0.95);
            V(v, v * 1.003, v * 1.02)
        }
        13 => V(0.30, 0.86, 0.42),
        _ => {
            let v = 0.05 + 0.05 * dif + e * f * 0.8;
            V(v, v, v * 1.05)
        }
    }
}
fn main() {
    let mut a: Vec<String> = std::env::args().collect();
    let kind = a.remove(1);
    let case = kind == "case";
    CASE.store(case, Ordering::Relaxed);
    let (w, h, fr, aa) = (
        a[1].parse::<usize>().unwrap(),
        a[2].parse::<usize>().unwrap(),
        a[3].parse::<usize>().unwrap(),
        a[4].parse::<usize>().unwrap(),
    );
    let next = AtomicUsize::new(0);
    let mut img = vec![0u8; w * h * 4 * fr];
    let rows: Vec<std::sync::Mutex<&mut [u8]>> =
        img.chunks_mut(w * 4).map(std::sync::Mutex::new).collect();
    let (pivot, cy, span, tilt) = if case {
        (V(0., 0., -4.6), 2.0, 62., 0.13f32)
    } else {
        (V(5.2, 0., -4.0), -6.75, 33.6, 0.)
    };
    let (ts, tc) = tilt.sin_cos();
    let far = if case { 420. } else { 150. };
    let px = span / h as f32;
    std::thread::scope(|s| {
        for _ in 0..std::env::var("THREADS").map_or(4, |t| t.parse().unwrap()) {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= h * fr {
                    break;
                }
                let (f, y) = (i / h, i % h);
                let th = f as f32 / fr as f32 * std::f32::consts::TAU;
                let (sn, cs) = th.sin_cos();
                let mut row = rows[i].lock().unwrap();
                for x in 0..w {
                    let mut acc = V(0., 0., 0.);
                    let mut cov = 0.;
                    for j in 0..aa * aa {
                        let ox = ((j % aa) as f32 + 0.5) / aa as f32;
                        let oy = ((j / aa) as f32 + 0.5) / aa as f32;
                        let sx = (x as f32 + ox - w as f32 / 2.) * px;
                        let sy = (h as f32 / 2. - y as f32 - oy) * px;
                        let lift = |d: V| V(d.0, d.1 * tc + d.2 * ts, -d.1 * ts + d.2 * tc);
                        let cam = V(0., 0., far);
                        let rd = lift((V(sx, sy, 0.) - cam).norm());
                        let cam = lift(cam);
                        let ro = roty(cam, -sn, cs) + pivot + V(0., cy, 0.);
                        let rdo = roty(rd, -sn, cs);
                        if let Some(t) = march(ro, rdo, far - 45., far + 45., 200) {
                            let p = ro + rdo * t;
                            let c = shade(
                                p,
                                rdo,
                                map(p).1,
                                (sn, cs),
                                (i * w + x) as u32 * 16 + j as u32,
                            );
                            acc = acc + c;
                            cov += 1.
                        }
                    }
                    if cov > 0. {
                        let g = |v: f32| {
                            let v = v / cov;
                            let v = if v > 0.8 {
                                0.8 + 0.2 * (1. - (-(v - 0.8) / 0.2).exp())
                            } else {
                                v
                            };
                            (v.clamp(0., 1.) * 255. + 0.5) as u8
                        };
                        row[x * 4] = g(acc.0);
                        row[x * 4 + 1] = g(acc.1);
                        row[x * 4 + 2] = g(acc.2);
                        row[x * 4 + 3] = (cov / (aa * aa) as f32 * 255. + 0.5) as u8
                    }
                }
            });
        }
    });
    std::fs::File::create(&a[5])
        .unwrap()
        .write_all(&img)
        .unwrap();
}
