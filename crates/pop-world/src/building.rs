//! Where a building stands and which model shows it.
//!
//! A level file, or a player placing a building, only names a cell. The
//! original then puts the building within that cell by the bounds of its
//! model and by its footprint; `docs/original-engine.md` has the details.

use pop_assets::GameDir;
use pop_assets::footprint::Footprints;
use pop_assets::object3d::ModelBank;
use pop_assets::smoke::SmokeOffsets;

use crate::{BuildingKind, CELL_UNITS, FULL_TURN, PersonKind, VehicleKind, WorldPos};

/// How many looks a hut can have; one is drawn at random when it is made.
pub const HUT_LOOKS: u32 = 3;

/// The model of the `General` things that stand by some huts: one of three
/// looks of things a household keeps outside.
pub const ADD_ON: u8 = 9;

/// The model, as the game numbers models, that shows an add-on.
pub fn add_on_model(look: u8) -> usize {
    51 + look as usize
}

impl BuildingKind {
    /// What a hut grows into (the byte at `0x34` of the building's row,
    /// `0x5a7228`): the next size up.
    pub fn grows_into(self) -> Option<Self> {
        match self {
            Self::SmallHut => Some(Self::MediumHut),
            Self::MediumHut => Some(Self::LargeHut),
            _ => None,
        }
    }

    pub fn is_hut(self) -> bool {
        matches!(self, Self::SmallHut | Self::MediumHut | Self::LargeHut)
    }

    /// The vehicle a building makes, from the wood its workers bring in
    /// (bit `0x40` at `0x48` of its row; the model is at `0x31`).
    pub fn makes(self) -> Option<VehicleKind> {
        match self {
            Self::BoatHut => Some(VehicleKind::Boat),
            Self::BalloonHut => Some(VehicleKind::Balloon),
            _ => None,
        }
    }

    /// A building of the player's smokes while people are in it (bit
    /// `0x10` at `0x49` of its row), and from which of its places
    /// ([`BuildingShapes::place_on`], `0x33` of its row).
    pub fn chimney(self) -> Option<usize> {
        match self {
            Self::SmallHut | Self::GuardTower => Some(0),
            Self::MediumHut => Some(1),
            Self::LargeHut => Some(2),
            _ => None,
        }
    }

    /// The kind of person a building trains those who go into it to be
    /// (`0x31` of its row, for the rows with bit 1 at `0x48`).
    pub fn trains(self) -> Option<PersonKind> {
        match self {
            Self::Temple => Some(PersonKind::Preacher),
            Self::SpyTrainer => Some(PersonKind::Spy),
            Self::WarriorTrainer => Some(PersonKind::Warrior),
            Self::FirewarriorTrainer => Some(PersonKind::Firewarrior),
            _ => None,
        }
    }

    /// The model that shows this building, as the game numbers models.
    /// `tribe` is 0 for buildings nobody owns; `look` matters for huts.
    pub fn model(self, tribe: usize, look: u8) -> usize {
        let hut = |size: usize| 107 + size + 3 * tribe + 12 * look as usize;
        match self {
            Self::SmallHut => hut(0),
            Self::MediumHut => hut(1),
            Self::LargeHut => hut(2),
            Self::GuardTower => 79 + tribe,
            Self::BoatHut => 83 + tribe,
            Self::BalloonHut => 87 + tribe,
            Self::SpyTrainer => 91 + tribe,
            Self::Temple => 95 + tribe,
            Self::FirewarriorTrainer => 99 + tribe,
            Self::WarriorTrainer => 103 + tribe,
            Self::VaultOfKnowledge => 154,
            Self::Prison => 156,
        }
    }

    /// The model the building is placed by. Only the vault is placed by
    /// another model than the one that shows it.
    pub fn placing_model(self, tribe: usize, look: u8) -> usize {
        match self {
            Self::VaultOfKnowledge => 152,
            _ => self.model(tribe, look),
        }
    }
}

/// What building a kind of building takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Plan {
    /// How many can work on it at once.
    pub most_workers: u8,
    /// While it has fewer workers than this, one standing idle nearby
    /// may join it of its own accord (`0x16` of its row).
    pub joined_below: u8,
    /// The wood that has to be there before it is begun, a hundred to
    /// the log.
    pub wood_to_begin: i16,
    /// How many of its workers level the ground at once.
    pub levellers: u8,
    /// How far from its front its workers spread out as they wait.
    pub spread: i32,
    /// How much a corner of the ground under it is raised or lowered at
    /// a go.
    pub dig: i16,
}

