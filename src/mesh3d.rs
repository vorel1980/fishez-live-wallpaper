use crate::sim::Fish;
use crate::sprites::{FishSprite, Species};

const GRID_U: usize = 24;
const GRID_V: usize = 16;

#[derive(Copy, Clone)]
struct Vertex3D {
    /// Local 3D position in fish-space (units: pixels at scale 1.0):
    /// +x = nose, -x = tail, +y = down, -y = up, +z = left flank, -z = right flank
    x: f32,
    y: f32,
    z: f32,
    /// Outward 3D unit normal
    nx: f32,
    ny: f32,
    nz: f32,
    /// Texture coordinates in sprite pixel space
    u: f32,
    v: f32,
    /// 0.0 at nose .. 1.0 at tail tip (controls 3D lateral swim wave)
    tail_t: f32,
    /// Normalized sprite coords (0..1) for mouth-opening jaw animation
    un: f32,
    vn: f32,
}

pub struct FishMesh {
    verts: Vec<Vertex3D>,
    /// Triangle indices (counter-clockwise when viewed from outside)
    tris: Vec<[u16; 3]>,
    pub half_w: f32,
    pub half_h: f32,
    pub max_thick: f32,
}

pub struct MeshBank {
    pub meshes: [FishMesh; 5],
}

impl MeshBank {
    pub fn generate(sprites: &[FishSprite; 5]) -> Self {
        Self {
            meshes: [
                build_fish_mesh(&sprites[0], Species::Clownfish),
                build_fish_mesh(&sprites[1], Species::CardinalTetra),
                build_fish_mesh(&sprites[2], Species::BlueTang),
                build_fish_mesh(&sprites[3], Species::Angelfish),
                build_fish_mesh(&sprites[4], Species::FantailGoldfish),
            ],
        }
    }

    #[inline]
    pub fn get(&self, sp: Species) -> &FishMesh {
        &self.meshes[sp as usize]
    }
}

/// Species-accurate 3D body thickness & body-start/end bounds (in normalized u: 0=tail tip, 1=nose tip).
fn species_3d_params(sp: Species) -> (f32, f32, f32) {
    // (max_half_thickness_frac_of_width, body_tail_u, body_nose_u)
    match sp {
        Species::Clownfish => (0.155, 0.22, 0.99),
        Species::CardinalTetra => (0.110, 0.22, 0.99),
        Species::BlueTang => (0.140, 0.20, 0.99),
        Species::Angelfish => (0.085, 0.28, 0.99),
        Species::FantailGoldfish => (0.175, 0.34, 0.99),
    }
}

