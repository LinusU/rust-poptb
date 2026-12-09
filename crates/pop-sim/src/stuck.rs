//! One under orders that found no way where it was going (state 33,
//! `0x4d9650`): it stands and looks for a way now and then, ever less
//! often, and goes hungry meanwhile. With a way found it takes it, in
//! its default state; its orders are still there for it to go on with.

use pop_world::{Slope, State, Thing, ThingClass, World};

use crate::people::{self, default_state};
use crate::routes;

/// The state.
pub(crate) const STUCK: State = State(33);

/// The stages: it looks where it stands; it looks again for a way four
/// times, eight turns apart; then eight times more, each with more
/// patience to go onto the land; and then every 128 turns.
mod stage {
    pub const BEGIN: u8 = 0;
    pub const AGAIN: u8 = 1;
    pub const LONGER: u8 = 2;
    pub const NOW_AND_THEN: u8 = 3;
}

/// How long it goes before it starts to starve, by its player: a person
/// or the computer. (With bit `0x40` of the tribe's `0x941`, never set,
/// `0x20`.)
const HUMAN_PATIENCE: i16 = 0x160;
const COMPUTER_PATIENCE: i16 = 0x360;
/// What it loses to hunger each eighth turn once starving.
const HUNGER: i16 = 0x38;
/// Turns between its tries.
const BETWEEN_TRIES: u8 = 8;

/// A turn in the state. Gives the state it is to go into, if any.
pub(crate) fn turn(world: &mut World, thing: &mut Thing) -> Option<State> {
    let ThingClass::Person(kind) = thing.class else {
        return None;
    };
    let tribe = thing.tribe?;
    // Every eighth turn it grows hungrier, and once starving loses life.
    // (Unless with bit 4 of `0x89c668`: not kept.)
    if thing.age & 7 == 0 {
        let patience = if world.tribes[tribe.index()].player == crate::build::COMPUTER {
            COMPUTER_PATIENCE
        } else {
            HUMAN_PATIENCE
        };
        let person = thing.person.as_mut()?;
        if person.countdown >= patience {
            person.life -= HUNGER;
        } else {
            person.countdown += 7;
        }
    }
    let person = thing.person?;
    match person.stage {
        stage::BEGIN => {
            // Where it stands is no place to stand: it has lost its
            // footing. (By the height there for a model with flag 8 at
            // `0x5a7ba8`: none such.)
            let pass = people::pass(world, thing);
            let quarter = pop_world::Quarter::of(thing.pos);
            if !world.land.footing_for(quarter, Slope::Any, pass) {
                thing.motion.as_mut()?.lost_footing = true;
                return Some(default_state(world, kind));
            }
            // Among a building's cells, it goes round to get out.
            if crate::huts::in_building(world, thing).is_some() {
                let motion = thing.motion.as_mut()?;
                motion.detour = 0;
                motion.going_round = true;
                motion.among = true;
                return Some(default_state(world, kind));
            }
            let person = thing.person.as_mut()?;
            person.stage = stage::AGAIN;
            person.entered = true;
            None
        }
        stage::AGAIN => {
            let person = thing.person.as_mut()?;
            if person.entered {
                person.settling = 0;
                person.activity = 4;
                person.entered = false;
            }
            if (person.settling as i8) > 0 {
                person.settling -= 1;
                return None;
            }
            person.activity = person.activity.wrapping_sub(1);
            if person.activity == 0 {
                person.stage = stage::LONGER;
                person.entered = true;
                return None;
            }
            person.settling = BETWEEN_TRIES;
            routes::look_again(world, thing).then(|| default_state(world, kind))
        }
        stage::LONGER => {
            let person = thing.person.as_mut()?;
            let mut done = false;
            if person.entered {
                person.settling = 0;
                person.activity = 1;
                person.entered = false;
                // One whose aim is a way to face, or of a tribe whose
                // people may not go over the water (bit `0x20` of `0x93d`,
                // which a computer player's tribe has, and a person's as
                // the game's options say: not kept), gives up at once.
                let facing = thing
                    .motion
                    .is_some_and(|motion| matches!(motion.aim, pop_world::Aim::Facing(_)));
                done = facing || world.tribes[tribe.index()].player != crate::build::COMPUTER;
            }
            if !done {
                let person = thing.person.as_mut()?;
                person.settling = person.settling.wrapping_sub(1);
                if (person.settling as i8) <= 0 {
                    if routes::look_again(world, thing) {
                        return Some(default_state(world, kind));
                    }
                    let person = thing.person.as_mut()?;
                    person.settling = BETWEEN_TRIES;
                    person.activity += 1;
                    done = person.activity >= 9;
                }
            }
            if done {
                let person = thing.person.as_mut()?;
                person.stage = stage::NOW_AND_THEN;
                person.entered = true;
            }
            None
        }
        stage::NOW_AND_THEN => {
            if thing.age & 0x7f != 0 {
                return None;
            }
            routes::look_again(world, thing).then(|| default_state(world, kind))
        }
        _ => None,
    }
}