impl BuildingKind {
    /// What building one takes. (The vault and the prison are not built.)
    pub fn plan(self) -> Plan {
        let (most_workers, joined_below, levellers, spread) = match self {
            Self::SmallHut => (6, 4, 6, 256),
            Self::MediumHut => (8, 6, 8, 256),
            Self::LargeHut => (10, 8, 10, 256),
            Self::GuardTower => (12, 9, 8, 32),
            Self::Temple => (20, 14, 16, 512),
            Self::SpyTrainer | Self::WarriorTrainer | Self::FirewarriorTrainer => (16, 12, 11, 512),
            Self::BoatHut | Self::BalloonHut => (16, 12, 8, 256),
            Self::VaultOfKnowledge | Self::Prison => (0, 0, 0, 0),
        };
        Plan {
            most_workers,
            joined_below,
            wood_to_begin: 100,
            levellers,
            spread,
            dig: if self == Self::SmallHut { 40 } else { 24 },
        }
    }
}

/// What placing a building needs from the game's files.
#[derive(Debug, Clone)]
pub struct BuildingShapes {
    pub models: ModelBank,
    pub footprints: Footprints,
    pub smoke: SmokeOffsets,
}

impl BuildingShapes {
    /// Reads the shapes from the game's files. Every object bank has the
    /// same buildings, so any will do.
    pub fn load(game: &GameDir) -> pop_assets::Result<Self> {
        Ok(Self {
            models: ModelBank::load(game, 2)?,
            footprints: Footprints::load(game)?,
            smoke: SmokeOffsets::load(game)?,
        })
    }

    /// Where a building stands that was put on the cell holding `at`,
    /// facing `angle`. `None` if the files lack its model or footprint.
    pub fn position(
        &self,
        kind: BuildingKind,
        tribe: usize,
        look: u8,
        at: WorldPos,
        angle: i32,
    ) -> Option<WorldPos> {
        let model = self.models.game_model(kind.placing_model(tribe, look))?;
        let quarter = (angle.rem_euclid(FULL_TURN) / (FULL_TURN / 4)) as usize;
        let footprint = self.footprints.get(model.footprints[quarter] as usize)?;

        let cell = CELL_UNITS as i32;
        let x = (model.offset[0] - model.min[0]) as i32;
        let z = (model.offset[2] - model.min[2]) as i32;
        let width = 2 * footprint.width as i32 - 6;
        let depth = 2 * footprint.depth as i32 - 6;
        let origin_x = footprint.origin.0 as i32 - 2;
        let origin_z = footprint.origin.1 as i32 - 2;
        let (dx, dz, half_cells_x, half_cells_z) = match quarter {
            0 => (x, z, -origin_x, -origin_z),
            1 => (z, cell - x, -origin_x, depth - origin_z),
            2 => (cell - x, cell - z, width - origin_x, depth - origin_z),
            _ => (cell - z, x, width - origin_x, -origin_z),
        };
        let corner = cell_corner(at);
        Some(corner.offset(dx + half_cells_x * cell / 2, dz + half_cells_z * cell / 2))
    }

    /// The footprint of a building as it faces.
    pub fn footprint(
        &self,
        kind: BuildingKind,
        tribe: usize,
        look: u8,
        angle: i32,
    ) -> Option<&pop_assets::footprint::Footprint> {
        let model = self.models.game_model(kind.placing_model(tribe, look))?;
        let quarter = (angle.rem_euclid(FULL_TURN) / (FULL_TURN / 4)) as usize;
        self.footprints.get(model.footprints[quarter] as usize)
    }

    /// The cells a building covers, by its footprint from the corner of
    /// the cell it was placed by.
    pub fn covered_cells(
        &self,
        kind: BuildingKind,
        tribe: usize,
        look: u8,
        angle: i32,
        corner: WorldPos,
    ) -> Vec<(i32, i32)> {
        let Some(print) = self.footprint(kind, tribe, look, angle) else {
            return Vec::new();
        };
        // Where the footprint begins, in half cells.
        let origin = (
            ((corner.x >> 8) as u8).wrapping_sub(print.origin.0),
            ((corner.z >> 8) as u8).wrapping_sub(print.origin.1),
        );
        let mut cells = Vec::new();
        for row in 0..print.depth {
            for column in 0..print.width {
                let says = print.cells[row as usize * print.width as usize + column as usize];
                // Bit 1: covered.
                if says & 1 != 0 {
                    let x = origin.0.wrapping_add(2 * column) >> 1;
                    let z = origin.1.wrapping_add(2 * row) >> 1;
                    cells.push((x as i32, z as i32));
                }
            }
        }
        cells
    }

