//! CPU port of `figure.wgsl` (platform independent).

#![allow(clippy::needless_range_loop)] // loops mirror the WGSL and index parallel arrays

use crate::figure::{Figure, MAX_GROUPS, Prim, Scene, Stroke, pack_scene};
use glam::{Vec2, Vec3, Vec4, vec2, vec3};

const PRIM_CAPSULE: u32 = 0;
const PRIM_ELLIP: u32 = 1;

const DISC: f32 = 1.0;
const STAR: f32 = 2.0;
const RING: f32 = 3.0;
const LEAF: f32 = 4.0;

const EXTRA: u32 = 1024;
const ON_SKULL: u32 = 65536;
const ON_BODY: u32 = 131072;
const GRP_ACTIVE: u32 = 1;
const GRP_HEAD_ATTACHED: u32 = 2;
const GRP_TIP0_FADE: u32 = 4;
const GRP_TIP1_FADE: u32 = 8;
const GRP_OUTSIDE_SKULL: u32 = 16;
const TINTED: u32 = 1;
const EXTRAS: u32 = 2;
const STICKER_COLOR: Vec3 = Vec3::new(0.965, 0.965, 0.953);

/// Channel order of the rendered premultiplied pixels.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PixelOrder {
    Rgba,
    Bgra,
}

/// Draws a figure in a square image, as premultiplied RGBA.
pub fn render_image(figure: &Figure, origin: Vec2, unit: f32, size: u32) -> Vec<u8> {
    let scene = pack_scene(figure, origin, unit, size as f32, size as f32);
    let mut pixels = vec![0; size as usize * size as usize * 4];
    render_into(&scene, size, &mut pixels, PixelOrder::Rgba);
    pixels
}

/// Draws a figure in the middle of a square image, as large as makes the
/// longer of its sides `fill` pixels.
pub fn render_fitted(figure: &Figure, fill: f32, size: u32) -> Vec<u8> {
    const SIDE: u32 = 512;
    const UNIT: f32 = 3.0;
    let from = vec2(0.5, 0.7) * SIDE as f32;
    let large = render_image(figure, from, UNIT, SIDE);
    let (mut least, mut most) = (Vec2::MAX, Vec2::MIN);
    for (i, pixel) in large.chunks_exact(4).enumerate() {
        if pixel[3] > 24 {
            let at = vec2((i as u32 % SIDE) as f32, (i as u32 / SIDE) as f32);
            least = least.min(at);
            most = most.max(at + Vec2::ONE);
        }
    }
    if least.x >= most.x {
        return render_image(figure, from, UNIT, size);
    }
    let unit = fill * UNIT / (most - least).max_element();
    let middle = ((least + most) / 2.0 - from) / UNIT;
    render_image(figure, Vec2::splat(size as f32 / 2.0) - middle * unit, unit, size)
}

// --- WGSL math helpers -------------------------------------------------------

#[inline]
fn wsign(x: f32) -> f32 {
    if x > 0.0 {
        1.0
    } else if x < 0.0 {
        -1.0
    } else {
        0.0
    }
}

#[inline]
fn mix3(a: Vec3, b: Vec3, t: f32) -> Vec3 {
    a + (b - a) * t
}

#[inline]
fn mix4(a: Vec4, b: Vec4, t: f32) -> Vec4 {
    a + (b - a) * t
}

#[inline]
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn smin(a: f32, b: f32, k: f32) -> f32 {
    if k <= 1.0e-4 {
        return a.min(b);
    }
    let h = (k - (a - b).abs()).max(0.0) / k;
    a.min(b) - h * h * k * 0.25
}

#[inline]
fn vec3_of(v: &[f32; 4]) -> Vec3 {
    vec3(v[0], v[1], v[2])
}

#[inline]
fn vec4_of(v: &[f32; 4]) -> Vec4 {
    Vec4::new(v[0], v[1], v[2], v[3])
}

// --- SDF primitives ----------------------------------------------------------

#[inline]
fn uneven_capsule(p: Vec2, pa: Vec2, pb: Vec2, ra: f32, rb: f32) -> (f32, f32) {
    let ba = pb - pa;
    let l2 = ba.dot(ba);
    if l2 < 1.0e-5 {
        return ((p - pa).length() - ra.max(rb), 0.5);
    }
    let rr = ra - rb;
    let a2 = l2 - rr * rr;
    let il2 = 1.0 / l2;
    let v = p - pa;
    let y = v.dot(ba);
    let t = (y * il2).clamp(0.0, 1.0);
    if a2 <= 1.0e-4 {
        let da = (p - pa).length() - ra;
        let db = (p - pb).length() - rb;
        return if da < db { (da, 0.0) } else { (db, 1.0) };
    }
    let z = y - l2;
    let w = v * l2 - ba * y;
    let x2 = w.dot(w);
    let y2 = y * y * l2;
    let z2 = z * z * l2;
    let k = wsign(rr) * rr * rr * x2;
    if wsign(z) * a2 * z2 > k {
        return ((x2 + z2).sqrt() * il2 - rb, 1.0);
    }
    if wsign(y) * a2 * y2 < k {
        return ((x2 + y2).sqrt() * il2 - ra, 0.0);
    }
    let d = ((x2 * a2 * il2).sqrt() + y * rr) * il2 - ra;
    (d, t)
}

