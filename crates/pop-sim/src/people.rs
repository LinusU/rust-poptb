//! What a person does in a turn.
//!
//! Every turn a person is first moved by the walking step
//! ([`crate::motion`]) and then does what the state it is in says, which
//! may be to go into another state. Wild men are run as the original runs
//! them ([`crate::wild`]). What followers do is still a first, plain
//! version of the original's states and queues of orders: enough for
//! someone told to walk somewhere to go there and stop. See "People" in
//! `docs/original-engine.md`.

use pop_world::{
    Aim, Errand, Motion, PersonKind, State, Thing, ThingClass, ThingId, World, WorldPos,
};

use crate::motion;
use crate::wild;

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
pub(crate) fn cell_middle(of: WorldPos) -> WorldPos {
    WorldPos::new((of.x & 0xfe00) | 0x100, (of.z & 0xfe00) | 0x100)
}

/// The state a kind of person is in when it has nothing else to be in.
pub fn default_state(kind: PersonKind) -> State {
    match kind {
        PersonKind::Wild => State::ROAMING,
        PersonKind::AngelOfDeath => State(28),
        _ => State::UNDER_ORDERS,
    }
}

/// Takes a person through one turn. Its age has been counted up for the
/// turn already.
pub fn update(world: &mut World, id: ThingId) {
    let Some(mut thing) = world.things.get(id).cloned() else {
        return;
    };
    let ThingClass::Person(kind) = thing.class else {
        return;
    };
    if kind == PersonKind::Wild {
        motion::advance(&mut thing, &world.land);
        // Whoever looks through the cells this turn finds it where it is.
        world.things.move_to(id, thing.pos);
        if let Some(state) = wild::turn(world, &mut thing) {
            enter(world, &mut thing, state);
        }
    } else {
        follow(world, &mut thing, kind);
    }
    if let Some(motion) = thing.motion.as_mut() {
        motion.shaken = false;
        motion.thrown = false;
    }
    world.things.put_back(thing);
}

/// Puts a person into a state. Whatever it was doing about its facing and
/// stopping is forgotten, it draws a new speed (but for the few states
/// that keep the old), and the state sets up what it needs. The state's
/// first stage is left to set itself up on the person's next turn in it.
pub fn enter(world: &mut World, thing: &mut Thing, state: State) {
    let (land, rules, random) = (&world.land, &world.rules, &mut world.random);
    let ThingClass::Person(kind) = thing.class else {
        return;
    };
    let (Some(mut person), Some(mut motion)) = (thing.person, thing.motion) else {
        return;
    };
    person.came_from = person.state;
    person.state = state;
    motion.facing_held = false;
    motion.slows_to_stop = false;
    motion.turns_at_once = false;
    motion.faces_backwards = false;
    if !state.keeps_speed() {
        motion.speed = rules.roll_speed(kind, random);
    }
    person.entered = true;
    person.stage = 0;
    person.countdown = 0;
    match state {
        State::WAITING => {
            motion.speed = 0;
            person.countdown = (random.next() % 50) as i16 + 50;
        }
        State::STROLLING => {
            person.countdown = (random.next() & 0x3f) as i16 + 0x20;
            face(&mut motion, (random.next() & 0x7ff) as i32);
        }
        State::TO_TREE => {
            settle(&mut motion);
            person.target = None;
            person.countdown = wild::PATIENCE;
        }
        State::TO_WATER => {
            settle(&mut motion);
            person.countdown = wild::PATIENCE;
        }
        State::ROAMING => person.target = None,
        State::AT_TREE => {
            // (The original has the tree take a blow here.)
            motion.speed = 0;
            person.countdown = (random.next() % 50) as i16 + 50;
        }
        State::AT_WATER => {
            motion.speed = 0;
            person.stage = wild::FIRST_SPLASH;
            person.countdown = (random.next() % 50) as i16 + 50;
            // Turned at once to look out over the water. (Where there is
            // no shore the original turns it to a direction that is none.)
            let (cx, cz) = ((thing.pos.x >> 9) as i32, (thing.pos.z >> 9) as i32);
            if let Some(shore) = land.shore(cx, cz) {
                if let Aim::Facing(_) = motion.aim {
                    motion.aim = Aim::Facing(shore.towards_water);
                }
                motion.heading = shore.towards_water;
                thing.angle = shore.towards_water;
            }
        }
        State::STARING => {
            motion.speed = 0;
            person.countdown = (random.next() % 100) as i16 + 100;
        }
        _ => {}
    }
    thing.person = Some(person);
    thing.motion = Some(motion);
}

/// Has a person turn to a direction, where it stands or as it walks.
pub(crate) fn face(motion: &mut Motion, angle: i32) {
    motion.aim = Aim::Facing(angle);
    motion.then = None;
    motion.re_aim = true;
}

/// Sends a person straight to a place.
pub(crate) fn go_to(thing: &mut Thing, to: WorldPos) {
    if let Some(person) = thing.person.as_mut() {
        person.goal = to;
    }
    if let Some(motion) = thing.motion.as_mut() {
        motion.aim = Aim::Point(to);
        motion.then = None;
        motion.re_aim = true;
    }
}

/// Forgets what a person knew of going round things.
fn settle(motion: &mut Motion) {
    motion.going_round = false;
    motion.re_aim = true;
    motion.detour = 0;
    motion.blocked = 0;
}

/// A follower's turn, for now: walk to where it was told and stop.
fn follow(world: &mut World, thing: &mut Thing, kind: PersonKind) {
    let (land, rules, random) = (&world.land, &world.rules, &mut world.random);
    let Some(mut motion) = thing.motion else {
        return;
    };

    // A new order is taken up before the step, so the first step of the
    // walk is made on the turn it is given.
    if let Errand::Told(to) = thing.errand {
        motion.speed = rules.roll_speed(kind, random);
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
            motion.speed = rules.roll_speed(kind, random);
            motion.aim = Aim::Point(spot);
            motion.then = None;
            motion.re_aim = true;
            motion.slows_to_stop = true;
            motion.turns_at_once = true;
            thing.errand = Errand::Settling(spot);
        }
        Errand::Settling(spot) if within(thing.pos, spot, ON_THE_SPOT) => {
            thing.pos = spot;
            thing.height = land.height_at(spot);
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