/// Automatically builds a 100% watertight 3D volumetric fish mesh from a photorealistic side-profile sprite
/// using an exact 2D distance-to-silhouette field so `+Z` and `-Z` flanks ALWAYS meet flush at `z = 0`
/// along the entire back, belly, snout, and fin margins — zero open clamshell or missing back/belly!
fn build_fish_mesh(sprite: &FishSprite, sp: Species) -> FishMesh {
    let sw = sprite.w as f32;
    let sh = sprite.h as f32;
    let w = sprite.w;
    let h = sprite.h;
    let (thick_frac, tail_u, nose_u) = species_3d_params(sp);
    let max_thick = sw * thick_frac;

    // 1. Two-pass Chamfer 2D Euclidean distance transform from every non-opaque pixel (alpha <= 210)
    // Guarantees z == 0.0 EXACTLY on the entire back, belly, snout, and fin contour!
    let mut dist = vec![0.0f32; w * h];
    let inf = (w + h) as f32;
    for y in 0..h {
        for x in 0..w {
            let idx = y * w + x;
            let on_border = x == 0 || y == 0 || x == w - 1 || y == h - 1;
            if on_border || sprite.rgba[idx][3] <= 210 {
                dist[idx] = 0.0;
            } else {
                dist[idx] = inf;
            }
        }
    }
    // Forward pass
    for y in 1..h {
        for x in 1..(w - 1) {
            let idx = y * w + x;
            if dist[idx] > 0.0 {
                let d = dist[idx]
                    .min(dist[idx - 1] + 1.0)
                    .min(dist[idx - w] + 1.0)
                    .min(dist[idx - w - 1] + 1.414)
                    .min(dist[idx - w + 1] + 1.414);
                dist[idx] = d;
            }
        }
    }
    // Backward pass
    for y in (0..(h - 1)).rev() {
        for x in (1..(w - 1)).rev() {
            let idx = y * w + x;
            if dist[idx] > 0.0 {
                let d = dist[idx]
                    .min(dist[idx + 1] + 1.0)
                    .min(dist[idx + w] + 1.0)
                    .min(dist[idx + w - 1] + 1.414)
                    .min(dist[idx + w + 1] + 1.414);
                dist[idx] = d;
            }
        }
    }

    let mut max_d = 1.0f32;
    for &d in &dist {
        if d > max_d {
            max_d = d;
        }
    }

    // Helper: smooth, watertight 3D half-thickness z >= 0 at normalized (un, vn).
    // Strictly 0.0 wherever the sprite is non-opaque, smoothly dome-shaped across the muscular body!
    let eval_z = |un: f32, vn: f32| -> f32 {
        if un <= tail_u || un >= nose_u {
            return 0.0;
        }
        let fx = (un * (sw - 1.0)).clamp(0.0, sw - 2.0);
        let fy = (vn * (sh - 1.0)).clamp(0.0, sh - 2.0);
        let xi = fx as usize;
        let yi = fy as usize;
        let tx = fx - xi as f32;
        let ty = fy - yi as f32;
        let i00 = yi * w + xi;
        let d0 = dist[i00] * (1.0 - tx) + dist[i00 + 1] * tx;
        let d1 = dist[i00 + w] * (1.0 - tx) + dist[i00 + w + 1] * tx;
        let d = d0 * (1.0 - ty) + d1 * ty;
        // Erode 7px inward before inflating so the outer opaque rim of the back, belly,
        // and snout meets 100% solidly at z == 0.0 BEFORE alpha ever drops to transparent!
        // Eliminates the narrow center-ridge slit when viewed head-on or tail-on.
        const RIM_ERODE: f32 = 7.0;
        if d <= RIM_ERODE {
            return 0.0;
        }
        let tail_fade = ((un - tail_u) / 0.14).clamp(0.0, 1.0);
        let dn = ((d - RIM_ERODE) / (max_d - RIM_ERODE).max(1.0)).clamp(0.0, 1.0);
        max_thick * dn.powf(0.55) * tail_fade
    };

    // Build two sides: side 0 (+Z left flank), side 1 (-Z right flank)
    let nu = GRID_U;
    let nv = GRID_V;
    let stride = nu * nv;
    let mut verts = Vec::with_capacity(stride * 2);

    for side in 0..2 {
        let sign = if side == 0 { 1.0f32 } else { -1.0f32 };
        for iv in 0..nv {
            let vn = (iv as f32) / ((nv - 1) as f32);
            for iu in 0..nu {
                let un = (iu as f32) / ((nu - 1) as f32);
                let z = eval_z(un, vn) * sign;

                // Finite-difference 3D surface normal
                let eps = 0.025;
                let zx1 = eval_z((un + eps).min(1.0), vn) * sign;
                let zx0 = eval_z((un - eps).max(0.0), vn) * sign;
                let zy1 = eval_z(un, (vn + eps).min(1.0)) * sign;
                let zy0 = eval_z(un, (vn - eps).max(0.0)) * sign;
                let dzdx = (zx1 - zx0) / (2.0 * eps * sw);
                let dzdy = (zy1 - zy0) / (2.0 * eps * sh);

                let mut nx = -dzdx * sign;
                let mut ny = -dzdy * sign;
                let mut nz = sign;
                let len = (nx * nx + ny * ny + nz * nz).sqrt().max(1e-4);
                nx /= len;
                ny /= len;
                nz /= len;

                verts.push(Vertex3D {
                    x: (un - 0.5) * sw,
                    y: (vn - 0.5) * sh,
                    z,
                    nx,
                    ny,
                    nz,
                    u: un * (sw - 1.001),
                    v: vn * (sh - 1.001),
                    tail_t: 1.0 - un, // 0 at nose, 1 at tail tip
                    un,
                    vn,
                });
            }
        }
    }

    // Build triangles, skipping completely empty (fully transparent) sprite cells for speed!
    let mut tris = Vec::with_capacity((nu - 1) * (nv - 1) * 4);
    let cell_has_pixels = |iu: usize, iv: usize| -> bool {
        let u0 = (iu * (sprite.w - 1)) / (nu - 1);
        let u1 = ((iu + 1) * (sprite.w - 1)) / (nu - 1);
        let v0 = (iv * (sprite.h - 1)) / (nv - 1);
        let v1 = ((iv + 1) * (sprite.h - 1)) / (nv - 1);
        for y in v0..=v1 {
            let row = y * sprite.w;
            for x in u0..=u1 {
                if sprite.rgba[row + x][3] > 6 {
                    return true;
                }
            }
        }
        false
    };

    for iv in 0..(nv - 1) {
        for iu in 0..(nu - 1) {
            if !cell_has_pixels(iu, iv) {
                continue;
            }
            // Side 0 (+Z left flank)
            let a = (iv * nu + iu) as u16;
            let b = a + 1;
            let c = a + (nu as u16);
            let d = c + 1;
            tris.push([a, b, d]);
            tris.push([a, d, c]);

            // Emit Side 1 (-Z right flank) per-triangle whenever ANY vertex of that triangle
            // is inflated (z > 0.05) — 100% watertight 3D hull with zero seams and zero fin double-blending!
            let a2 = a + (stride as u16);
            let b2 = b + (stride as u16);
            let c2 = c + (stride as u16);
            let d2 = d + (stride as u16);
            if verts[a as usize].z.abs() > 0.05
                || verts[b as usize].z.abs() > 0.05
                || verts[d as usize].z.abs() > 0.05
            {
                tris.push([a2, d2, b2]);
            }
            if verts[a as usize].z.abs() > 0.05
                || verts[d as usize].z.abs() > 0.05
                || verts[c as usize].z.abs() > 0.05
            {
                tris.push([a2, c2, d2]);
            }
        }
    }

    FishMesh {
        verts,
        tris,
        half_w: sw * 0.5,
        half_h: sh * 0.5,
        max_thick,
    }
}

