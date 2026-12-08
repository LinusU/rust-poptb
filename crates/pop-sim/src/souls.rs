//! What rises from one who has died (type 10, model 12; set up at
//! `0x502910`, turn at `0x5029d0`): a wild man's, as one dies for every
//! brave a hut makes, and the soul of one of a tribe's people who fell.
//! See "Making braves" under "Building" in `docs/original-engine.md`.

use pop_world::thing::unseen;
use pop_world::{PersonKind, Soul, Thing, ThingClass, ThingId, World};

use crate::census;

/// The stages of a soul (`0x2d`).
mod stage {
    /// Falling, as one of a tribe's people who fell on land does.
    pub const FALLING: u8 = 0;
    /// Lying where it fell.
    pub const LYING: u8 = 1;
    /// Fading away.
    pub const FADING: u8 = 2;
    /// Rising from where the person fell.
    pub const RISING: u8 = 3;
    /// Waiting where it rose to.
    pub const WAITING: u8 = 4;
    /// Done waiting: made again, or gone.
    pub const DONE: u8 = 5;
}

/// How many turns a soul falls for, lies for, and fades for.
const FALLING_FOR: i16 = 4;
const LYING_FOR: i16 = 0x80;
const FADING_FOR: i16 = 3;
/// How many turns a soul rises for, and how far in a turn.
const RISING_FOR: i16 = 0x20;
const RISE: i16 = 40;
/// How far a wild man's soul turns as it rises.
const SPIN: i32 = 0x5b;
/// How many turns it waits before it may be made again.
const WAITING_FOR: i16 = 300;

/// A person's soul rises where it fell: a wild man's, or that of one who
/// drowned (`0x4eeff0`), there and then; one of a tribe's people who fell
/// on land first falls, lies there and fades. It has taken its first
/// turn by the end of the turn it rose in. (What one carried is left
/// where its soul rises, as piles of wood; not ported.)
pub fn rise(world: &mut World, person: &Thing) {
    let ThingClass::Person(kind) = person.class else {
        return;
    };
    let class = ThingClass::Marker(10, unseen::SOUL);
    let Some(soul) = world.things.make(class, person.tribe, person.pos) else {
        return;
    };
    let drowned =
        person.height <= world.land.height_at(person.pos) && !world.land.is_ground(person.pos);
    soul.angle = person.angle;
    soul.height = person.height;
    soul.soul = Some(Soul {
        stage: if kind == PersonKind::Wild || drowned {
            stage::RISING
        } else {
            stage::FALLING
        },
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
    let pos = thing.pos;
    match soul.stage {
        stage::FALLING | stage::LYING | stage::FADING => {
            if soul.stage == stage::LYING {
                thing.height = world.land.height_at(pos);
            }
            if soul.begun {
                soul.begun = false;
                soul.countdown = match soul.stage {
                    stage::FALLING => FALLING_FOR,
                    stage::LYING => LYING_FOR,
                    _ => FADING_FOR,
                };
            }
            soul.countdown -= 1;
            if soul.countdown <= 0 {
                soul.stage += 1;
                soul.begun = true;
            }
            // (Fading in the sea, it makes a splash; not ported.)
        }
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
    // A soul goes if there is no room for a wild man to come back in
    // its place. (Coming back is not ported: it waits on. Neither is a
    // shaman's coming back.)
    if done && soul.of != PersonKind::Shaman && !room {
        world.things.remove(id);
    }
}
