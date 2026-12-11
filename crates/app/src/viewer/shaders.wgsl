// StokesFOAM viewer shaders: vertex-pulled surfaces, screen-space edges and points, weighted
// blended order-independent transparency, and the composite pass (background, transparency,
// selection glow, sRGB encode).
//
// Depth is reversed (near = 1, far = 0; compare Greater). Colours in vertex attributes are
// sRGB bytes and are decoded to linear before lighting; the scene targets are linear HDR.

struct Frame {
    view_proj: mat4x4<f32>,
    eye: vec4<f32>,          // xyz eye, w = 1 for orthographic
    forward: vec4<f32>,
    right: vec4<f32>,
    up: vec4<f32>,           // camera up
    world_up: vec4<f32>,
    viewport: vec4<f32>,     // width px, height px, 1/width, 1/height
    clip_plane: vec4<f32>,   // n.xyz, d: fragments with dot(n, p) > d are cut away
    clip_box_min: vec4<f32>,
    clip_box_max: vec4<f32>,
    params: vec4<f32>,       // edge width px, point size px, crease cos, specular
    scalar: vec4<f32>,       // min, max, log (0/1), bands
    flags: vec4<u32>,        // x shading (1 smooth), y clip plane on, z clip box on, w -
    key_light: vec4<f32>,    // world-space unit vectors towards the lights; w = intensity
    fill_light: vec4<f32>,
    sky: vec4<f32>,          // hemispheric ambient (linear)
    ground: vec4<f32>,
    edge_color: vec4<f32>,   // linear rgb, a = opacity
    select_color: vec4<f32>,
    highlight_color: vec4<f32>,
    nan_color: vec4<f32>,
};

struct Layer {
    color: vec4<f32>,        // linear rgb, a = opacity
    flags: vec4<u32>,        // x colour mode (0 attr, 1 scalar, 2 layer colour), y use source map,
                             // z force flat, w mask bits for the whole layer (2 = highlight)
    extra: vec4<f32>,        // x edge colour mix (slice outlines), y,z,w -
};

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var cmap: texture_2d<f32>;
@group(0) @binding(2) var cmap_sampler: sampler;

@group(1) @binding(0) var<uniform> layer: Layer;
@group(1) @binding(1) var<storage, read> positions: array<f32>;
@group(1) @binding(2) var<storage, read> normals: array<u32>;
@group(1) @binding(3) var<storage, read> indices: array<u32>;
@group(1) @binding(4) var<storage, read> attrs: array<u32>;
@group(1) @binding(5) var<storage, read> scalars: array<f32>;
@group(1) @binding(6) var<storage, read> edges: array<u32>;
@group(1) @binding(7) var<storage, read> source: array<u32>;

const FLAG_SELECTED: u32 = 1u;
const FLAG_HIGHLIGHT: u32 = 2u;
const FLAG_HIDDEN: u32 = 4u;

fn position(i: u32) -> vec3<f32> {
    return vec3<f32>(positions[3u * i], positions[3u * i + 1u], positions[3u * i + 2u]);
}

fn sign_nz(x: f32) -> f32 {
    return select(-1.0, 1.0, x >= 0.0);
}

fn oct_decode(p: u32) -> vec3<f32> {
    let v = unpack2x16snorm(p);
    var n = vec3<f32>(v.x, v.y, 1.0 - abs(v.x) - abs(v.y));
    if (n.z < 0.0) {
        let x = (1.0 - abs(n.y)) * sign_nz(n.x);
        let y = (1.0 - abs(n.x)) * sign_nz(n.y);
        n = vec3<f32>(x, y, n.z);
    }
    let l = length(n);
    return select(vec3<f32>(0.0), n / l, l > 0.0);
}

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    let lo = c / 12.92;
    let hi = pow((c + 0.055) / 1.055, vec3<f32>(2.4));
    return select(hi, lo, c <= vec3<f32>(0.04045));
}

fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    let c2 = clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
    let lo = c2 * 12.92;
    let hi = 1.055 * pow(c2, vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(hi, lo, c2 <= vec3<f32>(0.0031308));
}

fn unpack_rgb(a: u32) -> vec3<f32> {
    let c = vec3<f32>(f32(a & 255u), f32((a >> 8u) & 255u), f32((a >> 16u) & 255u)) / 255.0;
    return srgb_to_linear(c);
}

fn triangle_source(tri: u32) -> u32 {
    if (layer.flags.y == 1u) {
        return source[tri];
    }
    return tri;
}

// Degenerate, off-screen position for hidden primitives.
const HIDDEN_CLIP: vec4<f32> = vec4<f32>(0.0, 0.0, -2.0, 1.0);

struct SurfaceOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) @interpolate(flat) attr: u32,
    @location(3) @interpolate(flat) scalar: f32,
};

@vertex
fn vs_surface(@builtin(vertex_index) vid: u32) -> SurfaceOut {
    var out: SurfaceOut;
    let tri = vid / 3u;
    let vi = indices[vid];
    let src = triangle_source(tri);
    let attr = attrs[src];
    let p = position(vi);
    out.world = p;
    out.clip = frame.view_proj * vec4<f32>(p, 1.0);
    if (((attr >> 24u) & FLAG_HIDDEN) != 0u) {
        out.clip = HIDDEN_CLIP;
    }
    if (layer.flags.z == 1u) {
        out.normal = vec3<f32>(0.0);
    } else {
        // Crease-aware smooth normal, decided per corner: the vertex normal where it stays
        // within the crease angle of this triangle's face, else the face normal (so a cube
        // stays flat and a sphere smooth).
        let base = vid - vid % 3u;
        let a = position(indices[base]);
        let b = position(indices[base + 1u]);
        let c = position(indices[base + 2u]);
        let fc = cross(b - a, c - a);
        let fl = length(fc);
        let vn = oct_decode(normals[vi]);
        if (fl > 0.0) {
            let fnrm = fc / fl;
            let d = dot(vn, fnrm);
            if (abs(d) > frame.params.z) {
                out.normal = vn * sign_nz(d);
            } else {
                out.normal = fnrm;
            }
        } else {
            out.normal = vn;
        }
    }
    out.attr = attr;
    out.scalar = scalars[src];
    return out;
}

fn clipped(p: vec3<f32>) -> bool {
    var cut = false;
    if (frame.flags.y == 1u) {
        cut = cut || dot(frame.clip_plane.xyz, p) > frame.clip_plane.w;
    }
    if (frame.flags.z == 1u) {
        cut = cut || any(p < frame.clip_box_min.xyz) || any(p > frame.clip_box_max.xyz);
    }
    return cut;
}

fn view_vector(p: vec3<f32>) -> vec3<f32> {
    if (frame.eye.w > 0.5) {
        return -frame.forward.xyz;
    }
    return normalize(frame.eye.xyz - p);
}

fn scalar_t(v: f32) -> f32 {
    let lo = frame.scalar.x;
    let hi = frame.scalar.y;
    var t: f32;
    if (frame.scalar.z > 0.5 && lo > 0.0 && hi > lo) {
        t = (log(max(v, lo)) - log(lo)) / (log(hi) - log(lo));
    } else {
        t = (v - lo) / max(hi - lo, 1e-30);
    }
    t = clamp(t, 0.0, 1.0);
    let bands = frame.scalar.w;
    if (bands > 0.5) {
        t = (min(floor(t * bands), bands - 1.0) + 0.5) / bands;
    }
    return t;
}

struct Shaded {
    color: vec4<f32>,
    mask: vec2<f32>,
};

