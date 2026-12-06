//! Deterministic simulation of a [`World`].
//!
//! Nothing is simulated yet; this crate exists to pin down the contract the
//! rest of the project is built around:
//!
//! * The simulation advances in fixed ticks ([`TICKS_PER_SECOND`]) and is a
//!   pure function of the previous state and the [`Command`]s issued for that
//!   tick. No floats, no wall-clock time, no iteration over hash maps. That
//!   is what makes lockstep multiplayer and replays possible.
//! * It only knows `pop-world`. It never touches rendering; the renderer
//!   observes the world (for example through `Land::revision`) and
//!   interpolates between ticks on its own.
//! * Players (local input, AI, network peers) influence the world only
//!   through commands.

pub mod motion;

use pop_world::{Tribe, World, WorldPos};

/// Simulation rate. The original game logic ran at 12 turns per second.
pub const TICKS_PER_SECOND: u32 = 12;

/// An order from a player, applied at the start of a tick.
#[derive(Debug, Clone)]
pub enum Command {
    /// Raise or lower the land around a point. Placeholder for the land
    /// altering spells; lets the renderer's reaction to deformation be
    /// exercised before any spell exists.
    AdjustLand {
        tribe: Option<Tribe>,
        at: WorldPos,
        radius_cells: u8,
        delta: i16,
    },
}

/// Advances the world by exactly one tick.
pub fn step(world: &mut World, commands: &[Command]) {
    for command in commands {
        apply(world, command);
    }
    world.tick += 1;
}

fn apply(world: &mut World, command: &Command) {
    match *command {
        Command::AdjustLand {
            at,
            radius_cells,
            delta,
            ..
        } => {
            let (cx, cz) = at.cell();
            let r = radius_cells as i32;
            for dz in -r..=r {
                for dx in -r..=r {
                    let d2 = dx * dx + dz * dz;
                    if d2 > r * r {
                        continue;
                    }
                    // Integer falloff: full strength in the middle, zero at the rim.
                    let falloff = (r * r - d2) * 256 / (r * r).max(1);
                    let change = delta as i32 * falloff / 256;
                    let (x, z) = (cx as i32 + dx, cz as i32 + dz);
                    let h = (world.land.height(x, z) as i32 + change).clamp(0, 1024);
                    world.land.set_height(x, z, h as u16);
                }
            }
        }
    }
}
