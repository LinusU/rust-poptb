//! Renderer-independent world state.
//!
//! This is the single source of truth that simulation mutates and rendering
//! observes. It deliberately has no dependency on Bevy or on any graphics
//! concept: everything is integers in the original game's units, so that the
//! simulation can stay bit-for-bit deterministic for lockstep multiplayer.
//!
//! Units: the world is a torus [`WORLD_UNITS`] across in both directions,
//! divided into [`MAP_SIZE`] x [`MAP_SIZE`] cells of [`CELL_UNITS`] each.

pub mod building;
pub mod land;
pub mod random;
pub mod thing;

use pop_assets::level::Level;

pub use building::BuildingShapes;
pub use land::Land;
pub use random::Random;
pub use thing::{
    BuildingKind, PersonKind, SceneryKind, Thing, ThingClass, ThingId, Tribe, VehicleKind,
};

/// Cells along one side of the world.
pub const MAP_SIZE: usize = 128;
/// World units per cell.
pub const CELL_UNITS: u32 = 512;
/// World units along one side of the world; positions wrap at this.
pub const WORLD_UNITS: u32 = 65536;
/// A full turn in the game's angle units.
pub const FULL_TURN: i32 = 2048;

/// A position on the torus, in world units. Arithmetic wraps for free.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct WorldPos {
    pub x: u16,
    pub z: u16,
}

impl WorldPos {
    pub const fn new(x: u16, z: u16) -> Self {
        Self { x, z }
    }

    /// Centre of a cell.
    pub fn cell_center(cx: usize, cz: usize) -> Self {
        Self {
            x: (cx as u32 * CELL_UNITS + CELL_UNITS / 2) as u16,
            z: (cz as u32 * CELL_UNITS + CELL_UNITS / 2) as u16,
        }
    }

    pub fn cell(self) -> (usize, usize) {
        (
            (self.x as u32 / CELL_UNITS) as usize,
            (self.z as u32 / CELL_UNITS) as usize,
        )
    }

    /// Shortest signed offset from `self` to `other` around the torus.
    pub fn delta_to(self, other: WorldPos) -> (i32, i32) {
        (
            other.x.wrapping_sub(self.x) as i16 as i32,
            other.z.wrapping_sub(self.z) as i16 as i32,
        )
    }

    pub fn offset(self, dx: i32, dz: i32) -> Self {
        Self {
            x: (self.x as i32).wrapping_add(dx) as u16,
            z: (self.z as i32).wrapping_add(dz) as u16,
        }
    }
}

/// Lighting parameters stored with a level.
#[derive(Debug, Clone, Copy)]
pub struct Sunlight {
    pub shade_start: u8,
    pub shade_range: u8,
    pub inclination: u8,
}

/// Static facts about the loaded level.
#[derive(Debug, Clone)]
pub struct LevelInfo {
    pub number: u16,
    pub name: String,
    /// Landscape style, 0..36.
    pub land_style: u8,
    pub object_bank: u8,
    pub num_players: u8,
    pub fog: bool,
    pub sunlight: Sunlight,
    /// Where each tribe starts.
    pub tribe_starts: [WorldPos; 4],
}

/// The whole mutable state of a game in progress.
#[derive(Debug, Clone)]
pub struct World {
    pub info: LevelInfo,
    pub land: Land,
    things: Vec<Option<Thing>>,
    /// Simulation ticks elapsed.
    pub tick: u64,
    /// The simulation's random numbers.
    pub random: Random,
}

/// The seed the original starts every level from.
const LEVEL_SEED: u32 = 0x09d7_8afe;

impl World {
    /// Builds the starting state of a level.
    ///
    /// The original draws random numbers for most things it makes. Only the
    /// draw for a hut's look is made here so far, so the looks, and the seed
    /// the game starts with, do not match the original's yet.
    pub fn from_level(level: &Level, shapes: &BuildingShapes) -> Self {
        let land = Land::from_heights(level.heights.clone());
        let mut random = Random::new(LEVEL_SEED);
        let mut things: Vec<Option<Thing>> = Vec::new();
        for raw in &level.things {
            let Some(mut thing) = Thing::from_level(raw, ThingId(things.len() as u32)) else {
                continue;
            };
            if let ThingClass::Building(kind) = thing.class {
                if kind.is_hut() {
                    thing.look = (random.next() % building::HUT_LOOKS) as u8;
                }
                let tribe = thing.tribe.map_or(0, Tribe::index);
                if let Some(pos) = shapes.position(kind, tribe, thing.look, thing.pos, thing.angle)
                {
                    thing.pos = pos;
                }
            }
            things.push(Some(thing));
        }
        let mut tribe_starts = [WorldPos::default(); 4];
        for (start, raw) in tribe_starts.iter_mut().zip(&level.tribes) {
            *start = WorldPos::new(raw.start_x as u16, raw.start_z as u16);
        }
        Self {
            info: LevelInfo {
                number: level.number,
                name: level.header.name.clone(),
                land_style: level.header.land_style,
                object_bank: level.header.object_bank,
                num_players: level.header.num_players,
                fog: level.header.uses_fog(),
                sunlight: Sunlight {
                    shade_start: level.sunlight.shade_start,
                    shade_range: level.sunlight.shade_range,
                    inclination: level.sunlight.inclination,
                },
                tribe_starts,
            },
            land,
            things,
            tick: 0,
            random,
        }
    }

    pub fn things(&self) -> impl Iterator<Item = &Thing> {
        self.things.iter().flatten()
    }

    pub fn thing(&self, id: ThingId) -> Option<&Thing> {
        self.things.get(id.0 as usize).and_then(Option::as_ref)
    }

    /// A sensible place to first point the camera: the blue shaman, else the
    /// first building, else the middle of the map.
    pub fn default_focus(&self) -> WorldPos {
        let shaman = self.things().find(|t| {
            t.tribe == Some(Tribe::Blue)
                && matches!(t.class, ThingClass::Person(PersonKind::Shaman))
        });
        let building = self
            .things()
            .find(|t| matches!(t.class, ThingClass::Building(_)));
        shaman
            .or(building)
            .map(|t| t.pos)
            .unwrap_or(WorldPos::cell_center(MAP_SIZE / 2, MAP_SIZE / 2))
    }
}