// Lights the fragment. `face_n` comes from screen-space derivatives (always correct flat
// normal); smooth shading uses the vertex normal unless it bends further than the crease
// angle from the face, so hard CAD edges stay crisp.
fn shade(in: SurfaceOut, face_raw: vec3<f32>) -> Shaded {
    let v = view_vector(in.world);
    var face_n = normalize(face_raw);
    if (dot(face_n, v) < 0.0) {
        face_n = -face_n;
    }
    var n = face_n;
    if (frame.flags.x == 1u && layer.flags.z == 0u && dot(in.normal, in.normal) > 1e-6) {
        var vn = normalize(in.normal);
        if (dot(vn, face_n) < 0.0) {
            vn = -vn;
        }
        n = vn;
    }

    let flags = in.attr >> 24u;
    var base: vec3<f32>;
    if (layer.flags.x == 1u) {
        if (in.scalar != in.scalar) {
            base = frame.nan_color.rgb;
        } else {
            base = textureSampleLevel(cmap, cmap_sampler, vec2<f32>(scalar_t(in.scalar), 0.5), 0.0).rgb;
        }
    } else if (layer.flags.x == 2u) {
        base = layer.color.rgb;
    } else {
        base = unpack_rgb(in.attr);
    }
    var mask = vec2<f32>(0.0);
    if ((flags & FLAG_HIGHLIGHT) != 0u || (layer.flags.w & FLAG_HIGHLIGHT) != 0u) {
        base = mix(base, frame.highlight_color.rgb, 0.85);
        mask.y = 1.0;
    }
    if ((flags & FLAG_SELECTED) != 0u) {
        base = mix(base, frame.select_color.rgb, 0.55);
        mask.x = 1.0;
    }

    // Studio lighting: key + fill (camera-relative), hemispheric ambient, soft specular.
    let up = dot(n, frame.world_up.xyz) * 0.5 + 0.5;
    let ambient = mix(frame.ground.rgb, frame.sky.rgb, up);
    let key = max(dot(n, frame.key_light.xyz), 0.0) * frame.key_light.w;
    let fill = max(dot(n, frame.fill_light.xyz), 0.0) * frame.fill_light.w;
    let h = normalize(frame.key_light.xyz + v);
    let spec = pow(max(dot(n, h), 0.0), 48.0) * frame.params.w;
    // Gentle view-dependent darkening at grazing angles reads as shape on flat colours.
    let facing = clamp(dot(n, v), 0.0, 1.0);
    let rim = mix(0.82, 1.0, facing);
    let lit = base * (ambient + key + fill) * rim + vec3<f32>(spec);
    var out: Shaded;
    out.color = vec4<f32>(lit, 1.0);
    out.mask = mask;
    return out;
}

struct OpaqueOut {
    @location(0) color: vec4<f32>,
    @location(1) mask: vec2<f32>,
};

@fragment
fn fs_surface(in: SurfaceOut) -> OpaqueOut {
    let face_raw = cross(dpdx(in.world), dpdy(in.world));
    if (clipped(in.world)) {
        discard;
    }
    let s = shade(in, face_raw);
    var out: OpaqueOut;
    out.color = s.color;
    out.mask = s.mask;
    return out;
}

struct OitOut {
    @location(0) accum: vec4<f32>,
    @location(1) reveal: f32,
};

// Weighted blended OIT (McGuire & Bavoil 2013), depth weight from the reversed-Z depth.
@fragment
fn fs_surface_oit(in: SurfaceOut) -> OitOut {
    let face_raw = cross(dpdx(in.world), dpdy(in.world));
    if (clipped(in.world)) {
        discard;
    }
    let s = shade(in, face_raw);
    let alpha = clamp(layer.color.a, 0.0, 1.0);
    let z = in.clip.z; // 1 near .. 0 far
    let w = clamp(alpha * max(1e-2, 3e3 * pow(z, 3.0)), 1e-2, 3e3);
    var out: OitOut;
    out.accum = vec4<f32>(s.color.rgb * alpha, alpha) * w;
    out.reveal = alpha;
    return out;
}

struct LineOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) color: vec4<f32>,
    @location(2) uv: vec2<f32>,
};

