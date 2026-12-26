// 1:1 WebGL2 (GLSL ES 3.00) port of src/figure.wgsl.
// Reads the exact 15,936-byte Scene struct packed by cat-cursor-wasm.

export const SCENE_BYTE_LENGTH = 15936;

export const FIGURE_VERTEX_SHADER = `#version 300 es
precision highp float;
precision highp int;

struct Prim {
  vec4 a;
  vec4 b;
  vec4 c;
};

struct Stroke {
  vec4 a;
  vec4 b;
  vec4 color;
  vec4 more;
};

layout(std140) uniform SceneBlock {
  vec4 view;
  vec4 place;
  vec4 shadow;
  vec4 fur;
  vec4 line;
  vec4 ears;
  vec4 bounds;
  vec4 screen;
  vec4 tints[16];
  vec4 pads[4];
  vec4 group_blend[12];
  vec4 group_crease[12];
  Prim prims[80];
  Stroke strokes[176];
} scene;

void main() {
  bool hi_x = gl_VertexID == 1 || gl_VertexID == 3 || gl_VertexID == 4;
  bool hi_y = gl_VertexID == 2 || gl_VertexID == 4 || gl_VertexID == 5;
  vec2 c = vec2(
    hi_x ? scene.bounds.z : scene.bounds.x,
    hi_y ? scene.bounds.w : scene.bounds.y
  );
  vec2 at = c * scene.view.x + scene.place.xy;
  vec2 ndc = vec2(at.x * scene.screen.x * 2.0 - 1.0, 1.0 - at.y * scene.screen.y * 2.0);
  gl_Position = vec4(ndc, 0.0, 1.0);
}
`;

