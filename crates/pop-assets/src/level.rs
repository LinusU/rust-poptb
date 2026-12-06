//! Level files: `levels/levl2NNN.dat` (land + things) and `.hdr` (settings).
//!
//! Layout of the `.dat` (all little endian, 192137 bytes):
//!
//! | offset   | size        | contents                                   |
//! |----------|-------------|--------------------------------------------|
//! | 0x00000  | 128*128*2   | ground height, `u16`, indexed `z*128 + x`  |
//! | 0x08000  | 128*128     | land block (unused by the shipped game)    |
//! | 0x0C000  | 128*128     | land orientation (ditto)                   |
//! | 0x10000  | 128*128     | "no access" flags                          |
//! | 0x14000  | 4*16        | per-tribe start info                       |
//! | 0x14040  | 3           | sunlight                                   |
//! | 0x14043  | 2000*55     | things                                     |
//! | 0x2EDF3  | 50*3        | access info                                |
//!
//! Field names follow the community level editor (ALACN's PopWorldEditor).

use crate::reader::Reader;
use crate::{GameDir, Result, format_err};

/// Cells along each side of the (square, wrapping) world.
pub const MAP_SIZE: usize = 128;
pub const MAP_CELLS: usize = MAP_SIZE * MAP_SIZE;
/// Thing slots in a level file.
pub const MAX_THINGS: usize = 2000;
const THING_SIZE: usize = 55;
const DAT_SIZE: usize = MAP_CELLS * 5 + 4 * 16 + 3 + MAX_THINGS * THING_SIZE + 50 * 3;
const HDR_SIZE: usize = 616;

/// Everything stored for one level.
#[derive(Debug, Clone)]
pub struct Level {
    pub number: u16,
    pub header: LevelHeader,
    /// Ground height per grid point, `z * 128 + x`. Zero is sea level.
    pub heights: Vec<u16>,
    pub no_access: Vec<u8>,
    pub tribes: [TribeStart; 4],
    pub sunlight: Sunlight,
    pub things: Vec<Thing>,
}

#[derive(Debug, Clone)]
pub struct LevelHeader {
    pub name: String,
    pub num_players: u8,
    pub computer_player_index: [u8; 3],
    pub default_allies: [u8; 4],
    /// Landscape style, 0..36. Selects `pal0-?`, `bigf0-?` and so on, where
    /// `?` is the style as a base-36 digit.
    pub land_style: u8,
    /// Which bank of 3D objects (`objs0-?.dat`) the level uses.
    pub object_bank: u8,
    pub flags: u8,
    /// Scripting markers: packed cell positions.
    pub markers: Vec<u16>,
    pub start_pos: u16,
    pub start_angle: u16,
}

impl LevelHeader {
    /// The style as the character used in file names (`0`..`9`, `a`..`z`).
    pub fn land_style_char(&self) -> char {
        char::from_digit(self.land_style as u32, 36).unwrap_or('0')
    }

    pub fn uses_fog(&self) -> bool {
        self.flags & 1 != 0
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct TribeStart {
    pub start_x: i16,
    pub start_z: i16,
}

/// Parameters of the original software lighting model.
#[derive(Debug, Clone, Copy, Default)]
pub struct Sunlight {
    pub shade_start: u8,
    pub shade_range: u8,
    pub inclination: u8,
}

/// The broad class of a thing, the `Type` byte of the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ThingKind {
    Person,
    Building,
    Creature,
    Vehicle,
    Scenery,
    General,
    Effect,
    Shot,
    Shape,
    Internal,
    Spell,
    Unknown(u8),
}

impl From<u8> for ThingKind {
    fn from(v: u8) -> Self {
        match v {
            1 => Self::Person,
            2 => Self::Building,
            3 => Self::Creature,
            4 => Self::Vehicle,
            5 => Self::Scenery,
            6 => Self::General,
            7 => Self::Effect,
            8 => Self::Shot,
            9 => Self::Shape,
            10 => Self::Internal,
            11 => Self::Spell,
            other => Self::Unknown(other),
        }
    }
}

/// One placed object, exactly as stored.
#[derive(Debug, Clone)]
pub struct Thing {
    /// Slot in the file; scripts and triggers refer to things by this.
    pub index: u16,
    pub kind: ThingKind,
    /// Sub-type within the kind (which building, which tree...).
    pub model: u8,
    /// Owning tribe 0..3 (blue, red, yellow, green), or -1 for neutral.
    pub owner: i8,
    /// World position. The world is 65536 units across and wraps; one cell
    /// is 512 units.
    pub pos_x: u16,
    pub pos_z: u16,
    /// The 48 kind-specific bytes that follow, kept for later use.
    pub extra: [u8; 48],
}

impl Thing {
    /// Facing, in the game's angle units (2048 to a full turn), where the
    /// kind stores one.
    pub fn angle(&self) -> Option<i32> {
        match self.kind {
            ThingKind::Building => {
                Some(i32::from_le_bytes([self.extra[0], self.extra[1], self.extra[2], self.extra[3]]))
            }
            ThingKind::Scenery => Some(i16::from_le_bytes([self.extra[3], self.extra[4]]) as i32),
            _ => None,
        }
    }

