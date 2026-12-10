use std::f32::consts::PI;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::sprites::Species;

pub const ALGAE_W: usize = 48;
pub const ALGAE_H: usize = 27;
pub const SECS_DAY: u64 = 24 * 3600;
pub const SECS_SICK: u64 = 2 * SECS_DAY; // 2 days without food -> sick (slow & greyer)
pub const SECS_DEAD: u64 = 7 * SECS_DAY; // 7 days (1 week) without food -> disappears
pub const MAX_POPULATION: usize = 44;    // natural carrying capacity of the tank

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum Gender {
    Male = 0,
    Female = 1,
}

impl Gender {
    pub fn from_u8(v: u8) -> Self {
        if v == 1 { Gender::Female } else { Gender::Male }
    }
}

pub fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum Theme {
    PlantedFreshwater = 0,
    CoralReef = 1,
    MidnightTank = 2,
    MinimalOled = 3,
}

impl Theme {
    pub fn from_u32(v: u32) -> Self {
        match v {
            1 => Theme::CoralReef,
            2 => Theme::MidnightTank,
            3 => Theme::MinimalOled,
            _ => Theme::PlantedFreshwater,
        }
    }

    pub fn water_colors(self) -> ((u8, u8, u8), (u8, u8, u8), (u8, u8, u8)) {
        match self {
            Theme::PlantedFreshwater => ((30, 114, 126), (14, 62, 78), (7, 30, 42)),
            Theme::CoralReef => ((38, 142, 184), (16, 82, 130), (9, 38, 74)),
            Theme::MidnightTank => ((12, 30, 62), (7, 16, 38), (3, 7, 20)),
            Theme::MinimalOled => ((16, 22, 28), (9, 13, 17), (4, 6, 9)),
        }
    }

    pub fn substrate_colors(self) -> ((u8, u8, u8), (u8, u8, u8), (u8, u8, u8), (u8, u8, u8)) {
        match self {
            Theme::PlantedFreshwater => ((138, 122, 92), (72, 60, 42), (72, 78, 72), (34, 40, 38)),
            Theme::CoralReef => ((184, 172, 142), (108, 98, 78), (94, 84, 96), (48, 42, 58)),
            Theme::MidnightTank => ((42, 50, 70), (18, 22, 36), (32, 38, 56), (14, 18, 30)),
            Theme::MinimalOled => ((32, 36, 40), (16, 18, 22), (26, 30, 34), (12, 14, 16)),
        }
    }

    pub fn plant_colors(self) -> ((u8, u8, u8), (u8, u8, u8)) {
        match self {
            Theme::PlantedFreshwater => ((46, 138, 78), (22, 72, 42)),
            Theme::CoralReef => ((52, 142, 120), (24, 74, 72)),
            Theme::MidnightTank => ((22, 68, 76), (10, 34, 44)),
            Theme::MinimalOled => ((30, 54, 46), (16, 30, 26)),
        }
    }

    pub fn bubble_color(self) -> (u8, u8, u8) {
        match self {
            Theme::PlantedFreshwater => (190, 242, 246),
            Theme::CoralReef => (210, 248, 255),
            Theme::MidnightTank => (130, 208, 255),
            Theme::MinimalOled => (124, 144, 156),
        }
    }
}

#[derive(Clone)]
pub struct Settings {
    pub theme: Theme,
    pub fish_count: usize,
    pub target_fps: u32,
    pub mouse_interact: bool,
    pub auto_pause: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Theme::PlantedFreshwater,
            fish_count: 20,
            target_fps: 24,
            mouse_interact: true,
            auto_pause: true,
        }
    }
}

impl Settings {
    pub fn ini_path() -> Option<std::path::PathBuf> {
        let exe = std::env::current_exe().ok()?;
        Some(exe.with_file_name("fishez.ini"))
    }

    pub fn load() -> Self {
        let mut s = Self::default();
        let Some(path) = Self::ini_path() else { return s };
        let Ok(text) = std::fs::read_to_string(path) else { return s };
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let k = k.trim();
            let v = v.trim();
            match k {
                "theme" => if let Ok(n) = v.parse::<u32>() { s.theme = Theme::from_u32(n); },
                "fish_count" => if let Ok(n) = v.parse::<usize>() { s.fish_count = n.clamp(4, 44); },
                "target_fps" => if let Ok(n) = v.parse::<u32>() { s.target_fps = n.clamp(10, 60); },
                "mouse_interact" => s.mouse_interact = v == "1" || v.eq_ignore_ascii_case("true"),
                "auto_pause" => s.auto_pause = v == "1" || v.eq_ignore_ascii_case("true"),
                _ => {}
            }
        }
        s
    }

    pub fn save(&self) {
        let Some(path) = Self::ini_path() else { return };
        let body = format!(
            "theme={}\nfish_count={}\ntarget_fps={}\nmouse_interact={}\nauto_pause={}\n",
            self.theme as u32,
            self.fish_count,
            self.target_fps,
            if self.mouse_interact { 1 } else { 0 },
            if self.auto_pause { 1 } else { 0 },
        );
        let _ = std::fs::write(path, body);
    }
}

pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    #[inline]
    pub fn next_u32(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        ((x.wrapping_mul(0x2545F4914F6CDD1D)) >> 32) as u32
    }

    #[inline]
    pub fn f32(&mut self) -> f32 {
        (self.next_u32() as f32) / (u32::MAX as f32)
    }

    #[inline]
    pub fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.f32()
    }
}

/// Natural species-driven behavioral state (lightweight randomized FSM, zero AI overhead).
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum FishState {
    Cruise,       // Normal swimming within species' preferred water zone
    RestHover,    // Calmly hovering/floating in place (Angelfish, Clownfish)
    ForageSand,   // Dipping nose-down to nibble algae/sand on substrate (Goldfish, Blue Tang)
    HideInPlants, // Ducking behind swaying plant blades or cave (babies, shy Tetras, Clownfish)
    PlayChase,    // Short energetic burst weaving/chasing around tankmates
    Courtship,    // Male & female same-species pair gently circling together before spawning fry!
    Flee,         // Quick 3D dart away from fast cursor or big approaching fish
}

struct SpeciesProfile {
    y_min: f32,        // preferred vertical zone top (fraction of tank height)
    y_max: f32,        // preferred vertical zone bottom
    rest_prob: f32,    // likelihood to hover calmly
    forage_prob: f32,  // likelihood to dip down & nibble sand/rocks
    hide_prob: f32,    // likelihood to tuck into plants
    chase_prob: f32,   // likelihood of playful burst
    shyness: f32,      // 0.0 (bold) .. 1.0 (skittish)
    curiosity: f32,    // 0.0 (aloof) .. 1.0 (swims up to glass for cursor)
    bob_amp: f32,      // characteristic vertical wiggle/bob (high for Clownfish!)
    bob_freq: f32,
    dart_rhythm: bool, // true for Cardinal Tetra stop-and-go darting
}

fn profile_for(sp: Species) -> SpeciesProfile {
    match sp {
        Species::Clownfish => SpeciesProfile {
            y_min: 0.42,
            y_max: 0.78,
            rest_prob: 0.25,
            forage_prob: 0.12,
            hide_prob: 0.30, // Loves ducking into its home plant/anemone territory!
            chase_prob: 0.14,
            shyness: 0.45,
            curiosity: 0.85,
            bob_amp: 24.0,   // Signature clownfish bouncy waddle!
            bob_freq: 4.8,
            dart_rhythm: false,
        },
        Species::CardinalTetra => SpeciesProfile {
            y_min: 0.30,
            y_max: 0.64,
            rest_prob: 0.14,
            forage_prob: 0.05,
            hide_prob: 0.22,
            chase_prob: 0.10,
            shyness: 0.90,   // Skittish shoaling fish; darts into cover when startled!
            curiosity: 0.12,
            bob_amp: 5.0,
            bob_freq: 3.0,
            dart_rhythm: true, // Quick stop-and-go darting bursts
        },
        Species::BlueTang => SpeciesProfile {
            y_min: 0.20,
            y_max: 0.60,
            rest_prob: 0.08,
            forage_prob: 0.24, // Grazes algae off boulders!
            hide_prob: 0.14,
            chase_prob: 0.26,  // Active, loves energetic sweeping bursts!
            shyness: 0.40,
            curiosity: 0.65,
            bob_amp: 8.0,
            bob_freq: 2.2,
            dart_rhythm: false,
        },
        Species::Angelfish => SpeciesProfile {
            y_min: 0.18,
            y_max: 0.56,
            rest_prob: 0.44,   // Stately regal gliding + long serene hovers
            forage_prob: 0.04,
            hide_prob: 0.24,   // Camouflages vertical stripes among tall plant blades
            chase_prob: 0.05,
            shyness: 0.20,
            curiosity: 0.45,
            bob_amp: 4.0,
            bob_freq: 1.5,
            dart_rhythm: false,
        },
        Species::FantailGoldfish => SpeciesProfile {
            y_min: 0.38,
            y_max: 0.80,
            rest_prob: 0.18,
            forage_prob: 0.42, // Constantly loves sifting & nibbling the sand!
            hide_prob: 0.08,
            chase_prob: 0.12,
            shyness: 0.15,     // Bold & friendly!
            curiosity: 0.95,   // Swims right up to the glass to greet you!
            bob_amp: 11.0,
            bob_freq: 2.6,
            dart_rhythm: false,
        },
    }
}

pub struct Fish {
    pub x: f32,
    pub y: f32,
    pub z: f32,           // 0.0 (deep back) .. 1.0 (close front glass)
    pub vx: f32,
    pub vy: f32,
    pub vz: f32,
    pub target_dir: f32,
    pub yaw: f32,
    pub facing: f32,
    pub pitch: f32,
    pub roll: f32,
    pub base_speed: f32,
    pub base_scale: f32,
    pub scale: f32,
    pub phase: f32,
    pub target_x: f32,
    pub target_y: f32,
    pub target_z: f32,
    pub home_side: f32,   // 0.09 (left plants) or 0.89 (right plants) for territory/hiding
    pub state: FishState,
    pub state_timer: f32,
    pub last_state: FishState,
    pub repeat_state_count: u8, // prevents repeating the same movement set over and over
    pub anchor_x: f32,          // anti-stuck pocket detector X
    pub anchor_y: f32,          // anti-stuck pocket detector Y
    pub stuck_time: f32,        // seconds spent wiggling in the same small pocket
    pub dart_timer: f32,  // used for Tetra stop-and-go rhythm
    pub turn_cd: f32,     // cooldown preventing frequent 180° left-right flipping in open water
    pub food_react_cd: f32, // staggered per-fish reaction delay so clicking doesn't sync-choreograph the tank!
    pub hunger: f32,       // 0.0 (full) .. 1.0 (eager for food)
    pub satiety: f32,      // 0.0 (hungry) .. 1.0 (just ate full capacity — loses interest in food!)
    pub gender: Gender,
    pub born_epoch: u64,   // Unix timestamp of birth (drives growth from fry -> juvenile -> adult -> elder!)
    pub last_fed_epoch: u64,
    pub last_mated_epoch: u64,
    pub sickness: f32,     // 0.0 (healthy) .. 1.0 (severely sick, days 2..7 without food)
    pub age_scale: f32,    // 0.38 (newborn fry) .. 1.0 (adult)
    pub elder_factor: f32, // 0.0 (young/prime) .. 1.0 (nearing natural lifespan)
    pub mate_target: Option<(f32, f32, f32)>,
    pub family_id: u32,      // Bonded parents & their offspring share a family_id and swim together!
    pub forager_trait: f32,  // 0.0 (mid-water lover) .. 1.0 (loves sifting the sand!)
    pub explorer_trait: f32, // 0.0 (shy/homebody) .. 1.0 (bold/curious explorer!)
    pub calm_trait: f32,     // 0.0 (energetic/playful) .. 1.0 (calm/serene glider!)
    pub excited: f32,
    pub mouth_open: f32,   // 0.0 (closed) .. 1.0 (open while lunging/gulping food!)
    pub species: Species,
}

