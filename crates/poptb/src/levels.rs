//! Opening a level: the world as it begins.

use bevy::prelude::*;
use pop_assets::GameDir;
use pop_assets::level::Level;
use pop_assets::object3d::ModelBank;
use pop_world::{BuildingShapes, Rules, World};

/// What every level is opened with: the game's files, the buildings'
/// shapes and the rules, short of the models, which each level chooses
/// for itself.
#[derive(Resource)]
pub struct Opener {
    pub game: GameDir,
    pub shapes: BuildingShapes,
    pub rules: Rules,
}

impl Opener {
    /// The world level `number` begins as. Without its models the stock
    /// ones' numbers are played by.
    pub fn open(&self, number: u16) -> Result<World, String> {
        let level = Level::load(&self.game, number).map_err(|e| format!("level {number}: {e}"))?;
        let mut rules = self.rules.clone();
        match ModelBank::load_for_level(&self.game, level.header.object_bank) {
            Ok(bank) => rules.take_models(&bank),
            Err(e) => warn!("could not load the 3D models: {e}"),
        }
        let mut world = World::from_level(&level, &self.shapes, rules);
        pop_sim::begin(&mut world);
        Ok(world)
    }
}

/// The levels there are, and the one being played.
#[derive(Resource)]
pub struct LevelList {
    pub levels: Vec<u16>,
    pub current: u16,
}
