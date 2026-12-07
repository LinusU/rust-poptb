//! What rises from one who has died (type 10, model 12; set up at
//! `0x502910`, turn at `0x5029d0`). So far only a wild man's: one dies
//! for every brave a hut makes. See "Making braves" under "Building" in
//! `docs/original-engine.md`.

use pop_world::thing::unseen;
use pop_world::{PersonKind, Soul, Thing, ThingClass, ThingId, World};

use crate::census;

/// The stages of a soul (`0x2d`).
mod stage {
    /// Rising from where the person fell.
    pub const RISING: u8 = 3;
    /// Waiting where it rose to.
    pub const WAITING: u8 = 4;
    /// Done waiting: made again, or gone.
    pub const DONE: u8 = 5;
}

/// How many turns a soul rises for, and how far in a turn.
const RISING_FOR: i16 = 0x20;
const RISE: i16 = 40;
/// How far a wild man's soul turns as it rises.
const SPIN: i32 = 0x5b;
/// How many turns it waits before it may be made again.
const WAITING_FOR: i16 = 300;

/// A person's soul rises where it fell. It has risen once already by the
/// end of the turn it rose in.
pub fn rise(world: &mut World, person: &Thing) {
    let ThingClass::Person(kind) = person.class else {
        return;
    };
    let class = ThingClass::Marker(10, unseen::SOUL);
    let Some(soul) = world.things.make(class, person.tribe, person.pos) else {
        return;
    };
    soul.angle = person.angle;
    soul.height = person.height;
    soul.soul = Some(Soul {
        stage: stage::RISING,
        begun: true,
        countdown: 0,
        of: kind,
    });
    let id = soul.id;
    turn(world, id);
}

/// A soul's turn.
pub fn turn(world: &mut World, id: ThingId) {
    let room = census::room_to_come_back(world);
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    let Some(mut soul) = thing.soul else {
        return;
    };
    let was = soul.stage;
    match soul.stage {
        stage::RISING => {
            if soul.begun {
                soul.begun = false;
                soul.countdown = RISING_FOR;
            }
            thing.height += RISE;
            soul.countdown -= 1;
            if soul.countdown <= 0 {
                soul.stage = stage::WAITING;
                soul.begun = true;
            }
            if soul.of == PersonKind::Wild {
                thing.angle = (thing.angle + SPIN) & 0x7ff;
            }
        }
        stage::WAITING => {
            if soul.begun {
                soul.begun = false;
                soul.countdown = WAITING_FOR;
            }
            soul.countdown -= 1;
            if soul.countdown < 1 {
                soul.stage = stage::DONE;
                soul.begun = true;
            }
        }
        _ => {}
    }
    let done = was == stage::DONE;
    thing.soul = Some(soul);
    // A wild man's soul goes if there is no room for him to come back.
    // (Coming back is not ported: it waits on.)
    if done && soul.of == PersonKind::Wild && !room {
        world.things.remove(id);
    }
}
