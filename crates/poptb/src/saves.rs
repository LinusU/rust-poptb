//! Saving and loading a game.
//!
//! The simulation plays the same way every time from the same orders, so
//! a saved game is only the level's number, the turn it was saved on and
//! every order given until then; loading opens the level afresh and gives
//! the orders again. F5 saves to `saves/quicksave.jsonl`, F9 loads it.
//! A game of several players saves how many played, and where each
//! looked: loaded, it plays again the same, the others' tribes played
//! by nobody from then on.

use std::path::{Path, PathBuf};

use bevy::prelude::*;
use pop_render::GameWorld;
use pop_sim::players::Setup;

use crate::game::{Log, Orders, Played, Script};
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
    net: Option<Res<crate::net::Net>>,
) {
    if !keys.just_pressed(KeyCode::F5) {
        return;
    }
    let path = quicksave();
    let together = net.map(|net| (net.players(), net.setup()));
    match write(&path, list.current, world.0.tick, together, &played) {
        Ok(()) => info!("saved turn {} to {}", world.0.tick, path.display()),
        Err(e) => error!("cannot save to {}: {e}", path.display()),
    }
}

/// The first line names the level, the turn and, for a game of several
/// players, how many and what was chosen; the rest are the orders.
fn write(
    path: &Path,
    level: u16,
    turn: u64,
    together: Option<(usize, Setup)>,
    played: &Played,
) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut header = serde_json::json!({ "level": level, "turn": turn });
    if let Some((players, setup)) = together {
        header["players"] = players.into();
        crate::net::write_setup(&setup, &mut header);
    }
    let mut text = header.to_string();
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
    net: Option<Res<crate::net::Net>>,
) {
    // The other players' games could not follow.
    if !keys.just_pressed(KeyCode::F9) || net.is_some() {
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
/// again, the player looking where the save says. Says the level, the
/// world and what was given.
fn read(path: &Path, opener: &Opener) -> Result<(u16, pop_world::World, Log), String> {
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
    let players = header["players"].as_u64().unwrap_or(1) as usize;
    let mut world = opener.open_for(level, players)?;
    for tribe in pop_world::Tribe::ALL.into_iter().take(players).skip(1) {
        pop_sim::players::play_by_human(&mut world, tribe);
    }
    if players > 1 {
        pop_sim::players::set_up(&mut world, &crate::net::read_setup(&header));
    }
    let mut given = Log::default();
    while world.tick < turn {
        script.play_turn(&mut world, &mut Vec::new(), None, &mut given);
    }
    Ok((level, world, given))
}