#[inline]
fn rounded_triangle(p: Vec2, p0: Vec2, p1: Vec2, p2: Vec2, r: f32) -> f32 {
    let e0 = p1 - p0;
    let e1 = p2 - p1;
    let e2 = p0 - p2;
    let v0 = p - p0;
    let v1 = p - p1;
    let v2 = p - p2;
    let pq0 = v0 - e0 * (v0.dot(e0) / e0.dot(e0).max(1.0e-5)).clamp(0.0, 1.0);
    let pq1 = v1 - e1 * (v1.dot(e1) / e1.dot(e1).max(1.0e-5)).clamp(0.0, 1.0);
    let pq2 = v2 - e2 * (v2.dot(e2) / e2.dot(e2).max(1.0e-5)).clamp(0.0, 1.0);
    let s = wsign(e0.x * e2.y - e0.y * e2.x);
    let d0 = (pq0.dot(pq0), s * (v0.x * e0.y - v0.y * e0.x));
    let d1 = (pq1.dot(pq1), s * (v1.x * e1.y - v1.y * e1.x));
    let d2 = (pq2.dot(pq2), s * (v2.x * e2.y - v2.y * e2.x));
    let dx = d0.0.min(d1.0).min(d2.0);
    let dy = d0.1.min(d1.1).min(d2.1);
    -dx.sqrt() * wsign(dy) - r
}

#[inline]
fn prim_kind(pr: &Prim) -> u32 {
    let tag = (pr.c[3] + 0.5) as u32;
    (tag >> 4) & 3
}

#[inline]
fn prim_sdf(p: Vec2, pr: &Prim) -> f32 {
    let kind = prim_kind(pr);
    if kind == PRIM_CAPSULE {
        let pad = pr.a[3].max(pr.b[3]) + 24.0;
        let lo = vec2(pr.a[0].min(pr.b[0]) - pad, pr.a[1].min(pr.b[1]) - pad);
        let hi = vec2(pr.a[0].max(pr.b[0]) + pad, pr.a[1].max(pr.b[1]) + pad);
        if p.x < lo.x || p.x > hi.x || p.y < lo.y || p.y > hi.y {
            return 1.0e4;
        }
        return uneven_capsule(p, vec2(pr.a[0], pr.a[1]), vec2(pr.b[0], pr.b[1]), pr.a[3], pr.b[3]).0;
    }
    if kind == PRIM_ELLIP {
        let d = p - vec2(pr.a[0], pr.a[1]);
        if d.x.abs() > pr.a[3] || d.y.abs() > pr.a[3] {
            return 1.0e4;
        }
        let q = pr.b[0] * d.x * d.x + 2.0 * pr.b[1] * d.x * d.y + pr.b[2] * d.y * d.y;
        let gx = pr.b[0] * d.x + pr.b[1] * d.y;
        let gy = pr.b[1] * d.x + pr.b[2] * d.y;
        let gl = vec2(gx, gy).length().max(1.0e-6);
        if q > 1.0e-6 {
            let sq = q.sqrt();
            return (q - sq) / gl;
        }
        return -1.0 / (0.5 * (pr.b[0] + pr.b[2])).max(1.0e-6).sqrt();
    }
    let pad = pr.a[3] + 24.0;
    let lo = vec2(
        pr.a[0].min(pr.b[0]).min(pr.c[0]) - pad,
        pr.a[1].min(pr.b[1]).min(pr.c[1]) - pad,
    );
    let hi = vec2(
        pr.a[0].max(pr.b[0]).max(pr.c[0]) + pad,
        pr.a[1].max(pr.b[1]).max(pr.c[1]) + pad,
    );
    if p.x < lo.x || p.x > hi.x || p.y < lo.y || p.y > hi.y {
        return 1.0e4;
    }
    rounded_triangle(p, vec2(pr.a[0], pr.a[1]), vec2(pr.b[0], pr.b[1]), vec2(pr.c[0], pr.c[1]), pr.a[3])
}