/// Reusable scratch buffers for zero-allocation 3D fish rasterization.
pub struct RasterScratch {
    proj: Vec<ProjVert>,
    zbuf: Vec<f32>,
}

#[derive(Copy, Clone, Default)]
struct ProjVert {
    sx: f32,
    sy: f32,
    sz: f32, // smaller = closer to camera
    u: f32,
    v: f32,
    light: f32,
}

impl RasterScratch {
    pub fn new() -> Self {
        Self {
            proj: Vec::with_capacity(GRID_U * GRID_V * 2),
            zbuf: Vec::with_capacity(280 * 280),
        }
    }
}

#[inline]
fn alpha_blend_px(dst_px: u32, sr: u32, sg: u32, sb: u32, sa: u32) -> u32 {
    if sa == 0 {
        return dst_px;
    }
    if sa >= 255 {
        return 0xFF00_0000 | (sr << 16) | (sg << 8) | sb;
    }
    let dr = (dst_px >> 16) & 0xFF;
    let dg = (dst_px >> 8) & 0xFF;
    let db = dst_px & 0xFF;
    let inv = 255 - sa;
    let or = (sr * sa + dr * inv) >> 8;
    let og = (sg * sa + dg * inv) >> 8;
    let ob = (sb * sa + db * inv) >> 8;
    0xFF00_0000 | (or << 16) | (og << 8) | ob
}