fn screen_offset(c: vec4<f32>, px: vec2<f32>) -> vec4<f32> {
    let ndc = px * 2.0 * frame.viewport.zw;
    return vec4<f32>(c.xy + ndc * c.w, c.z, c.w);
}

@vertex
fn vs_edge(@builtin(vertex_index) vid: u32) -> LineOut {
    var out: LineOut;
    let e = vid / 6u;
    let corner = vid % 6u;
    let a = edges[3u * e];
    let b = edges[3u * e + 1u];
    let t = edges[3u * e + 2u];
    let attr = attrs[t];
    let pa = position(a);
    let pb = position(b);
    let ca = frame.view_proj * vec4<f32>(pa, 1.0);
    let cb = frame.view_proj * vec4<f32>(pb, 1.0);
    out.color = frame.edge_color;
    if (layer.extra.x > 0.0) {
        out.color = vec4<f32>(mix(frame.edge_color.rgb, layer.color.rgb, layer.extra.x), frame.edge_color.a);
    }
    if (((attr >> 24u) & FLAG_HIDDEN) != 0u || ca.w <= 0.0 || cb.w <= 0.0) {
        out.clip = HIDDEN_CLIP;
        return out;
    }
    let sa = ca.xy / ca.w * frame.viewport.xy * 0.5;
    let sb = cb.xy / cb.w * frame.viewport.xy * 0.5;
    var dir = sb - sa;
    let len = length(dir);
    dir = select(vec2<f32>(1.0, 0.0), dir / len, len > 1e-6);
    let side_n = vec2<f32>(-dir.y, dir.x);
    let at_b = corner == 1u || corner == 2u || corner == 4u;
    let side = select(-1.0, 1.0, corner == 2u || corner == 4u || corner == 5u);
    let half_w = frame.params.x * 0.5;
    var c = select(ca, cb, at_b);
    let along = select(-1.0, 1.0, at_b) * half_w;
    c = screen_offset(c, side_n * side * half_w + dir * along);
    // Nudge towards the viewer (reversed Z) so edges win over their own faces.
    c.z = c.z + 2e-6 * c.w;
    out.clip = c;
    out.world = select(pa, pb, at_b);
    out.uv = vec2<f32>(side, 0.0);
    return out;
}

@fragment
fn fs_line(in: LineOut) -> OpaqueOut {
    if (clipped(in.world)) {
        discard;
    }
    var out: OpaqueOut;
    out.color = vec4<f32>(in.color.rgb * in.color.a, in.color.a);
    out.mask = vec2<f32>(0.0);
    return out;
}

@vertex
fn vs_point(@builtin(vertex_index) vid: u32) -> LineOut {
    var out: LineOut;
    let i = vid / 6u;
    let corner = vid % 6u;
    let p = position(i);
    let c0 = frame.view_proj * vec4<f32>(p, 1.0);
    var offs = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(-1.0, 1.0)
    );
    let o = offs[corner];
    var c = screen_offset(c0, o * frame.params.y * 0.5);
    c.z = c.z + 2e-6 * c.w;
    out.clip = c;
    out.world = p;
    out.uv = o;
    out.color = vec4<f32>(layer.color.rgb, 1.0);
    if (c0.w <= 0.0) {
        out.clip = HIDDEN_CLIP;
    }
    return out;
}

@fragment
fn fs_point(in: LineOut) -> OpaqueOut {
    if (clipped(in.world) || dot(in.uv, in.uv) > 1.0) {
        discard;
    }
    var out: OpaqueOut;
    let shade = 1.0 - 0.35 * dot(in.uv, in.uv);
    out.color = vec4<f32>(in.color.rgb * shade, 1.0);
    out.mask = vec2<f32>(0.0);
    return out;
}

// ---- Composite -------------------------------------------------------------------------
// (A separate shader module: everything above is not visible here.)

