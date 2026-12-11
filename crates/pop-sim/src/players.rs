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

/// What is chosen before a game of several players, past each tribe
/// having the first's spells and buildings.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Setup {
    /// Each tribe's team, 1 for none (`0x8956b7`).
    pub teams: [u8; 4],
    /// A spell every tribe has besides the level's: Armageddon,
    /// bloodlust or teleport (bits 2, 4 and 8 of `0x89bc61`).
    pub spell: Option<u8>,
    /// How often each shaman may die, 0 for no limit (bit `0x20` of
    /// `0x89bc61`, the number at `0x89bc60`).
    pub lives: u8,
}

impl Default for Setup {
    fn default() -> Self {
        Self {
            teams: [1; 4],
            spell: None,
            lives: 0,
        }
    }
}

/// The spells that may be added, by name.
pub const EXTRA_SPELLS: [(&str, u8); 3] = [("armageddon", 18), ("bloodlust", 20), ("teleport", 21)];

/// Applies what was chosen, once every tribe has its player: those of a
/// team are allied, and nobody else (`0x516eb0`).
pub fn set_up(world: &mut World, setup: &Setup) {
    for (tribe, &team) in setup.teams.iter().enumerate() {
        world.allies[tribe] = if team == 1 {
            1 << tribe
        } else {
            (0..4)
                .filter(|&other| setup.teams[other] == team)
                .fold(0, |allies, other| allies | 1 << other)
        };
    }
    for state in &mut world.tribes {
        state.lives = setup.lives;
    }
    // (`0x42ca00`.)
    if let Some(model) = setup.spell
        && EXTRA_SPELLS.iter().any(|&(_, known)| known == model)
    {
        world.rules.spells[model as usize].sort = 1;
        for state in world.tribes.iter_mut().filter(|state| state.in_play) {
            state.spells |= 1 << model;
        }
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
