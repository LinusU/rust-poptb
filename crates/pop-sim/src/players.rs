//! Who plays each tribe.
//!
//! A level opens with the first tribe a human's and the others in the
//! game the computer's. In a game of several human players each of
//! theirs is played as the first tribe is: no script runs for it, and it
//! has the spells and buildings the level's header gives the first tribe.

use pop_world::{Tribe, World};

/// Who plays a tribe (`0xc1f`): a human.
const HUMAN: u8 = 2;

/// Has a human play a tribe that is in the game, in place of the
/// computer. To be done as the level begins, before its first turn.
pub fn play_by_human(world: &mut World, tribe: Tribe) {
    let first = world.tribes[Tribe::Blue.index()].clone();
    if !world.tribes[tribe.index()].in_play {
        return;
    }
    world.several_players = true;
    let state = &mut world.tribes[tribe.index()];
    state.player = HUMAN;
    state.spells = first.spells;
    state.not_charging = first.not_charging;
    state.buildings = first.buildings;
    state.buildings_once = first.buildings_once;
    state.charges = first.charges;
}
