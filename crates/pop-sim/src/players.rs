//! Who plays each tribe.
//!
//! A level opens with the first tribe a human's and the others in the
//! game the computer's. In a game of several human players each of
//! theirs is played as the first tribe is: no script runs for it, and it
//! has the spells and buildings the level's header gives the first tribe.

use pop_world::thing::ThingClass;
use pop_world::{Tribe, World};

/// Who plays a tribe (`0xc1f`): a human.
const HUMAN: u8 = 2;

/// The model of the ghost army spell.
const GHOST_ARMY: usize = 9;

/// Has a human play a tribe that is in the game, in place of the
/// computer. To be done as the level begins, before its first turn.
pub fn play_by_human(world: &mut World, tribe: Tribe) {
    let first = world.tribes[Tribe::Blue.index()].clone();
    if !world.tribes[tribe.index()].in_play {
        return;
    }
    world.several_players = true;
    // Where more than one plays, the ghost army is a spell to be had
    // (`0x4c3200`).
    world.rules.spells[GHOST_ARMY].sort = 1;
    let state = &mut world.tribes[tribe.index()];
    state.player = HUMAN;
    state.spells = first.spells;
    state.buildings = first.buildings;
    // Of what is set up before the game, only the spells and buildings
    // are anyone's: nothing is had once or kept from charging
    // (`0x486160`).
    for state in &mut world.tribes {
        state.not_charging = 0;
        state.buildings_once = 0;
        state.charges = Default::default();
    }
}

/// Takes a tribe out of the game as its player leaves it (`0x4996b0`):
/// every one of its people is hurt by all the life it has, to nobody's
/// credit, and the tribe is in play no more.
pub(crate) fn leave(world: &mut World, tribe: Tribe) {
    let theirs: Vec<_> = world
        .things()
        .filter(|thing| thing.tribe == Some(tribe))
        .filter(|thing| matches!(thing.class, ThingClass::Person(_)))
        .map(|thing| thing.id)
        .collect();
    for id in theirs {
        if let Some(thing) = world.things.get_mut(id)
            && let Some(person) = thing.person
        {
            crate::melee::hurt(&world.rules, thing, None, person.life.into(), false);
        }
    }
    world.tribes[tribe.index()].in_play = false;
}