#[inline]
fn prim_depth(p: Vec2, pr: &Prim, soft: f32) -> f32 {
    let kind = prim_kind(pr);
    if kind == PRIM_CAPSULE {
        let rmax = pr.a[3].max(pr.b[3]) + soft;
        let lo = vec2(pr.a[0].min(pr.b[0]) - rmax, pr.a[1].min(pr.b[1]) - rmax);
        let hi = vec2(pr.a[0].max(pr.b[0]) + rmax, pr.a[1].max(pr.b[1]) + rmax);
        if p.x < lo.x || p.x > hi.x || p.y < lo.y || p.y > hi.y {
            return -1.0e5;
        }
        let res = uneven_capsule(p, vec2(pr.a[0], pr.a[1]), vec2(pr.b[0], pr.b[1]), pr.a[3], pr.b[3]);
        if res.0 < soft {
            let c = mix4(vec4_of(&pr.a), vec4_of(&pr.b), res.1);
            let away = (p - vec2(c.x, c.y)).length();
            return c.z + (c.w * c.w - away * away).max(0.0).sqrt();
        }
        return -1.0e5;
    }
    if kind == PRIM_ELLIP {
        let d = p - vec2(pr.a[0], pr.a[1]);
        if d.x.abs() > pr.a[3] || d.y.abs() > pr.a[3] {
            return -1.0e5;
        }
        let q = pr.b[0] * d.x * d.x + 2.0 * pr.b[1] * d.x * d.y + pr.b[2] * d.y * d.y;
        if q < 1.0 + 2.0 * soft * pr.b[0].max(pr.b[2]).sqrt() {
            let b = pr.c[0] * d.x + pr.c[1] * d.y;
            let dz = (-b + ((1.0 - q) * pr.c[2]).max(0.0).sqrt()) * pr.b[3];
            return pr.a[2] + dz;
        }
        return -1.0e5;
    }
    let r = pr.a[3] + soft;
    let lo = vec2(
        pr.a[0].min(pr.b[0]).min(pr.c[0]) - r,
        pr.a[1].min(pr.b[1]).min(pr.c[1]) - r,
    );
    let hi = vec2(
        pr.a[0].max(pr.b[0]).max(pr.c[0]) + r,
        pr.a[1].max(pr.b[1]).max(pr.c[1]) + r,
    );
    if p.x < lo.x || p.x > hi.x || p.y < lo.y || p.y > hi.y {
        return -1.0e5;
    }
    let d = rounded_triangle(p, vec2(pr.a[0], pr.a[1]), vec2(pr.b[0], pr.b[1]), vec2(pr.c[0], pr.c[1]), pr.a[3]);
    if d < soft {
        let v0 = vec2(pr.b[0], pr.b[1]) - vec2(pr.a[0], pr.a[1]);
        let v1 = vec2(pr.c[0], pr.c[1]) - vec2(pr.a[0], pr.a[1]);
        let v2 = p - vec2(pr.a[0], pr.a[1]);
        let denom = v0.x * v1.y - v1.x * v0.y;
        let mut w1 = 0.33f32;
        let mut w2 = 0.33f32;
        if denom.abs() > 1.0e-3 {
            w1 = ((v2.x * v1.y - v1.x * v2.y) / denom).clamp(0.0, 1.0);
            w2 = ((v0.x * v2.y - v2.x * v0.y) / denom).clamp(0.0, 1.0);
        }
        let w0 = (1.0 - w1 - w2).max(0.0);
        let sum = (w0 + w1 + w2).max(1.0e-4);
        let zp = (w0 * pr.a[2] + w1 * pr.b[2] + w2 * pr.c[2]) / sum;
        return zp + (-d * 4.5).max(0.0).sqrt();
    }
    -1.0e5
}

fn hq_depth(scene: &Scene, p: Vec2, exclude_mask: u32, count: usize) -> f32 {
    let mut best = -1.0e5f32;
    for i in 0..count {
        let pr = &scene.prims[i];
        let pid = ((pr.c[3] + 0.5) as u32) & 15;
        if ((1u32 << pid) & exclude_mask) != 0 {
            continue;
        }
        best = best.max(prim_depth(p, pr, 0.0));
    }
    best
}

fn extra_cover(scene: &Scene, p: Vec2, z: f32, unit: f32, count: usize) -> f32 {
    let mut cover = 0.0f32;
    for i in 0..count {
        let pr = &scene.prims[i];
        if (((pr.c[3] + 0.5) as u32) & EXTRA) != 0 && prim_depth(p, pr, 0.6 / unit) > z {
            cover = cover.max((0.5 - prim_sdf(p, pr) * unit).clamp(0.0, 1.0));
        }
    }
    cover
}

// --- Marks -------------------------------------------------------------------