fn encode_srgb(c: vec3<f32>) -> vec3<f32> {
    let c2 = clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
    let lo = c2 * 12.92;
    let hi = 1.055 * pow(c2, vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(hi, lo, c2 <= vec3<f32>(0.0031308));
}

struct Composite {
    bg_top: vec4<f32>,       // linear
    bg_bottom: vec4<f32>,
    select_glow: vec4<f32>,  // linear rgb, a = strength
    highlight_glow: vec4<f32>,
    params: vec4<f32>,       // x transparent background, y encode sRGB, z OIT on, w glow radius px
    size: vec4<f32>,         // target width, height
};

@group(0) @binding(0) var<uniform> comp: Composite;
@group(0) @binding(1) var scene_tex: texture_2d<f32>;
@group(0) @binding(2) var mask_tex: texture_2d<f32>;
@group(0) @binding(3) var accum_tex: texture_2d<f32>;
@group(0) @binding(4) var reveal_tex: texture_2d<f32>;

struct BlitOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_blit(@builtin(vertex_index) vid: u32) -> BlitOut {
    let x = f32((vid << 1u) & 2u);
    let y = f32(vid & 2u);
    var out: BlitOut;
    out.clip = vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
    out.uv = vec2<f32>(x, y);
    return out;
}

fn load(t: texture_2d<f32>, p: vec2<i32>) -> vec4<f32> {
    let size = vec2<i32>(textureDimensions(t));
    return textureLoad(t, clamp(p, vec2<i32>(0), size - vec2<i32>(1)), 0);
}

@fragment
fn fs_composite(in: BlitOut) -> @location(0) vec4<f32> {
    let p = vec2<i32>(floor(in.uv * comp.size.xy));
    var scene = load(scene_tex, p);
    if (comp.params.z > 0.5) {
        let accum = load(accum_tex, p);
        let reveal = load(reveal_tex, p).r;
        let a = 1.0 - reveal;
        if (a > 1e-4) {
            let col = accum.rgb / max(accum.a, 1e-5);
            scene = vec4<f32>(col * a + scene.rgb * (1.0 - a), a + scene.a * (1.0 - a));
        }
    }

    // Selection / highlight glow: a soft halo just outside the masked region.
    let m0 = load(mask_tex, p).rg;
    var halo = vec2<f32>(0.0);
    let r = comp.params.w;
    if (r > 0.0) {
        for (var ring = 1; ring <= 3; ring = ring + 1) {
            let rr = r * f32(ring) / 3.0;
            let fall = 1.0 - f32(ring - 1) / 3.0;
            for (var k = 0; k < 8; k = k + 1) {
                let ang = f32(k) * 0.7853982 + f32(ring) * 0.39;
                let o = vec2<i32>(round(vec2<f32>(cos(ang), sin(ang)) * rr));
                halo = max(halo, load(mask_tex, p + o).rg * fall);
            }
        }
    }
    let outside = clamp(halo - m0, vec2<f32>(0.0), vec2<f32>(1.0));
    var rgb = scene.rgb;
    var alpha = scene.a;
    let gh = outside.y * comp.highlight_glow.a;
    rgb = rgb * (1.0 - gh) + comp.highlight_glow.rgb * gh;
    alpha = max(alpha, gh);
    let gs = outside.x * comp.select_glow.a;
    rgb = rgb * (1.0 - gs) + comp.select_glow.rgb * gs;
    alpha = max(alpha, gs);

    if (comp.params.x < 0.5) {
        let bg = mix(comp.bg_bottom.rgb, comp.bg_top.rgb, 1.0 - in.uv.y);
        rgb = rgb + bg * (1.0 - alpha);
        alpha = 1.0;
    }
    // Soft shoulder instead of a hard clip for highlights above 1.
    rgb = rgb / (1.0 + max(rgb - vec3<f32>(0.85), vec3<f32>(0.0)) * 0.6);
    if (comp.params.y > 0.5) {
        // Premultiplied: encode the straight colour, then re-premultiply.
        let straight = select(rgb, rgb / alpha, alpha > 1e-4);
        rgb = encode_srgb(straight) * alpha;
    }
    return vec4<f32>(rgb, alpha);
}
