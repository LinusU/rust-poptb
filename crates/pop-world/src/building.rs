//! Where a building stands and which model shows it.
//!
//! A level file, or a player placing a building, only names a cell. The
//! original then puts the building within that cell by the bounds of its
//! model and by its footprint; `docs/original-engine.md` has the details.

use pop_assets::GameDir;
use pop_assets::footprint::Footprints;
use pop_assets::object3d::ModelBank;

use crate::{BuildingKind, CELL_UNITS, FULL_TURN, WorldPos};

/// How many looks a hut can have; one is drawn at random when it is made.
pub const HUT_LOOKS: u32 = 3;

impl BuildingKind {
    pub fn is_hut(self) -> bool {
        matches!(self, Self::SmallHut | Self::MediumHut | Self::LargeHut)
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
    fn placing_model(self, tribe: usize, look: u8) -> usize {
        match self {
            Self::VaultOfKnowledge => 152,
            _ => self.model(tribe, look),
        }
    }
}

/// What placing a building needs from the game's files.
#[derive(Debug, Clone)]
pub struct BuildingShapes {
    pub models: ModelBank,
    pub footprints: Footprints,
}

impl BuildingShapes {
    /// Reads the shapes from the game's files. Every object bank has the
    /// same buildings, so any will do.
    pub fn load(game: &GameDir) -> pop_assets::Result<Self> {
        Ok(Self {
            models: ModelBank::load(game, 2)?,
            footprints: Footprints::load(game)?,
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
        let corner = WorldPos::new(
            at.x & !(CELL_UNITS as u16 - 1),
            at.z & !(CELL_UNITS as u16 - 1),
        );
        Some(corner.offset(dx + half_cells_x * cell / 2, dz + half_cells_z * cell / 2))
    }
}