fn tint(scene: &Scene, lane: &LaneData, unit: f32) -> Vec3 {
    let dist = lane.tint_dist;
    let depth = lane.tint_depth;

    let mut near = (0usize, 0usize);
    let mut far = (1.0e5f32, 1.0e5f32);
    for g in 0..16usize {
        if dist[g] < far.0 {
            near.1 = near.0;
            near.0 = g;
            far.1 = far.0;
            far.0 = dist[g];
        } else if dist[g] < far.1 {
            near.1 = g;
            far.1 = dist[g];
        }
    }
    let mut color = mix3(
        vec3_of(&scene.tints[near.1]),
        vec3_of(&scene.tints[near.0]),
        (0.5 + (far.1 - far.0) * unit * 0.5).clamp(0.0, 1.0),
    );

    let mut front = [16usize; 3];
    for n in 0..3 {
        let mut most = -1.0e4f32;
        for g in 0..16usize {
            if depth[g] > most && g != front[0] && g != front[1] {
                most = depth[g];
                front[n] = g;
            }
        }
    }
    for n in (0..3).rev() {
        let g = front[n];
        if g > 15 {
            continue;
        }
        let mut cover = (0.5 - dist[g] * unit).clamp(0.0, 1.0);
        if n < 2 && front[n + 1] < 16 {
            let next = front[n + 1];
            let under = (0.5 - dist[next] * unit).clamp(0.0, 1.0);
            cover *= 1.0 - 0.5 * under * (1.0 - smoothstep(0.0, 0.9, depth[g] - depth[next]));
        }
        color = mix3(color, vec3_of(&scene.tints[g]), cover);
    }
    color
}

fn ground(scene: &Scene, p: Vec2) -> f32 {
    let mut dark = 0.0f32;
    if scene.place[2] > 0.0 && scene.place[3] > 0.0 {
        let g = vec2(
            (p.x - scene.shadow[0]) / scene.place[2],
            (p.y - scene.shadow[1]) / scene.place[3],
        );
        let gd = g.length();
        if gd < 1.38 {
            dark = scene.shadow[2] * (1.0 - smoothstep(0.45, 1.32, gd));
        }
    }
    let pads = (scene.line[3] as i32).clamp(0, 4) as usize;
    for i in 0..pads {
        let g = &scene.pads[i];
        let away = vec2(p.x - g[0], (p.y - g[1]) / 0.52).length() - g[2];
        dark = dark.max(g[3] * (1.0 - smoothstep(-3.0, 3.2, away)));
    }
    dark
}

#[inline]
fn safe_norm(g: Vec2) -> Vec2 {
    let l = g.length();
    if l > 1.0e-5 { g / l } else { vec2(1.0, 0.0) }
}

fn nearest(p: Vec2, s: &Stroke) -> Vec4 {
    let ab = vec2(s.b[0], s.b[1]) - vec2(s.a[0], s.a[1]);
    let long = ab.length().max(1.0e-3);
    let v = p - vec2(s.a[0], s.a[1]);
    let along = v.dot(ab) / long;
    let aside = (v.x * ab.y - v.y * ab.x).abs() / long;
    let taper = s.a[3] - s.b[3];
    let lean = taper / (long * long - taper * taper).max(1.0e-4).sqrt();
    mix4(vec4_of(&s.a), vec4_of(&s.b), ((along - aside * lean) / long).clamp(0.0, 1.0))
}

fn leaf_half(p: Vec2, s: &Stroke, start: f32) -> Vec2 {
    let a = vec3(s.a[0], s.a[1], s.a[2]);
    let ab = vec3(s.b[0], s.b[1], s.b[2]) - a;
    let bend = vec3(s.more[1], s.b[3], s.more[2]);
    let mut t = start + 0.25;
    let ab2 = vec2(ab.x, ab.y);
    let bend2 = vec2(bend.x, bend.y);
    for _ in 0..4 {
        let off = vec2(s.a[0], s.a[1]) + ab2 * t + bend2 * 4.0 * t * (1.0 - t) - p;
        let along = ab2 + bend2 * 4.0 * (1.0 - 2.0 * t);
        let steep = along.dot(along);
        let curve = (steep - 8.0 * off.dot(bend2)).max(0.3 * steep + 1.0e-3);
        t = (t - off.dot(along) / curve).clamp(start, start + 0.5);
    }
    let full = 4.0 * t * (1.0 - t);
    let c = a + ab * t + bend * full;
    vec2((p - vec2(c.x, c.y)).length() - s.a[3] * full.sqrt(), c.z)
}

fn five_points(at: Vec2, r: f32) -> f32 {
    let k1 = vec2(0.809017, -0.587785);
    let k2 = vec2(-k1.x, k1.y);
    let mut p = vec2(at.x.abs(), -at.y);
    p -= k1 * (2.0 * k1.dot(p).max(0.0));
    p -= k2 * (2.0 * k2.dot(p).max(0.0));
    p = vec2(p.x.abs(), p.y - r);
    let ba = 0.5 * vec2(-k1.y, k1.x) - vec2(0.0, 1.0);
    let h = (p.dot(ba) / ba.dot(ba)).clamp(0.0, r);
    (p - ba * h).length() * wsign(p.y * ba.x - p.x * ba.y)
}