/// Renders a fully 3D, undulating, photorealistically textured fish mesh with:
/// - True 3D rotation (`yaw`, `pitch`, `roll` banking into turns)
/// - Real-time 3D lateral spine & tail wave
/// - True perspective projection (you see the 3D rounded nose, cheeks, belly, & whipping tail as it turns!)
/// - Per-pixel Z-buffer self-occlusion
/// - Dynamic 3D overhead aquarium lighting + specular wet sheen + caustic shimmer + depth haze
pub fn draw_fish_3d(
    dst: &mut [u32],
    screen_w: i32,
    screen_h: i32,
    mesh: &FishMesh,
    sprite: &FishSprite,
    f: &Fish,
    water: (u8, u8, u8),
    clarity: f32,
    time: f32,
    scratch: &mut RasterScratch,
) {
    // 1. Build 3D orientation matrix: R = Ry(yaw) * Rz(pitch) * Rx(roll)
    // Fish local: +x = nose, +y = down, +z = left flank (toward viewer when yaw=0)
    // Screen/world: +X = right, +Y = down, +Z = toward viewer (closer)
    let cy = f.yaw.cos();
    let sy = f.yaw.sin();
    let cp = f.pitch.cos();
    let sp = f.pitch.sin();
    let cr = f.roll.cos();
    let sr = f.roll.sin();

    // Basis vectors of fish in world space:
    // Forward (+x local) rotated by pitch then yaw:
    let fx = cp * cy;
    let fy = sp;
    let fz = -cp * sy;

    // Down (+y local) rotated by roll, pitch, yaw:
    let ux0 = -sp * cr;
    let uy0 = cp * cr;
    let uz0 = sr;
    let dx_v = ux0 * cy + uz0 * sy;
    let dy_v = uy0;
    let dz_v = -ux0 * sy + uz0 * cy;

    // Left (+z local) rotated by roll, pitch, yaw:
    let rx0 = sp * sr;
    let ry0 = -cp * sr;
    let rz0 = cr;
    let lx_v = rx0 * cy + rz0 * sy;
    let ly_v = ry0;
    let lz_v = -rx0 * sy + rz0 * cy;

    // Perspective camera distance based on fish depth `z` (0=far, 1=close)
    // Realistic aquarium proportions: fish are ~42% smaller so the display tank feels grand & spacious!
    // Multiply by `f.age_scale` so newborn fry render tiny (0.38x) and grow smoothly into adults (1.0x).
    let focal = 860.0f32;
    let cam_dist = 1140.0 - f.z * 500.0; // 1140 (far) .. 640 (close to front glass)
    let s = f.base_scale * f.age_scale * 0.68;

    // Overhead caustic shimmer
    let caustic = ((f.x * 0.0085 - f.y * 0.004 + time * 1.15).sin() * 0.5 + 0.5).powi(2) * 0.16;
    let wave_amp = (10.5 + f.excited * 6.5) * (1.0 - f.sickness * 0.65);
    let desat = (f.sickness.clamp(0.0, 1.0) * 0.78 + f.elder_factor * 0.14).clamp(0.0, 0.85);
    let sick_q = (desat * 256.0) as u32;

    // 2. Transform & light all vertices
    scratch.proj.clear();
    let mut min_x = screen_w as f32;
    let mut max_x = 0.0f32;
    let mut min_y = screen_h as f32;
    let mut max_y = 0.0f32;

    for v in &mesh.verts {
        // Real-time 3D lateral swimming wave bends body & tail in local Z!
        let t2 = v.tail_t * v.tail_t;
        let z_wave = (f.phase - v.tail_t * 4.6).sin() * wave_amp * t2;

        // Animated mouth opening when lunging/gulping food!
        let mut jaw_dy = 0.0f32;
        if f.mouth_open > 0.01 && v.un > 0.78 {
            let snout_t = ((v.un - 0.78) / 0.22).clamp(0.0, 1.0);
            let amt = snout_t * snout_t * f.mouth_open * 13.0;
            if v.vn >= 0.50 {
                jaw_dy = amt;        // lower jaw hinges down
            } else {
                jaw_dy = -amt * 0.42; // upper lip lifts slightly
            }
        }

        let px = v.x * s;
        let py = (v.y + jaw_dy) * s;
        let pz = (v.z + z_wave) * s;

        let wx = px * fx + py * dx_v + pz * lx_v;
        let wy = px * fy + py * dy_v + pz * ly_v;
        let wz = px * fz + py * dz_v + pz * lz_v;

        let depth = (cam_dist - wz).max(120.0);
        let inv_d = focal / depth;
        let sx = f.x + wx * inv_d;
        let sy_p = f.y + wy * inv_d;

        if sx < min_x { min_x = sx; }
        if sx > max_x { max_x = sx; }
        if sy_p < min_y { min_y = sy_p; }
        if sy_p > max_y { max_y = sy_p; }

        // Transform 3D surface normal to world space for realistic overhead lighting
        let wnx = v.nx * fx + v.ny * dx_v + v.nz * lx_v;
        let wny = v.nx * fy + v.ny * dy_v + v.nz * ly_v;
        let wnz = v.nx * fz + v.ny * dz_v + v.nz * lz_v;

        // Flip normal if viewing a single-sided thin fin from the back
        let nz_eff = if v.z.abs() < 0.2 { wnz.abs() } else { wnz };
        let ny_eff = if v.z.abs() < 0.2 && wnz < 0.0 { -wny } else { wny };

        // Overhead aquarium light (0.20, -0.72, 0.66) + gentle sand bounce + subtle specular sheen
        let ndl = (wnx * 0.20 - ny_eff * 0.72 + nz_eff * 0.66).max(0.0);
        let bounce = (ny_eff * 0.5 + 0.5).clamp(0.0, 1.0) * 0.14;
        let spec = (nz_eff * 0.85 - ny_eff * 0.42).max(0.0).powi(10) * 0.20;
        let light = (0.56 + ndl * 0.52 + bounce + spec + caustic).clamp(0.42, 1.32);

        scratch.proj.push(ProjVert {
            sx,
            sy: sy_p,
            sz: depth,
            u: v.u,
            v: v.v,
            light,
        });
    }

    // 3. Allocate/clear tiny local Z-buffer covering only this fish's screen bounding box
    let bx0 = (min_x.floor() as i32).max(0);
    let bx1 = (max_x.ceil() as i32).min(screen_w - 1);
    let by0 = (min_y.floor() as i32).max(0);
    let by1 = (max_y.ceil() as i32).min(screen_h - 1);
    if bx0 > bx1 || by0 > by1 {
        return;
    }
    let bw = (bx1 - bx0 + 1) as usize;
    let bh = (by1 - by0 + 1) as usize;
    let zlen = bw * bh;
    if scratch.zbuf.len() < zlen {
        scratch.zbuf.resize(zlen, f32::MAX);
    } else {
        scratch.zbuf[..zlen].fill(f32::MAX);
    }

    let clarity_i = (clarity.clamp(0.0, 1.0) * 256.0) as u32;
    let haze_i = 256 - clarity_i;
    let wr = water.0 as u32;
    let wg = water.1 as u32;
    let wb = water.2 as u32;
    let sp_w = sprite.w;
    let sp_h = sprite.h;
    let rgba = &sprite.rgba;
    let max_u = (sp_w - 2) as f32;
    let max_v = (sp_h - 2) as f32;

    // 4. Two-pass rasterization:
    //    Pass 0: Opaque body pixels (writes Z-buffer, back-face culled for closed body)
    //    Pass 1: Semi-transparent fin pixels (tests Z-buffer so body cleanly occludes rear fins!)
    for pass in 0..2 {
        for &[i0, i1, i2] in &mesh.tris {
            let v0 = scratch.proj[i0 as usize];
            let v1 = scratch.proj[i1 as usize];
            let v2 = scratch.proj[i2 as usize];

            // 2D signed screen area
            let area = (v1.sx - v0.sx) * (v2.sy - v0.sy) - (v2.sx - v0.sx) * (v1.sy - v0.sy);
            if area.abs() < 0.25 {
                continue;
            }
            // Closed 3D body hull triangles (both +Z and -Z flanks exist) are back-face culled;
            // strictly flat fin triangles (all 3 vertices z == 0) render double-sided with zero seams!
            let is_body_tri = mesh.verts[i0 as usize].z.abs() > 0.05
                || mesh.verts[i1 as usize].z.abs() > 0.05
                || mesh.verts[i2 as usize].z.abs() > 0.05;
            if is_body_tri && area < 0.0 {
                continue;
            }
            // Pass 0 draws closed 3D body first; Pass 1 draws strictly flat translucent fins
            if (pass == 0 && !is_body_tri) || (pass == 1 && is_body_tri) {
                continue;
            }

            let inv_area = 1.0 / area;

            let tx0 = (v0.sx.min(v1.sx).min(v2.sx).floor() as i32).max(bx0);
            let tx1 = (v0.sx.max(v1.sx).max(v2.sx).ceil() as i32).min(bx1);
            let ty0 = (v0.sy.min(v1.sy).min(v2.sy).floor() as i32).max(by0);
            let ty1 = (v0.sy.max(v1.sy).max(v2.sy).ceil() as i32).min(by1);

            for py in ty0..=ty1 {
                let pfy = py as f32 + 0.5;
                let dst_row = (py as usize) * (screen_w as usize);
                let z_row = ((py - by0) as usize) * bw;

                for px in tx0..=tx1 {
                    let pfx = px as f32 + 0.5;
                    let w0 = ((v1.sx - pfx) * (v2.sy - pfy) - (v2.sx - pfx) * (v1.sy - pfy)) * inv_area;
                    if w0 < -1e-4 { continue; }
                    let w1 = ((v2.sx - pfx) * (v0.sy - pfy) - (v0.sx - pfx) * (v2.sy - pfy)) * inv_area;
                    if w1 < -1e-4 { continue; }
                    let w2 = 1.0 - w0 - w1;
                    if w2 < -1e-4 { continue; }

                    let z_interp = v0.sz * w0 + v1.sz * w1 + v2.sz * w2;
                    let z_idx = z_row + ((px - bx0) as usize);
                    if z_interp >= scratch.zbuf[z_idx] {
                        continue;
                    }

                    let u = (v0.u * w0 + v1.u * w1 + v2.u * w2).clamp(0.0, max_u);
                    let v = (v0.v * w0 + v1.v * w1 + v2.v * w2).clamp(0.0, max_v);

                    // Fast bilinear texture lookup
                    let ui = u as usize;
                    let vi = v as usize;
                    let fu = ((u - ui as f32) * 256.0) as u32;
                    let fv = ((v - vi as f32) * 256.0) as u32;
                    let ifu = 256 - fu;
                    let ifv = 256 - fv;

                    let idx00 = vi * sp_w + ui;
                    let p00 = rgba[idx00];
                    let p10 = rgba[idx00 + 1];
                    let p01 = rgba[idx00 + sp_w];
                    let p11 = rgba[idx00 + sp_w + 1];
                    if (p00[3] | p10[3] | p01[3] | p11[3]) == 0 {
                        continue;
                    }

                    let bw00 = (ifu * ifv) >> 8;
                    let bw10 = (fu * ifv) >> 8;
                    let bw01 = (ifu * fv) >> 8;
                    let bw11 = (fu * fv) >> 8;

                    let sa = (p00[3] as u32 * bw00 + p10[3] as u32 * bw10 + p01[3] as u32 * bw01 + p11[3] as u32 * bw11) >> 8;
                    if sa < 6 {
                        continue;
                    }

                    let mut sr = (p00[0] as u32 * bw00 + p10[0] as u32 * bw10 + p01[0] as u32 * bw01 + p11[0] as u32 * bw11) >> 8;
                    let mut sg = (p00[1] as u32 * bw00 + p10[1] as u32 * bw10 + p01[1] as u32 * bw01 + p11[1] as u32 * bw11) >> 8;
                    let mut sb = (p00[2] as u32 * bw00 + p10[2] as u32 * bw10 + p01[2] as u32 * bw01 + p11[2] as u32 * bw11) >> 8;

                    let lq = ((v0.light * w0 + v1.light * w1 + v2.light * w2) * 256.0) as u32;
                    sr = ((sr * lq) >> 8).min(255);
                    sg = ((sg * lq) >> 8).min(255);
                    sb = ((sb * lq) >> 8).min(255);

                    // Desaturate sick / dead fish smoothly toward pale grey
                    if sick_q > 0 {
                        let luma = ((sr * 77 + sg * 150 + sb * 29) >> 8).min(220);
                        let inv_s = 256 - sick_q;
                        sr = (sr * inv_s + luma * sick_q) >> 8;
                        sg = (sg * inv_s + luma * sick_q) >> 8;
                        sb = (sb * inv_s + luma * sick_q) >> 8;
                    }

                    if haze_i > 0 {
                        sr = (sr * clarity_i + wr * haze_i) >> 8;
                        sg = (sg * clarity_i + wg * haze_i) >> 8;
                        sb = (sb * clarity_i + wb * haze_i) >> 8;
                    }

                    if sa > 220 {
                        scratch.zbuf[z_idx] = z_interp;
                    }
                    let dst_idx = dst_row + (px as usize);
                    dst[dst_idx] = alpha_blend_px(dst[dst_idx], sr, sg, sb, sa);
                }
            }
        }
    }

    // 5. Render dark open mouth cavity when fish opens mouth to gulp food!
    if f.mouth_open > 0.14 {
        let mx_local = mesh.half_w * 0.90 * s;
        let my_local = mesh.half_h * 0.06 * s;
        let wx = mx_local * fx + my_local * dx_v;
        let wy = mx_local * fy + my_local * dy_v;
        let wz = mx_local * fz + my_local * dz_v;
        let depth = (cam_dist - wz).max(120.0);
        let inv_d = focal / depth;
        let msx = f.x + wx * inv_d;
        let msy = f.y + wy * inv_d;
        let mr = (5.8 * s * f.mouth_open * inv_d).clamp(2.0, 10.0);
        let x0 = ((msx - mr) as i32).max(0);
        let x1 = ((msx + mr) as i32).min(screen_w - 1);
        let y0 = ((msy - mr) as i32).max(0);
        let y1 = ((msy + mr) as i32).min(screen_h - 1);
        for py in y0..=y1 {
            let dy = (py as f32 - msy) / mr;
            let row = (py as usize) * (screen_w as usize);
            for px in x0..=x1 {
                let dx = (px as f32 - msx) / (mr * 0.85);
                let d2 = dx * dx + dy * dy;
                if d2 < 1.0 {
                    let a = ((1.0 - d2) * f.mouth_open * 235.0) as u32;
                    dst[row + px as usize] = alpha_blend_px(dst[row + px as usize], 32, 14, 16, a);
                }
            }
        }
    }
}
