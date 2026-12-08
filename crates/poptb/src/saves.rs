//! Saving and loading a game.
//!
//! The simulation plays the same way every time from the same orders, so
//! a saved game is only the level's number, the turn it was saved on and
//! every order given until then; loading opens the level afresh and gives
//! the orders again. F5 saves to `saves/quicksave.jsonl`, F9 loads it.

use std::path::{Path, PathBuf};

use bevy::prelude::*;
use pop_render::GameWorld;

use crate::game::{Orders, Played, Script};
use crate::levels::{LevelList, Opener};

pub struct SavesPlugin;

impl Plugin for SavesPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (save, load));
    }
}

fn quicksave() -> PathBuf {
    PathBuf::from("saves").join("quicksave.jsonl")
}

fn save(
    keys: Res<ButtonInput<KeyCode>>,
    world: Res<GameWorld>,
    list: Res<LevelList>,
    played: Res<Played>,
) {
    if !keys.just_pressed(KeyCode::F5) {
        return;
    }
    let path = quicksave();
    match write(&path, list.current, world.0.tick, &played) {
        Ok(()) => info!("saved turn {} to {}", world.0.tick, path.display()),
        Err(e) => error!("cannot save to {}: {e}", path.display()),
    }
}

/// The first line names the level and the turn, the rest are the orders.
fn write(path: &Path, level: u16, turn: u64, played: &Played) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut text = serde_json::json!({ "level": level, "turn": turn }).to_string();
    for line in Script::from_played(played).to_lines() {
        text.push('\n');
        text.push_str(&line);
    }
    text.push('\n');
    std::fs::write(path, text)
}

fn load(
    keys: Res<ButtonInput<KeyCode>>,
    opener: Res<Opener>,
    mut world: ResMut<GameWorld>,
    mut list: ResMut<LevelList>,
    mut played: ResMut<Played>,
    mut orders: ResMut<Orders>,
) {
    if !keys.just_pressed(KeyCode::F9) {
        return;
    }
    let path = quicksave();
    match read(&path, &opener) {
        Ok((level, loaded, given)) => {
            info!("loaded turn {} of level {level}", loaded.tick);
            list.current = level;
            world.0 = loaded;
            played.0 = given;
            orders.0.clear();
        }
        Err(e) => error!("cannot load {}: {e}", path.display()),
    }
}

/// Opens the level and plays it to the turn saved on, giving the orders
/// again. Says the level, the world and the orders given.
fn read(
    path: &Path,
    opener: &Opener,
) -> Result<(u16, pop_world::World, Vec<(u64, pop_sim::Command)>), String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let header: serde_json::Value = text
        .lines()
        .next()
        .and_then(|line| serde_json::from_str(line).ok())
        .ok_or("no level named")?;
    let (Some(level), Some(turn)) = (header["level"].as_u64(), header["turn"].as_u64()) else {
        return Err("no level named".into());
    };
    let level = u16::try_from(level).map_err(|_| "no such level")?;
    let script = Script::load(path)?;
    let mut world = opener.open(level)?;
    let mut given = Vec::new();
    while world.tick < turn {
        let at = world.tick;
        given.extend(
            script
                .play_turn(&mut world, &mut Vec::new())
                .into_iter()
                .map(|command| (at, command)),
        );
    }
    Ok((level, world, given))
}