impl Fish {
    /// Small fish & babies fill up after 1 pellet; larger adult fish after 2 pellets.
    pub fn meal_capacity(&self) -> f32 {
        if self.age_scale < 0.75 {
            return 1.0;
        }
        match self.species {
            Species::CardinalTetra | Species::Clownfish => 1.0,
            Species::BlueTang | Species::Angelfish | Species::FantailGoldfish => 2.0,
        }
    }

    /// Natural lifespan in days (~68..120 days).
    pub fn lifespan_days(&self) -> f32 {
        match self.species {
            Species::CardinalTetra => 68.0,
            Species::Clownfish => 96.0,
            Species::BlueTang => 105.0,
            Species::Angelfish => 92.0,
            Species::FantailGoldfish => 120.0,
        }
    }

    /// Natural mating cooldown in seconds (~7..14 days like real aquarium spawning cycles).
    pub fn mating_cooldown_secs(&self) -> u64 {
        match self.species {
            Species::CardinalTetra => 7 * SECS_DAY,
            Species::Clownfish => 10 * SECS_DAY,
            Species::Angelfish => 12 * SECS_DAY,
            Species::BlueTang | Species::FantailGoldfish => 14 * SECS_DAY,
        }
    }

    pub fn age_days(&self, now: u64) -> f32 {
        now.saturating_sub(self.born_epoch) as f32 / (SECS_DAY as f32)
    }

    pub fn is_baby(&self) -> bool {
        self.age_scale < 0.72
    }

    pub fn can_mate(&self, now: u64) -> bool {
        let age = self.age_days(now);
        let mature = age >= 10.0 && age <= self.lifespan_days() * 0.85;
        let healthy = self.sickness < 0.05 && now.saturating_sub(self.last_fed_epoch) < SECS_SICK;
        let off_cd = now.saturating_sub(self.last_mated_epoch) >= self.mating_cooldown_secs();
        mature && healthy && off_cd
    }
}

pub struct MagPad {
    pub x: f32,
    pub y: f32,
    pub half_w: f32,
    pub half_h: f32,
    pub dragging: bool,
    pub grab_ox: f32,
    pub grab_oy: f32,
}

pub struct FoodPellet {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub vy: f32,
    pub drift_phase: f32,
    pub life: f32,
}

pub struct Bubble {
    pub x: f32,
    pub y: f32,
    pub r: f32,
    pub vy: f32,
    pub drift_phase: f32,
    pub source: u8, // 0 = ambient, 1 = main right bubbler, 2 = left mini bubbler
    pub ephemeral: bool,
}

pub struct Snail {
    pub x: f32,
    pub y: f32,
    pub dir: f32,       // +1 or -1 along its path
    pub speed: f32,
    pub on_glass: bool, // true = climbs front glass edges; false = crawls on floor rocks
    pub path_t: f32,    // 0..1 parametric progress along glass perimeter or rock contour
    pub pause_timer: f32,
    pub angle: f32,     // body orientation angle (radians)
    pub scale: f32,
}

/// True 3D solid rock collision volume (height-proportional radii match rendered sprites on any monitor aspect ratio!).
/// Arches are modeled as left pillar + right pillar + top bridge so the center archway is genuinely HOLLOW and swim-through!
#[derive(Copy, Clone)]
pub struct RockSolid {
    pub x_frac: f32, // horizontal center as fraction of tank width
    pub x_off_h: f32, // additional horizontal offset as fraction of tank HEIGHT (matches aspect-locked sprite!)
    pub y_frac: f32, // vertical center as fraction of tank height
    pub rx_h: f32,   // horizontal radius as fraction of tank HEIGHT
    pub ry_h: f32,   // vertical radius as fraction of tank HEIGHT
    pub z_min: f32,  // back depth of this solid rock slab
    pub z_max: f32,  // front depth of this solid rock slab
}

pub const ROCK_SOLIDS: [RockSolid; 11] = [
    // 1. Far-left tall coral reef shoulder (x=0.11, z=0.62, h=0.27) — solid mass, fish can hide BEHIND it (z < 0.54)!
    RockSolid { x_frac: 0.11, x_off_h: 0.0, y_frac: 0.80, rx_h: 0.17, ry_h: 0.11, z_min: 0.54, z_max: 0.70 },

    // 2. Left-center GRAND Seiryu Arch Cave (x=0.275, z=0.48, h=0.35) — 3 solid pieces, HOLLOW center archway!
    RockSolid { x_frac: 0.275, x_off_h: -0.21, y_frac: 0.79, rx_h: 0.085, ry_h: 0.13, z_min: 0.40, z_max: 0.56 }, // left pillar
    RockSolid { x_frac: 0.275, x_off_h:  0.21, y_frac: 0.79, rx_h: 0.085, ry_h: 0.13, z_min: 0.40, z_max: 0.56 }, // right pillar
    RockSolid { x_frac: 0.275, x_off_h:  0.00, y_frac: 0.645, rx_h: 0.20, ry_h: 0.065, z_min: 0.40, z_max: 0.56 }, // top arch bridge

    // 3. Mid-tank sunken stone arch bridge (x=0.51, z=0.34, h=0.26) — deep background arch with hollow swim-through!
    RockSolid { x_frac: 0.51, x_off_h: -0.16, y_frac: 0.81, rx_h: 0.065, ry_h: 0.10, z_min: 0.26, z_max: 0.41 }, // left pillar
    RockSolid { x_frac: 0.51, x_off_h:  0.16, y_frac: 0.81, rx_h: 0.065, ry_h: 0.10, z_min: 0.26, z_max: 0.41 }, // right pillar
    RockSolid { x_frac: 0.51, x_off_h:  0.00, y_frac: 0.705, rx_h: 0.15, ry_h: 0.052, z_min: 0.26, z_max: 0.41 }, // top bridge

    // 4. Right-center TALL back Seiryu spire/arch (x=0.77, z=0.35, h=0.41) — forms back wall of 3D reef canyon!
    RockSolid { x_frac: 0.77, x_off_h: -0.24, y_frac: 0.76, rx_h: 0.095, ry_h: 0.16, z_min: 0.27, z_max: 0.42 }, // left pillar
    RockSolid { x_frac: 0.77, x_off_h:  0.24, y_frac: 0.76, rx_h: 0.095, ry_h: 0.16, z_min: 0.27, z_max: 0.42 }, // right pillar
    RockSolid { x_frac: 0.77, x_off_h:  0.00, y_frac: 0.59, rx_h: 0.23, ry_h: 0.075, z_min: 0.27, z_max: 0.42 }, // tall crown bridge

    // 5. Right-center foreground coral reef mound (x=0.71, z=0.58, h=0.31) — leaves open 3D canyon at z=0.43..0.50!
    RockSolid { x_frac: 0.71, x_off_h: 0.0, y_frac: 0.785, rx_h: 0.195, ry_h: 0.13, z_min: 0.50, z_max: 0.66 },
];

pub struct PlantBlade {
    pub base_x_frac: f32,
    pub height_frac: f32,
    pub width: f32,
    pub z: f32,           // 3D depth in tank (0.22 back .. 0.84 front)
    pub phase: f32,
    pub twist_phase: f32, // independent 3D axial twist phase
    pub lean: f32,
    pub bend: f32,
}

pub struct World {
    pub width: f32,
    pub height: f32,
    pub time: f32,
    pub rng: Rng,
    pub fish: Vec<Fish>,
    pub pellets: Vec<FoodPellet>,
    pub bubbles: Vec<Bubble>,
    pub plants: Vec<PlantBlade>,
    pub snails: Vec<Snail>,
    pub mag_pad: MagPad,
    pub algae: [f32; ALGAE_W * ALGAE_H], // 0.0 (sparkling clean) .. 1.0 (green algae film on glass)
    pub last_save_epoch: u64,
    pub prev_mouse: Option<(f32, f32)>,
    pub mouse_speed: f32,
    pub food_cd: f32,
}

impl World {
    pub fn new(width: i32, height: i32, fish_count: usize, seed: u64) -> Self {
        let wf = width.max(320) as f32;
        let hf = height.max(240) as f32;
        let mut w = Self {
            width: wf,
            height: hf,
            time: 0.0,
            rng: Rng::new(seed),
            fish: Vec::with_capacity(fish_count),
            pellets: Vec::with_capacity(18),
            bubbles: Vec::with_capacity(56),
            plants: Vec::with_capacity(96),
            snails: Vec::with_capacity(2),
            mag_pad: MagPad {
                x: wf * 0.945,
                y: hf * 0.22,
                half_w: 30.0,
                half_h: 46.0,
                dragging: false,
                grab_ox: 0.0,
                grab_oy: 0.0,
            },
            algae: [0.0; ALGAE_W * ALGAE_H],
            last_save_epoch: unix_now(),
            prev_mouse: None,
            mouse_speed: 0.0,
            food_cd: 0.0,
        };
        w.set_fish_count(fish_count);
        w.init_bubbles();
        w.init_plants();
        w.init_snails();
        w.seed_initial_algae();
        w.load_state();
        w.refresh_health(unix_now());
        w
    }

    /// Seeds a subtle starter algae patina near the glass edges so the magnetic pad is fun right away!
    fn seed_initial_algae(&mut self) {
        for y in 0..ALGAE_H {
            let ny = y as f32 / (ALGAE_H - 1) as f32;
            for x in 0..ALGAE_W {
                let nx = x as f32 / (ALGAE_W - 1) as f32;
                let edge_x = (1.0 - (nx * 2.0 - 1.0).abs()).clamp(0.0, 1.0);
                let edge_y = (1.0 - (ny * 2.0 - 1.0).abs()).clamp(0.0, 1.0);
                let corner = (1.0 - edge_x.min(edge_y)).powi(2);
                let patch = ((nx * 9.0).sin() * (ny * 7.0).cos() * 0.5 + 0.5) * 0.35;
                self.algae[y * ALGAE_W + x] = (corner * 0.52 + patch * corner * 0.45).clamp(0.0, 0.55);
            }
        }
    }

    pub fn state_path() -> Option<std::path::PathBuf> {
        let exe = std::env::current_exe().ok()?;
        Some(exe.with_file_name("fishez_state.txt"))
    }

    /// Saves per-fish last-fed timestamps, dead flags, magnetic pad position, and glass algae.
    pub fn save_state(&mut self) {
        let Some(path) = Self::state_path() else { return };
        let now = unix_now();
        self.last_save_epoch = now;
        let mut out = String::with_capacity(4096);
        out.push_str(&format!("saved={}\n", now));
        out.push_str(&format!(
            "pad={:.4},{:.4}\n",
            self.mag_pad.x / self.width.max(1.0),
            self.mag_pad.y / self.height.max(1.0)
        ));
        for f in &self.fish {
            out.push_str(&format!(
                "fish={},{},{},{},{},{}\n",
                f.species as u8,
                f.gender as u8,
                f.born_epoch,
                f.last_fed_epoch,
                f.last_mated_epoch,
                f.family_id,
            ));
        }
        out.push_str("algae=");
        for &a in &self.algae {
            let v = (a.clamp(0.0, 1.0) * 9.0).round() as u8;
            out.push((b'0' + v) as char);
        }
        out.push('\n');
        let _ = std::fs::write(path, out);
    }