    /// Where the builders of a building gather (`0x404420`) and where
    /// its wood is laid down (`0x4044b0`), from the corner of the cell it
    /// was placed by.
    pub fn front_and_yard(
        &self,
        kind: BuildingKind,
        tribe: usize,
        look: u8,
        corner: WorldPos,
        angle: i32,
    ) -> Option<(WorldPos, WorldPos)> {
        let print = self.footprint(kind, tribe, look, angle)?;
        let place = |at: (u8, u8)| {
            corner.offset(
                at.0 as i8 as i32 * 64 - print.origin.0 as i32 * 256,
                at.1 as i8 as i32 * 64 - print.origin.1 as i32 * 256,
            )
        };
        Some((place(print.front), place(print.yard)))
    }

    /// Where the add-on of a hut stands; the arguments are those of
    /// [`Self::position`], and `place` is which of its three places.
    pub fn add_on_position(
        &self,
        kind: BuildingKind,
        tribe: usize,
        look: u8,
        at: WorldPos,
        angle: i32,
        place: usize,
    ) -> Option<WorldPos> {
        let model = self.models.game_model(kind.model(tribe, look))?;
        let quarter = (angle.rem_euclid(FULL_TURN) / (FULL_TURN / 4)) as usize;
        let footprint = self.footprints.get(model.footprints[quarter] as usize)?;
        let (x, z) = footprint.add_ons[place];
        let half_cell = CELL_UNITS as i32 / 2;
        Some(cell_corner(at).offset(
            x as i32 * 32 - footprint.origin.0 as i32 * half_cell,
            z as i32 * 32 - footprint.origin.1 as i32 * half_cell,
        ))
    }
}

impl BuildingShapes {
    /// One of the three places on a building (`0x404540`), and how high
    /// above the ground it is: where it is given in the footprint, moved
    /// by the building's offset in [`SmokeOffsets`] if it has one
    /// (`0x4047b0`); blue's buildings have none. The one on watch in a
    /// guard tower stands at the second, and [`BuildingKind::chimney`]
    /// says which one smoke rises from.
    pub fn place_on(
        &self,
        kind: BuildingKind,
        tribe: usize,
        look: u8,
        at: WorldPos,
        angle: i32,
        place: usize,
    ) -> Option<(WorldPos, i16)> {
        let model = self.models.game_model(kind.model(tribe, look))?;
        let quarter = (angle.rem_euclid(FULL_TURN) / (FULL_TURN / 4)) as usize;
        let footprint = self.footprints.get(model.footprints[quarter] as usize)?;
        let (x, height, z) = footprint.places[place];
        let half_cell = CELL_UNITS as i32 / 2;
        let place = cell_corner(at).offset(
            x as i32 * 32 - footprint.origin.0 as i32 * half_cell,
            z as i32 * 32 - footprint.origin.1 as i32 * half_cell,
        );
        let mut height = height as i16 * 16;
        let offset = smoke_index(kind.placing_model(tribe, look))
            .and_then(|index| self.smoke.get(index, quarter as u8));
        let place = match offset {
            Some((x, y, z)) => {
                height += y * 4;
                place.offset(x as i32 * 4, z as i32 * 4)
            }
            None => place,
        };
        Some((place, height))
    }
}

/// Which line of [`SmokeOffsets`] a building's model record has
/// (`0x404990`, for the records from `0x50` on).
fn smoke_index(record: usize) -> Option<u8> {
    const INDEX: [u8; 63] = [
        0, 1, 2, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30,
        30, 30, 30, 30, 30, 30, 30, 3, 4, 5, 6, 7, 8, 9, 10, 11, 30, 30, 30, 12, 13, 14, 15, 16,
        17, 18, 19, 20, 30, 30, 30, 21, 22, 23, 24, 25, 26, 27, 28, 29,
    ];
    let index = *INDEX.get(record.checked_sub(0x50)?)?;
    (index < 30).then_some(index)
}

fn cell_corner(at: WorldPos) -> WorldPos {
    let mask = !(CELL_UNITS as u16 - 1);
    WorldPos::new(at.x & mask, at.z & mask)
}