fn shape(p: Vec2, s: &Stroke) -> Vec2 {
    if s.more[0] == DISC || s.more[0] == RING {
        let v = p - vec2(s.a[0], s.a[1]);
        let det = s.b[0] * s.b[3] - s.b[1] * s.b[2];
        if det.abs() < 1.0e-3 {
            return vec2(1.0e5, -1.0e5);
        }
        let q = vec2(v.x * s.b[3] - v.y * s.b[2], v.y * s.b[0] - v.x * s.b[1]) / det;
        let l = q.length();
        let slope = vec2(q.x * s.b[3] - q.y * s.b[1], q.y * s.b[0] - q.x * s.b[2]) / (det * l.max(1.0e-3));
        let sd = (l - 1.0) / slope.length().max(1.0e-3);
        let z = s.a[2] + q.dot(vec2(s.more[1], s.more[2]));
        if s.more[0] == RING {
            return vec2(sd.abs() - s.a[3], z);
        }
        return vec2(sd, z);
    }
    if s.more[0] == STAR {
        return vec2(five_points(p - vec2(s.a[0], s.a[1]), s.a[3]), s.a[2]);
    }
    if s.more[0] == LEAF {
        let one = leaf_half(p, s, 0.0);
        let two = leaf_half(p, s, 0.5);
        if one.x.max(two.x) < 0.0 {
            return if two.y > one.y { two } else { one };
        }
        return if two.x < one.x { two } else { one };
    }
    let c = nearest(p, s);
    vec2((p - vec2(c.x, c.y)).length() - c.w, c.z)
}

#[inline]
fn over(under: Vec4, color: Vec3, alpha: f32) -> Vec4 {
    let a = alpha.clamp(0.0, 1.0);
    let lit = color * a;
    Vec4::new(lit.x, lit.y, lit.z, a) + under * (1.0 - a)
}

// --- Fragment shader ---------------------------------------------------------

#[derive(Clone, Copy)]
struct LaneData {
    d_grp: [f32; MAX_GROUPS],
    tint_dist: [f32; 16],
    tint_depth: [f32; 16],
}

impl LaneData {
    fn empty() -> Self {
        Self { d_grp: [1.0e4; MAX_GROUPS], tint_dist: [1.0e4; 16], tint_depth: [-1.0e5; 16] }
    }
}

/// Evaluates every primitive once for a pixel, collecting both the shape-group
/// distances and the colour-group field used by `tint`.
fn groups_at(scene: &Scene, p: Vec2, prim_count: usize, tinted: bool) -> LaneData {
    let mut lane = LaneData::empty();
    let unit = scene.view[0];
    for i in 0..prim_count {
        let pr = &scene.prims[i];
        let d = prim_sdf(p, pr);
        if d > 80.0 {
            continue;
        }
        let tag = (pr.c[3] + 0.5) as u32;
        let pid = ((tag & 15) as usize).min(MAX_GROUPS - 1);
        lane.d_grp[pid] = smin(lane.d_grp[pid], d, scene.group_blend[pid][0]);
        if tinted {
            let g = ((tag >> 6) & 15) as usize;
            lane.tint_dist[g] = lane.tint_dist[g].min(d);
            if d * unit < 0.6 {
                lane.tint_depth[g] = lane.tint_depth[g].max(prim_depth(p, pr, 0.7 / unit));
            }
        }
    }
    lane
}