    /// Restores per-fish lifecycle timestamps & glass algae (growing algae proportional to offline hours!).
    pub fn load_state(&mut self) {
        let Some(path) = Self::state_path() else { return };
        let Ok(text) = std::fs::read_to_string(path) else { return };
        let now = unix_now();
        let mut saved_epoch = now;
        let mut loaded_fish = Vec::new();

        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("saved=") {
                if let Ok(v) = rest.trim().parse::<u64>() {
                    saved_epoch = v;
                }
            } else if let Some(rest) = line.strip_prefix("pad=") {
                let mut parts = rest.split(',');
                if let (Some(px), Some(py)) = (parts.next(), parts.next()) {
                    if let (Ok(fx), Ok(fy)) = (px.parse::<f32>(), py.parse::<f32>()) {
                        self.mag_pad.x = (fx * self.width).clamp(36.0, self.width - 36.0);
                        self.mag_pad.y = (fy * self.height).clamp(48.0, self.height - 60.0);
                    }
                }
            } else if let Some(rest) = line.strip_prefix("fish=") {
                let parts: Vec<&str> = rest.split(',').collect();
                if parts.len() >= 5 {
                    let sp_u = parts[0].parse::<u8>().unwrap_or(0);
                    let g_u = parts[1].parse::<u8>().unwrap_or(0);
                    let born = parts[2].parse::<u64>().unwrap_or(now);
                    let fed = parts[3].parse::<u64>().unwrap_or(now);
                    let mated = parts[4].parse::<u64>().unwrap_or(0);
                    let fam = parts.get(5).and_then(|s| s.parse::<u32>().ok()).unwrap_or(sp_u as u32 + 1);
                    loaded_fish.push((sp_u, g_u, born, fed, mated, fam));
                }
            } else if let Some(rest) = line.strip_prefix("algae=") {
                for (i, ch) in rest.bytes().take(ALGAE_W * ALGAE_H).enumerate() {
                    if (b'0'..=b'9').contains(&ch) {
                        self.algae[i] = ((ch - b'0') as f32) / 9.0;
                    }
                }
            }
        }

        if !loaded_fish.is_empty() {
            self.fish.clear();
            for (idx, (sp_u, g_u, born, fed, mated, fam)) in loaded_fish.into_iter().take(MAX_POPULATION).enumerate() {
                let sp = match sp_u {
                    0 => Species::Clownfish,
                    1 => Species::CardinalTetra,
                    2 => Species::BlueTang,
                    3 => Species::Angelfish,
                    _ => Species::FantailGoldfish,
                };
                let mut f = self.spawn_fish_with(idx, sp, Gender::from_u8(g_u), born, fam, None);
                f.last_fed_epoch = fed;
                f.last_mated_epoch = mated;
                self.fish.push(f);
            }
            self.sort_by_depth();
        }

