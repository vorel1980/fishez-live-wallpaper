pub const MAX_SPRITE_W: usize = 256;

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum Species {
    Clownfish = 0,
    CardinalTetra = 1,
    BlueTang = 2,
    Angelfish = 3,
    FantailGoldfish = 4,
}

/// Embedded photorealistic macro-photography RGBA fish sprite.
/// Fish faces RIGHT (+x), with clean alpha-matted translucent fins.
pub struct FishSprite {
    pub w: usize,
    pub h: usize,
    pub rgba: Vec<[u8; 4]>,
}

pub struct SpriteBank {
    pub sprites: [FishSprite; 5],
}

const RAW_CLOWNFISH: &[u8] = include_bytes!("../assets/clownfish.rgba");
const RAW_TETRA: &[u8] = include_bytes!("../assets/tetra.rgba");
const RAW_BLUETANG: &[u8] = include_bytes!("../assets/bluetang.rgba");
const RAW_ANGELFISH: &[u8] = include_bytes!("../assets/angelfish.rgba");
const RAW_GOLDFISH: &[u8] = include_bytes!("../assets/goldfish.rgba");

const RAW_LEAF: &[u8] = include_bytes!("../assets/leaf.rgba");
const RAW_CAVE: &[u8] = include_bytes!("../assets/cave.rgba");
const RAW_CORAL_ROCK: &[u8] = include_bytes!("../assets/coral_rock.rgba");
const RAW_SAND_FLOOR: &[u8] = include_bytes!("../assets/sand_floor.rgba");
const RAW_SNAIL: &[u8] = include_bytes!("../assets/snail.rgba");

pub struct DecorBank {
    pub leaf: FishSprite,
    pub cave: FishSprite,
    pub coral_rock: FishSprite,
    pub sand_floor: FishSprite,
    pub snail: FishSprite,
}

impl DecorBank {
    pub fn load() -> Self {
        Self {
            leaf: decode_sprite(RAW_LEAF),
            cave: decode_sprite(RAW_CAVE),
            coral_rock: decode_sprite(RAW_CORAL_ROCK),
            sand_floor: decode_sprite(RAW_SAND_FLOOR),
            snail: decode_sprite(RAW_SNAIL),
        }
    }
}

fn decode_sprite(bytes: &[u8]) -> FishSprite {
    let w = u16::from_le_bytes([bytes[0], bytes[1]]) as usize;
    let h = u16::from_le_bytes([bytes[2], bytes[3]]) as usize;
    let count = w * h;
    let mut rgba = Vec::with_capacity(count);
    let data = &bytes[4..];
    for i in 0..count {
        let o = i * 4;
        rgba.push([data[o], data[o + 1], data[o + 2], data[o + 3]]);
    }
    FishSprite { w, h, rgba }
}

impl SpriteBank {
    pub fn generate() -> Self {
        Self {
            sprites: [
                decode_sprite(RAW_CLOWNFISH),
                decode_sprite(RAW_TETRA),
                decode_sprite(RAW_BLUETANG),
                decode_sprite(RAW_ANGELFISH),
                decode_sprite(RAW_GOLDFISH),
            ],
        }
    }

    #[inline]
    pub fn get(&self, sp: Species) -> &FishSprite {
        &self.sprites[sp as usize]
    }
}
