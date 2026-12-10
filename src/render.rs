use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr::null_mut;

use crate::mesh3d::{draw_fish_3d, MeshBank, RasterScratch};
use crate::sim::{Bubble, Fish, FoodPellet, MagPad, PlantBlade, Snail, Theme, World, ALGAE_H, ALGAE_W};
use crate::sprites::{DecorBank, FishSprite, SpriteBank};
use crate::win32::*;

struct CachedRock {
    z: f32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    pixels: Vec<[u8; 4]>,
}

pub struct Renderer {
    width: i32,
    height: i32,
    theme: Theme,
    sprites: SpriteBank,
    decor: DecorBank,
    meshes: MeshBank,
    scratch: RefCell<RasterScratch>,
    draw_order: RefCell<Vec<(f32, u8, usize)>>, // (z, kind: 0=leaf 1=rock 2=fish, idx)
    ray_prof: RefCell<Vec<u16>>,                // Reusable 1D wave-focused light ray profile
    bg_pixels: Vec<u32>,
    fg_sand_lip: Vec<[u8; 4]>,
    fg_sand_y0: i32,
    rocks: Vec<CachedRock>, // Pre-scaled & depth-tinted 3D rock formations for 1:1 zero-float blitting
    cave_ridge: Vec<(f32, f32, f32)>, // Pixel-exact top rock surface (x, y, tangent_angle) for rock-grazing snail!
    buf_dc: HDC,
    buf_bmp: HBITMAP,
    buf_bits: *mut u32,
    buf_old: HGDIOBJ,
}

impl Renderer {
    pub fn new(hwnd: HWND, width: i32, height: i32, theme: Theme) -> Self {
        let sprites = SpriteBank::generate();
        let decor = DecorBank::load();
        let meshes = MeshBank::generate(&sprites.sprites);
        let mut r = Self {
            width: 0,
            height: 0,
            theme,
            sprites,
            decor,
            meshes,
            scratch: RefCell::new(RasterScratch::new()),
            draw_order: RefCell::new(Vec::with_capacity(160)),
            ray_prof: RefCell::new(Vec::with_capacity(2048)),
            bg_pixels: Vec::new(),
            fg_sand_lip: Vec::new(),
            fg_sand_y0: 0,
            rocks: Vec::with_capacity(5),
            cave_ridge: Vec::new(),
            buf_dc: null_mut(),
            buf_bmp: null_mut(),
            buf_bits: null_mut(),
            buf_old: null_mut(),
        };
        r.resize(hwnd, width, height, theme);
        r
    }

    pub fn set_theme(&mut self, _hwnd: HWND, theme: Theme) {
        if self.theme != theme {
            self.theme = theme;
            let w = self.width;
            let h = self.height;
            self.rebuild_background(w, h, theme);
        }
    }

