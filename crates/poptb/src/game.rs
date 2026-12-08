//! Runs the simulation.

use std::path::Path;

use bevy::prelude::*;
use pop_render::GameWorld;
use pop_sim::Command;
use pop_world::Tribe;

pub struct GamePlugin;

impl Plugin for GamePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Time::<Fixed>::from_hz(pop_sim::TICKS_PER_SECOND as f64))
            .init_resource::<Orders>()
            .init_resource::<Played>()
            .add_systems(FixedUpdate, run_turn);
    }
}

/// Orders given since the last turn, to be carried out on the next.
#[derive(Resource, Default)]
pub struct Orders(pub Vec<Command>);

/// Every order given so far in the level, with the turn it was given
/// for. With the level's number that is all a saved game needs: the
/// simulation always plays the same way from the same orders.
#[derive(Resource, Default)]
pub struct Played(pub Vec<(u64, Command)>);

/// Orders to give on set turns, as from `--commands`.
#[derive(Resource, Default)]
pub struct Script(Vec<(u64, Command)>);

impl Script {
    /// Reads a file of the original's command packets, one to a line. The
    /// ones the simulation does not understand yet are left out, with a
    /// warning. A line that names a level (as a saved game begins with)
    /// is passed over.
    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut script = Vec::new();
        for line in text.lines().filter(|line| !line.trim().is_empty()) {
            let packet: serde_json::Value =
                serde_json::from_str(line).map_err(|e| format!("{}: {e}", path.display()))?;
            if packet.get("level").is_some() {
                continue;
            }
            let field = |name: &str| packet[name].as_u64();
            let (Some(turn), Some(kind), Some(a), Some(b)) =
                (field("turn"), field("type"), field("a"), field("b"))
            else {
                return Err(format!("{}: not a command packet: {line}", path.display()));
            };
            let player = Tribe::ALL
                .get(field("player").unwrap_or(0) as usize)
                .copied()
                .ok_or_else(|| format!("{}: no such player: {line}", path.display()))?;
            match Command::from_packet(player, kind as u8, a as u32, b as u32) {
                Some(command) => script.push((turn, command)),
                None => warn!("command packet {kind:#x} is not understood yet: {line}"),
            }
        }
        Ok(Self(script))
    }

    /// The orders given so far, to be given again on the same turns.
    pub fn from_played(played: &Played) -> Self {
        Self(played.0.clone())
    }

    /// The orders, one of the original's command packets to a line, as
    /// [`Script::load`] reads them.
    pub fn to_lines(&self) -> Vec<String> {
        self.0
            .iter()
            .filter_map(|(turn, command)| {
                let (tribe, kind, a, b) = command.to_packet()?;
                Some(
                    serde_json::json!({
                        "turn": turn,
                        "player": tribe.index(),
                        "type": kind,
                        "a": a,
                        "b": b,
                    })
                    .to_string(),
                )
            })
            .collect()
    }
}

impl Script {
    /// Plays one turn of a world, giving the orders that are for it and
    /// then any others. Says which were given.
    pub fn play_turn(
        &self,
        world: &mut pop_world::World,
        others: &mut Vec<Command>,
    ) -> Vec<Command> {
        let turn = world.tick;
        let mut commands: Vec<Command> = self
            .0
            .iter()
            .filter(|(at, _)| *at == turn)
            .map(|(_, command)| command.clone())
            .collect();
        commands.append(others);
        pop_sim::step(world, &commands);
        commands
    }
}

fn run_turn(
    mut world: ResMut<GameWorld>,
    script: Res<Script>,
    mut orders: ResMut<Orders>,
    mut played: ResMut<Played>,
) {
    let turn = world.0.tick;
    // The orders go as the original's packets would carry them, so that
    // what is played is what a saved game gives again: a walk, for one,
    // ends in the middle of a half cell.
    let mut sent = orders
        .0
        .drain(..)
        .map(|command| {
            command
                .to_packet()
                .and_then(|(tribe, kind, a, b)| Command::from_packet(tribe, kind, a, b))
                .unwrap_or(command)
        })
        .collect();
    let given = script.play_turn(&mut world.0, &mut sent);
    played
        .0
        .extend(given.into_iter().map(|command| (turn, command)));
}