export const FIGURE_FRAGMENT_SHADER = `#version 300 es
precision highp float;
precision highp int;

struct Prim {
  vec4 a;
  vec4 b;
  vec4 c;
};

struct Stroke {
  vec4 a;
  vec4 b;
  vec4 color;
  vec4 more;
};

layout(std140) uniform SceneBlock {
  vec4 view;
  vec4 place;
  vec4 shadow;
  vec4 fur;
  vec4 line;
  vec4 ears;
  vec4 bounds;
  vec4 screen;
  vec4 tints[16];
  vec4 pads[4];
  vec4 group_blend[12];
  vec4 group_crease[12];
  Prim prims[80];
  Stroke strokes[176];
} scene;

uniform float u_height;    // render target pixel height for top-down coordinate parity with WGSL

out vec4 fragColor;

const uint PRIM_CAPSULE = 0u;
const uint PRIM_ELLIP = 1u;
const uint PRIM_TRI = 2u;

const float DISC = 1.0;
const float STAR = 2.0;
const float RING = 3.0;
const float LEAF = 4.0;

const uint MAX_GROUPS = 12u;
const uint PART_BODY = 0u;
const uint PART_SKULL = 1u;

const uint GRP_ACTIVE = 1u;
const uint GRP_HEAD_ATTACHED = 2u;
const uint GRP_TIP0_FADE = 4u;
const uint GRP_TIP1_FADE = 8u;
const uint GRP_OUTSIDE_SKULL = 16u;

const uint TINTED = 1u;
const uint EXTRAS = 2u;

const uint EXTRA = 1024u;
const uint ON_SKULL = 65536u;
const uint ON_BODY = 131072u;

const vec3 STICKER_COLOR = vec3(0.965, 0.965, 0.953);

float smin(float a, float b, float k) {
  if (k <= 1.0e-4) {
    return min(a, b);
  }
  float h = max(k - abs(a - b), 0.0) / k;
  return min(a, b) - h * h * k * 0.25;
}

vec2 uneven_capsule(vec2 p, vec2 pa, vec2 pb, float ra, float rb) {
  vec2 ba = pb - pa;
  float l2 = dot(ba, ba);
  if (l2 < 1.0e-5) {
    return vec2(length(p - pa) - max(ra, rb), 0.5);
  }
  float rr = ra - rb;
  float a2 = l2 - rr * rr;
  float il2 = 1.0 / l2;
  vec2 v = p - pa;
  float y = dot(v, ba);
  float t = clamp(y * il2, 0.0, 1.0);
  if (a2 <= 1.0e-4) {
    float da = length(p - pa) - ra;
    float db = length(p - pb) - rb;
    return da < db ? vec2(da, 0.0) : vec2(db, 1.0);
  }
  float z = y - l2;
  vec2 w = v * l2 - ba * y;
  float x2 = dot(w, w);
  float y2 = y * y * l2;
  float z2 = z * z * l2;
  float k = sign(rr) * rr * rr * x2;
  if (sign(z) * a2 * z2 > k) {
    return vec2(sqrt(x2 + z2) * il2 - rb, 1.0);
  }
  if (sign(y) * a2 * y2 < k) {
    return vec2(sqrt(x2 + y2) * il2 - ra, 0.0);
  }
  float d = (sqrt(x2 * a2 * il2) + y * rr) * il2 - ra;
  return vec2(d, t);
}

float rounded_triangle(vec2 p, vec2 p0, vec2 p1, vec2 p2, float r) {
  vec2 e0 = p1 - p0;
  vec2 e1 = p2 - p1;
  vec2 e2 = p0 - p2;
  vec2 v0 = p - p0;
  vec2 v1 = p - p1;
  vec2 v2 = p - p2;
  vec2 pq0 = v0 - e0 * clamp(dot(v0, e0) / max(dot(e0, e0), 1.0e-5), 0.0, 1.0);
  vec2 pq1 = v1 - e1 * clamp(dot(v1, e1) / max(dot(e1, e1), 1.0e-5), 0.0, 1.0);
  vec2 pq2 = v2 - e2 * clamp(dot(v2, e2) / max(dot(e2, e2), 1.0e-5), 0.0, 1.0);
  float s = sign(e0.x * e2.y - e0.y * e2.x);
  vec2 d0 = vec2(dot(pq0, pq0), s * (v0.x * e0.y - v0.y * e0.x));
  vec2 d1 = vec2(dot(pq1, pq1), s * (v1.x * e1.y - v1.y * e1.x));
  vec2 d2 = vec2(dot(pq2, pq2), s * (v2.x * e2.y - v2.y * e2.x));
  vec2 d = min(min(d0, d1), d2);
  return -sqrt(d.x) * sign(d.y) - r;
}

float prim_sdf(vec2 p, Prim pr) {
  uint tag = uint(pr.c.w + 0.5);
  uint kind = (tag >> 4u) & 3u;
  if (kind == PRIM_CAPSULE) {
    float pad = max(pr.a.w, pr.b.w) + 24.0;
    vec2 lo = min(pr.a.xy, pr.b.xy) - pad;
    vec2 hi = max(pr.a.xy, pr.b.xy) + pad;
    if (p.x < lo.x || p.x > hi.x || p.y < lo.y || p.y > hi.y) {
      return 1.0e4;
    }
    return uneven_capsule(p, pr.a.xy, pr.b.xy, pr.a.w, pr.b.w).x;
  }
  if (kind == PRIM_ELLIP) {
    vec2 d = p - pr.a.xy;
    if (abs(d.x) > pr.a.w || abs(d.y) > pr.a.w) {
      return 1.0e4;
    }
    float q = pr.b.x * d.x * d.x + 2.0 * pr.b.y * d.x * d.y + pr.b.z * d.y * d.y;
    float gx = pr.b.x * d.x + pr.b.y * d.y;
    float gy = pr.b.y * d.x + pr.b.z * d.y;
    float gl = max(length(vec2(gx, gy)), 1.0e-6);
    if (q > 1.0e-6) {
      float sq = sqrt(q);
      return (q - sq) / gl;
    }
    return -1.0 / sqrt(max(0.5 * (pr.b.x + pr.b.z), 1.0e-6));
  }
  float pad = pr.a.w + 24.0;
  vec2 lo = min(min(pr.a.xy, pr.b.xy), pr.c.xy) - pad;
  vec2 hi = max(max(pr.a.xy, pr.b.xy), pr.c.xy) + pad;
  if (p.x < lo.x || p.x > hi.x || p.y < lo.y || p.y > hi.y) {
    return 1.0e4;
  }
  return rounded_triangle(p, pr.a.xy, pr.b.xy, pr.c.xy, pr.a.w);
}

float prim_depth(vec2 p, Prim pr, float soft) {
  uint tag = uint(pr.c.w + 0.5);
  uint kind = (tag >> 4u) & 3u;
  if (kind == PRIM_CAPSULE) {
    float rmax = max(pr.a.w, pr.b.w) + soft;
    vec2 lo = min(pr.a.xy, pr.b.xy) - rmax;
    vec2 hi = max(pr.a.xy, pr.b.xy) + rmax;
    if (p.x < lo.x || p.x > hi.x || p.y < lo.y || p.y > hi.y) {
      return -1.0e5;
    }
    vec2 res = uneven_capsule(p, pr.a.xy, pr.b.xy, pr.a.w, pr.b.w);
    if (res.x < soft) {
      vec4 c = mix(pr.a, pr.b, res.y);
      float away = length(p - c.xy);
      return c.z + sqrt(max(c.w * c.w - away * away, 0.0));
    }
    return -1.0e5;
  }
  if (kind == PRIM_ELLIP) {
    vec2 d = p - pr.a.xy;
    if (abs(d.x) > pr.a.w || abs(d.y) > pr.a.w) {
      return -1.0e5;
    }
    float q = pr.b.x * d.x * d.x + 2.0 * pr.b.y * d.x * d.y + pr.b.z * d.y * d.y;
    if (q < 1.0 + 2.0 * soft * sqrt(max(pr.b.x, pr.b.z))) {
      float b = pr.c.x * d.x + pr.c.y * d.y;
      float dz = (-b + sqrt(max((1.0 - q) * pr.c.z, 0.0))) * pr.b.w;
      return pr.a.z + dz;
    }
    return -1.0e5;
  }
  float r = pr.a.w + soft;
  vec2 lo = min(min(pr.a.xy, pr.b.xy), pr.c.xy) - r;
  vec2 hi = max(max(pr.a.xy, pr.b.xy), pr.c.xy) + r;
  if (p.x < lo.x || p.x > hi.x || p.y < lo.y || p.y > hi.y) {
    return -1.0e5;
  }
  float d = rounded_triangle(p, pr.a.xy, pr.b.xy, pr.c.xy, pr.a.w);
  if (d < soft) {
    vec2 v0 = pr.b.xy - pr.a.xy;
    vec2 v1 = pr.c.xy - pr.a.xy;
    vec2 v2 = p - pr.a.xy;
    float denom = v0.x * v1.y - v1.x * v0.y;
    float w1 = 0.33;
    float w2 = 0.33;
    if (abs(denom) > 1.0e-3) {
      w1 = clamp((v2.x * v1.y - v1.x * v2.y) / denom, 0.0, 1.0);
      w2 = clamp((v0.x * v2.y - v2.x * v0.y) / denom, 0.0, 1.0);
    }
    float w0 = max(1.0 - w1 - w2, 0.0);
    float sum = max(w0 + w1 + w2, 1.0e-4);
    float zp = (w0 * pr.a.z + w1 * pr.b.z + w2 * pr.c.z) / sum;
    return zp + sqrt(max(-d * 4.5, 0.0));
  }
  return -1.0e5;
}

float hq_depth(vec2 p, uint exclude_mask, int count) {
  float best = -1.0e5;
  for (int i = 0; i < 80; i++) {
    if (i >= count) break;
    Prim pr = scene.prims[i];
    uint pid = uint(pr.c.w + 0.5) & 15u;
    if (((1u << pid) & exclude_mask) != 0u) {
      continue;
    }
    best = max(best, prim_depth(p, pr, 0.0));
  }
  return best;
}

float extra_cover(vec2 p, float z, float unit, int count) {
  float cover = 0.0;
  for (int i = 0; i < 80; i++) {
    if (i >= count) break;
    Prim pr = scene.prims[i];
    if ((uint(pr.c.w + 0.5) & EXTRA) != 0u && prim_depth(p, pr, 0.6 / unit) > z) {
      cover = max(cover, clamp(0.5 - prim_sdf(p, pr) * unit, 0.0, 1.0));
    }
  }
  return cover;
}

vec3 tint(vec2 p, float unit, int count) {
  float dist[16];
  float depth[16];
  for (int g = 0; g < 16; g++) {
    dist[g] = 1.0e4;
    depth[g] = -1.0e5;
  }
  for (int i = 0; i < 80; i++) {
    if (i >= count) break;
    Prim pr = scene.prims[i];
    int g = int((uint(pr.c.w + 0.5) >> 6u) & 15u);
    float d = prim_sdf(p, pr);
    dist[g] = min(dist[g], d);
    if (d * unit < 0.6) {
      depth[g] = max(depth[g], prim_depth(p, pr, 0.7 / unit));
    }
  }

  ivec2 near_g = ivec2(0, 0);
  vec2 far_d = vec2(1.0e5, 1.0e5);
  for (int g = 0; g < 16; g++) {
    if (dist[g] < far_d.x) {
      near_g = ivec2(g, near_g.x);
      far_d = vec2(dist[g], far_d.x);
    } else if (dist[g] < far_d.y) {
      near_g.y = g;
      far_d.y = dist[g];
    }
  }
  vec3 color = mix(
    scene.tints[near_g.y].rgb,
    scene.tints[near_g.x].rgb,
    clamp(0.5 + (far_d.y - far_d.x) * unit * 0.5, 0.0, 1.0)
  );

  int front[3];
  front[0] = 16;
  front[1] = 16;
  front[2] = 16;
  for (int n = 0; n < 3; n++) {
    float most = -1.0e4;
    for (int g = 0; g < 16; g++) {
      if (depth[g] > most && g != front[0] && g != front[1]) {
        most = depth[g];
        front[n] = g;
      }
    }
  }
  for (int n = 2; n >= 0; n--) {
    int g = front[n];
    if (g > 15) continue;
    float cover = clamp(0.5 - dist[g] * unit, 0.0, 1.0);
    if (n < 2 && front[n + 1] < 16) {
      int next = front[n + 1];
      float under = clamp(0.5 - dist[next] * unit, 0.0, 1.0);
      cover *= 1.0 - 0.5 * under * (1.0 - smoothstep(0.0, 0.9, depth[g] - depth[next]));
    }
    color = mix(color, scene.tints[g].rgb, cover);
  }
  return color;
}

float ground_shadow(vec2 p) {
  float dark = 0.0;
  if (scene.place.z > 0.0 && scene.place.w > 0.0) {
    vec2 g = (p - scene.shadow.xy) / scene.place.zw;
    float gd = length(g);
    if (gd < 1.38) {
      dark = scene.shadow.z * (1.0 - smoothstep(0.45, 1.32, gd));
    }
  }
  int pads = int(scene.line.w + 0.5);
  for (int i = 0; i < 4; i++) {
    if (i >= pads) break;
    vec4 g = scene.pads[i];
    float away = length(vec2(p.x - g.x, (p.y - g.y) / 0.52)) - g.z;
    dark = max(dark, g.w * (1.0 - smoothstep(-3.0, 3.2, away)));
  }
  return dark;
}

vec2 safe_norm(vec2 g) {
  float l = length(g);
  return l > 1.0e-5 ? g / l : vec2(1.0, 0.0);
}

vec4 nearest_pt(vec2 p, Stroke s) {
  vec2 ab = s.b.xy - s.a.xy;
  float len = max(length(ab), 1.0e-3);
  vec2 v = p - s.a.xy;
  float along = dot(v, ab) / len;
  float aside = abs(v.x * ab.y - v.y * ab.x) / len;
  float taper = s.a.w - s.b.w;
  float lean = taper / sqrt(max(len * len - taper * taper, 1.0e-4));
  return mix(s.a, s.b, clamp((along - aside * lean) / len, 0.0, 1.0));
}

vec2 leaf_half(vec2 p, Stroke s, float start_t) {
  vec3 ab = s.b.xyz - s.a.xyz;
  vec3 bend = vec3(s.more.y, s.b.w, s.more.z);
  float t = start_t + 0.25;
  for (int i = 0; i < 4; i++) {
    vec2 off = s.a.xy + ab.xy * t + bend.xy * 4.0 * t * (1.0 - t) - p;
    vec2 along = ab.xy + bend.xy * 4.0 * (1.0 - 2.0 * t);
    float steep = dot(along, along);
    float curve = max(steep - 8.0 * dot(off, bend.xy), 0.3 * steep + 1.0e-3);
    t = clamp(t - dot(off, along) / curve, start_t, start_t + 0.5);
  }
  float full = 4.0 * t * (1.0 - t);
  vec3 c = s.a.xyz + ab * t + bend * full;
  return vec2(length(p - c.xy) - s.a.w * sqrt(max(full, 0.0)), c.z);
}

float five_points(vec2 at, float r) {
  vec2 k1 = vec2(0.809017, -0.587785);
  vec2 k2 = vec2(-k1.x, k1.y);
  vec2 p = vec2(abs(at.x), -at.y);
  p -= 2.0 * max(dot(k1, p), 0.0) * k1;
  p -= 2.0 * max(dot(k2, p), 0.0) * k2;
  p = vec2(abs(p.x), p.y - r);
  vec2 ba = 0.5 * vec2(-k1.y, k1.x) - vec2(0.0, 1.0);
  float h = clamp(dot(p, ba) / dot(ba, ba), 0.0, r);
  return length(p - ba * h) * sign(p.y * ba.x - p.x * ba.y);
}

vec2 stroke_shape(vec2 p, Stroke s) {
  if (s.more.x == DISC || s.more.x == RING) {
    vec2 v = p - s.a.xy;
    float det = s.b.x * s.b.w - s.b.y * s.b.z;
    if (abs(det) < 1.0e-3) {
      return vec2(1.0e5, -1.0e5);
    }
    vec2 q = vec2(v.x * s.b.w - v.y * s.b.z, v.y * s.b.x - v.x * s.b.y) / det;
    float l = length(q);
    vec2 slope = vec2(q.x * s.b.w - q.y * s.b.y, q.y * s.b.x - q.x * s.b.z) / (det * max(l, 1.0e-3));
    float sd = (l - 1.0) / max(length(slope), 1.0e-3);
    float z = s.a.z + dot(q, s.more.yz);
    if (s.more.x == RING) {
      return vec2(abs(sd) - s.a.w, z);
    }
    return vec2(sd, z);
  }
  if (s.more.x == STAR) {
    return vec2(five_points(p - s.a.xy, s.a.w), s.a.z);
  }
  if (s.more.x == LEAF) {
    vec2 one = leaf_half(p, s, 0.0);
    vec2 two = leaf_half(p, s, 0.5);
    if (max(one.x, two.x) < 0.0) {
      return two.y > one.y ? two : one;
    }
    return two.x < one.x ? two : one;
  }
  vec4 c = nearest_pt(p, s);
  return vec2(length(p - c.xy) - c.w, c.z);
}

vec4 blend_over(vec4 under, vec3 color, float alpha) {
  float a = clamp(alpha, 0.0, 1.0);
  return vec4(color * a, a) + under * (1.0 - a);
}

void main() {
  float unit = scene.view.x;
  vec2 at = vec2(gl_FragCoord.x, u_height - gl_FragCoord.y);
  vec2 p = (at - scene.place.xy) / unit;
  int prim_count = int(scene.view.y + 0.5);
  int marks = int(scene.view.z + 0.5);
  int all_strokes = int(scene.view.w + 0.5);
  uint flags = uint(scene.screen.w + 0.5);
  bool extras = (flags & EXTRAS) != 0u;

  vec4 out_col = vec4(0.0);

  if (prim_count > 0) {
    float d_grp[12];
    for (int g = 0; g < 12; g++) {
      d_grp[g] = 1.0e4;
    }

    for (int i = 0; i < 80; i++) {
      if (i >= prim_count) break;
      Prim pr = scene.prims[i];
      float d = prim_sdf(p, pr);
      if (d > 80.0) continue;
      int pid = min(int(uint(pr.c.w + 0.5) & 15u), 11);
      d_grp[pid] = smin(d_grp[pid], d, scene.group_blend[pid].x);
    }

    // Flip dFdy sign because WebGL gl_FragCoord.y runs upward while cat coordinates run downward.
    vec2 grads[12];
    for (int g = 0; g < 12; g++) {
      if (scene.group_crease[g].x > 0.005) {
        float dg = d_grp[g];
        grads[g] = vec2(dFdx(dg), -dFdy(dg));
      } else {
        grads[g] = vec2(1.0, 0.0);
      }
    }

    float d_body = d_grp[0];
    float d_skull = d_grp[1];

    float d_tip = min(length(p - scene.ears.xy), length(p - scene.ears.zw));
    float tip_soft = smoothstep(4.0, 13.0, d_tip);
    float bonus = 2.6 * tip_soft;

    float d_head_att = 1.0e4;
    float att_k = 0.0;
    float att_bonus = 0.0;
    for (int g = 2; g < 12; g++) {
      vec4 gb = scene.group_blend[g];
      uint gf = uint(gb.w + 0.5);
      if ((gf & (GRP_ACTIVE | GRP_HEAD_ATTACHED)) == (GRP_ACTIVE | GRP_HEAD_ATTACHED)) {
        d_head_att = min(d_head_att, d_grp[g]);
        att_k = max(att_k, gb.y);
        att_bonus = max(att_bonus, gb.z);
      }
    }
    float d_he = smin(d_skull, d_head_att, att_k);
    float d_he_out = smin(d_skull, d_head_att, att_k + bonus * att_bonus);

    vec4 g_skull_b = scene.group_blend[1];
    float d_fur = d_body;
    float d_out = d_body;
    if ((uint(g_skull_b.w + 0.5) & GRP_ACTIVE) != 0u) {
      d_fur = smin(d_fur, d_he, g_skull_b.y);
      d_out = smin(d_out, d_he_out, g_skull_b.y + bonus * g_skull_b.z);
    }
    for (int g = 2; g < 12; g++) {
      vec4 gb = scene.group_blend[g];
      uint gf = uint(gb.w + 0.5);
      if ((gf & GRP_ACTIVE) != 0u && (gf & GRP_HEAD_ATTACHED) == 0u) {
        d_fur = smin(d_fur, d_grp[g], gb.y);
        d_out = smin(d_out, d_grp[g], gb.y + bonus * gb.z);
      }
    }

    out_col.a = ground_shadow(p);

    float rim = scene.fur.w;
    out_col = blend_over(out_col, vec3(0.0), 0.09 * (1.0 - smoothstep(rim + 0.5, rim + 6.4, d_out)));
    out_col = blend_over(out_col, STICKER_COLOR, clamp(0.5 - (d_out - rim) * unit, 0.0, 1.0));

    float inside = clamp(0.5 - d_fur * unit, 0.0, 1.0);
    if (inside > 0.0) {
      vec3 color = scene.fur.rgb;
      if ((flags & TINTED) != 0u) {
        color = tint(p, unit, prim_count);
      }

      for (int i = 0; i < 176; i++) {
        if (i >= marks) break;
        Stroke s = scene.strokes[i];
        uint mask = uint(s.more.w + 0.5);
        if (s.more.x == LEAF || mask >= ON_SKULL) {
          vec2 to = stroke_shape(p, s);
          if (to.x * unit < 0.6) {
            float occl = hq_depth(p, mask, prim_count);
            if (to.y + 1.8 > occl) {
              float alpha = clamp(0.5 - to.x * unit, 0.0, 1.0) * s.color.a;
              if ((mask & ON_SKULL) != 0u) {
                alpha *= clamp(0.5 - d_skull * unit, 0.0, 1.0);
              } else if ((mask & ON_BODY) != 0u) {
                alpha *= clamp(0.5 - d_body * unit, 0.0, 1.0);
              }
              if (extras) {
                alpha *= 1.0 - extra_cover(p, to.y + 1.8, unit, prim_count);
              }
              color = mix(color, s.color.rgb, alpha);
            }
          }
        }
      }

      float inner_mask = smoothstep(0.9, 2.7, -d_fur);
      if (inner_mask > 0.02) {
        float stroke_half = 0.66;
        for (int g = 0; g < 12; g++) {
          vec4 gc = scene.group_crease[g];
          if (gc.x <= 0.005) continue;
          float dg = d_grp[g];
          if (abs(dg) >= stroke_half + 1.0) continue;
          uint gf = uint(scene.group_blend[g].w + 0.5);
          if ((gf & GRP_OUTSIDE_SKULL) != 0u && d_skull <= -1.5) continue;
          float tip_fade = 1.0;
          if ((gf & GRP_TIP0_FADE) != 0u) {
            tip_fade = smoothstep(5.0, 13.0, length(p - scene.ears.xy));
          } else if ((gf & GRP_TIP1_FADE) != 0u) {
            tip_fade = smoothstep(5.0, 13.0, length(p - scene.ears.zw));
          }
          if (tip_fade <= 0.02) continue;
          vec2 n = safe_norm(grads[g]);
          uint bit = 1u << uint(g);
          float z_self = hq_depth(p - n * 0.5, ~bit, prim_count);
          uint other_mask = uint(gc.w + 0.5);
          float z_other = hq_depth(p + n * 0.8, other_mask, prim_count);
          float edge_step = smoothstep(gc.y, gc.z, z_self - z_other);
          if (edge_step > 0.05 && z_other > -1.0e4) {
            float la = clamp(0.5 + (stroke_half - abs(dg)) * unit, 0.0, 1.0);
            color = mix(color, scene.line.rgb, la * edge_step * tip_fade * inner_mask * gc.x);
          }
        }
      }

      for (int i = 0; i < 176; i++) {
        if (i >= marks) break;
        Stroke s = scene.strokes[i];
        uint mask = uint(s.more.w + 0.5);
        if (s.more.x != LEAF && mask < ON_SKULL) {
          vec2 to = stroke_shape(p, s);
          if (to.x * unit < 0.6) {
            bool visible = true;
            if (mask != 0u) {
              float occl = hq_depth(p, mask, prim_count);
              visible = to.y + 1.6 > occl;
            }
            if (visible) {
              float alpha = clamp(0.5 - to.x * unit, 0.0, 1.0) * s.color.a;
              if (extras) {
                alpha *= 1.0 - extra_cover(p, to.y + 1.6, unit, prim_count);
              }
              color = mix(color, s.color.rgb, alpha);
            }
          }
        }
      }

      out_col = blend_over(out_col, color, inside);
    }
  }

  for (int i = 0; i < 176; i++) {
    int idx = marks + i;
    if (idx >= all_strokes) break;
    Stroke s = scene.strokes[idx];
    out_col = blend_over(out_col, s.color.rgb, clamp(0.5 - stroke_shape(p, s).x * unit, 0.0, 1.0) * s.color.a);
  }

  fragColor = out_col;
}
`;