#[allow(clippy::too_many_arguments)]
fn shade_pixel(
    scene: &Scene,
    p: Vec2,
    lane: &LaneData,
    grads: &[Vec2; MAX_GROUPS],
    prim_count: usize,
    marks: usize,
    all: usize,
    flags: u32,
) -> Vec4 {
    let d_grp = &lane.d_grp;
    let unit = scene.view[0];
    let extras = (flags & EXTRAS) != 0;
    let marks = marks.min(scene.strokes.len());
    let all = all.min(scene.strokes.len());
    let mut out = Vec4::ZERO;

    if prim_count > 0 {
        let d_body = d_grp[0];
        let d_skull = d_grp[1];

        let d_tip = (p - vec2(scene.ears[0], scene.ears[1]))
            .length()
            .min((p - vec2(scene.ears[2], scene.ears[3])).length());
        let tip_soft = smoothstep(4.0, 13.0, d_tip);
        let bonus = 2.6 * tip_soft;

        let mut d_head_att = 1.0e4f32;
        let mut att_k = 0.0f32;
        let mut att_bonus = 0.0f32;
        for g in 2..MAX_GROUPS {
            let gb = &scene.group_blend[g];
            let gf = (gb[3] + 0.5) as u32;
            if (gf & (GRP_ACTIVE | GRP_HEAD_ATTACHED)) == (GRP_ACTIVE | GRP_HEAD_ATTACHED) {
                d_head_att = d_head_att.min(d_grp[g]);
                att_k = att_k.max(gb[1]);
                att_bonus = att_bonus.max(gb[2]);
            }
        }
        let d_he = smin(d_skull, d_head_att, att_k);
        let d_he_out = smin(d_skull, d_head_att, att_k + bonus * att_bonus);

        let g_skull_b = &scene.group_blend[1];
        let mut d_fur = d_body;
        let mut d_out = d_body;
        if ((g_skull_b[3] + 0.5) as u32 & GRP_ACTIVE) != 0 {
            d_fur = smin(d_fur, d_he, g_skull_b[1]);
            d_out = smin(d_out, d_he_out, g_skull_b[1] + bonus * g_skull_b[2]);
        }
        for g in 2..MAX_GROUPS {
            let gb = &scene.group_blend[g];
            let gf = (gb[3] + 0.5) as u32;
            if (gf & GRP_ACTIVE) != 0 && (gf & GRP_HEAD_ATTACHED) == 0 {
                d_fur = smin(d_fur, d_grp[g], gb[1]);
                d_out = smin(d_out, d_grp[g], gb[1] + bonus * gb[2]);
            }
        }

        out.w = ground(scene, p);

        let rim = scene.fur[3];
        out = over(out, Vec3::ZERO, 0.09 * (1.0 - smoothstep(rim + 0.5, rim + 6.4, d_out)));
        out = over(out, STICKER_COLOR, (0.5 - (d_out - rim) * unit).clamp(0.0, 1.0));

        let inside = (0.5 - d_fur * unit).clamp(0.0, 1.0);
        if inside > 0.0 {
            let mut color = vec3(scene.fur[0], scene.fur[1], scene.fur[2]);
            if (flags & TINTED) != 0 {
                color = tint(scene, lane, unit);
            }

            for i in 0..marks {
                let s = &scene.strokes[i];
                let mask = (s.more[3] + 0.5) as u32;
                if s.more[0] == LEAF || mask >= ON_SKULL {
                    let to = shape(p, s);
                    if to.x * unit < 0.6 {
                        let occl = hq_depth(scene, p, mask, prim_count);
                        if to.y + 1.8 > occl {
                            let mut alpha = (0.5 - to.x * unit).clamp(0.0, 1.0) * s.color[3];
                            if (mask & ON_SKULL) != 0 {
                                alpha *= (0.5 - d_skull * unit).clamp(0.0, 1.0);
                            } else if (mask & ON_BODY) != 0 {
                                alpha *= (0.5 - d_body * unit).clamp(0.0, 1.0);
                            }
                            if extras {
                                alpha *= 1.0 - extra_cover(scene, p, to.y + 1.8, unit, prim_count);
                            }
                            color = mix3(color, vec3(s.color[0], s.color[1], s.color[2]), alpha);
                        }
                    }
                }
            }

            let inner_mask = smoothstep(0.9, 2.7, -d_fur);
            if inner_mask > 0.02 {
                let stroke_half = 0.66;
                for g in 0..MAX_GROUPS {
                    let gc = &scene.group_crease[g];
                    if gc[0] <= 0.005 {
                        continue;
                    }
                    let dg = d_grp[g];
                    if dg.abs() >= stroke_half + 1.0 {
                        continue;
                    }
                    let gf = (scene.group_blend[g][3] + 0.5) as u32;
                    if (gf & GRP_OUTSIDE_SKULL) != 0 && d_skull <= -1.5 {
                        continue;
                    }
                    let mut tip_fade = 1.0f32;
                    if (gf & GRP_TIP0_FADE) != 0 {
                        tip_fade = smoothstep(5.0, 13.0, (p - vec2(scene.ears[0], scene.ears[1])).length());
                    } else if (gf & GRP_TIP1_FADE) != 0 {
                        tip_fade = smoothstep(5.0, 13.0, (p - vec2(scene.ears[2], scene.ears[3])).length());
                    }
                    if tip_fade <= 0.02 {
                        continue;
                    }
                    let n = safe_norm(grads[g]);
                    let bit = 1u32 << g;
                    let z_self = hq_depth(scene, p - n * 0.5, !bit, prim_count);
                    let other_mask = (gc[3] + 0.5) as u32;
                    let z_other = hq_depth(scene, p + n * 0.8, other_mask, prim_count);
                    let step = smoothstep(gc[1], gc[2], z_self - z_other);
                    if step > 0.05 && z_other > -1.0e4 {
                        let la = (0.5 + (stroke_half - dg.abs()) * unit).clamp(0.0, 1.0);
                        color = mix3(
                            color,
                            vec3(scene.line[0], scene.line[1], scene.line[2]),
                            la * step * tip_fade * inner_mask * gc[0],
                        );
                    }
                }
            }

            for i in 0..marks {
                let s = &scene.strokes[i];
                let mask = (s.more[3] + 0.5) as u32;
                if s.more[0] != LEAF && mask < ON_SKULL {
                    let to = shape(p, s);
                    if to.x * unit < 0.6 {
                        let mut visible = true;
                        if mask != 0 {
                            let occl = hq_depth(scene, p, mask, prim_count);
                            visible = to.y + 1.6 > occl;
                        }
                        if visible {
                            let mut alpha = (0.5 - to.x * unit).clamp(0.0, 1.0) * s.color[3];
                            if extras {
                                alpha *= 1.0 - extra_cover(scene, p, to.y + 1.6, unit, prim_count);
                            }
                            color = mix3(color, vec3(s.color[0], s.color[1], s.color[2]), alpha);
                        }
                    }
                }
            }

            out = over(out, color, inside);
        }
    }

    for i in marks..all {
        let s = &scene.strokes[i];
        out = over(
            out,
            vec3(s.color[0], s.color[1], s.color[2]),
            (0.5 - shape(p, s).x * unit).clamp(0.0, 1.0) * s.color[3],
        );
    }
    out
}