    pub fn resize(&mut self, hwnd: HWND, width: i32, height: i32, theme: Theme) {
        let w = width.max(1);
        let h = height.max(1);
        if w == self.width && h == self.height && !self.buf_dc.is_null() {
            if self.theme != theme {
                self.set_theme(hwnd, theme);
            }
            return;
        }
        self.destroy_surfaces();
        self.width = w;
        self.height = h;
        self.theme = theme;

        unsafe {
            let screen_dc = GetDC(hwnd);
            self.buf_dc = CreateCompatibleDC(screen_dc);
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    biSizeImage: 0,
                    biXPelsPerMeter: 0,
                    biYPelsPerMeter: 0,
                    biClrUsed: 0,
                    biClrImportant: 0,
                },
                bmiColors: [RGBQUAD { rgbBlue: 0, rgbGreen: 0, rgbRed: 0, rgbReserved: 0 }],
            };
            let mut bits: *mut c_void = null_mut();
            self.buf_bmp = CreateDIBSection(screen_dc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            self.buf_bits = bits as *mut u32;
            self.buf_old = SelectObject(self.buf_dc, self.buf_bmp);
            ReleaseDC(hwnd, screen_dc);
        }
        self.rebuild_background(w, h, theme);
    }

    fn rebuild_background(&mut self, w: i32, h: i32, theme: Theme) {
        let len = (w as usize) * (h as usize);
        if self.bg_pixels.len() != len {
            self.bg_pixels.resize(len, 0);
        }
        paint_aquarium_backdrop(&mut self.bg_pixels, w, h, theme, &self.decor);
        // Pre-bake the foreground sand lip (bottom ~11% of screen) that overlaps grass roots & rock bases!
        let y0 = ((h as f32) * 0.890) as i32;
        self.fg_sand_y0 = y0.clamp(0, h);
        let lip_h = (h - self.fg_sand_y0).max(0) as usize;
        self.fg_sand_lip.resize((w as usize) * lip_h, [0; 4]);
        bake_foreground_sand_lip(&mut self.fg_sand_lip, w, h, self.fg_sand_y0, theme, &self.decor.sand_floor);

        // Pre-scale & depth-tint all 5 bigger, taller, multi-layered 3D rock formations ONCE!
        // Placed at real 3D depths `z` so fish swim BEHIND them, THROUGH their archways & canyon gaps, and IN FRONT of them!
        let (_, mid_water, _) = theme.water_colors();
        let theme_dim = match theme {
            Theme::PlantedFreshwater => 0.96,
            Theme::CoralReef => 1.00,
            Theme::MidnightTank => 0.56,
            Theme::MinimalOled => 0.44,
        };
        // (x_frac, h_frac, z, is_cave, flip_x, clarity)
        let specs: [(f32, f32, f32, bool, bool, f32); 5] = [
            (0.510, 0.260, 0.34, true,  true,  0.72), // Deep mid-tank sunken stone arch bridge
            (0.770, 0.410, 0.35, true,  true,  0.75), // Tall right back Seiryu rock spire/arch (canyon back wall!)
            (0.275, 0.350, 0.48, true,  false, 0.88), // Grand left-center Seiryu Arch Cave
            (0.710, 0.310, 0.58, false, false, 0.92), // Right foreground coral reef mound (creates 3D canyon gap!)
            (0.110, 0.270, 0.62, false, true,  0.90), // Far-left tall coral reef shoulder (hide behind!)
        ];
        self.rocks.clear();
        for &(xf, hf_r, z, is_cave, flip_x, clarity) in &specs {
            let sp = if is_cave { &self.decor.cave } else { &self.decor.coral_rock };
            let rh = ((h as f32) * hf_r).max(12.0) as i32;
            let rw = ((rh * sp.w as i32) / sp.h.max(1) as i32).max(12);
            let rx = ((w as f32) * xf) as i32 - rw / 2;
            // True 3D perspective floor grounding: deeper rocks sit slightly higher on the sand bed!
            let base_y = ((h as f32) * (0.888 + 0.048 * z)) as i32;
            let ry = base_y - rh;
            let mut pixels = Vec::new();
            bake_scaled_sprite(&mut pixels, sp, rw, rh, flip_x, mid_water, clarity, theme_dim);
            self.rocks.push(CachedRock { z, x: rx, y: ry, w: rw, h: rh, pixels });
        }

        // Extract the PIXEL-EXACT top rock silhouette of the Grand Seiryu Arch Cave (`self.rocks[2]`)
        // so the rock-grazing snail clings directly onto the real stone surface and NEVER floats!
        self.cave_ridge.clear();
        if let Some(cave) = self.rocks.get(2) {
            let cw = cave.w.max(1) as usize;
            let ch = cave.h.max(1) as usize;
            let u0 = (cw * 15) / 100;
            let u1 = (cw * 85) / 100;
            let mut raw_pts: Vec<(f32, f32)> = Vec::new();
            for col in u0..=u1.min(cw - 1) {
                for row in 0..ch {
                    if cave.pixels[row * cw + col][3] > 180 {
                        raw_pts.push(((cave.x + col as i32) as f32, (cave.y + row as i32) as f32 + 1.5));
                        break;
                    }
                }
            }
            // Smooth Y & compute exact surface tangent slope along the real rock contour
            let m = raw_pts.len();
            if m >= 8 {
                let mut smooth_y = vec![0.0f32; m];
                for i in 0..m {
                    let lo = i.saturating_sub(4);
                    let hi = (i + 4).min(m - 1);
                    let mut sum = 0.0f32;
                    for j in lo..=hi { sum += raw_pts[j].1; }
                    smooth_y[i] = sum / ((hi - lo + 1) as f32);
                }
                for i in 0..m {
                    let i0 = i.saturating_sub(5);
                    let i1 = (i + 5).min(m - 1);
                    let dx = (raw_pts[i1].0 - raw_pts[i0].0).max(1.0);
                    let dy = smooth_y[i1] - smooth_y[i0];
                    let ang = dy.atan2(dx).clamp(-1.15, 1.15);
                    self.cave_ridge.push((raw_pts[i].0, smooth_y[i], ang));
                }
            }
        }
    }

    pub fn draw_frame(&self, world: &World) {
        if self.buf_bits.is_null() || self.bg_pixels.is_empty() {
            return;
        }
        let w = self.width;
        let h = self.height;
        let len = (w as usize) * (h as usize);
        let dst = unsafe { std::slice::from_raw_parts_mut(self.buf_bits, len) };

        // 1. Ultra-fast SIMD memcpy of cached 3D perspective aquarium + photorealistic rocks/corals
        dst.copy_from_slice(&self.bg_pixels);

        // 1b. Dynamic overhead light shafts (god-rays) refracting through the live waves on top!
        {
            let mut ray_prof = self.ray_prof.borrow_mut();
            draw_dynamic_light_rays(dst, w, h, self.theme, world.time, &mut ray_prof);
        }

        let (_, mid_water, _) = self.theme.water_colors();
        let b_col = self.theme.bubble_color();
        let theme_dim = match self.theme {
            Theme::PlantedFreshwater => 0.96,
            Theme::CoralReef => 1.00,
            Theme::MidnightTank => 0.56,
            Theme::MinimalOled => 0.44,
        };

        // 2. Soft 3D cast shadows on the aquarium sand beneath each fish
        for f in &world.fish {
            draw_sand_shadow(dst, w, h, f);
        }

        // 3. Glassy rising bubbles (from right air-stone bubbler & left mini-bubbler)
        for b in &world.bubbles {
            draw_bubble_soft(dst, w, h, b, b_col);
        }

        // 4. Exact back-to-front 3D depth-sorted pass (z < 0.72) interleaving ALL 5 layered 3D rock formations,
        //    individual 3D sea-grass leaves, and 3D fish — so fish swim BEHIND rocks, THROUGH archways & canyons, and IN FRONT!
        {
            let mut order = self.draw_order.borrow_mut();
            order.clear();
            for (i, pl) in world.plants.iter().enumerate() {
                if pl.z < 0.72 {
                    order.push((pl.z, 0, i));
                }
            }
            for (i, rk) in self.rocks.iter().enumerate() {
                order.push((rk.z, 1, i));
            }
            for (i, s) in world.snails.iter().enumerate() {
                if !s.on_glass {
                    order.push((0.486, 3, i)); // Right on top of the Grand Seiryu Arch Cave (z=0.48)!
                }
            }
            for (i, f) in world.fish.iter().enumerate() {
                if f.z < 0.72 {
                    order.push((f.z, 2, i));
                }
            }
            order.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));

            let mut scratch = self.scratch.borrow_mut();
            for &(_, kind, idx) in order.iter() {
                match kind {
                    0 => {
                        draw_leaf_3d(dst, w, h, &self.decor.leaf, &world.plants[idx], world.time, mid_water, theme_dim);
                    }
                    1 => {
                        let rk = &self.rocks[idx];
                        blit_cached_rgba(dst, w, h, &rk.pixels, rk.x, rk.y, rk.w, rk.h);
                    }
                    3 => {
                        let s = &world.snails[idx];
                        if !self.cave_ridge.is_empty() {
                            let max_i = (self.cave_ridge.len() - 1) as f32;
                            let fi = (s.path_t.clamp(0.0, 1.0) * max_i).clamp(0.0, max_i);
                            let i0 = (fi.floor() as usize).min(self.cave_ridge.len() - 1);
                            let i1 = (i0 + 1).min(self.cave_ridge.len() - 1);
                            let frac = fi - (i0 as f32);
                            let (x0, y0, a0) = self.cave_ridge[i0];
                            let (x1, y1, a1) = self.cave_ridge[i1];
                            let sx = x0 + (x1 - x0) * frac;
                            let sy = y0 + (y1 - y0) * frac;
                            let sa = a0 + (a1 - a0) * frac;
                            draw_snail_sprite(
                                dst, w, h, &self.decor.snail,
                                sx, sy, sa, s.dir < 0.0, s.scale * 0.34,
                                mid_water, 0.86, theme_dim,
                            );
                        }
                    }
                    _ => {
                        let f = &world.fish[idx];
                        let sp = self.sprites.get(f.species);
                        let mesh = self.meshes.get(f.species);
                        let clarity = 0.48 + 0.52 * f.z;
                        draw_fish_3d(dst, w, h, mesh, sp, f, mid_water, clarity, world.time, &mut scratch);
                    }
                }
            }
        }

        // 7. Foreground individual 3D-moving & twisting sea-grass leaves (z >= 0.72)
        for pl in &world.plants {
            if pl.z >= 0.72 {
                draw_leaf_3d(dst, w, h, &self.decor.leaf, pl, world.time, mid_water, theme_dim);
            }
        }

        // 7b. Composite foreground sand & gravel lip OVER the grass roots and cave base so leaves grow OUT of the sand!
        composite_foreground_sand_lip(dst, w, h, self.fg_sand_y0, &self.fg_sand_lip);

        // 7c. Live dancing caustic light ribbons projected onto the sandy floor from the waves above!
        draw_sand_caustics(dst, w, h, self.theme, world.time);

        // 8. Sinking golden fish-food pellets
        for pel in &world.pellets {
            draw_pellet_soft(dst, w, h, pel);
        }

        // 9. Close foreground 3D fish (z >= 0.72 — swim RIGHT IN FRONT of foreground sea grass!)
        {
            let mut scratch = self.scratch.borrow_mut();
            for f in &world.fish {
                if f.z >= 0.72 {
                    let sp = self.sprites.get(f.species);
                    let mesh = self.meshes.get(f.species);
                    let clarity = 0.48 + 0.52 * f.z;
                    draw_fish_3d(dst, w, h, mesh, sp, f, mid_water, clarity, world.time, &mut scratch);
                }
            }
        }

        // 10. Glass-climbing photorealistic snail pressed flush against the left inner glass frame!
        for s in &world.snails {
            if s.on_glass {
                draw_snail_sprite(
                    dst, w, h, &self.decor.snail,
                    10.5, s.y, std::f32::consts::FRAC_PI_2, s.dir < 0.0, s.scale * 0.36,
                    mid_water, 0.96, theme_dim,
                );
            }
        }

        // 10b. Subtle translucent green algae film on the front glass + draggable magnetic cleaning pad!
        draw_glass_algae(dst, w, h, &world.algae, self.theme);
        draw_mag_pad(dst, w, h, &world.mag_pad);

        // 11. Live calm shimmering water surface meniscus at the top of the tank!
        draw_live_water_surface(dst, w, h, self.theme, world.time);

        // 12. Crisp aquarium glass frame borders (keeps everything cleanly framed inside the tank!)
        draw_aquarium_frame_overlay(dst, w, h);
    }

    pub fn buf_pixels(&self) -> (*const u32, i32, i32) {
        (self.buf_bits as *const u32, self.width, self.height)
    }

    pub fn render(&self, target_dc: HDC, world: &World) {
        if self.buf_dc.is_null() {
            return;
        }
        self.draw_frame(world);
        unsafe {
            BitBlt(target_dc, 0, 0, self.width, self.height, self.buf_dc, 0, 0, SRCCOPY);
        }
    }

    fn destroy_surfaces(&mut self) {
        unsafe {
            if !self.buf_dc.is_null() {
                SelectObject(self.buf_dc, self.buf_old);
                DeleteObject(self.buf_bmp);
                DeleteDC(self.buf_dc);
                self.buf_dc = null_mut();
                self.buf_bmp = null_mut();
                self.buf_bits = null_mut();
                self.buf_old = null_mut();
            }
        }
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        self.destroy_surfaces();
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

/// Fast bilinear sample of a FishSprite at continuous `(u, v)` coordinates.
#[inline]
fn sample_bilinear(sp: &FishSprite, u: f32, v: f32) -> [u32; 4] {
    let max_u = (sp.w - 2) as f32;
    let max_v = (sp.h - 2) as f32;
    let uc = u.clamp(0.0, max_u);
    let vc = v.clamp(0.0, max_v);
    let ui = uc as usize;
    let vi = vc as usize;
    let fu = ((uc - ui as f32) * 256.0) as u32;
    let fv = ((vc - vi as f32) * 256.0) as u32;
    let ifu = 256 - fu;
    let ifv = 256 - fv;
    let i00 = vi * sp.w + ui;
    let p00 = sp.rgba[i00];
    let p10 = sp.rgba[i00 + 1];
    let p01 = sp.rgba[i00 + sp.w];
    let p11 = sp.rgba[i00 + sp.w + 1];
    if (p00[3] | p10[3] | p01[3] | p11[3]) == 0 {
        return [0; 4];
    }
    let w00 = (ifu * ifv) >> 8;
    let w10 = (fu * ifv) >> 8;
    let w01 = (ifu * fv) >> 8;
    let w11 = (fu * fv) >> 8;
    [
        (p00[0] as u32 * w00 + p10[0] as u32 * w10 + p01[0] as u32 * w01 + p11[0] as u32 * w11) >> 8,
        (p00[1] as u32 * w00 + p10[1] as u32 * w10 + p01[1] as u32 * w01 + p11[1] as u32 * w11) >> 8,
        (p00[2] as u32 * w00 + p10[2] as u32 * w10 + p01[2] as u32 * w01 + p11[2] as u32 * w11) >> 8,
        (p00[3] as u32 * w00 + p10[3] as u32 * w10 + p01[3] as u32 * w01 + p11[3] as u32 * w11) >> 8,
    ]
}

/// Soft ambient-occlusion contact shadow where rocks or plant roots meet the sand.
fn draw_ground_ao(dst: &mut [u32], w: i32, h: i32, cx: f32, cy: f32, rx: f32, ry: f32, strength: f32) {
    let x0 = ((cx - rx) as i32).max(0);
    let x1 = ((cx + rx) as i32).min(w - 1);
    let y0 = ((cy - ry) as i32).max(0);
    let y1 = ((cy + ry) as i32).min(h - 1);
    if x0 > x1 || y0 > y1 { return; }
    for py in y0..=y1 {
        let dy = ((py as f32) - cy) / ry;
        let dy2 = dy * dy;
        let row = (py as usize) * (w as usize);
        for px in x0..=x1 {
            let dx = ((px as f32) - cx) / rx;
            let d2 = dx * dx + dy2;
            if d2 >= 1.0 { continue; }
            let falloff = (1.0 - d2) * (1.0 - d2);
            let sa = (falloff * strength * 255.0) as u32;
            if sa > 0 {
                let idx = row + (px as usize);
                dst[idx] = alpha_blend_px(dst[idx], 8, 12, 10, sa);
            }
        }
    }
}

/// Blits a photorealistic decor sprite (rock cave, coral mound, or background grass) with
/// silky bilinear sampling, underwater atmospheric haze, and theme brightness tinting.
fn blit_decor_sprite(
    dst: &mut [u32],
    w: i32,
    h: i32,
    sp: &FishSprite,
    dst_x: i32,
    dst_y: i32,
    dst_w: i32,
    dst_h: i32,
    flip_x: bool,
    water: (u8, u8, u8),
    clarity: f32,
    dim: f32,
) {
    if dst_w <= 0 || dst_h <= 0 { return; }
    let x0 = dst_x.max(0);
    let x1 = (dst_x + dst_w - 1).min(w - 1);
    let y0 = dst_y.max(0);
    let y1 = (dst_y + dst_h - 1).min(h - 1);
    if x0 > x1 || y0 > y1 { return; }

    let clarity_i = (clarity.clamp(0.0, 1.0) * 256.0) as u32;
    let haze_i = 256 - clarity_i;
    let dim_i = (dim.clamp(0.1, 1.2) * 256.0) as u32;
    let wr = water.0 as u32;
    let wg = water.1 as u32;
    let wb = water.2 as u32;

    let sw = (sp.w - 1) as f32;
    let sh = (sp.h - 1) as f32;
    let inv_dw = sw / (dst_w as f32);
    let inv_dh = sh / (dst_h as f32);

    for py in y0..=y1 {
        let sv = ((py - dst_y) as f32) * inv_dh;
        let dst_row = (py as usize) * (w as usize);
        for px in x0..=x1 {
            let mut su = ((px - dst_x) as f32) * inv_dw;
            if flip_x { su = sw - su; }
            let p = sample_bilinear(sp, su, sv);
            let sa = p[3];
            if sa < 8 { continue; }
            let mut sr = (p[0] * dim_i) >> 8;
            let mut sg = (p[1] * dim_i) >> 8;
            let mut sb = (p[2] * dim_i) >> 8;
            if haze_i > 0 {
                sr = (sr * clarity_i + wr * haze_i) >> 8;
                sg = (sg * clarity_i + wg * haze_i) >> 8;
                sb = (sb * clarity_i + wb * haze_i) >> 8;
            }
            let idx = dst_row + (px as usize);
            dst[idx] = alpha_blend_px(dst[idx], sr.min(255), sg.min(255), sb.min(255), sa);
        }
    }
}

/// Renders an individual flat 2D photorealistic Vallisneria leaf moving in FULL 3D:
/// - Independent traveling 3D S-wave sway in X (current + passing fish & cursor wake)
/// - Smooth 3D depth sway in Z (perspective scale + underwater haze modulation)
/// - Natural 3D helical axial twist (foreshortens flat blade width & catches overhead light glints!)
/// - Root naturally grounded & buried in the sand floor.
fn draw_leaf_3d(
    dst: &mut [u32],
    w: i32,
    h: i32,
    leaf: &FishSprite,
    pl: &PlantBlade,
    time: f32,
    water: (u8, u8, u8),
    theme_dim: f32,
) {
    let wf = w as f32;
    let hf = h as f32;
    let root_x = pl.base_x_frac * wf;
    // Root sits at its true 3D perspective depth on the sandy floor (back y=86%, front y=93.5%)
    let root_y = hf * (0.862 + 0.074 * pl.z);
    let len = pl.height_frac * hf;

    let y_top = ((root_y - len).floor() as i32).max(0);
    let y_bot = (root_y.ceil() as i32).min(h - 1);
    if y_top > y_bot {
        return;
    }

    let sw = (leaf.w - 1) as f32;
    let sh = (leaf.h - 1) as f32;
    let wr = water.0 as u32;
    let wg = water.1 as u32;
    let wb = water.2 as u32;

    // Base clarity from 3D depth `pl.z`
    let base_clarity = 0.50 + 0.44 * pl.z;
    let sway_main = (time * 0.92 + pl.phase).sin() * 18.0 + (time * 0.44 + pl.phase * 1.6).cos() * 8.0 + pl.bend;

    for py in y_top..=y_bot {
        let t = ((root_y - py as f32) / len.max(1.0)).clamp(0.0, 1.0); // 0 at root, 1 at leaf tip
        let t2 = t * t;

        // 1. 3D X-sway: smooth lean + traveling S-wave ripple along the flexible blade
        let travel_wave = (time * 1.65 + pl.phase - t * 3.4).sin() * 7.5 * t;
        let cx = root_x + (pl.lean * len * 0.42 + sway_main) * t2 + travel_wave;

        // 2. 3D Z-sway: blade gently arcs toward/away from front glass
        let z_live = (pl.z + (time * 0.78 + pl.phase * 1.3 - t * 2.2).cos() * 0.10 * t2).clamp(0.15, 1.0);

        // 3. 3D Helical Axial Twist: flat leaf twists gently along its height & over time!
        let twist = pl.twist_phase + t * 2.1 + (time * 0.65 + pl.phase).sin() * 0.85 * t;
        let cos_tw = twist.cos();
        let abs_cos = cos_tw.abs();
        let flip_u = cos_tw < 0.0;

        // Flat leaf foreshortens cleanly as it twists edge-on (clamped >= 0.24 so thin edge stays visible)
        let persp_w = pl.width * (0.76 + 0.34 * z_live) * (0.24 + 0.76 * abs_cos);
        let half_w = persp_w * 0.5;
        if half_w < 0.8 {
            continue;
        }

        // 3D directional lighting glint as flat face turns toward overhead LED light + root grounding shade
        let root_ao = if t < 0.14 { 0.62 + (t / 0.14) * 0.38 } else { 1.0 };
        let face_lit = (0.76 + 0.36 * abs_cos) * root_ao * theme_dim;
        let dim_i = (face_lit.clamp(0.15, 1.25) * 256.0) as u32;

        let clarity = (base_clarity + (z_live - pl.z) * 0.35).clamp(0.38, 0.96);
        let clarity_i = (clarity * 256.0) as u32;
        let haze_i = 256 - clarity_i;

        let sv = (((1.0 - t) * sh) as usize).min(leaf.h - 1);
        let leaf_row = sv * leaf.w;

        let x0 = ((cx - half_w).floor() as i32).max(0);
        let x1 = ((cx + half_w).ceil() as i32).min(w - 1);
        let dst_row = (py as usize) * (w as usize);
        let inv_w = sw / persp_w.max(1.0);
        let x_start = cx - half_w;

        for px in x0..=x1 {
            let mut su_f = ((px as f32) - x_start) * inv_w;
            if su_f < 0.0 || su_f > sw {
                continue;
            }
            if flip_u {
                su_f = sw - su_f;
            }
            // Fast 1-tap lookup on the oversampled 46x440 leaf texture (3x faster than 4-tap bilinear!)
            let p = leaf.rgba[leaf_row + (su_f as usize)];
            let sa = p[3] as u32;
            if sa < 10 {
                continue;
            }
            let mut sr = ((p[0] as u32) * dim_i) >> 8;
            let mut sg = ((p[1] as u32) * dim_i) >> 8;
            let mut sb = ((p[2] as u32) * dim_i) >> 8;
            if haze_i > 0 {
                sr = (sr * clarity_i + wr * haze_i) >> 8;
                sg = (sg * clarity_i + wg * haze_i) >> 8;
                sb = (sb * clarity_i + wb * haze_i) >> 8;
            }
            let idx = dst_row + (px as usize);
            dst[idx] = alpha_blend_px(dst[idx], sr.min(255), sg.min(255), sb.min(255), sa);
        }
    }
}

/// Pre-bakes the front-most photographic sand dunes & front-glass gravel cutaway (`y >= y0`)
/// with a soft organic feathered upper rim so swaying grass roots and cave bases are naturally buried!
fn bake_foreground_sand_lip(lip: &mut [[u8; 4]], w: i32, h: i32, y0: i32, theme: Theme, sand: &FishSprite) {
    let wf = w.max(1) as f32;
    let hf = h.max(1) as f32;
    let (_, mid, _) = theme.water_colors();
    let dim = match theme {
        Theme::PlantedFreshwater => 0.88f32,
        Theme::CoralReef => 1.00,
        Theme::MidnightTank => 0.42,
        Theme::MinimalOled => 0.30,
    };
    let sand_top_y = hf * 0.785;
    let sand_h = (hf * 0.992 - sand_top_y).max(1.0);
    let sw = (sand.w - 1) as f32;
    let sh = (sand.h - 1) as f32;
    // Mirror-tile sand horizontally on ultra-wide multi-monitor spans so pebbles stay crisp & unstretched!
    let sand_tile_w = (hf * 1.85).max(1.0);

    for py in y0..h {
        let yf = py as f32;
        let sv = (((yf - sand_top_y) / sand_h) * sh).clamp(0.0, sh);
        let row_out = ((py - y0) as usize) * (w as usize);
        for px in 0..w {
            let nx = (px as f32) / wf;
            let bury_y = hf * (0.908 + 0.009 * (nx * 9.0).sin() + 0.005 * (nx * 21.0 + 1.1).cos());
            let fade = ((yf - bury_y) / (hf * 0.016)).clamp(0.0, 1.0);
            if fade <= 0.01 {
                lip[row_out + px as usize] = [0; 4];
                continue;
            }
            let u_norm = mirror_tile((px as f32) / sand_tile_w);
            let p = sample_bilinear(sand, u_norm * sw, sv);
            let sr = ((p[0] as f32 * dim) * 0.88 + mid.0 as f32 * 0.12).min(255.0) as u8;
            let sg = ((p[1] as f32 * dim) * 0.88 + mid.1 as f32 * 0.12).min(255.0) as u8;
            let sb = ((p[2] as f32 * dim) * 0.88 + mid.2 as f32 * 0.12).min(255.0) as u8;
            let sa = (((p[3] as f32) * fade).min(255.0)) as u8;
            lip[row_out + px as usize] = [sr, sg, sb, sa];
        }
    }
}

/// Pre-scales and theme-tints a sprite ONCE into a cached RGBA buffer for ultra-fast 1:1 blitting.
fn bake_scaled_sprite(
    out: &mut Vec<[u8; 4]>,
    sp: &FishSprite,
    dst_w: i32,
    dst_h: i32,
    flip_x: bool,
    water: (u8, u8, u8),
    clarity: f32,
    dim: f32,
) {
    let dw = dst_w.max(1) as usize;
    let dh = dst_h.max(1) as usize;
    out.resize(dw * dh, [0; 4]);
    let clarity_i = (clarity.clamp(0.0, 1.0) * 256.0) as u32;
    let haze_i = 256 - clarity_i;
    let dim_i = (dim.clamp(0.1, 1.2) * 256.0) as u32;
    let wr = water.0 as u32;
    let wg = water.1 as u32;
    let wb = water.2 as u32;
    let sw = (sp.w - 1) as f32;
    let sh = (sp.h - 1) as f32;
    let inv_dw = sw / (dw as f32);
    let inv_dh = sh / (dh as f32);

    for py in 0..dh {
        let sv = (py as f32) * inv_dh;
        let row = py * dw;
        for px in 0..dw {
            let mut su = (px as f32) * inv_dw;
            if flip_x {
                su = sw - su;
            }
            let p = sample_bilinear(sp, su, sv);
            if p[3] < 8 {
                out[row + px] = [0; 4];
                continue;
            }
            let mut sr = (p[0] * dim_i) >> 8;
            let mut sg = (p[1] * dim_i) >> 8;
            let mut sb = (p[2] * dim_i) >> 8;
            if haze_i > 0 {
                sr = (sr * clarity_i + wr * haze_i) >> 8;
                sg = (sg * clarity_i + wg * haze_i) >> 8;
                sb = (sb * clarity_i + wb * haze_i) >> 8;
            }
            out[row + px] = [sr.min(255) as u8, sg.min(255) as u8, sb.min(255) as u8, p[3] as u8];
        }
    }
}

/// Ultra-fast 1:1 integer blit of a pre-scaled cached RGBA sprite (zero floating-point math!).
fn blit_cached_rgba(dst: &mut [u32], w: i32, h: i32, src: &[[u8; 4]], dst_x: i32, dst_y: i32, dst_w: i32, dst_h: i32) {
    let x0 = dst_x.max(0);
    let x1 = (dst_x + dst_w - 1).min(w - 1);
    let y0 = dst_y.max(0);
    let y1 = (dst_y + dst_h - 1).min(h - 1);
    if x0 > x1 || y0 > y1 { return; }
    let swu = dst_w as usize;
    let wu = w as usize;
    for py in y0..=y1 {
        let srow = ((py - dst_y) as usize) * swu;
        let drow = (py as usize) * wu;
        for px in x0..=x1 {
            let p = src[srow + ((px - dst_x) as usize)];
            let sa = p[3] as u32;
            if sa == 0 { continue; }
            let idx = drow + (px as usize);
            dst[idx] = alpha_blend_px(dst[idx], p[0] as u32, p[1] as u32, p[2] as u32, sa);
        }
    }
}

/// Fast per-frame composite of the pre-baked foreground sand lip over grass roots & rock bases.
fn composite_foreground_sand_lip(dst: &mut [u32], w: i32, h: i32, y0: i32, lip: &[[u8; 4]]) {
    let wu = w as usize;
    for py in y0..h {
        let src_row = ((py - y0) as usize) * wu;
        let dst_row = (py as usize) * wu;
        for px in 0..wu {
            let p = lip[src_row + px];
            let sa = p[3] as u32;
            if sa == 0 { continue; }
            dst[dst_row + px] = alpha_blend_px(dst[dst_row + px], p[0] as u32, p[1] as u32, p[2] as u32, sa);
        }
    }
}

/// Soft 3D cast shadow on the aquarium sand directly beneath a swimming fish.
fn draw_sand_shadow(dst: &mut [u32], w: i32, h: i32, f: &Fish) {
    let hf = h as f32;
    let sand_base = hf * (0.905 + 0.035 * f.z);
    let height_above = ((sand_base - f.y) / (hf * 0.85)).clamp(0.05, 1.0);
    // Closer to sand -> darker & tighter shadow; higher up -> wider & fainter
    let max_alpha = ((1.0 - height_above * 0.72) * 0.34 * (0.55 + 0.45 * f.z)).clamp(0.03, 0.34);
    let rx = (28.0 * f.scale * f.facing.abs().max(0.35) * (0.85 + height_above * 0.55)).max(8.0);
    let ry = (6.5 * f.scale * (0.75 + height_above * 0.45)).max(2.5);

    let cx = f.x + height_above * 22.0; // slight diagonal shift matching overhead light rays!
    let cy = sand_base;
    let x0 = ((cx - rx) as i32).max(0);
    let x1 = ((cx + rx) as i32).min(w - 1);
    let y0 = ((cy - ry) as i32).max(0);
    let y1 = ((cy + ry) as i32).min(h - 1);
    if x0 > x1 || y0 > y1 {
        return;
    }

    for py in y0..=y1 {
        let dy = ((py as f32) - cy) / ry;
        let dy2 = dy * dy;
        let row_off = (py as usize) * (w as usize);
        for px in x0..=x1 {
            let dx = ((px as f32) - cx) / rx;
            let d2 = dx * dx + dy2;
            if d2 >= 1.0 {
                continue;
            }
            let falloff = (1.0 - d2) * (1.0 - d2);
            let sa = (falloff * max_alpha * 255.0) as u32;
            if sa > 0 {
                let idx = row_off + (px as usize);
                dst[idx] = alpha_blend_px(dst[idx], 4, 10, 14, sa);
            }
        }
    }
}

/// Golden sinking fish-food pellet dropped when clicking on the desktop.
fn draw_pellet_soft(dst: &mut [u32], w: i32, h: i32, pel: &FoodPellet) {
    let r = 3.2f32 * (0.75 + 0.35 * pel.z);
    let x0 = ((pel.x - r - 1.0) as i32).max(0);
    let x1 = ((pel.x + r + 1.0) as i32).min(w - 1);
    let y0 = ((pel.y - r - 1.0) as i32).max(0);
    let y1 = ((pel.y + r + 1.0) as i32).min(h - 1);

    for py in y0..=y1 {
        let dy = (py as f32) - pel.y;
        let row_off = (py as usize) * (w as usize);
        for px in x0..=x1 {
            let dx = (px as f32) - pel.x;
            let d = (dx * dx + dy * dy).sqrt();
            if d > r + 0.7 {
                continue;
            }
            let aa = (r + 0.7 - d).clamp(0.0, 1.0);
            let hi = ((1.0 - ((dx + r * 0.3).hypot(dy + r * 0.3) / (r * 0.9))).clamp(0.0, 1.0)) * 0.5;
            let sr = (196.0 + hi * 59.0) as u32;
            let sg = (138.0 + hi * 92.0) as u32;
            let sb = (56.0 + hi * 80.0) as u32;
            let idx = row_off + (px as usize);
            dst[idx] = alpha_blend_px(dst[idx], sr, sg, sb, (aa * 235.0) as u32);
        }
    }
}

/// Renders our photorealistic macro aquarium snail sprite (`assets/snail.rgba`) with its flat foot
/// anchored directly at `(ax, ay)` and rotated by `surf_angle` so it clings pixel-perfectly to rocks & glass!
fn draw_snail_sprite(
    dst: &mut [u32],
    w: i32,
    h: i32,
    sp: &FishSprite,
    ax: f32,
    ay: f32,
    surf_angle: f32,
    flip_x: bool,
    scale: f32,
    water: (u8, u8, u8),
    clarity: f32,
    dim: f32,
) {
    let sw = (sp.w - 1) as f32;
    let sh = (sp.h - 1) as f32;
    let draw_w = (sp.w as f32) * scale;
    let draw_h = (sp.h as f32) * scale;
    let rad = draw_w.hypot(draw_h) * 0.65 + 4.0;

    let x0 = ((ax - rad) as i32).max(0);
    let x1 = ((ax + rad) as i32).min(w - 1);
    let y0 = ((ay - rad) as i32).max(0);
    let y1 = ((ay + rad) as i32).min(h - 1);
    if x0 > x1 || y0 > y1 {
        return;
    }

    let ca = surf_angle.cos();
    let sa_sin = surf_angle.sin();
    let inv_sc = 1.0 / scale.max(0.05);
    let foot_v = sh * 0.94; // flat muscular foot sits at bottom edge of sprite!
    let half_u = sw * 0.5;

    let clarity_i = (clarity.clamp(0.0, 1.0) * 256.0) as u32;
    let haze_i = 256 - clarity_i;
    let dim_i = (dim.clamp(0.15, 1.2) * 256.0) as u32;
    let wr = water.0 as u32;
    let wg = water.1 as u32;
    let wb = water.2 as u32;

    for py in y0..=y1 {
        let dy = (py as f32) - ay;
        let row_off = (py as usize) * (w as usize);
        for px in x0..=x1 {
            let dx = (px as f32) - ax;
            // Inverse rotate into sprite local space (anchor at foot center: u = half_u, v = foot_v)
            let lx = (dx * ca + dy * sa_sin) * inv_sc;
            let ly = (-dx * sa_sin + dy * ca) * inv_sc;
            let mut u = half_u + lx;
            if flip_x {
                u = sw - u;
            }
            let v = foot_v + ly;
            if u < 0.0 || u > sw || v < 0.0 || v > sh {
                continue;
            }
            let p = sample_bilinear(sp, u, v);
            let sa = p[3];
            if sa < 10 {
                continue;
            }
            let mut sr = (p[0] * dim_i) >> 8;
            let mut sg = (p[1] * dim_i) >> 8;
            let mut sb = (p[2] * dim_i) >> 8;
            if haze_i > 0 {
                sr = (sr * clarity_i + wr * haze_i) >> 8;
                sg = (sg * clarity_i + wg * haze_i) >> 8;
                sb = (sb * clarity_i + wb * haze_i) >> 8;
            }
            let idx = row_off + (px as usize);
            dst[idx] = alpha_blend_px(dst[idx], sr.min(255), sg.min(255), sb.min(255), sa);
        }
    }
}

/// Renders subtle translucent green aquarium algae growing on the front glass (scrubbed away by the magnetic pad!).
fn draw_glass_algae(dst: &mut [u32], w: i32, h: i32, algae: &[f32; ALGAE_W * ALGAE_H], theme: Theme) {
    let wf = w.max(1) as f32;
    let hf = h.max(1) as f32;
    let (ar, ag, ab) = match theme {
        Theme::PlantedFreshwater => (58u32, 118u32, 46u32),
        Theme::CoralReef => (64, 128, 56),
        Theme::MidnightTank => (26, 62, 34),
        Theme::MinimalOled => (28, 52, 28),
    };
    let cw = wf / (ALGAE_W as f32);
    let ch = hf / (ALGAE_H as f32);

    // Block-accelerated bilinear rendering: completely skips clean cells (algae < 0.02)!
    for gy in 0..ALGAE_H {
        let gy1 = (gy + 1).min(ALGAE_H - 1);
        let py0 = ((gy as f32) * ch) as i32;
        let py1 = (((gy + 1) as f32) * ch).ceil() as i32;
        let y_lo = py0.max(14);
        let y_hi = py1.min(h - 16);
        if y_lo >= y_hi { continue; }

        for gx in 0..ALGAE_W {
            let gx1 = (gx + 1).min(ALGAE_W - 1);
            let a00 = algae[gy * ALGAE_W + gx];
            let a10 = algae[gy * ALGAE_W + gx1];
            let a01 = algae[gy1 * ALGAE_W + gx];
            let a11 = algae[gy1 * ALGAE_W + gx1];
            if a00 < 0.02 && a10 < 0.02 && a01 < 0.02 && a11 < 0.02 {
                continue;
            }
            let px0 = ((gx as f32) * cw) as i32;
            let px1 = (((gx + 1) as f32) * cw).ceil() as i32;
            let x_lo = px0.max(10);
            let x_hi = px1.min(w - 10);
            if x_lo >= x_hi { continue; }

            let inv_cw = 1.0 / cw.max(1.0);
            let inv_ch = 1.0 / ch.max(1.0);
            for py in y_lo..y_hi {
                let fy = ((py as f32) - (gy as f32) * ch) * inv_ch;
                let a_l = a00 + (a01 - a00) * fy;
                let a_r = a10 + (a11 - a10) * fy;
                let row = (py as usize) * (w as usize);
                for px in x_lo..x_hi {
                    let fx = ((px as f32) - (gx as f32) * cw) * inv_cw;
                    let val = a_l + (a_r - a_l) * fx;
                    if val < 0.02 { continue; }
                    // Organic mottled algae texture so it looks like real glass biofilm, not flat green
                    let mottle = 0.72 + 0.28 * hash2(px / 4, py / 4);
                    let sa = ((val * mottle * 115.0).min(135.0)) as u32;
                    let idx = row + (px as usize);
                    dst[idx] = alpha_blend_px(dst[idx], ar, ag, ab, sa);
                }
            }
        }
    }
}

/// Renders a realistic draggable magnetic aquarium glass cleaning pad (Mag-Float style) on the front glass!
fn draw_mag_pad(dst: &mut [u32], w: i32, h: i32, pad: &MagPad) {
    let hw = pad.half_w;
    let hh = pad.half_h;
    let rad = 7.0f32;
    let x0 = ((pad.x - hw - 6.0) as i32).max(0);
    let x1 = ((pad.x + hw + 10.0) as i32).min(w - 1);
    let y0 = ((pad.y - hh - 6.0) as i32).max(0);
    let y1 = ((pad.y + hh + 10.0) as i32).min(h - 1);
    if x0 > x1 || y0 > y1 { return; }

    for py in y0..=y1 {
        let dy = (py as f32) - pad.y;
        let row = (py as usize) * (w as usize);
        for px in x0..=x1 {
            let dx = (px as f32) - pad.x;

            // Soft glass drop shadow slightly offset bottom-right
            let sdx = (dx - 4.0).abs() - (hw - rad);
            let sdy = (dy - 5.0).abs() - (hh - rad);
            let sd = sdx.max(0.0).hypot(sdy.max(0.0)) + sdx.max(sdy).min(0.0) - rad;
            if sd < 4.0 && sd > -2.0 {
                let sa = (((4.0 - sd) / 6.0).clamp(0.0, 1.0) * 65.0) as u32;
                let idx = row + (px as usize);
                dst[idx] = alpha_blend_px(dst[idx], 4, 8, 12, sa);
            }

            // Rounded-rectangle SDF for magnetic pad body
            let qx = dx.abs() - (hw - rad);
            let qy = dy.abs() - (hh - rad);
            let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - rad;
            if d > 1.0 {
                continue;
            }
            let aa = (1.0 - d).clamp(0.0, 1.0);

            // Outer charcoal casing + subtle aqua-blue trim stripe + raised ergonomic center grip handle
            let is_trim = d > -3.2;
            let on_handle = dx.abs() < hw * 0.36 && dy.abs() < hh * 0.62;
            let (mut r, mut g, mut b) = if is_trim {
                (38.0f32, 92.0f32, 118.0f32) // subtle marine-teal rim accent
            } else if on_handle {
                let ridge = if ((dy as i32) % 6).abs() < 2 { 1.16 } else { 0.92 };
                (54.0 * ridge, 58.0 * ridge, 64.0 * ridge) // ribbed ergonomic grip handle
            } else {
                (30.0, 34.0, 39.0) // matte dark-slate body
            };

            // Top-left bevel specular highlight (stronger when actively dragged!)
            let bevel = (-dy / hh * 0.35 - dx / hw * 0.25 + 0.5).clamp(0.25, 1.25);
            let drag_glow = if pad.dragging { 1.18 } else { 1.0 };
            r = (r * bevel * drag_glow).clamp(0.0, 255.0);
            g = (g * bevel * drag_glow).clamp(0.0, 255.0);
            b = (b * bevel * drag_glow).clamp(0.0, 255.0);

            let idx = row + (px as usize);
            dst[idx] = alpha_blend_px(dst[idx], r as u32, g as u32, b as u32, (aa * 245.0) as u32);
        }
    }
}

/// Renders a realistic, gently undulating live aquarium water surface meniscus along the top of the tank
/// (soft dark-aqua air strip under the hood + silky Snell's-window underside reflection fading smoothly into water).
fn draw_live_water_surface(dst: &mut [u32], w: i32, h: i32, theme: Theme, time: f32) {
    let wf = w.max(1) as f32;
    let hf = h.max(1) as f32;
    let top_bar = 14i32;
    let max_y = ((hf * 0.088) as i32).min(h - 1);
    if max_y <= top_bar {
        return;
    }

    let (surf, _, deep) = theme.water_colors();
    let brightness = match theme {
        Theme::PlantedFreshwater => 1.0f32,
        Theme::CoralReef => 1.12,
        Theme::MidnightTank => 0.48,
        Theme::MinimalOled => 0.34,
    };

    let air_r = (deep.0 as f32 * 0.55) as u32;
    let air_g = (deep.1 as f32 * 0.65) as u32;
    let air_b = (deep.2 as f32 * 0.78) as u32;

    let crest_r = ((surf.0 as f32 + 135.0 * brightness).min(255.0)) as u32;
    let crest_g = ((surf.1 as f32 + 155.0 * brightness).min(255.0)) as u32;
    let crest_b = ((surf.2 as f32 + 165.0 * brightness).min(255.0)) as u32;

    for x in 10..(w - 10).max(10) {
        let nx = (x as f32) / wf;
        // Centered overhead aquarium LED light falloff
        let led = (1.0 - ((nx - 0.5) * 1.35).powi(2)).clamp(0.30, 1.0);

        // Smooth, natural multi-wave front waterline (gentle lapping!)
        let w1 = (nx * 14.0 + time * 1.35).sin();
        let w2 = (nx * 29.0 - time * 1.95 + 0.8).sin();
        let w3 = (nx * 51.0 + time * 2.60).cos();
        let y_front = hf * 0.036 + (w1 * 2.2 + w2 * 1.1 + w3 * 0.5);
        // Subtle receding back-glass waterline reflection slightly below front meniscus
        let y_back = hf * 0.056 + (w1 * 1.3 - w2 * 0.8);

        for y in top_bar..=max_y {
            let yf = y as f32;
            let idx = (y as usize) * (w as usize) + (x as usize);

            if yf < y_front - 1.0 {
                // Clean glass air space between hood & water surface (subtle LED glow in center)
                let t = ((yf - top_bar as f32) / (y_front - top_bar as f32).max(1.0)).clamp(0.0, 1.0);
                let led_glow = (led * 34.0 * brightness * (0.4 + 0.6 * t)) as u32;
                let r = (air_r + (led_glow * 7) / 10).min(255);
                let g = (air_g + led_glow).min(255);
                let b = (air_b + (led_glow * 11) / 10).min(255);
                dst[idx] = alpha_blend_px(dst[idx], r, g, b, 195);
            } else if yf <= y_front + 2.5 {
                // Crisp silky glass-water meniscus rim (glints softly with wave slope)
                let d = ((yf - y_front).abs() / 2.5).clamp(0.0, 1.0);
                let glint = (0.65 + 0.35 * (w2 * 0.5 + 0.5)) * led;
                let a = ((1.0 - d * d) * 185.0 * glint * brightness).clamp(0.0, 215.0) as u32;
                dst[idx] = alpha_blend_px(dst[idx], crest_r, crest_g, crest_b, a);
            } else if yf < y_back + 14.0 {
                // Soft underwater underside-of-surface mirror band (Snell's window shimmer)
                let d_back = ((yf - y_back).abs() / 6.0).clamp(0.0, 1.0);
                let band = (1.0 - d_back * d_back) * 0.55;
                let fade = (1.0 - (yf - y_front) / (hf * 0.052)).clamp(0.0, 1.0);
                let shimmer = (0.35 + 0.65 * ((nx * 24.0 - time * 1.4 + yf * 0.12).sin() * 0.5 + 0.5)) * led;
                let a = ((fade * 0.45 + band) * shimmer * 95.0 * brightness).clamp(0.0, 130.0) as u32;
                if a > 2 {
                    dst[idx] = alpha_blend_px(dst[idx], crest_r, crest_g, crest_b, a);
                }
            }
        }
    }
}

/// Ultra-lightweight dynamic volumetric light shafts ("god-rays") shining down through the live top waves!
/// Computes a 1D wave-refracted focus profile ONCE per frame, then projects slanted shimmering beams
/// with 2-row vertical stepping (< 0.25 ms/frame!).
fn draw_dynamic_light_rays(
    dst: &mut [u32],
    w: i32,
    h: i32,
    theme: Theme,
    time: f32,
    prof: &mut Vec<u16>,
) {
    let wu = w as usize;
    if prof.len() != wu {
        prof.resize(wu, 0);
    }

    // Theme-tuned light shaft tint (R, G, B) & strength
    let (lr, lg, lb, strength): (u32, u32, u32, f32) = match theme {
        Theme::PlantedFreshwater => (185, 245, 240, 1.00),
        Theme::CoralReef => (195, 248, 255, 1.15),
        Theme::MidnightTank => (130, 185, 235, 0.48),
        Theme::MinimalOled => (90, 145, 185, 0.24),
    };

    let wf = w.max(1) as f32;
    let hf = h.max(1) as f32;
    let span_cycles = (wf / hf.max(1.0)).clamp(1.2, 4.5);

    for x in 0..wu {
        let nx = (x as f32) / wf;
        let u = nx * span_cycles;
        // Driven by the same live surface waves as `draw_live_water_surface`!
        let w1 = (u * 7.8 + time * 1.15).sin() * 0.5 + 0.5;
        let w2 = (u * 14.5 - time * 1.55 + 0.8).sin() * 0.5 + 0.5;
        let w3 = (u * 4.2 + time * 0.55 - 1.2).cos() * 0.5 + 0.5;
        let focus = (w1 * w2 * 0.72 + w1 * w3 * 0.48).clamp(0.0, 1.0);
        let beam = if focus > 0.30 {
            let t = (focus - 0.30) / 0.70;
            t * t
        } else {
            0.0
        };
        let hood = (1.0 - ((nx - 0.5) * 1.65).powi(2)).clamp(0.12, 1.0);
        prof[x] = ((beam * hood * strength * 42.0).min(54.0)) as u16;
    }

    let y_start = ((hf * 0.042) as i32).max(14);
    let y_end = ((hf * 0.885) as i32).min(h - 16);
    let y_span = (y_end - y_start).max(1) as f32;
    let x_min = 12usize.min(wu);
    let x_max = (wu.saturating_sub(12)).max(x_min);

    let mut y = y_start;
    while y < y_end {
        let ny = (y - y_start) as f32 / y_span;
        let v_fade = ((1.0 - ny * 0.82) * (1.0 - ny * 0.35) * 256.0) as u32;
        let shift = ((y - y_start) as f32 * (0.19 + 0.025 * (time * 0.45).sin())) as i32;
        let row0 = (y as usize) * wu;
        let has_r1 = y + 1 < y_end;
        let row1 = if has_r1 { ((y + 1) as usize) * wu } else { row0 };

        for x in x_min..x_max {
            let sx = (x as i32 - shift).clamp(0, w - 1) as usize;
            let p = prof[sx] as u32;
            if p == 0 {
                continue;
            }
            let a = (p * v_fade) >> 8;
            if a == 0 {
                continue;
            }
            let ar = (lr * a) >> 8;
            let ag = (lg * a) >> 8;
            let ab = (lb * a) >> 8;

            let px0 = dst[row0 + x];
            let r0 = (((px0 >> 16) & 0xFF) + ar).min(255);
            let g0 = (((px0 >> 8) & 0xFF) + ag).min(255);
            let b0 = ((px0 & 0xFF) + ab).min(255);
            dst[row0 + x] = 0xFF00_0000 | (r0 << 16) | (g0 << 8) | b0;

            if has_r1 {
                let px1 = dst[row1 + x];
                let r1 = (((px1 >> 16) & 0xFF) + ar).min(255);
                let g1 = (((px1 >> 8) & 0xFF) + ag).min(255);
                let b1 = ((px1 & 0xFF) + ab).min(255);
                dst[row1 + x] = 0xFF00_0000 | (r1 << 16) | (g1 << 8) | b1;
            }
        }
        y += 2;
    }
}

/// Live shimmering caustic light ribbons dancing across the sandy aquarium floor!
fn draw_sand_caustics(dst: &mut [u32], w: i32, h: i32, theme: Theme, time: f32) {
    let strength: f32 = match theme {
        Theme::PlantedFreshwater => 24.0,
        Theme::CoralReef => 30.0,
        Theme::MidnightTank => 11.0,
        Theme::MinimalOled => 5.0,
    };
    let wf = w.max(1) as f32;
    let hf = h.max(1) as f32;
    let wu = w as usize;
    let y0 = ((hf * 0.845) as i32).max(0);
    let y1 = ((hf * 0.968) as i32).min(h - 16);
    if y0 >= y1 {
        return;
    }
    let y_span = (y1 - y0).max(1) as f32;
    let span_cycles = (wf / hf.max(1.0)).clamp(1.2, 4.5);

    let mut y = y0;
    while y < y1 {
        let ty = (y - y0) as f32 / y_span;
        let env = (ty * (1.0 - ty) * 4.0).clamp(0.0, 1.0) * strength;
        if env < 1.5 {
            y += 2;
            continue;
        }
        let row0 = (y as usize) * wu;
        let has_r1 = y + 1 < y1;
        let row1 = if has_r1 { ((y + 1) as usize) * wu } else { row0 };
        let z_phase = ty * 6.5;

        for x in 12..(wu.saturating_sub(12)) {
            let nx = (x as f32) / wf;
            let u = nx * span_cycles;
            let c1 = (u * 13.0 + time * 1.45 + z_phase).sin();
            let c2 = (u * 21.0 - time * 1.85 - z_phase * 1.3).cos();
            let net = (c1 + c2) * 0.5;
            if net <= 0.25 {
                continue;
            }
            let t = (net - 0.25) / 0.75;
            let add = (t * t * env) as u32;
            if add == 0 {
                continue;
            }
            let ar = (add * 82) / 100;
            let ag = add;
            let ab = (add * 92) / 100;

            let px0 = dst[row0 + x];
            let r0 = (((px0 >> 16) & 0xFF) + ar).min(255);
            let g0 = (((px0 >> 8) & 0xFF) + ag).min(255);
            let b0 = ((px0 & 0xFF) + ab).min(255);
            dst[row0 + x] = 0xFF00_0000 | (r0 << 16) | (g0 << 8) | b0;

            if has_r1 {
                let px1 = dst[row1 + x];
                let r1 = (((px1 >> 16) & 0xFF) + ar).min(255);
                let g1 = (((px1 >> 8) & 0xFF) + ag).min(255);
                let b1 = ((px1 & 0xFF) + ab).min(255);
                dst[row1 + x] = 0xFF00_0000 | (r1 << 16) | (g1 << 8) | b1;
            }
        }
        y += 2;
    }
}

/// Crisp dark anodized aquarium frame trim + subtle inner glass bevel & glare along screen borders.
fn draw_aquarium_frame_overlay(dst: &mut [u32], w: i32, h: i32) {
    let top_bar = 14i32;
    let bot_bar = 16i32;
    let side_bar = 10i32;

    // Top & bottom aquarium hood/base trim
    for y in 0..top_bar.min(h) {
        let row = (y as usize) * (w as usize);
        let shade = if y == top_bar - 1 { 56u32 } else if y == top_bar - 2 { 30u32 } else { 14 + (y as u32) };
        let px = 0xFF00_0000 | (shade << 16) | ((shade + 3) << 8) | (shade + 7);
        dst[row..row + (w as usize)].fill(px);
    }
    for y in (h - bot_bar).max(0)..h {
        let row = (y as usize) * (w as usize);
        let d = (y - (h - bot_bar)) as u32;
        let shade = if d == 0 { 52u32 } else if d == 1 { 28u32 } else { 16u32.saturating_sub(d / 3) };
        let px = 0xFF00_0000 | (shade << 16) | ((shade + 2) << 8) | (shade + 5);
        dst[row..row + (w as usize)].fill(px);
    }

    // Left & right side frame trim + crisp 2px inner glass reflection edge
    for y in top_bar..(h - bot_bar).max(top_bar) {
        let row = (y as usize) * (w as usize);
        for x in 0..side_bar.min(w) {
            let shade = if x == side_bar - 1 { 52u32 } else { 14 + (x as u32) };
            dst[row + x as usize] = 0xFF00_0000 | (shade << 16) | ((shade + 3) << 8) | (shade + 7);
        }
        // Subtle 3px inner glass rim specular refraction on left
        for k in 0..3 {
            let x = side_bar + k;
            if x < w {
                let a = (52 - k * 16) as u32;
                let idx = row + x as usize;
                dst[idx] = alpha_blend_px(dst[idx], 190, 232, 245, a);
            }
        }
        for x in (w - side_bar).max(0)..w {
            let d = (x - (w - side_bar)) as u32;
            let shade = if d == 0 { 52u32 } else { 22u32.saturating_sub(d) };
            dst[row + x as usize] = 0xFF00_0000 | (shade << 16) | ((shade + 3) << 8) | (shade + 7);
        }
        // Subtle 3px inner glass rim specular refraction on right
        for k in 0..3 {
            let x = w - side_bar - 1 - k;
            if x >= 0 {
                let a = (52 - k * 16) as u32;
                let idx = row + x as usize;
                dst[idx] = alpha_blend_px(dst[idx], 190, 232, 245, a);
            }
        }
    }
}

/// Glassy translucent aquarium bubble with soft rim and bright top-left specular catchlight.
fn draw_bubble_soft(dst: &mut [u32], w: i32, h: i32, b: &Bubble, col: (u8, u8, u8)) {
    let r = b.r;
    let x0 = ((b.x - r - 1.0) as i32).max(0);
    let x1 = ((b.x + r + 1.0) as i32).min(w - 1);
    let y0 = ((b.y - r - 1.0) as i32).max(0);
    let y1 = ((b.y + r + 1.0) as i32).min(h - 1);

    for py in y0..=y1 {
        let dy = (py as f32) - b.y;
        let row_off = (py as usize) * (w as usize);
        for px in x0..=x1 {
            let dx = (px as f32) - b.x;
            let d = (dx * dx + dy * dy).sqrt();
            if d > r + 0.8 {
                continue;
            }
            let nr = d / r.max(0.5);
            // Translucent glass shell: faint interior, brighter rim
            let rim = ((nr - 0.55) / 0.45).clamp(0.0, 1.0);
            let outer_aa = (r + 0.8 - d).clamp(0.0, 1.0);
            let mut a = (0.10 + rim * rim * 0.42) * outer_aa;
            let mut sr = col.0 as f32;
            let mut sg = col.1 as f32;
            let mut sb = col.2 as f32;

            // Crisp top-left specular dot
            let gx = dx + r * 0.34;
            let gy = dy + r * 0.34;
            let gd = (gx * gx + gy * gy).sqrt();
            let gr = (r * 0.34).max(0.9);
            if gd < gr {
                let gl = (1.0 - gd / gr).powi(2);
                sr = sr + (255.0 - sr) * gl;
                sg = sg + (255.0 - sg) * gl;
                sb = sb + (255.0 - sb) * gl;
                a = (a + gl * 0.72).min(0.92);
            }

            let idx = row_off + (px as usize);
            dst[idx] = alpha_blend_px(dst[idx], sr as u32, sg as u32, sb as u32, (a * 255.0) as u32);
        }
    }
}

#[inline]
fn blend_rgb(a: (u8, u8, u8), b: (u8, u8, u8), t: f32) -> (u8, u8, u8) {
    let t = t.clamp(0.0, 1.0);
    let inv = 1.0 - t;
    (
        (a.0 as f32 * inv + b.0 as f32 * t) as u8,
        (a.1 as f32 * inv + b.1 as f32 * t) as u8,
        (a.2 as f32 * inv + b.2 as f32 * t) as u8,
    )
}

#[inline]
fn hash2(x: i32, y: i32) -> f32 {
    let mut n = (x.wrapping_mul(374761393) ^ y.wrapping_mul(668265263)) as u32;
    n = (n ^ (n >> 13)).wrapping_mul(1274126177);
    ((n ^ (n >> 16)) & 0xFF) as f32 / 255.0
}

/// Pre-renders a mathematically exact 1-point perspective 3D glass aquarium backdrop ONCE into a 32-bit BGRA buffer,
/// then composites photorealistic river-rock & coral mounds and background sea grass directly into the cache (0 ms/frame!).
fn paint_aquarium_backdrop(pixels: &mut [u32], w: i32, h: i32, theme: Theme, decor: &DecorBank) {
    let (surf, mid, deep) = theme.water_colors();
    let (sand_l, sand_d, _rock_l, _rock_d) = theme.substrate_colors();
    let wf = w.max(1) as f32;
    let hf = h.max(1) as f32;

    // Exact 1-point perspective 3D glass tank coordinates (aspect-aware for single & multi-monitor spans!)
    let l0: f32 = 10.0 / wf;
    let r0: f32 = 1.0 - 10.0 / wf;
    let t0: f32 = 14.0 / hf;
    let b0: f32 = 1.0 - 16.0 / hf;
    // Side-glass perspective inset scales with height so ultrawide/dual monitors keep crisp realistic glass corners!
    let side_inset = ((hf * 0.13) / wf).clamp(0.025, 0.095);
    let l1: f32 = l0 + side_inset;
    let r1: f32 = r0 - side_inset;
    const T1: f32 = 0.098;
    const B1: f32 = 0.838;
    const WATER_FRONT: f32 = 0.044;
    const SAND_FRONT: f32 = 0.922;
    let sand_tile_w = (hf * 1.85).max(1.0);

    let mut sand_front_y = vec![0.0f32; w as usize];
    for x in 0..w {
        let nx = (x as f32) / wf;
        sand_front_y[x as usize] = hf * (SAND_FRONT + 0.012 * (nx * 7.0).sin() + 0.006 * (nx * 17.0 + 0.8).cos());
    }

    for y in 0..h {
        let yf = y as f32;
        let ny = yf / hf;
        let row_off = (y as usize) * (w as usize);

        // Smooth 3-stop underwater color for this row
        let (wr, wg, wb) = if ny < 0.45 {
            let t = ny / 0.45;
            (
                surf.0 as f32 * (1.0 - t) + mid.0 as f32 * t,
                surf.1 as f32 * (1.0 - t) + mid.1 as f32 * t,
                surf.2 as f32 * (1.0 - t) + mid.2 as f32 * t,
            )
        } else {
            let t = ((ny - 0.45) / 0.55).min(1.0);
            (
                mid.0 as f32 * (1.0 - t) + deep.0 as f32 * t,
                mid.1 as f32 * (1.0 - t) + deep.1 as f32 * t,
                mid.2 as f32 * (1.0 - t) + deep.2 as f32 * t,
            )
        };

        // Top & bottom perspective left/right x-boundaries at this row `ny`
        let top_left_x = if ny <= T1 { l0 + (l1 - l0) * ((ny - t0) / (T1 - t0)).clamp(0.0, 1.0) } else { l1 };
        let top_right_x = if ny <= T1 { r0 - (r0 - r1) * ((ny - t0) / (T1 - t0)).clamp(0.0, 1.0) } else { r1 };
        let bot_left_x = if ny >= B1 { l1 - (l1 - l0) * ((ny - B1) / (b0 - B1)).clamp(0.0, 1.0) } else { l1 };
        let bot_right_x = if ny >= B1 { r1 + (r0 - r1) * ((ny - B1) / (b0 - B1)).clamp(0.0, 1.0) } else { r1 };

        for x in 0..w {
            let xf = x as f32;
            let nx = xf / wf;
            let xi = x as usize;

            let mut r = wr;
            let mut g = wg;
            let mut b = wb;

            // 1. Soft overhead LED light pool at top of water (live meniscus & ripples drawn per-frame on top!)
            if ny < 0.16 {
                let led = (1.0 - ((nx - 0.5) * 1.35).powi(2)).clamp(0.20, 1.0);
                let t = (1.0 - ny / 0.16).powi(2);
                let boost = t * led * if theme == Theme::MinimalOled { 10.0 } else if theme == Theme::MidnightTank { 16.0 } else { 32.0 };
                r += boost * 0.72;
                g += boost * 1.00;
                b += boost * 1.06;
            }

            // 2. True 1-Point Perspective Left & Right Side-Glass Panels (subtle thick-glass aqua reflection!)
            let in_left_glass = nx < top_left_x.min(bot_left_x) && ny >= t0 && ny <= sand_front_y[xi] / hf;
            let in_right_glass = nx > top_right_x.max(bot_right_x) && ny >= t0 && ny <= sand_front_y[xi] / hf;
            if in_left_glass || in_right_glass {
                let d_side = if in_left_glass {
                    ((top_left_x.min(bot_left_x) - nx) / (l1 - l0)).clamp(0.0, 1.0)
                } else {
                    ((nx - top_right_x.max(bot_right_x)) / (r0 - r1)).clamp(0.0, 1.0)
                };
                // Thick aquarium side-glass has a slightly cooler, darker aqua total-internal-reflection sheen
                let tint = 1.0 - d_side * 0.22;
                r = r * tint * 0.90;
                g = g * tint * 1.04 + d_side * 8.0;
                b = b * tint * 1.06 + d_side * 10.0;
            }

            // 3. Volumetric diagonal sunlight shafts inside the water volume
            if theme != Theme::MinimalOled && ny >= WATER_FRONT && ny < B1 + 0.06 {
                let ray_coord = nx * 5.2 - ny * 1.65;
                let ray1 = ((ray_coord * 3.14159).sin() * 0.5 + 0.5).powi(4);
                let ray2 = (((nx * 8.4 - ny * 2.4 + 1.1) * 3.14159).sin() * 0.5 + 0.5).powi(5);
                let fade = (1.0 - ny * 0.88).max(0.0);
                let ray = (ray1 * 18.0 + ray2 * 10.0) * fade * if theme == Theme::MidnightTank { 0.45 } else { 1.0 };
                r += ray * 0.65;
                g += ray * 1.0;
                b += ray * 1.05;
            }

            // 4. Photorealistic Sand & River-Pebble Aquarium Floor (`sand_floor.rgba`, bilinear!)
            let sand_top_y = hf * 0.785;
            if yf >= sand_top_y {
                let sand_h = (hf * 0.992 - sand_top_y).max(1.0);
                let tz = ((yf - sand_top_y) / sand_h).clamp(0.0, 1.0);
                let u_norm = mirror_tile(xf / sand_tile_w);
                let su = u_norm * ((decor.sand_floor.w - 1) as f32);
                let sv = tz * ((decor.sand_floor.h - 1) as f32);
                let p = sample_bilinear(&decor.sand_floor, su, sv);
                if p[3] > 6 {
                    let sand_dim = match theme {
                        Theme::PlantedFreshwater => 0.88f32,
                        Theme::CoralReef => 1.00,
                        Theme::MidnightTank => 0.42,
                        Theme::MinimalOled => 0.30,
                    };
                    // Soft underwater depth haze near the back horizon (tz=0), razor-crisp in front (tz=1)
                    let clarity = 0.48 + tz * 0.42;
                    let sr = (p[0] as f32 * sand_dim) * clarity + deep.0 as f32 * (1.0 - clarity);
                    let sg = (p[1] as f32 * sand_dim) * clarity + deep.1 as f32 * (1.0 - clarity);
                    let sb = (p[2] as f32 * sand_dim) * clarity + deep.2 as f32 * (1.0 - clarity);
                    let a = (p[3] as f32) / 255.0;
                    r = r * (1.0 - a) + sr * a;
                    g = g * (1.0 - a) + sg * a;
                    b = b * (1.0 - a) + sb * a;
                }
            }

            // 6. Exact 1-Point Perspective Silicone Corner Seams (back verticals + 4 converging edges!)
            let d_bl_vert = if ny >= T1 && ny <= B1 { (nx - l1).abs() } else { 1.0 };
            let d_br_vert = if ny >= T1 && ny <= B1 { (nx - r1).abs() } else { 1.0 };
            let d_back_top = if nx >= l1 && nx <= r1 { (ny - T1).abs() } else { 1.0 };
            let d_back_bot = if nx >= l1 && nx <= r1 { (ny - B1).abs() } else { 1.0 };
            let d_tl = seg_dist(nx, ny, l0, t0, l1, T1);
            let d_tr = seg_dist(nx, ny, r0, t0, r1, T1);
            let d_bl = seg_dist(nx, ny, l0, b0, l1, B1);
            let d_br = seg_dist(nx, ny, r0, b0, r1, B1);

            let seam_d = d_bl_vert.min(d_br_vert).min(d_tl).min(d_tr).min(d_bl).min(d_br);
            if seam_d < 0.0018 {
                let s_strength = (1.0 - seam_d / 0.0018) * 0.42;
                r *= 1.0 - s_strength;
                g *= 1.0 - s_strength * 0.90;
                b *= 1.0 - s_strength * 0.85;
            } else if d_back_top < 0.0016 || d_back_bot < 0.0016 {
                let s_strength = 0.22;
                r *= 1.0 - s_strength;
                g *= 1.0 - s_strength * 0.90;
                b *= 1.0 - s_strength * 0.85;
            }

            // 7. Ceramic Aquarium Air-Stone Bubbler (right floor x ≈ 84.5%) + Silicone Tube along exact r1 corner seam!
            if (nx - 0.845).abs() < 0.015 && (ny - 0.878).abs() < 0.011 {
                let lx = (nx - 0.845) / 0.015;
                let ly = (ny - 0.878) / 0.011;
                let lit = (0.72 - ly * 0.38 - lx * 0.15).clamp(0.25, 1.1);
                let grain = (hash2(x, y) - 0.5) * 20.0;
                r = (118.0 * lit + grain).clamp(0.0, 255.0);
                g = (146.0 * lit + grain).clamp(0.0, 255.0);
                b = (164.0 * lit + grain).clamp(0.0, 255.0);
            }
            {
                let d_horiz = seg_dist(nx, ny, 0.860, 0.880, r1, B1);
                let d_vert = seg_dist(nx, ny, r1, B1, r1, T1);
                let d_top = seg_dist(nx, ny, r1, T1, r0 - 0.005, t0);
                let d_tube = d_horiz.min(d_vert).min(d_top);
                if d_tube < 0.0020 {
                    let edge = 1.0 - (d_tube / 0.0020);
                    r = r * 0.58 + 185.0 * 0.42 * (0.65 + edge * 0.45);
                    g = g * 0.58 + 215.0 * 0.42 * (0.65 + edge * 0.45);
                    b = b * 0.58 + 228.0 * 0.42 * (0.65 + edge * 0.45);
                }
            }

            // 8. Subtle diagonal front-glass reflection sheen
            if theme != Theme::MinimalOled {
                let glare1 = (-((nx * 1.15 + ny * 0.85 - 0.30) / 0.042).powi(2)).exp() * 13.0;
                let glare2 = (-((nx * 1.15 + ny * 0.85 - 0.41) / 0.016).powi(2)).exp() * 8.0;
                let g_add = (glare1 + glare2) * (1.0 - ny * 0.65).max(0.0);
                r += g_add * 0.85;
                g += g_add * 0.96;
                b += g_add * 1.05;
            }

            let rb = r.clamp(0.0, 255.0) as u32;
            let gb = g.clamp(0.0, 255.0) as u32;
            let bb = b.clamp(0.0, 255.0) as u32;
            pixels[row_off + xi] = 0xFF00_0000 | (rb << 16) | (gb << 8) | bb;
        }
    }

    // Ground ambient-occlusion contact shadows on the sand bed under all 5 3D rock formations!
    let _ = decor;
    draw_ground_ao(pixels, w, h, wf * 0.110, hf * 0.916, hf * 0.22, 13.0, 0.36);
    draw_ground_ao(pixels, w, h, wf * 0.275, hf * 0.908, hf * 0.29, 14.0, 0.40);
    draw_ground_ao(pixels, w, h, wf * 0.510, hf * 0.902, hf * 0.22, 11.0, 0.32);
    draw_ground_ao(pixels, w, h, wf * 0.770, hf * 0.904, hf * 0.32, 14.0, 0.36);
    draw_ground_ao(pixels, w, h, wf * 0.710, hf * 0.915, hf * 0.26, 13.0, 0.40);
}

/// Seamless ping-pong mirror tiling in [0, 1] so the photographic sand bed never stretches across multi-monitor spans!
#[inline]
fn mirror_tile(t: f32) -> f32 {
    let m = t.rem_euclid(2.0);
    if m <= 1.0 { m } else { 2.0 - m }
}

#[inline]
fn seg_dist(px: f32, py: f32, x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    let dx = x2 - x1;
    let dy = y2 - y1;
    let len2 = dx * dx + dy * dy;
    if len2 < 1e-8 {
        return (px - x1).hypot(py - y1);
    }
    let t = (((px - x1) * dx + (py - y1) * dy) / len2).clamp(0.0, 1.0);
    (px - (x1 + t * dx)).hypot(py - (y1 + t * dy))
}

/// Generates a crisp 32x32 procedural aquarium clownfish tray icon.
pub fn create_fish_tray_icon() -> HICON {
    const S: i32 = 32;
    unsafe {
        let screen_dc = GetDC(null_mut());
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: S,
                biHeight: -S,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [RGBQUAD { rgbBlue: 0, rgbGreen: 0, rgbRed: 0, rgbReserved: 0 }],
        };

        let mut bits: *mut c_void = null_mut();
        let color_bmp = CreateDIBSection(screen_dc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        let mask_bmp = CreateCompatibleBitmap(screen_dc, S, S);
        ReleaseDC(null_mut(), screen_dc);

        if !bits.is_null() {
            let px = std::slice::from_raw_parts_mut(bits as *mut u32, (S * S) as usize);
            for y in 0..S {
                for x in 0..S {
                    let fx = (x as f32 - 15.5) / 14.5;
                    let fy = (y as f32 - 15.5) / 14.5;
                    let d = (fx * fx + fy * fy).sqrt();
                    let mut col: u32 = 0x00000000;
                    if d <= 1.0 {
                        col = 0xFF145666;
                        if d > 0.88 {
                            col = 0xFF349CB0;
                        }
                        let bx = (fx - 0.10) / 0.48;
                        let by = fy / 0.32;
                        let in_body = bx * bx + by * by <= 1.0;
                        let in_tail = fx < -0.26 && fx > -0.78 && fy.abs() < (-0.26 - fx) * 0.95;
                        if in_body || in_tail {
                            col = 0xFFF2681A;
                            if (fx - 0.08).abs() < 0.08 || (fx + 0.18).abs() < 0.06 {
                                col = 0xFFF8F8FA;
                            }
                        }
                        let ex = fx - 0.36;
                        let ey = fy + 0.07;
                        if ex * ex + ey * ey < 0.009 {
                            col = 0xFF101418;
                        }
                    }
                    px[(y * S + x) as usize] = col;
                }
            }
        }

        let mut info = ICONINFO {
            fIcon: 1,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask_bmp,
            hbmColor: color_bmp,
        };
        let icon = CreateIconIndirect(&mut info);
        DeleteObject(color_bmp);
        DeleteObject(mask_bmp);
        icon
    }
}