        let offline_hours = now.saturating_sub(saved_epoch) as f32 / 3600.0;
        if offline_hours > 0.1 {
            let growth = (offline_hours * 0.008).min(0.65);
            for y in 0..ALGAE_H {
                let ny = y as f32 / (ALGAE_H - 1) as f32;
                for x in 0..ALGAE_W {
                    let nx = x as f32 / (ALGAE_W - 1) as f32;
                    let bias = 0.65 + 0.35 * ((nx * 7.0).sin() * (ny * 5.0).cos() * 0.5 + 0.5);
                    let idx = y * ALGAE_W + x;
                    self.algae[idx] = (self.algae[idx] + growth * bias).clamp(0.0, 0.92);
                }
            }
        }
    }

    /// Updates each fish's age growth curve, elder slowdown, starvation sickness,
    /// and cleanly removes any fish that died of starvation (>= 7 days unfed) or old age!
    pub fn refresh_health(&mut self, now: u64) {
        let before = self.fish.len();
        self.fish.retain_mut(|f| {
            let unfed = now.saturating_sub(f.last_fed_epoch);
            let age_d = f.age_days(now);
            let life_d = f.lifespan_days();

            // Clean disappearance on starvation (>= 7 days unfed) or natural old age!
            if unfed >= SECS_DEAD || age_d >= life_d {
                return false;
            }

            // Smooth natural growth curve: newborn fry (0.38x) -> juvenile (0.65x) -> adult (1.0x at day 10)
            f.age_scale = if age_d < 3.0 {
                0.38 + (age_d / 3.0) * 0.27
            } else if age_d < 10.0 {
                0.65 + ((age_d - 3.0) / 7.0) * 0.35
            } else {
                1.0
            };

            let elder_start = life_d * 0.80;
            f.elder_factor = if age_d > elder_start {
                ((age_d - elder_start) / (life_d - elder_start)).clamp(0.0, 1.0)
            } else {
                0.0
            };

            if unfed >= SECS_SICK {
                let t = ((unfed - SECS_SICK) as f32) / ((SECS_DEAD - SECS_SICK) as f32);
                f.sickness = (0.25 + 0.75 * t).clamp(0.0, 1.0);
                f.hunger = 1.0;
            } else {
                f.sickness = 0.0;
            }
            true
        });
        if self.fish.len() != before {
            self.save_state();
        }
    }

    /// Heals any sick fish and restocks the tank back up to `target_count` if fish died off.
    pub fn restock_tank(&mut self, target_count: usize) {
        let now = unix_now();
        for f in &mut self.fish {
            if f.sickness > 0.0 {
                f.sickness = 0.0;
                f.satiety = 0.0;
                f.hunger = 0.55;
                f.last_fed_epoch = now;
            }
        }
        if self.fish.len() < target_count {
            self.set_fish_count(target_count);
        }
        self.refresh_health(now);
        self.save_state();
    }

    /// Scrubs glass algae clean under the magnetic pad's footprint!
    pub fn scrub_algae_at(&mut self, cx: f32, cy: f32) {
        let rx = self.mag_pad.half_w * 1.35;
        let ry = self.mag_pad.half_h * 1.35;
        for gy in 0..ALGAE_H {
            let py = ((gy as f32 + 0.5) / ALGAE_H as f32) * self.height;
            if (py - cy).abs() > ry + 24.0 { continue; }
            for gx in 0..ALGAE_W {
                let px = ((gx as f32 + 0.5) / ALGAE_W as f32) * self.width;
                let dx = (px - cx) / rx;
                let dy = (py - cy) / ry;
                if dx * dx + dy * dy <= 1.25 {
                    self.algae[gy * ALGAE_W + gx] = 0.0;
                }
            }
        }
    }

    pub fn is_point_on_pad(&self, x: f32, y: f32) -> bool {
        (x - self.mag_pad.x).abs() <= self.mag_pad.half_w + 18.0
            && (y - self.mag_pad.y).abs() <= self.mag_pad.half_h + 18.0
    }

    /// Returns (total_alive, babies, sick, cleanliness_pct) for the tray menu.
    pub fn tank_summary(&self) -> (usize, usize, usize, u32) {
        let total = self.fish.len();
        let mut babies = 0;
        let mut sick = 0;
        for f in &self.fish {
            if f.is_baby() { babies += 1; }
            if f.sickness > 0.05 { sick += 1; }
        }
        let avg_algae: f32 = self.algae.iter().sum::<f32>() / (self.algae.len() as f32);
        let clean_pct = ((1.0 - avg_algae).clamp(0.0, 1.0) * 100.0).round() as u32;
        (total, babies, sick, clean_pct)
    }

    pub fn resize(&mut self, width: i32, height: i32) {
        let old_w = self.width.max(1.0);
        let old_h = self.height.max(1.0);
        self.width = width.max(320) as f32;
        self.height = height.max(240) as f32;
        self.mag_pad.x = ((self.mag_pad.x / old_w) * self.width).clamp(36.0, self.width - 36.0);
        self.mag_pad.y = ((self.mag_pad.y / old_h) * self.height).clamp(48.0, self.height - 60.0);
        let max_y = self.height * 0.85;
        for f in &mut self.fish {
            f.x = f.x.clamp(50.0, self.width - 50.0);
            f.y = f.y.clamp(self.height * 0.05, max_y);
            f.target_x = f.target_x.clamp(60.0, self.width - 60.0);
            f.target_y = f.target_y.clamp(self.height * 0.14, max_y - 10.0);
        }
    }

    pub fn set_fish_count(&mut self, target: usize) {
        while self.fish.len() > target {
            self.fish.pop();
        }
        while self.fish.len() < target {
            let idx = self.fish.len();
            let f = self.spawn_fish(idx);
            self.fish.push(f);
        }
        self.sort_by_depth();
    }

    fn sort_by_depth(&mut self) {
        self.fish.sort_by(|a, b| a.z.partial_cmp(&b.z).unwrap_or(std::cmp::Ordering::Equal));
    }

    fn spawn_fish(&mut self, idx: usize) -> Fish {
        const MIX: [Species; 8] = [
            Species::Clownfish,
            Species::CardinalTetra,
            Species::Angelfish,
            Species::BlueTang,
            Species::FantailGoldfish,
            Species::CardinalTetra,
            Species::Clownfish,
            Species::CardinalTetra,
        ];
        let species = MIX[idx % MIX.len()];
        let gender = if idx % 2 == 0 { Gender::Male } else { Gender::Female };
        let now = unix_now();
        // Start tank with diverse ages: ~18% fresh babies/fry, ~20% juveniles, ~50% prime adults, ~12% elders!
        let age_roll = self.rng.f32();
        let init_age_days = if age_roll < 0.18 {
            self.rng.range(0.1, 2.5)
        } else if age_roll < 0.38 {
            self.rng.range(3.5, 9.0)
        } else if age_roll < 0.88 {
            self.rng.range(14.0, 58.0)
        } else {
            self.rng.range(60.0, 76.0)
        };
        let born = now.saturating_sub((init_age_days * SECS_DAY as f32) as u64);
        // Group initial fish into natural family units (1-2 families per species)
        let family_id = (species as u32) * 10 + ((idx / 6) as u32 % 2) + 1;
        self.spawn_fish_with(idx, species, gender, born, family_id, None)
    }

    fn spawn_fish_with(
        &mut self,
        idx: usize,
        species: Species,
        gender: Gender,
        born_epoch: u64,
        family_id: u32,
        pos_override: Option<(f32, f32, f32)>,
    ) -> Fish {
        let prof = profile_for(species);
        let dir = if self.rng.f32() < 0.5 { -1.0 } else { 1.0 };
        let (x, y, z) = pos_override.unwrap_or_else(|| {
            (
                self.rng.range(self.width * 0.14, self.width * 0.86),
                self.rng.range(self.height * prof.y_min, self.height * prof.y_max),
                self.rng.range(0.18, 0.90),
            )
        });

        let (sz_lo, sz_hi, spd_lo, spd_hi) = match species {
            Species::CardinalTetra => (0.45, 0.57, 56.0, 76.0),
            Species::Clownfish => (0.64, 0.80, 36.0, 52.0),
            Species::BlueTang => (0.78, 0.96, 52.0, 74.0),
            Species::Angelfish => (0.80, 1.00, 24.0, 38.0),
            Species::FantailGoldfish => (0.78, 0.96, 30.0, 46.0),
        };

        let gender_size = if gender == Gender::Female { 1.04 } else { 0.98 };
        let base_scale = self.rng.range(sz_lo, sz_hi) * gender_size;
        let now = unix_now();
        let age_d = now.saturating_sub(born_epoch) as f32 / (SECS_DAY as f32);
        let age_scale = if age_d < 3.0 {
            0.38 + (age_d / 3.0) * 0.27
        } else if age_d < 10.0 {
            0.65 + ((age_d - 3.0) / 7.0) * 0.35
        } else {
            1.0
        };
        let scale = base_scale * age_scale * (0.60 + 0.54 * z);
        let base_speed = self.rng.range(spd_lo, spd_hi);
        let yaw = if dir >= 0.0 { 0.0 } else { PI };
        let home_side = if idx % 2 == 0 { 0.095 } else { 0.885 };

        Fish {
            x,
            y,
            z,
            vx: dir * base_speed,
            vy: self.rng.range(-5.0, 5.0),
            vz: 0.0,
            target_dir: dir,
            yaw,
            facing: dir,
            pitch: 0.0,
            roll: 0.0,
            base_speed,
            base_scale,
            scale,
            phase: self.rng.range(0.0, 2.0 * PI),
            target_x: x,
            target_y: y,
            target_z: z,
            home_side,
            state: FishState::Cruise,
            state_timer: self.rng.range(3.0, 8.5),
            last_state: FishState::Cruise,
            repeat_state_count: 0,
            anchor_x: x,
            anchor_y: y,
            stuck_time: 0.0,
            dart_timer: self.rng.range(0.4, 1.8),
            turn_cd: self.rng.range(4.0, 12.0),
            food_react_cd: 0.0,
            hunger: self.rng.range(0.45, 0.85),
            satiety: 0.0,
            gender,
            born_epoch,
            last_fed_epoch: now,
            last_mated_epoch: now.saturating_sub(self.rng.range(2.0, 15.0) as u64 * SECS_DAY),
            sickness: 0.0,
            age_scale,
            elder_factor: 0.0,
            mate_target: None,
            family_id,
            forager_trait: self.rng.f32(),
            explorer_trait: self.rng.f32(),
            calm_trait: self.rng.f32(),
            excited: 0.0,
            mouth_open: 0.0,
            species,
        }
    }

    fn init_bubbles(&mut self) {
        self.bubbles.clear();
        // 22 lively bubbles from the main right air-stone bubbler, 8 from left mini bubbler, 6 ambient
        for i in 0..36 {
            let source = if i < 22 { 1 } else if i < 30 { 2 } else { 0 };
            let bx = match source {
                1 => self.width * 0.845 + self.rng.range(-14.0, 14.0),
                2 => self.width * 0.145 + self.rng.range(-10.0, 10.0),
                _ => self.rng.range(self.width * 0.08, self.width * 0.92),
            };
            self.bubbles.push(Bubble {
                x: bx,
                y: self.rng.range(self.height * 0.07, self.height * 0.88),
                r: match source {
                    1 => self.rng.range(2.0, 5.4),
                    2 => self.rng.range(1.6, 3.8),
                    _ => self.rng.range(1.3, 2.5),
                },
                vy: match source {
                    1 => self.rng.range(34.0, 66.0),
                    2 => self.rng.range(24.0, 44.0),
                    _ => self.rng.range(12.0, 22.0),
                },
                drift_phase: self.rng.range(0.0, 2.0 * PI),
                source,
                ephemeral: false,
            });
        }
    }

    fn init_plants(&mut self) {
        self.plants.clear();
        // Lush natural clumps of several dozen individual 3D-moving Vallisneria leaves (96 blades total!)
        // Tightly rooted in organic rosettes on left, cave flanks, mid-right, and right beds.
        let clusters: [(f32, usize, f32, f32, f32); 6] = [
            // (center_x, leaf_count, spread_x, height_min, height_max)
            (0.062, 22, 0.055, 0.22, 0.46), // Far-left dense lush clump
            (0.142, 16, 0.048, 0.16, 0.35), // Left mid-clump behind left boulders
            (0.212, 10, 0.032, 0.14, 0.28), // Left cave-flank clump
            (0.378, 12, 0.038, 0.14, 0.29), // Right cave-flank clump
            (0.822, 16, 0.048, 0.18, 0.39), // Right-center clump behind coral & bubbler
            (0.922, 20, 0.055, 0.24, 0.48), // Far-right dense lush clump
        ];
        let mut idx = 0usize;
        for &(cx, count, span, h_lo, h_hi) in &clusters {
            for k in 0..count {
                let frac = (k as f32) / ((count - 1).max(1) as f32) - 0.5;
                let spread = frac * span + self.rng.range(-0.006, 0.006);
                let z = self.rng.range(0.22, 0.84);
                // Taller leaves toward center of clump, shorter arching leaves on outer edges
                let center_boost = 1.0 - (frac.abs() * 0.45);
                let hf = self.rng.range(h_lo, h_hi) * center_boost * (0.80 + 0.26 * z);
                let width = self.rng.range(13.0, 22.0) * (0.72 + 0.36 * z);
                let lean = frac * 0.65 + self.rng.range(-0.12, 0.12);
                self.plants.push(PlantBlade {
                    base_x_frac: (cx + spread).clamp(0.020, 0.980),
                    height_frac: hf,
                    width,
                    z,
                    phase: self.rng.range(0.0, 2.0 * PI) + (idx as f32) * 0.29,
                    twist_phase: self.rng.range(0.0, 2.0 * PI),
                    lean,
                    bend: 0.0,
                });
                idx += 1;
            }
        }
        self.plants.sort_by(|a, b| a.z.partial_cmp(&b.z).unwrap_or(std::cmp::Ordering::Equal));
    }

    fn init_snails(&mut self) {
        self.snails.clear();
        // Snail #1: Climbs slowly up and down the left/right front aquarium glass!
        self.snails.push(Snail {
            x: self.width * 0.032,
            y: self.height * 0.62,
            dir: -1.0, // climbing upward
            speed: 0.0085,
            on_glass: true,
            path_t: 0.45,
            pause_timer: 0.0,
            angle: -PI * 0.5,
            scale: 1.0,
        });
        // Snail #2: Grazes slowly across the floor rocks & cave arch!
        self.snails.push(Snail {
            x: self.width * 0.28,
            y: self.height * 0.80,
            dir: 1.0,
            speed: 0.007,
            on_glass: false,
            path_t: 0.35,
            pause_timer: 1.5,
            angle: 0.0,
            scale: 0.92,
        });
    }

    /// Drops sinking fish-food pellets when user clicks on the desktop.
    pub fn drop_food(&mut self, x: f32, y: f32) {
        if self.food_cd > 0.0 {
            return;
        }
        self.food_cd = 0.25;
        for _ in 0..4 {
            if self.pellets.len() >= 18 {
                self.pellets.remove(0);
            }
            self.pellets.push(FoodPellet {
                x: (x + self.rng.range(-26.0, 26.0)).clamp(30.0, self.width - 30.0),
                y: (y + self.rng.range(-12.0, 12.0)).clamp(self.height * 0.06, self.height * 0.78),
                z: self.rng.range(0.55, 0.90),
                vy: self.rng.range(16.0, 28.0),
                drift_phase: self.rng.range(0.0, 2.0 * PI),
                life: 16.0,
            });
        }
        // Assign staggered, species-authentic reaction delays so the tank NEVER snaps in synced choreography!
        for f in &mut self.fish {
            let (d_lo, d_hi) = match f.species {
                Species::BlueTang => (0.10, 0.55),
                Species::FantailGoldfish => (0.15, 0.65),
                Species::Clownfish => (0.25, 0.95),
                Species::CardinalTetra => (0.55, 1.45), // skittish: hesitates before darting to sinking pellets
                Species::Angelfish => (0.75, 1.85),     // stately & unhurried
            };
            // Only assign a fresh delay if not already actively eating
            if f.food_react_cd <= 0.0 {
                f.food_react_cd = self.rng.range(d_lo, d_hi);
            }
        }
    }

    fn spawn_happy_bubbles(&mut self, x: f32, y: f32, count: usize) {
        for _ in 0..count {
            if self.bubbles.len() < 56 {
                self.bubbles.push(Bubble {
                    x: x + self.rng.range(-8.0, 8.0),
                    y: y + self.rng.range(-6.0, 6.0),
                    r: self.rng.range(1.6, 3.4),
                    vy: self.rng.range(36.0, 60.0),
                    drift_phase: self.rng.range(0.0, 2.0 * PI),
                    source: 0,
                    ephemeral: true,
                });
            }
        }
    }

    pub fn step(&mut self, dt: f32, mouse: Option<(f32, f32)>, mouse_interact: bool) {
        let dt = dt.clamp(0.001, 0.06);
        self.time += dt;
        self.food_cd = (self.food_cd - dt).max(0.0);

        let w = self.width;
        let h = self.height;
        // Respect inner aquarium glass borders, top water surface, and sandy floor!
        let border_x = (w * 0.055).clamp(58.0, 115.0);
        let top_limit = h * 0.105;
        let bot_limit = h * 0.845;
        let margin_x = border_x + 42.0;

        // Periodic health refresh & state autosave (~every 60s) + slow live algae growth
        let now_epoch = unix_now();
        if now_epoch.saturating_sub(self.last_save_epoch) >= 60 {
            self.refresh_health(now_epoch);
            self.save_state();
        }
        // Very slow live algae growth on glass (~100% over ~5 days of active viewing)
        let algae_dt = dt * 0.0000025;
        for a in &mut self.algae {
            *a = (*a + algae_dt).min(0.92);
        }

        // Glass-climbing snail ALSO slowly cleans a tiny trail of algae where it crawls!
        for s in &self.snails {
            if s.on_glass {
                let gx = ((s.x / w) * ALGAE_W as f32) as isize;
                let gy = ((s.y / h) * ALGAE_H as f32) as isize;
                if gx >= 0 && gx < ALGAE_W as isize && gy >= 0 && gy < ALGAE_H as isize {
                    let idx = (gy as usize) * ALGAE_W + (gx as usize);
                    self.algae[idx] = (self.algae[idx] - dt * 0.35).max(0.0);
                }
            }
        }

        // Cursor velocity (gentle hover = curious, fast swipe = startle/flee)
        let mut mouse_vel = (0.0f32, 0.0f32);
        if let Some((mx, my)) = mouse {
            if let Some((pmx, pmy)) = self.prev_mouse {
                let vx = (mx - pmx) / dt;
                let vy = (my - pmy) / dt;
                mouse_vel = (vx, vy);
                let spd = (vx * vx + vy * vy).sqrt();
                self.mouse_speed = self.mouse_speed * 0.7 + spd * 0.3;
            }
            self.prev_mouse = Some((mx, my));
        } else {
            self.prev_mouse = None;
            self.mouse_speed *= 0.8;
        }
        let fast_swipe = self.mouse_speed > 400.0;

        // Snapshot fish for social schooling, family bonding, chasing, yielding, and predator-avoidance
        let n = self.fish.len();
        let mut snap = [(0.0f32, 0.0f32, 0.0f32, 0.0f32, 0.0f32, Species::Clownfish, 0.0f32, FishState::Cruise, 0u32, false); 48];
        let mut active_foragers = 0usize;
        for (i, f) in self.fish.iter().enumerate().take(48) {
            if f.state == FishState::ForageSand {
                active_foragers += 1;
            }
            snap[i] = (f.x, f.y, f.z, f.vx, f.vy, f.species, f.base_scale, f.state, f.family_id, f.is_baby());
        }
        let max_foragers = (n / 5).clamp(2, 5);

        let mut eaten_pellets = Vec::new();
        let mut newborns: Vec<(Species, u32, f32, f32, f32)> = Vec::new();
        let mut any_state_change = false;

        // Natural courtship & mating between nearby fertile opposite-gender same-species pairs
        if self.fish.len() < MAX_POPULATION {
            let mut paired = [false; 48];
            for i in 0..n.min(48) {
                if paired[i] || self.fish[i].state == FishState::Courtship || !self.fish[i].can_mate(now_epoch) {
                    continue;
                }
                for j in (i + 1)..n.min(48) {
                    if paired[j] || self.fish[j].state == FishState::Courtship || !self.fish[j].can_mate(now_epoch) {
                        continue;
                    }
                    if self.fish[i].species == self.fish[j].species && self.fish[i].gender != self.fish[j].gender {
                        let dx = self.fish[i].x - self.fish[j].x;
                        let dy = self.fish[i].y - self.fish[j].y;
                        if dx * dx + dy * dy < 165.0 * 165.0 && self.rng.f32() < 0.012 * dt * 24.0 {
                            let mx = 0.5 * (self.fish[i].x + self.fish[j].x);
                            let my = 0.5 * (self.fish[i].y + self.fish[j].y);
                            let mz = 0.5 * (self.fish[i].z + self.fish[j].z);
                            // Bond parents into the same family unit so they & their fry swim together!
                            let fam = if self.fish[i].gender == Gender::Female {
                                self.fish[i].family_id
                            } else {
                                self.fish[j].family_id
                            };
                            self.fish[i].family_id = fam;
                            self.fish[j].family_id = fam;
                            self.fish[i].state = FishState::Courtship;
                            self.fish[i].state_timer = 4.2;
                            self.fish[i].mate_target = Some((mx, my, mz));
                            self.fish[i].last_mated_epoch = now_epoch;
                            self.fish[j].state = FishState::Courtship;
                            self.fish[j].state_timer = 4.2;
                            self.fish[j].mate_target = Some((mx, my, mz));
                            self.fish[j].last_mated_epoch = now_epoch;
                            paired[i] = true;
                            paired[j] = true;
                            any_state_change = true;
                            break;
                        }
                    }
                }
            }
        }

        for i in 0..n {
            let (fx, fy, fz, _fvx, _fvy, fsp, fbs, fstate, ffam, fbaby) = snap[i.min(47)];
            let prof = profile_for(fsp);
            let mut steer_x = 0.0f32;
            let mut steer_y = 0.0f32;
            let mut steer_z = 0.0f32;

            // --- 1. Species-Specific & Family Social Schooling ---
            let mut align_x = 0.0f32;
            let mut align_y = 0.0f32;
            let mut coh_x = 0.0f32;
            let mut coh_y = 0.0f32;
            let mut coh_z = 0.0f32;
            let mut mates_w = 0.0f32;
            let mut spooked_by_mate = false;
            let mut chase_target: Option<(f32, f32, f32)> = None;
            let mut best_chase_d2 = 340.0f32 * 340.0;

            for j in 0..n.min(48) {
                if i == j { continue; }
                let (ox, oy, oz, ovx, ovy, osp, obs, ostate, ofam, obaby) = snap[j];
                let dx = fx - ox;
                let dy = fy - oy;
                let dz = (fz - oz) * 260.0;
                let d2 = dx * dx + dy * dy + dz * dz;

                // 3D separation & big-fish yielding
                let same_sp = fsp == osp;
                let same_fam = same_sp && ffam == ofam && ffam != 0;
                let sep_rad = if same_fam && (fbaby || obaby) {
                    38.0
                } else if fsp == Species::CardinalTetra && same_sp {
                    48.0
                } else if same_sp {
                    76.0
                } else {
                    94.0
                };
                if d2 < sep_rad * sep_rad && d2 > 1.0 {
                    let d = d2.sqrt();
                    let push = (sep_rad - d) / sep_rad;
                    let big_approach = !same_fam && obs > fbs * 1.25;
                    let yield_mult = if big_approach { 1.85 } else { 1.0 };
                    steer_x += (dx / d) * push * 42.0 * yield_mult;
                    steer_y += (dy / d) * push * 32.0 * yield_mult;
                    steer_z += (if fz >= oz { 1.0 } else { -1.0 }) * push * 0.38;
                    // Shy Cardinal Tetras scatter if a big fish glides right into them!
                    if fsp == Species::CardinalTetra && big_approach && d < 68.0 {
                        spooked_by_mate = true;
                    }
                }

                // Cohesive 3D schooling for ALL same-species fish + extra-warm family bonding!
                let school_rad = if same_fam { 460.0f32 } else { 360.0f32 };
                if same_sp && d2 < school_rad * school_rad && d2 > 30.0 * 30.0 {
                    // Families bond tighter; babies stick close to their parents/siblings!
                    let mut w_pair = 1.0f32;
                    if same_fam {
                        w_pair = if fbaby && !obaby { 2.6 } else { 1.7 };
                    }
                    align_x += ovx * w_pair;
                    align_y += ovy * w_pair;
                    coh_x += ox * w_pair;
                    coh_y += oy * w_pair;
                    coh_z += oz * w_pair;
                    mates_w += w_pair;
                    if fsp == Species::CardinalTetra && ostate == FishState::Flee && d2 < 210.0 * 210.0 {
                        spooked_by_mate = true;
                    }
                }

                // Candidate for playful chase (Blue Tang / Clownfish)
                if fstate == FishState::PlayChase && d2 < best_chase_d2 && d2 > 75.0 * 75.0 {
                    best_chase_d2 = d2;
                    chase_target = Some((ox, oy, oz));
                }
            }

            let mut school_avg_vx = 0.0f32;
            let mut school_avg_y = fy;
            if mates_w > 0.0 && fstate != FishState::HideInPlants {
                let sp_weight = match fsp {
                    Species::CardinalTetra => 0.62,
                    Species::BlueTang => 0.42,
                    Species::Clownfish => 0.40,
                    Species::FantailGoldfish => 0.36,
                    Species::Angelfish => 0.34,
                };
                let avg_vx = align_x / mates_w;
                let avg_vy = align_y / mates_w;
                let avg_x = coh_x / mates_w;
                let avg_y = coh_y / mates_w;
                let avg_z = coh_z / mates_w;
                school_avg_vx = avg_vx;
                school_avg_y = avg_y;
                steer_x += avg_vx * sp_weight;
                steer_y += avg_vy * sp_weight * 0.85;
                steer_x += (avg_x - fx) * sp_weight * 0.48;
                steer_y += (avg_y - fy) * sp_weight * 0.44;
                steer_z += ((avg_z - fz) * 0.45).clamp(-0.22, 0.22);
            }

            // --- 2. Species-Authentic Food Detection & Eating (staggered reactions — NO synced tank choreo!) ---
            let mut chasing_food = false;
            let mut want_mouth_open = 0.0f32;
            let mut food_accel = 3.2f32;
            let food_interest = (1.0 - self.fish[i].satiety).clamp(0.0, 1.0);
            if self.fish[i].food_react_cd > 0.0 {
                self.fish[i].food_react_cd = (self.fish[i].food_react_cd - dt).max(0.0);
            }
            if food_interest > 0.15 && fstate != FishState::Flee && self.fish[i].food_react_cd <= 0.0 {
                let mut best_pi = None;
                // Species-authentic food detection range & preferences!
                let base_vision = match fsp {
                    Species::BlueTang => (w * 0.62).max(860.0),
                    Species::FantailGoldfish => (w * 0.56).max(780.0),
                    Species::Angelfish => (w * 0.36).max(520.0),      // calm: only nearby mid-water pellets
                    Species::CardinalTetra => (w * 0.34).max(480.0),  // shy: waits for pellets to sink nearby
                    Species::Clownfish => (w * 0.32).max(460.0),      // territorial: stays near its area
                };
                let food_vision = (base_vision + self.fish[i].hunger * 260.0) * (0.40 + 0.60 * food_interest);
                let mut best_pd2 = food_vision * food_vision;
                for (pi, pel) in self.pellets.iter().enumerate() {
                    if eaten_pellets.contains(&pi) { continue; }
                    // Shy Tetras wait until pellets sink away from the top surface; Angelfish ignore bottom sand pellets
                    if fsp == Species::CardinalTetra && pel.y < h * 0.22 { continue; }
                    if fsp == Species::Angelfish && pel.y > h * 0.74 { continue; }
                    let dx = pel.x - fx;
                    let dy = pel.y - fy;
                    let d2 = dx * dx + dy * dy;
                    if d2 < best_pd2 {
                        best_pd2 = d2;
                        best_pi = Some(pi);
                    }
                }
                if let Some(pi) = best_pi {
                    let pel = &self.pellets[pi];
                    let dx = pel.x - fx;
                    let dy = pel.y - fy;
                    let dist = best_pd2.sqrt().max(1.0);
                    let eat_dist = 26.0 * self.fish[i].scale.max(0.55);
                    if dist < eat_dist {
                        eaten_pellets.push(pi);
                        any_state_change = true;
                        let cap = self.fish[i].meal_capacity();
                        self.fish[i].satiety = (self.fish[i].satiety + (1.0 / cap)).min(1.0);
                        self.fish[i].hunger = (1.0 - self.fish[i].satiety).clamp(0.05, 1.0);
                        self.fish[i].last_fed_epoch = now_epoch;
                        self.fish[i].sickness = 0.0; // Eating heals a sick fish!
                        self.fish[i].mouth_open = 1.0;
                    } else {
                        chasing_food = true;
                        if dist < eat_dist * 3.4 {
                            want_mouth_open = (1.0 - (dist - eat_dist) / (eat_dist * 2.4)).clamp(0.0, 1.0);
                        }
                        let health_mult = 1.0 - self.fish[i].sickness * 0.55;
                        // Species-distinct feeding choreography!
                        let (sp_eager, sp_accel, y_wobble) = match fsp {
                            Species::BlueTang => (1.55, 3.6, (self.time * 2.4 + self.fish[i].phase).sin() * 14.0),
                            Species::FantailGoldfish => (1.28, 2.8, (self.time * 4.8 + self.fish[i].phase).sin() * 16.0),
                            Species::Clownfish => (1.35, 3.4, (self.time * 6.2 + self.fish[i].phase).sin() * 20.0),
                            Species::CardinalTetra => {
                                let burst = if self.fish[i].dart_timer < 0.35 { 1.65 } else { 0.72 };
                                (burst, 4.2, 0.0)
                            }
                            Species::Angelfish => (0.88, 1.55, (self.time * 1.4 + self.fish[i].phase).sin() * 5.0),
                        };
                        food_accel = sp_accel;
                        let rush = self.fish[i].base_speed * sp_eager * (0.75 + 0.45 * food_interest) * health_mult;
                        steer_x += (dx / dist) * rush;
                        steer_y += (dy / dist) * rush + y_wobble;
                        steer_z += ((pel.z - fz) * 1.15).clamp(-0.38, 0.38);
                    }
                }
            }

            // --- 3. Cursor Interaction (Species-Weighted Curiosity vs. Shyness/Hiding!) ---
            let mut cursor_flee = false;
            if mouse_interact && !chasing_food {
                if let Some((mx, my)) = mouse {
                    if mx >= 0.0 && my >= 0.0 && mx <= w && my <= h {
                        let dx = fx - mx;
                        let dy = fy - my;
                        let d2 = dx * dx + dy * dy;
                        let scare_rad = 150.0 + prof.shyness * 110.0;
                        if fast_swipe && d2 < scare_rad * scare_rad && d2 > 1.0 {
                            let d = d2.sqrt();
                            let push = (scare_rad - d) / scare_rad;
                            steer_x += (dx / d) * push * (180.0 + prof.shyness * 90.0);
                            steer_y += (dy / d) * push * 130.0;
                            steer_z -= push * 1.2;
                            cursor_flee = true;
                        } else if !fast_swipe && prof.curiosity > 0.3 && d2 < 250.0 * 250.0 && d2 > 68.0 * 68.0 {
                            // Curious species glide past the cursor at an angle (without staring nose-on into glass!)
                            let d = d2.sqrt();
                            let pull = (250.0 - d) / 250.0 * prof.curiosity;
                            steer_x -= (dx / d) * pull * 48.0;
                            steer_y -= (dy / d) * pull * 36.0;
                            steer_z += (0.84 - fz) * pull * 0.22;
                        } else if d2 <= 68.0 * 68.0 && d2 > 1.0 {
                            let d = d2.sqrt();
                            let push = (68.0 - d) / 68.0;
                            steer_x += (dx / d) * push * 95.0;
                            steer_y += (dy / d) * push * 70.0;
                            if prof.shyness > 0.7 {
                                cursor_flee = true;
                            }
                        }
                    }
                }
            }

            // --- 4. Randomized Species Behavioral State Transitions ---
            let roll = self.rng.f32();
            let dur_roll = self.rng.range(2.8, 7.8);
            let tx_rand = self.rng.range(w * 0.12, w * 0.88);
            let ty_pref = self.rng.range(h * prof.y_min, h * prof.y_max);
            let tz_rand = self.rng.range(0.14, 0.95);
            let flip_roll = self.rng.f32();
            let hide_side_roll = self.rng.f32();
            let forage_x_rand = self.rng.range(w * 0.16, w * 0.84);
            let dart_next = self.rng.range(0.45, 1.45);
            let time_now = self.time;

            let f = &mut self.fish[i];
            f.turn_cd = (f.turn_cd - dt).max(0.0);
            f.satiety = (f.satiety - dt * 0.0055).max(0.0);
            f.hunger = (f.hunger + dt * 0.008).clamp(0.05, 1.0);
            if want_mouth_open > f.mouth_open {
                f.mouth_open += (want_mouth_open - f.mouth_open) * (10.0 * dt).min(1.0);
            } else {
                f.mouth_open = (f.mouth_open - dt * 3.8).max(0.0);
            }
            f.state_timer -= dt;

            if cursor_flee || spooked_by_mate {
                f.state = FishState::Flee;
                f.state_timer = 1.4 + prof.shyness * 1.4;
                let shelter_x = if f.x < w * 0.5 { w * 0.095 } else { w * 0.885 };
                f.target_x = shelter_x;
                f.target_y = h * 0.66;
                f.target_z = 0.40;
            } else if f.state_timer <= 0.0 {
                if f.state == FishState::Courtship {
                    if f.gender == Gender::Female {
                        let clutch = if roll < 0.65 { 1 } else { 2 };
                        for _ in 0..clutch {
                            newborns.push((f.species, f.family_id, f.x, f.y, f.z));
                        }
                    }
                    f.mate_target = None;
                    f.state = FishState::Cruise;
                    f.state_timer = dur_roll;
                } else if f.state == FishState::Flee && prof.shyness > 0.4 {
                    f.state = FishState::HideInPlants;
                    f.state_timer = dur_roll * 0.8;
                    f.target_x = if f.x < w * 0.5 { w * 0.095 } else { w * 0.885 };
                    f.target_y = h * 0.68;
                    f.target_z = 0.42;
                } else {
                    // Pick next natural behavior weighted by species personality + THIS fish's unique random personality!
                    let p_rest = (prof.rest_prob * (0.55 + 0.95 * f.calm_trait)).clamp(0.04, 0.52);
                    // Cap simultaneous sand-foragers so only 1..few individuals forage at a time (never all at once!)
                    let forage_mult = if active_foragers >= max_foragers {
                        0.0
                    } else {
                        0.45 + 1.45 * f.forager_trait
                    };
                    let p_forage = p_rest + (prof.forage_prob * forage_mult).clamp(0.0, 0.42);
                    let p_hide = p_forage + (prof.hide_prob * (1.35 - 0.75 * f.explorer_trait)).clamp(0.04, 0.34);
                    let p_chase = p_hide + (prof.chase_prob * (1.35 - 0.70 * f.calm_trait)).clamp(0.02, 0.28);

                    let mut next_state = if roll < p_rest {
                        FishState::RestHover
                    } else if roll < p_forage {
                        FishState::ForageSand
                    } else if roll < p_hide {
                        FishState::HideInPlants
                    } else if roll < p_chase {
                        FishState::PlayChase
                    } else {
                        FishState::Cruise
                    };

                    // Prevent repeating identical movement sets (e.g. hiding/foraging twice in a row in grass!)
                    let max_repeats = match next_state {
                        FishState::HideInPlants | FishState::ForageSand => 0,
                        FishState::RestHover | FishState::PlayChase => 1,
                        _ => 2,
                    };
                    if next_state == f.last_state && f.repeat_state_count >= max_repeats {
                        next_state = FishState::Cruise;
                    }
                    if next_state == f.last_state {
                        f.repeat_state_count = f.repeat_state_count.saturating_add(1);
                    } else {
                        f.last_state = next_state;
                        f.repeat_state_count = 0;
                    }

                    match next_state {
                        FishState::RestHover => {
                            f.state = FishState::RestHover;
                            f.state_timer = dur_roll * if fsp == Species::Angelfish { 1.15 } else { 0.65 };
                            f.target_y = f.y.clamp(h * prof.y_min, h * prof.y_max);
                            f.target_z = f.z;
                        }
                        FishState::ForageSand => {
                            f.state = FishState::ForageSand;
                            active_foragers += 1;
                            f.state_timer = dur_roll * 1.15;
                            // Pick an OPEN front-sand patch ahead of the fish (clear of rocks!) so she visibly noses the sand!
                            const SAND_SPOTS: [f32; 5] = [0.19, 0.41, 0.50, 0.59, 0.85];
                            let mut best_sx = w * SAND_SPOTS[((forage_x_rand as usize) + i) % SAND_SPOTS.len()];
                            let mut best_score = f32::MAX;
                            for &sf in &SAND_SPOTS {
                                let sx = w * sf;
                                let dx = sx - f.x;
                                // Prefer open sand patch ahead in current swimming direction!
                                let ahead_bonus = if dx * f.target_dir >= -30.0 { 0.55 } else { 1.45 };
                                let score = dx.abs() * ahead_bonus;
                                if score < best_score && dx.abs() > 40.0 {
                                    best_score = score;
                                    best_sx = sx;
                                }
                            }
                            f.target_x = best_sx;
                            f.target_y = h * 0.870; // right down at the sandy floor!
                            f.target_z = 0.72 + tz_rand * 0.16; // open front sand strip clear of back/mid rocks!
                        }
                        FishState::HideInPlants => {
                            f.state = FishState::HideInPlants;
                            f.state_timer = dur_roll * 1.05;
                            // Explore & hide in true 3D rock spaces: grand archway, sunken bridge, 3D reef canyon, or behind tall rocks!
                            if hide_side_roll < 0.28 && fsp != Species::Angelfish {
                                f.target_x = w * 0.275;
                                f.target_y = h * 0.805;
                                f.target_z = 0.43;
                            } else if hide_side_roll < 0.50 {
                                f.target_x = w * 0.73;
                                f.target_y = h * 0.76;
                                f.target_z = 0.46;
                            } else if hide_side_roll < 0.68 && fsp != Species::Angelfish {
                                f.target_x = w * 0.51;
                                f.target_y = h * 0.815;
                                f.target_z = 0.29;
                            } else {
                                let side = if fsp == Species::Clownfish {
                                    f.home_side
                                } else if hide_side_roll < 0.84 {
                                    0.11
                                } else {
                                    0.895
                                };
                                f.target_x = w * side;
                                f.target_y = h * if fsp == Species::Angelfish { 0.56 } else { 0.74 };
                                f.target_z = 0.42;
                            }
                        }
                        FishState::PlayChase => {
                            f.state = FishState::PlayChase;
                            f.state_timer = dur_roll * 0.55;
                            f.target_y = ty_pref;
                            f.target_z = tz_rand;
                        }
                        _ => {
                            f.state = FishState::Cruise;
                            f.state_timer = dur_roll;
                            f.target_x = if fsp == Species::Clownfish {
                                (w * f.home_side + (tx_rand - w * 0.5) * 0.65).clamp(w * 0.08, w * 0.92)
                            } else {
                                tx_rand
                            };
                            if mates_w > 0.8 && school_avg_vx.abs() > 14.0 && flip_roll < 0.72 {
                                let new_dir = if school_avg_vx >= 0.0 { 1.0 } else { -1.0 };
                                if new_dir == f.target_dir || f.turn_cd <= 0.0 {
                                    if new_dir != f.target_dir {
                                        f.turn_cd = 9.0 + dur_roll;
                                    }
                                    f.target_dir = new_dir;
                                }
                                f.target_y = (school_avg_y * 0.65 + ty_pref * 0.35).clamp(h * prof.y_min, h * prof.y_max);
                            } else {
                                f.target_y = ty_pref;
                                if f.turn_cd <= 0.0 && flip_roll < 0.14 {
                                    f.target_dir = -f.target_dir;
                                    f.turn_cd = 10.0 + dur_roll;
                                }
                            }
                            // Shift 3D depth cleanly if exiting a low/hiding spot so she breaks free into open water!
                            f.target_z = if f.y > h * 0.68 {
                                if f.z < 0.5 { 0.76 } else { 0.24 }
                            } else {
                                tz_rand
                            };
                        }
                    }
                }
            }

            // --- 4b. Anti-Stuck / Oscillation Breaker ---
            // If a fish wiggles back and forth inside grass/rocks/corner too long, force her to lift above
            // into open water OR shift depth (front/back) and glide smoothly away!
            if !chasing_food && f.state != FishState::Courtship {
                let moved_d2 = (f.x - f.anchor_x).powi(2) + (f.y - f.anchor_y).powi(2);
                if moved_d2 > 58.0 * 58.0 {
                    f.anchor_x = f.x;
                    f.anchor_y = f.y;
                    f.stuck_time = 0.0;
                } else {
                    let rate = if f.state == FishState::RestHover { 0.45 } else { 1.0 };
                    f.stuck_time += dt * rate;
                    let limit = if f.state == FishState::HideInPlants
                        || f.state == FishState::RestHover
                        || f.state == FishState::ForageSand
                    {
                        6.8
                    } else {
                        3.2
                    };
                    if f.stuck_time > limit {
                        f.stuck_time = 0.0;
                        f.anchor_x = f.x;
                        f.anchor_y = f.y;
                        f.state = FishState::Cruise;
                        f.last_state = FishState::Cruise;
                        f.repeat_state_count = 0;
                        f.state_timer = 4.8 + dur_roll * 0.5;
                        f.turn_cd = 9.0;
                        // Steer away from whichever wall/grass clump she's in, lift above obstacles, and shift 3D depth!
                        f.target_dir = if f.x < w * 0.5 { 1.0 } else { -1.0 };
                        f.target_x = w * (0.35 + roll * 0.30);
                        f.target_y = if f.y > h * 0.55 {
                            h * (0.22 + roll * 0.24) // float well above grass & rocks!
                        } else {
                            h * (0.48 + roll * 0.20) // dive deeper into open mid-water!
                        };
                        f.target_z = if f.z < 0.5 { 0.80 } else { 0.22 }; // shift front/back cleanly!
                        f.vx = f.target_dir * f.base_speed * 0.85;
                        f.vy = if f.target_y < f.y { -34.0 } else { 26.0 };
                        f.vz = (f.target_z - f.z).signum() * 0.28;
                    }
                }
            }

            // --- 5. Execute Current Behavioral State Velocity & Way of Movement ---
            let mut desired_vx;
            let mut desired_vy;
            let mut desired_vz = ((f.target_z - f.z) * 0.45).clamp(-0.36, 0.36) + steer_z;
            let mut extra_pitch = 0.0f32;

            if chasing_food {
                desired_vx = steer_x;
                desired_vy = steer_y;
                f.excited = (f.excited + dt * 3.5).min(1.0);
            } else {
                match f.state {
                    FishState::RestHover => {
                        // Gentle hovering with subtle buoyancy breathing bob
                        desired_vx = f.target_dir * (f.base_speed * 0.14) + steer_x * 0.5;
                        desired_vy = (time_now * 1.6 + f.phase).sin() * 6.0 + steer_y * 0.5;
                        f.excited = (f.excited - dt * 2.0).max(0.0);
                    }
                    FishState::ForageSand => {
                        let dx = f.target_x - f.x;
                        let dy = f.target_y - f.y;
                        let dist_x = dx.abs();
                        if dist_x > 48.0 {
                            let want_dir = if dx >= 0.0 { 1.0 } else { -1.0 };
                            if want_dir == f.target_dir || f.turn_cd <= 0.0 {
                                if want_dir != f.target_dir {
                                    f.turn_cd = 8.0;
                                }
                                f.target_dir = want_dir;
                            }
                            desired_vx = f.target_dir * (f.base_speed * 0.76) + steer_x * 0.25;
                        } else {
                            // Slow nose-down sifting & nibbling right over the open sand bed!
                            desired_vx = f.target_dir * (f.base_speed * 0.20);
                            extra_pitch = 0.30; // clear nose-down sand-pecking angle!
                            let peck = ((time_now * 4.2 + f.phase).sin() * 0.5 + 0.5).powi(3);
                            if peck > 0.55 && f.y > h * 0.81 {
                                f.mouth_open = f.mouth_open.max(peck * 0.65);
                            }
                        }
                        // Ignore mid-water schooling vertical pull (`steer_y`) so schoolmates don't yank her off the sand!
                        desired_vy = (dy * 1.15).clamp(-45.0, 56.0) + (time_now * 5.2 + f.phase).sin() * 6.0;
                        f.excited = (f.excited - dt * 1.5).max(0.0);
                    }
                    FishState::HideInPlants => {
                        let dx = f.target_x - f.x;
                        let dy = f.target_y - f.y;
                        if dx.abs() > 42.0 {
                            let want_dir = if dx >= 0.0 { 1.0 } else { -1.0 };
                            if want_dir == f.target_dir || f.turn_cd <= 0.0 {
                                if want_dir != f.target_dir {
                                    f.turn_cd = 7.0;
                                }
                                f.target_dir = want_dir;
                            }
                            desired_vx = f.target_dir * (f.base_speed * 0.90) + steer_x * 0.5;
                        } else {
                            // Peek gently out from inside the rock arch/plant cluster without rapid flipping!
                            desired_vx = f.target_dir * (f.base_speed * 0.14) + steer_x * 0.3;
                        }
                        desired_vy = (dy * 0.65).clamp(-36.0, 36.0) + (time_now * 1.8 + f.phase).sin() * 5.0 + steer_y * 0.4;
                        f.excited = (f.excited - dt * 1.8).max(0.0);
                    }
                    FishState::PlayChase => {
                        if let Some((cx, cy, cz)) = chase_target {
                            let dx = cx - f.x;
                            let dy = cy - f.y;
                            let d = (dx * dx + dy * dy).sqrt().max(1.0);
                            if (dx >= 0.0) == (f.target_dir >= 0.0) || f.turn_cd <= 0.0 {
                                let nd = if dx >= 0.0 { 1.0 } else { -1.0 };
                                if nd != f.target_dir { f.turn_cd = 6.0; }
                                f.target_dir = nd;
                                desired_vx = (dx / d) * (f.base_speed * 1.50) + steer_x;
                            } else {
                                desired_vx = f.target_dir * (f.base_speed * 1.35) + steer_x;
                            }
                            desired_vy = (dy / d) * (f.base_speed * 1.05) + steer_y;
                            desired_vz += (cz - f.z) * 0.7;
                        } else {
                            desired_vx = f.target_dir * (f.base_speed * 1.40) + steer_x;
                            desired_vy = ((f.target_y - f.y) * 0.55).clamp(-45.0, 45.0) + steer_y;
                        }
                        f.excited = (f.excited + dt * 2.4).min(0.85);
                    }
                    FishState::Courtship => {
                        let (mx, my, mz) = f.mate_target.unwrap_or((f.x, f.y, f.z));
                        let orbit_ang = time_now * 2.4 + if f.gender == Gender::Male { 0.0 } else { PI };
                        let ox = mx + orbit_ang.cos() * 34.0;
                        let oy = my + (orbit_ang * 1.3).sin() * 16.0;
                        desired_vx = ((ox - f.x) * 2.2).clamp(-f.base_speed, f.base_speed);
                        desired_vy = ((oy - f.y) * 2.2).clamp(-45.0, 45.0);
                        desired_vz = ((mz - f.z) * 1.2).clamp(-0.35, 0.35);
                        f.excited = (f.excited + dt * 1.8).min(0.6);
                    }
                    FishState::Flee => {
                        let dx = f.target_x - f.x;
                        let dy = f.target_y - f.y;
                        let d = (dx * dx + dy * dy).sqrt().max(1.0);
                        desired_vx = (dx / d) * (f.base_speed * 1.8) + steer_x;
                        desired_vy = (dy / d) * (f.base_speed * 1.2) + steer_y;
                        desired_vz += (f.target_z - f.z) * 1.3;
                        f.excited = (f.excited + dt * 4.0).min(1.0);
                    }
                    FishState::Cruise => {
                        // Species-authentic cruising signature!
                        let mut speed_mult = 1.0f32;
                        let mut species_bob = (time_now * prof.bob_freq + f.phase).sin() * prof.bob_amp;
                        match fsp {
                            Species::CardinalTetra => {
                                // Crisp stop-and-go darting school rhythm
                                f.dart_timer -= dt;
                                if f.dart_timer <= 0.0 { f.dart_timer = dart_next; }
                                speed_mult = if f.dart_timer < 0.34 { 1.58 } else { 0.56 };
                            }
                            Species::Clownfish => {
                                // Signature playful bouncy anemone-dweller wiggle!
                                species_bob = (time_now * 4.4 + f.phase).sin() * 17.0;
                                speed_mult = 0.85 + 0.25 * (time_now * 2.2 + f.phase).sin();
                            }
                            Species::BlueTang => {
                                // Smooth sweeping reef cruiser with confident speed surges
                                speed_mult = 1.08 + 0.22 * (time_now * 0.9 + f.phase).sin();
                            }
                            Species::Angelfish => {
                                // Regal, calm, level gliding
                                speed_mult = 0.86;
                                species_bob *= 0.65;
                            }
                            Species::FantailGoldfish => {
                                // Buoyant gentle waddle
                                species_bob = (time_now * 2.8 + f.phase).sin() * 12.0;
                            }
                        }
                        desired_vx = f.target_dir * (f.base_speed * speed_mult) + steer_x;
                        desired_vy = ((f.target_y - f.y) * 0.42).clamp(-32.0, 32.0) + species_bob + steer_y;
                        f.excited = (f.excited - dt * 1.5).max(0.0);
                    }
                }
            }

            // True 3D Solid Rock Avoidance: fish swim AROUND, OVER, IN FRONT OF, BEHIND, or THROUGH open archways —
            // never clipping through solid rock pillars or coral masses!
            let z_pad = 0.045f32;
            for rock in &ROCK_SOLIDS {
                if f.z < rock.z_min - z_pad || f.z > rock.z_max + z_pad {
                    continue; // Fish is cleanly in front of or behind this rock layer!
                }
                let ox = rock.x_frac * w + rock.x_off_h * h;
                let oy = rock.y_frac * h;
                let pad_xy = 22.0 * f.scale;
                let rx = rock.rx_h * h + pad_xy;
                let ry = rock.ry_h * h + pad_xy;
                let dx = (f.x - ox) / rx;
                let dy = (f.y - oy) / ry;
                let d2 = dx * dx + dy * dy;
                if d2 < 1.25 && d2 > 1e-4 {
                    let d = d2.sqrt();
                    let z_mid = 0.5 * (rock.z_min + rock.z_max);
                    let push = ((1.25 - d) / 1.25) * 145.0;
                    desired_vx += (dx / d) * push * 0.95;
                    desired_vy += ((dy / d) - 0.35) * push * 0.90;
                    // Also smoothly glide in front of or behind the rock slab in 3D depth Z!
                    let z_dir = if f.z >= z_mid { 1.0 } else { -1.0 };
                    desired_vz += z_dir * ((1.25 - d) / 1.25) * 0.65;
                }
            }

            // Soft aquarium glass-wall turnaround (primary reason fish turn 180° — with a fresh turn cooldown!)
            if f.x < margin_x {
                if f.target_dir < 0.0 {
                    f.turn_cd = 10.0;
                }
                f.target_dir = 1.0;
                let wall_push = ((margin_x - f.x) / 60.0).clamp(0.0, 1.5);
                desired_vx = desired_vx.max(f.base_speed * (0.55 + wall_push));
            } else if f.x > w - margin_x {
                if f.target_dir > 0.0 {
                    f.turn_cd = 10.0;
                }
                f.target_dir = -1.0;
                let wall_push = ((f.x - (w - margin_x)) / 60.0).clamp(0.0, 1.5);
                desired_vx = desired_vx.min(-f.base_speed * (0.55 + wall_push));
            }
            // Gently curve away from front/back glass panes too!
            if f.z > 0.92 {
                desired_vz -= (f.z - 0.92) * 3.0;
            } else if f.z < 0.10 {
                desired_vz += (0.10 - f.z) * 3.0;
            }

            if f.state == FishState::Flee {
                if desired_vx.abs() > 16.0 {
                    f.target_dir = if desired_vx >= 0.0 { 1.0 } else { -1.0 };
                    f.turn_cd = 5.0;
                }
            } else if chasing_food && desired_vx.abs() > 24.0 {
                let want_dir = if desired_vx >= 0.0 { 1.0 } else { -1.0 };
                if want_dir != f.target_dir {
                    f.target_dir = want_dir;
                    f.turn_cd = 6.0;
                }
            }

            let accel = if f.state == FishState::Flee {
                4.8
            } else if chasing_food {
                food_accel
            } else if f.state == FishState::RestHover {
                2.2
            } else if fsp == Species::Angelfish {
                1.35
            } else {
                1.75
            };
            f.vx += (desired_vx - f.vx) * (accel * dt).min(1.0);
            f.vy += (desired_vy - f.vy) * (accel * dt).min(1.0);
            f.vz += (desired_vz - f.vz) * (2.2 * dt).min(1.0);

            // Sick fish (2..7 days unfed) and elders swim gently slower; babies are nimble!
            let age_spd = (1.0 - f.elder_factor * 0.25) * if f.is_baby() { 1.12 } else { 1.0 };
            let health_spd = (1.0 - f.sickness * 0.62) * age_spd;
            let max_vx = f.base_speed * (1.45 + 1.15 * f.excited) * health_spd;
            f.vx = f.vx.clamp(-max_vx, max_vx);
            f.vy = f.vy.clamp(-120.0 * health_spd, 120.0 * health_spd);
            f.vz = f.vz.clamp(-0.60 * health_spd, 0.60 * health_spd);

            f.x += f.vx * dt;
            f.y += f.vy * dt;
            f.z = (f.z + f.vz * dt).clamp(0.05, 1.0);

            // Hard 3D solid-rock push-out safety net: guarantees fish NEVER clip inside solid stone!
            for rock in &ROCK_SOLIDS {
                if f.z >= rock.z_min && f.z <= rock.z_max {
                    let ox = rock.x_frac * w + rock.x_off_h * h;
                    let oy = rock.y_frac * h;
                    let rx = rock.rx_h * h + 8.0 * f.scale;
                    let ry = rock.ry_h * h + 8.0 * f.scale;
                    let dx = (f.x - ox) / rx;
                    let dy = (f.y - oy) / ry;
                    let d2 = dx * dx + dy * dy;
                    if d2 < 1.0 {
                        // Push out along whichever 3D escape axis is closest (front/back Z or XY rim)
                        let z_dist_back = (f.z - rock.z_min).abs();
                        let z_dist_front = (rock.z_max - f.z).abs();
                        let min_z_out = z_dist_back.min(z_dist_front);
                        if min_z_out < 0.045 {
                            f.z = if z_dist_front <= z_dist_back {
                                (rock.z_max + 0.008).min(0.98)
                            } else {
                                (rock.z_min - 0.008).max(0.06)
                            };
                        } else {
                            let d = d2.sqrt().max(0.001);
                            f.x = ox + (dx / d) * rx;
                            f.y = oy + (dy / d) * ry;
                        }
                    }
                }
            }

            // Perspective scale incorporates BOTH 3D depth `z` AND natural age growth `age_scale`!
            f.scale = f.base_scale * f.age_scale * (0.60 + 0.54 * f.z);

            let fish_bot_limit = if f.state == FishState::ForageSand { h * 0.878 } else { bot_limit };
            if f.y < top_limit {
                f.y = top_limit;
                f.vy = f.vy.abs() * 0.4;
                f.target_y = h * prof.y_min.max(0.28);
            } else if f.y > fish_bot_limit {
                f.y = fish_bot_limit;
                f.vy = -f.vy.abs() * 0.35;
            }

            // Natural 3D yaw heading: commit to smooth long 3D diagonal arcs (up to ~49° off profile!)
            // without jitter-flipping 180° left-to-right or staring dead-on at ±90°!
            let eff_vx = if f.vx * f.target_dir < -24.0 {
                f.vx
            } else {
                let mag = f.vx.abs().max(22.0);
                f.target_dir * mag
            };
            let max_vz_px = eff_vx.abs().max(24.0) * 1.15; // rich 3D diagonal angles (~49°), never dead-on 90°!
            let vz_px = (f.vz * 165.0).clamp(-max_vz_px, max_vz_px);
            let horiz_3d = eff_vx.hypot(vz_px);
            let desired_yaw = if horiz_3d > 6.0 {
                (-vz_px).atan2(eff_vx)
            } else {
                if f.target_dir >= 0.0 { 0.0 } else { PI }
            };
            let mut dyaw = desired_yaw - f.yaw;
            while dyaw > PI { dyaw -= 2.0 * PI; }
            while dyaw < -PI { dyaw += 2.0 * PI; }
            // Turn briskly when crossing head-on/tail-on so fish never linger facing the glass!
            let cross_boost = if f.yaw.cos().abs() < 0.38 { 1.85 } else { 1.0 };
            let turn_spd = (if fsp == Species::Angelfish { 3.0 } else { 4.4 }) * cross_boost;
            let yaw_step = dyaw.clamp(-turn_spd * dt, turn_spd * dt);
            f.yaw += yaw_step;
            // Normalize yaw to [-PI, PI]
            while f.yaw > PI { f.yaw -= 2.0 * PI; }
            while f.yaw < -PI { f.yaw += 2.0 * PI; }
            f.facing = f.yaw.cos();

            // Natural 3D roll banking smoothly into horizontal turns!
            let target_roll = (-dyaw * 0.32).clamp(-0.28, 0.28);
            f.roll += (target_roll - f.roll) * (4.5 * dt).min(1.0);

            let horiz = horiz_3d.max(26.0);
            let target_pitch = ((f.vy / horiz).atan() + extra_pitch).clamp(-0.38, 0.38);
            f.pitch += (target_pitch - f.pitch) * (4.0 * dt).min(1.0);

            let speed = (f.vx * f.vx + f.vy * f.vy + vz_px * vz_px * 0.35).sqrt();
            f.phase += dt * ((3.6 + speed * 0.075) * health_spd.max(0.32));
        }

        // Remove eaten food pellets & hatch any newborn baby fry!
        eaten_pellets.sort_unstable();
        for &pi in eaten_pellets.iter().rev() {
            if pi < self.pellets.len() {
                self.pellets.remove(pi);
            }
        }
        for (sp, fam, bx, by, bz) in newborns {
            if self.fish.len() < MAX_POPULATION {
                let g = if self.rng.f32() < 0.5 { Gender::Male } else { Gender::Female };
                let idx = self.fish.len();
                let sx = (bx + self.rng.range(-18.0, 18.0)).clamp(50.0, w - 50.0);
                let sy = (by + self.rng.range(-12.0, 12.0)).clamp(h * 0.14, h * 0.80);
                let sz = bz.clamp(0.20, 0.85);
                let baby = self.spawn_fish_with(idx, sp, g, now_epoch, fam, Some((sx, sy, sz)));
                self.fish.push(baby);
                any_state_change = true;
            }
        }
        if any_state_change {
            self.save_state();
        }

        // Re-sort back-to-front by live 3D depth `z`
        self.sort_by_depth();

        // Update sinking food pellets
        for pel in &mut self.pellets {
            pel.life -= dt;
            pel.y += pel.vy * dt;
            pel.x += (self.time * 2.4 + pel.drift_phase).sin() * 10.0 * dt;
            if pel.y > h * 0.875 {
                pel.vy = 0.0;
            }
        }
        self.pellets.retain(|p| p.life > 0.0);

        // Plants sway away from cursor wake AND hiding fish!
        for pl in &mut self.plants {
            let mut target_bend = 0.0f32;
            let px = pl.base_x_frac * w;
            let py = h * (0.94 - pl.height_frac * 0.55);
            if mouse_interact {
                if let Some((mx, my)) = mouse {
                    let dx = px - mx;
                    let dy = py - my;
                    let d2 = dx * dx + dy * dy;
                    if d2 < 170.0 * 170.0 && d2 > 1.0 {
                        let push = (170.0 - d2.sqrt()) / 170.0;
                        target_bend += (dx.signum() * 34.0 + mouse_vel.0 * 0.04).clamp(-55.0, 55.0) * push;
                    }
                }
            }
            // Fish brushing through plants gently part the blades!
            for f in &self.fish {
                let dx = px - f.x;
                let dy = py - f.y;
                if dx.abs() < 48.0 && dy.abs() < 95.0 {
                    target_bend += (f.vx * 0.18).clamp(-18.0, 18.0);
                }
            }
            pl.bend += (target_bend.clamp(-60.0, 60.0) - pl.bend) * (4.0 * dt).min(1.0);
        }

        // Update bubbles (main right air-stone bubbler + left mini-bubbler + ambient)
        for b in &mut self.bubbles {
            b.y -= b.vy * dt;
            let wobble = if b.source == 1 { 15.0 } else { 9.0 };
            b.x += (self.time * 2.5 + b.drift_phase).sin() * wobble * dt;
            // Bubbles gently expand slightly as water pressure decreases near surface
            if b.source > 0 && b.r < 6.0 {
                b.r += dt * 0.22;
            }
            if mouse_interact {
                if let Some((mx, my)) = mouse {
                    let dx = b.x - mx;
                    let dy = b.y - my;
                    let d2 = dx * dx + dy * dy;
                    if d2 < 110.0 * 110.0 && d2 > 1.0 {
                        let push = (110.0 - d2.sqrt()) / 110.0;
                        b.x += (dx / d2.sqrt()) * push * 65.0 * dt;
                    }
                }
            }
            if b.y < h * 0.055 {
                if b.ephemeral {
                    b.r = 0.0;
                } else if b.source == 1 {
                    b.y = h * 0.875 + self.rng.range(-5.0, 5.0);
                    b.x = w * 0.845 + self.rng.range(-12.0, 12.0);
                    b.r = self.rng.range(1.8, 4.6);
                } else if b.source == 2 {
                    b.y = h * 0.885 + self.rng.range(-5.0, 5.0);
                    b.x = w * 0.145 + self.rng.range(-8.0, 8.0);
                    b.r = self.rng.range(1.4, 3.2);
                } else {
                    b.y = h * 0.89;
                    b.x = self.rng.range(w * 0.08, w * 0.92);
                }
            }
        }
        self.bubbles.retain(|b| b.r > 0.1);

        // Update climbing aquarium snails (Snail #1 on front glass, Snail #2 on floor rocks!)
        for s in &mut self.snails {
            if s.pause_timer > 0.0 {
                s.pause_timer -= dt;
                continue;
            }
            s.path_t += s.dir * s.speed * dt;
            if s.on_glass {
                // Climbs smoothly up & down the left glass panel (0.14..0.84 of tank height)
                if s.path_t <= 0.05 {
                    s.path_t = 0.05;
                    s.dir = 1.0;
                    s.pause_timer = 4.0;
                } else if s.path_t >= 0.95 {
                    s.path_t = 0.95;
                    s.dir = -1.0;
                    s.pause_timer = 3.5;
                }
                let prev_x = s.x;
                let prev_y = s.y;
                s.x = w * (0.022 + 0.012 * (s.path_t * 5.0).sin().abs());
                s.y = h * (0.16 + s.path_t * 0.68);
                let dx = s.x - prev_x;
                let dy = s.y - prev_y;
                if dx * dx + dy * dy > 1e-4 {
                    s.angle = dy.atan2(dx);
                }
            } else {
                // Slowly grazes across the rock cave arch & floor boulders (x: 20%..44%)
                if s.path_t <= 0.05 {
                    s.path_t = 0.05;
                    s.dir = 1.0;
                    s.pause_timer = 5.0;
                } else if s.path_t >= 0.95 {
                    s.path_t = 0.95;
                    s.dir = -1.0;
                    s.pause_timer = 4.5;
                }
                let prev_x = s.x;
                let prev_y = s.y;
                let nx = 0.21 + s.path_t * 0.20;
                // Follow top contour of the rock cave arch!
                let arch = (-((nx - 0.29) / 0.072).powi(2)).exp() * 0.095;
                let pebble = (-((nx - 0.38) / 0.045).powi(2)).exp() * 0.030;
                s.x = w * nx;
                s.y = h * (0.885 - arch - pebble);
                let dx = s.x - prev_x;
                let dy = s.y - prev_y;
                if dx * dx + dy * dy > 1e-4 {
                    s.angle = dy.atan2(dx);
                }
            }
        }
    }
}