// --- Rasterizer --------------------------------------------------------------

pub(super) fn render_into(scene: &Scene, size: u32, out: &mut [u8], order: PixelOrder) {
    let side = size as usize;
    let threads = if side >= 120 {
        std::thread::available_parallelism().map_or(1, |n| n.get()).min(8)
    } else {
        1
    };
    render_with_threads(scene, size, out, order, threads);
}

fn render_with_threads(scene: &Scene, size: u32, out: &mut [u8], order: PixelOrder, threads: usize) {
    match order {
        PixelOrder::Rgba => render_format::<false>(scene, size, out, threads),
        PixelOrder::Bgra => render_format::<true>(scene, size, out, threads),
    }
}

fn render_format<const BGRA: bool>(scene: &Scene, size: u32, out: &mut [u8], threads: usize) {
    let side = size as usize;
    let total = side * side * 4;
    if out.len() != total || size == 0 {
        return;
    }
    out.fill(0);
    let unit = scene.view[0];
    let prim_count = (scene.view[1] as usize).min(scene.prims.len());
    let marks = scene.view[2] as usize;
    let all = scene.view[3] as usize;
    let flags = (scene.screen[3] + 0.5) as u32;

    let x0 = scene.bounds[0] * unit + scene.place[0];
    let x1 = scene.bounds[2] * unit + scene.place[0];
    let y0 = scene.bounds[1] * unit + scene.place[1];
    let y1 = scene.bounds[3] * unit + scene.place[1];
    if !(x1 > x0 && y1 > y0) {
        return;
    }

    let qrows = side.div_ceil(2);
    let threads = threads.max(1);
    if threads == 1 {
        render_band::<BGRA>(scene, size, 0, qrows, 0, x0, x1, y0, y1, prim_count, marks, all, flags, out);
        return;
    }

    let band_rows = qrows.div_ceil(threads);
    let mut jobs: Vec<(usize, usize, usize, &mut [u8])> = Vec::new();
    let mut rest = out;
    let mut qy = 0;
    while qy < qrows {
        let end = (qy + band_rows).min(qrows);
        let py0 = qy * 2;
        let py1 = (end * 2).min(side);
        let len = (py1 - py0) * side * 4;
        let (band, tail) = rest.split_at_mut(len);
        rest = tail;
        jobs.push((qy, end, py0, band));
        qy = end;
    }
    let last = jobs.pop().expect("at least one band");
    std::thread::scope(|scope| {
        for (qy0, qy1, py0, band) in jobs {
            scope.spawn(move || {
                render_band::<BGRA>(
                    scene, size, qy0, qy1, py0, x0, x1, y0, y1, prim_count, marks, all, flags, band,
                );
            });
        }
        let (qy0, qy1, py0, band) = last;
        render_band::<BGRA>(scene, size, qy0, qy1, py0, x0, x1, y0, y1, prim_count, marks, all, flags, band);
    });
}