    /// For the decorative scenery kinds, which model of the object bank to
    /// show.
    pub fn decoration_model(&self) -> Option<u8> {
        (self.kind == ThingKind::Scenery).then_some(self.extra[8])
    }
}

impl Level {
    /// Level numbers present in the game directory, ascending.
    pub fn available(game: &GameDir) -> Vec<u16> {
        let mut out: Vec<u16> = game
            .list("levels")
            .iter()
            .filter_map(|name| {
                let num = name.strip_prefix("levl2")?.strip_suffix(".dat")?;
                let num: u16 = num.parse().ok()?;
                game.exists(&format!("levels/levl2{num:03}.hdr")).then_some(num)
            })
            .collect();
        out.sort_unstable();
        out
    }

    pub fn load(game: &GameDir, number: u16) -> Result<Self> {
        let dat = game.read(&format!("levels/levl2{number:03}.dat"))?;
        let hdr = game.read(&format!("levels/levl2{number:03}.hdr"))?;
        Self::parse(number, &dat, &hdr)
    }

    pub fn parse(number: u16, dat: &[u8], hdr: &[u8]) -> Result<Self> {
        if dat.len() < DAT_SIZE {
            return Err(format_err(
                format!("level {number} .dat"),
                format!("{} bytes, expected {DAT_SIZE}", dat.len()),
            ));
        }
        let header = parse_header(number, hdr)?;

        let mut r = Reader::new(dat);
        let heights: Vec<u16> = (0..MAP_CELLS).map(|_| r.u16()).collect();
        r.skip(MAP_CELLS * 2);
        let no_access = r.bytes(MAP_CELLS).to_vec();

        let mut tribes = [TribeStart::default(); 4];
        for t in &mut tribes {
            t.start_x = r.i16();
            t.start_z = r.i16();
            r.skip(12);
        }
        let sunlight = Sunlight {
            shade_start: r.u8(),
            shade_range: r.u8(),
            inclination: r.u8(),
        };

        let mut things = Vec::new();
        for index in 0..MAX_THINGS {
            let model = r.u8();
            let kind = r.u8();
            let owner = r.i8();
            let pos_x = r.u16();
            let pos_z = r.u16();
            let mut extra = [0u8; 48];
            extra.copy_from_slice(r.bytes(48));
            if kind == 0 || model == 0 {
                continue;
            }
            things.push(Thing {
                index: index as u16,
                kind: ThingKind::from(kind),
                model,
                owner,
                pos_x,
                pos_z,
                extra,
            });
        }

        Ok(Self {
            number,
            header,
            heights,
            no_access,
            tribes,
            sunlight,
            things,
        })
    }
}

fn parse_header(number: u16, hdr: &[u8]) -> Result<LevelHeader> {
    if hdr.len() < HDR_SIZE {
        return Err(format_err(
            format!("level {number} .hdr"),
            format!("{} bytes, expected {HDR_SIZE}", hdr.len()),
        ));
    }
    // Skip the 56 bytes of spell/building availability; not needed yet.
    let mut r = Reader::at(hdr, 56);
    let name_bytes = r.bytes(32);
    let name_len = name_bytes.iter().position(|&b| b == 0).unwrap_or(32);
    let name = String::from_utf8_lossy(&name_bytes[..name_len]).trim().to_string();
    let num_players = r.u8();
    let computer_player_index = [r.u8(), r.u8(), r.u8()];
    let default_allies = [r.u8(), r.u8(), r.u8(), r.u8()];
    let land_style = r.u8();
    let object_bank = r.u8();
    let flags = r.u8();
    r.skip(1);
    let markers = (0..256).map(|_| r.u16()).collect();
    let start_pos = r.u16();
    let start_angle = r.u16();
    if land_style >= 36 {
        return Err(format_err(
            format!("level {number} .hdr"),
            format!("landscape style {land_style} out of range"),
        ));
    }
    Ok(LevelHeader {
        name,
        num_players,
        computer_player_index,
        default_allies,
        land_style,
        object_bank,
        flags,
        markers,
        start_pos,
        start_angle,
    })
}
