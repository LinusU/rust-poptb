//! What a person does in a turn.
//!
//! The walking step is the original's ([`crate::motion`]). What is round
//! it here is a first, plain version of what the original does with
//! states and queues of orders: enough for someone told to walk somewhere
//! to go there and stop. It follows the original where that is known
//! ("An order to walk" in `docs/original-engine.md`) and says where not.

use pop_world::{Aim, Errand, Land, PersonKind, Random, Thing, ThingClass, WorldPos};

use crate::motion::{self, Gait};

/// How close on both axes counts as having walked to a place. The
/// original's depends on how big the person is; this is a brave's.
const ARRIVED: i32 = 440;
/// How close on both axes to the place to stand counts as being on it.
const ON_THE_SPOT: i32 = 0x30;

fn within(from: WorldPos, to: WorldPos, reach: i32) -> bool {
    let (dx, dz) = from.delta_to(to);
    dx.abs() < reach && dz.abs() < reach
}

/// The middle of the cell a place is in.
fn cell_middle(of: WorldPos) -> WorldPos {
    WorldPos::new((of.x & 0xfe00) | 0x100, (of.z & 0xfe00) | 0x100)
}

/// Takes a person through one turn.
pub fn update(thing: &mut Thing, land: &Land, random: &mut Random) {
    let ThingClass::Person(kind) = thing.class else {
        return;
    };
    if thing.dormant {
        return;
    }
    thing.age = thing.age.wrapping_add(1);
    let Some(mut motion) = thing.motion else {
        return;
    };

    // A new order is taken up before the step, so the first step of the
    // walk is made on the turn it is given.
    if let Errand::Told(to) = thing.errand {
        motion.speed = Gait::of(kind).roll_speed(random);
        // Across open ground the way there is the middle of the cell the
        // walk ends in, then the place itself. (There is no route search
        // yet for when something lies between.)
        motion.aim = Aim::Point(cell_middle(to));
        motion.then = Some(to);
        motion.re_aim = true;
        motion.slows_to_stop = true;
        motion.turns_at_once = false;
        motion.facing_held = false;
        motion.going_round = false;
        motion.detour = 0;
        motion.blocked = 0;
        thing.errand = Errand::Walking(to);
    }
    thing.motion = Some(motion);

    motion::advance(thing, land);

    let Some(mut motion) = thing.motion else {
        return;
    };
    match thing.errand {
        // Whether it is there yet is only looked at every fourth turn.
        Errand::Walking(to) if thing.age & 3 == 0 && within(thing.pos, to, ARRIVED) => {
            // The original has each person in a cell stand on a spot of
            // its own. Until that is known, it is the middle of the cell.
            let spot = cell_middle(thing.pos);
            motion.speed = Gait::of(kind).roll_speed(random);
            motion.aim = Aim::Point(spot);
            motion.then = None;
            motion.re_aim = true;
            motion.slows_to_stop = true;
            motion.turns_at_once = true;
            thing.errand = Errand::Settling(spot);
        }
        Errand::Settling(spot) if within(thing.pos, spot, ON_THE_SPOT) => {
            thing.pos = spot;
            motion.height = land.height_at(spot);
            motion.speed = 0;
            motion.turns_at_once = false;
            thing.errand = Errand::None;
        }
        _ => {}
    }
    thing.motion = Some(motion);
}

/// Whether a kind of person takes orders from its tribe's player.
pub fn takes_orders(kind: PersonKind) -> bool {
    !matches!(kind, PersonKind::Wild | PersonKind::AngelOfDeath)
}