#[allow(clippy::too_many_arguments)]
fn render_band<const BGRA: bool>(
    scene: &Scene,
    size: u32,
    qy_start: usize,
    qy_end: usize,
    py_start: usize,
    x0: f32,
    x1: f32,
    y0: f32,
    y1: f32,
    prim_count: usize,
    marks: usize,
    all: usize,
    flags: u32,
    out: &mut [u8],
) {
    let side = size as usize;
    let row_bytes = side * 4;
    let qcols = side.div_ceil(2);
    let place = vec2(scene.place[0], scene.place[1]);
    let unit = scene.view[0];
    let inv_unit = if unit != 0.0 { 1.0 / unit } else { 0.0 };

    for qy in qy_start..qy_end {
        let cy0 = (qy * 2) as f32 + 0.5;
        let cy1 = (qy * 2 + 1) as f32 + 0.5;
        if cy1 < y0 || cy0 > y1 {
            continue;
        }
        for qx in 0..qcols {
            let cx0 = (qx * 2) as f32 + 0.5;
            let cx1 = (qx * 2 + 1) as f32 + 0.5;
            if cx1 < x0 || cx0 > x1 {
                continue;
            }
            let mut lanes = [LaneData::empty(); 4];
            if prim_count > 0 {
                let tinted = (flags & TINTED) != 0;
                for lane in 0..4 {
                    let px = qx * 2 + (lane & 1);
                    let py = qy * 2 + (lane >> 1);
                    if px < side && py < side {
                        let at = vec2(px as f32 + 0.5, py as f32 + 0.5);
                        let p = (at - place) * inv_unit;
                        lanes[lane] = groups_at(scene, p, prim_count, tinted);
                    }
                }
            }
            let mut grads = [vec2(1.0, 0.0); MAX_GROUPS];
            for lane in 0..4 {
                let dx = lane & 1;
                let dy = lane >> 1;
                let px = qx * 2 + dx;
                let py = qy * 2 + dy;
                if px >= side || py >= side {
                    continue;
                }
                let cx = px as f32 + 0.5;
                let cy = py as f32 + 0.5;
                if cx < x0 || cx > x1 || cy < y0 || cy > y1 {
                    continue;
                }
                if prim_count > 0 {
                    for g in 0..MAX_GROUPS {
                        if scene.group_crease[g][0] > 0.005 {
                            let ddx = lanes[dy * 2 + 1].d_grp[g] - lanes[dy * 2].d_grp[g];
                            let ddy = lanes[2 + dx].d_grp[g] - lanes[dx].d_grp[g];
                            grads[g] = vec2(ddx, ddy);
                        }
                    }
                }
                let at = vec2(cx, cy);
                let p = (at - place) * inv_unit;
                let color = shade_pixel(scene, p, &lanes[lane], &grads, prim_count, marks, all, flags);
                let row = py - py_start;
                let at_byte = row * row_bytes + px * 4;
                if at_byte + 4 <= out.len() {
                    let to = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                    let (r, g, b, a) = (to(color.x), to(color.y), to(color.z), to(color.w));
                    if BGRA {
                        out[at_byte] = b;
                        out[at_byte + 1] = g;
                        out[at_byte + 2] = r;
                    } else {
                        out[at_byte] = r;
                        out[at_byte + 1] = g;
                        out[at_byte + 2] = b;
                    }
                    out[at_byte + 3] = a;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{cat::Cat, figure::ANCHOR, pet::Pet};

    #[test]
    fn software_renderer_draws_a_pet() {
        let pet = Pet::built_in("black").unwrap();
        let cat = Cat::new(Vec2::ZERO);
        let figure = pet.figure(&cat);
        let size = 128;
        let image = render_image(&figure, ANCHOR * 2.0, 2.0, size);
        assert_eq!(image.len(), (size * size * 4) as usize);
        let pixel = |x: u32, y: u32| &image[((y * size + x) * 4) as usize..((y * size + x) * 4 + 4) as usize];
        assert_eq!(pixel(0, 0)[3], 0);
        assert_eq!(pixel(size - 1, 0)[3], 0);
        let painted = image.chunks_exact(4).filter(|p| p[3] > 0).count();
        assert!(painted > 500, "only {painted} pixels were painted");
        let again = render_image(&figure, ANCHOR * 2.0, 2.0, size);
        assert_eq!(image, again);
    }

    #[test]
    fn software_renderer_fits_an_icon() {
        let pet = Pet::built_in("orange").unwrap();
        let image = render_fitted(&pet.icon(), 52.0, 64);
        assert_eq!(image.len(), 64 * 64 * 4);
        assert!(image.chunks_exact(4).any(|p| p[3] > 0));
        assert_eq!(&image[..4], &[0, 0, 0, 0]);
    }

    #[test]
    fn bgra_writes_swapped_channels() {
        let pet = Pet::built_in("black").unwrap();
        let cat = Cat::new(Vec2::ZERO);
        let figure = pet.figure(&cat);
        let size = 64;
        let scene = pack_scene(&figure, ANCHOR * 2.0, 2.0, size as f32, size as f32);
        let mut rgba = vec![0u8; (size * size * 4) as usize];
        let mut bgra = vec![0u8; rgba.len()];
        render_with_threads(&scene, size, &mut rgba, PixelOrder::Rgba, 1);
        render_with_threads(&scene, size, &mut bgra, PixelOrder::Bgra, 4);
        for (r, b) in rgba.chunks_exact(4).zip(bgra.chunks_exact(4)) {
            assert_eq!((r[0], r[1], r[2], r[3]), (b[2], b[1], b[0], b[3]));
        }
    }

    #[test]
    fn software_renderer_draws_screen_marks() {
        let image = render_image(&Figure::dot(), Vec2::splat(8.0), 1.0, 16);
        assert!(image.chunks_exact(4).any(|p| p[3] > 0));
        assert_eq!(&image[..4], &[0, 0, 0, 0]);
    }
}
