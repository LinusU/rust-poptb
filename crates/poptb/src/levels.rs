//! Opening a level: the world as it begins.

use bevy::prelude::*;
use pop_assets::GameDir;
use pop_assets::level::Level;
use pop_assets::object3d::ModelBank;
use pop_render::GameWorld;
use pop_world::{BuildingShapes, Rules, World};

use crate::game::{Orders, Played, Script};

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
        self.open_for(number, false)
    }

    /// As [`Opener::open`], for a game of several human players or not.
    pub fn open_for(&self, number: u16, several_players: bool) -> Result<World, String> {
        let level = Level::load(&self.game, number).map_err(|e| format!("level {number}: {e}"))?;
        let mut rules = self.rules.clone();
        match ModelBank::load_for_level(&self.game, level.header.object_bank) {
            Ok(bank) => rules.take_models(&bank),
            Err(e) => warn!("could not load the 3D models: {e}"),
        }
        let mut world = World::from_level_for(&level, &self.shapes, rules, several_players);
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

/// How long the end of a level is shown in a game of several players
/// before it begins again, in turns.
pub const ENDING_TURNS: u64 = 10 * pop_sim::TICKS_PER_SECOND as u64;

/// How a level has ended, if it has.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ending {
    /// Every other tribe is beaten.
    Won,
    /// The player's tribe is beaten.
    Lost,
}

impl Ending {
    pub fn of(world: &World) -> Option<Self> {
        if world.won {
            Some(Self::Won)
        } else if world.tribes[crate::orders::player().index()].out != 0 {
            Some(Self::Lost)
        } else {
            None
        }
    }
}

/// With the end of a level shown, the space bar moves on: to the next
/// level once it is won (the same one after the last), and to the same
/// one again once it is lost.
pub fn move_on(
    opener: Res<Opener>,
    mut world: ResMut<GameWorld>,
    mut list: ResMut<LevelList>,
    mut played: ResMut<Played>,
    mut orders: ResMut<Orders>,
    mut script: ResMut<Script>,
    keys: Res<ButtonInput<KeyCode>>,
    net: Option<Res<crate::net::Net>>,
) {
    // A game of several players begins again with every player
    // (`game::run_turn`).
    if net.is_some() {
        return;
    }
    let Some(ending) = Ending::of(&world.0) else {
        return;
    };
    if !keys.just_pressed(KeyCode::Space) {
        return;
    }
    let next = match ending {
        Ending::Won => list
            .levels
            .iter()
            .copied()
            .find(|&n| n > list.current)
            .unwrap_or(list.current),
        Ending::Lost => list.current,
    };
    info!("level {} {ending:?}: opening level {next}", list.current);
    match opener.open(next) {
        Ok(opened) => {
            list.current = next;
            world.0 = opened;
            played.0.clear();
            orders.0.clear();
            // The orders of `--commands` were for the level as it began.
            *script = Script::default();
        }
        Err(e) => error!("cannot load {e}"),
    }
}
