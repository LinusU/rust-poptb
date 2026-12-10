//! Those a preacher has drawn to listen to him (state 23, `0x4d83b0`).
//!
//! One drawn walks to a place about the preacher, turns to him, cheers
//! him once, and listens until he stops preaching or converts it.

use pop_world::{Aim, PersonKind, State, Thing, ThingClass, ThingId, World, WorldPos};

use crate::motion::{bearing, cosine, sine};

/// How near the place it makes for one has to be, along both axes, to
/// take it.
const NEAR: i32 = 0x70;

/// What one cheering is shown doing (`0x5a6e3a` by its kind, through
/// `0x5a6858`): the same for every follower.
const CHEERING: u16 = 144;
/// How many frames that takes.
const CHEERING_FRAMES: u8 = 6;

/// The most people a tribe may have for its preacher to convert another
/// (`0x91d`).
const MOST_PEOPLE: i32 = 200;

/// How far from a preacher one converted makes for, in a direction
/// drawn of [`CONVERTED_WAYS`].
const CONVERTED_GO: i32 = 0x500;
const CONVERTED_WAYS: i32 = 64;

/// The stages of listening (`0x2d`).
mod stage {
    pub const TO_FIND_A_PLACE: u8 = 0;
    pub const GOING: u8 = 1;
    pub const THERE: u8 = 2;
    pub const LISTENING: u8 = 3;
    pub const CHEERING: u8 = 4;
    pub const CHEERED: u8 = 5;
}

/// What a turn of listening comes to.
pub(crate) enum Listened {
    /// It listens on.
    On,
    /// It goes into another state.
    Into(State),
    /// It is gone: converted, or a ghost that was to be.
    Gone,
}

/// The places about a preacher where his listeners stand (`0x972ae8`,
/// set up at `0x429a00` by `0x49bb20`): 8 at `0x100` from him, 16 at
/// `0x200` and 24 at `0x300`, each ring evenly round from angle 0.
fn place(index: u8) -> (i32, i32) {
    let (reach, ways, first) = match index {
        0..8 => (0x100, 8, 0),
        8..24 => (0x200, 16, 8),
        _ => (0x300, 24, 24),
    };
    round(reach, ways, (index - first) as i32)
}

/// How far along x and z it is to a point a way round a circle
/// (`0x49bb20`): the circle cut into so many ways, from angle 0.
fn round(reach: i32, ways: i32, way: i32) -> (i32, i32) {
    let angle = (way << 11) / ways;
    ((cosine(angle) * reach) >> 16, (sine(angle) * reach) >> 16)
}

const PLACES: u8 = 48;

/// Whether nobody listening stands just at a place about a preacher
/// (`0x49bc20`). With the preacher gone, it is.
fn free(world: &World, preacher: ThingId, index: u8) -> bool {
    let Some(preacher) = world.things.get(preacher) else {
        return true;
    };
    let (dx, dz) = place(index);
    let at = preacher.pos.offset(dx, dz);
    let (cx, cz) = at.cell();
    !world.things.in_cell(cx, cz).any(|id| {
        world.things.get(id).is_some_and(|other| {
            matches!(other.class, ThingClass::Person(_))
                && other
                    .person
                    .is_some_and(|person| person.state == crate::preach::LISTENING)
                && other.pos == at
        })
    })
}

/// The free place about a preacher nearest one at an offset from him,
/// as the sum of the two axes, the first of equals, where one may rest
/// (`0x49bb60`).
fn nearest(world: &World, preacher: &Thing, (dx, dz): (i32, i32)) -> Option<u8> {
    let mut best = 0x10000;
    let mut found = None;
    for index in 0..PLACES {
        let (x, z) = place(index);
        let apart = (dz - z).abs() + (dx - x).abs();
        if apart < best
            && free(world, preacher.id, index)
            && crate::followers::free_to_rest(world, preacher.pos.offset(x, z))
        {
            best = apart;
            found = Some(index);
        }
    }
    found
}

/// How far apart two places are along x and z, with no wrapping round.
fn apart(a: WorldPos, b: WorldPos) -> (i32, i32) {
    let along = |a: u16, b: u16| (a as i16 as i32 - b as i16 as i32).abs();
    (along(a.x, b.x), along(a.z, b.z))
}

/// Going into state 23 (`0x4d8300`): it has about half
/// [`Rules::listens_for`](pop_world::Rules) turns to listen, give or take
/// an eighth of that (a draw), is no longer picked, turns at once and
/// slows to a stop. (Flag `0x80` of `0x10` is set: not ported.)
pub(crate) fn begin(world: &mut World, thing: &mut Thing) {
    let half = world.rules.listens_for >> 1;
    let spread = half >> 3;
    let mut turns = half;
    if spread != 0 {
        let drawn = (world.random.next() % spread as u32) as i16;
        turns += drawn - spread / 2;
    }
    thing.selected = false;
    if let Some(person) = thing.person.as_mut() {
        person.countdown = turns;
    }
    if let Some(motion) = thing.motion.as_mut() {
        motion.turns_at_once = true;
        motion.slows_to_stop = true;
        motion.finds_way = false;
    }
}

/// A turn of one listening to a preacher (`0x4d83b0`).
///
/// It goes back to its default state when the preacher is gone, or no
/// longer kneels or preaches standing still and unshaken, or it is
/// jolted itself.
///
/// Its time to listen counts down, and once past 0 the preacher may
/// convert it each turn, one in [`Rules::converts_one_in`]
/// (pop_world::Rules) (a draw); failing, it has
/// [`Rules::listens_for`](pop_world::Rules) turns again, give or take an
/// eighth of that. See [`convert`].
///
/// * **0**, finding a place: the free place about him nearest it (its
///   number kept at `0xa8`), to walk to; with none it stops where it is
///   and listens there (stage 2).
/// * **1**, going there: on even turns, within [`NEAR`] of it, it is put
///   just there and stops; if someone listening stands there now it
///   looks again.
/// * **2**: it turns to him there and then, its route given up.
/// * **3**, listening: every sixteenth turn a draw, even, has it cheer.
/// * **4**, cheering, as long as that is shown (6 frames; a
///   firewarrior's twice as long, by the row of `0x5a6af9`), then it is
///   held at the last frame (stage 5) for as long as it listens. One
///   carrying wood puts it down there then, as piles
///   ([`crate::wood::lay_down`]).
pub(crate) fn turn(world: &mut World, thing: &mut Thing) -> Listened {
    let ThingClass::Person(kind) = thing.class else {
        return Listened::On;
    };
    let Some(person) = thing.person else {
        return Listened::On;
    };
    let home = crate::people::default_state(world, kind);
    let Some(preacher) = person.work.and_then(|id| world.things.get(id)).cloned() else {
        return Listened::Into(home);
    };
    if thing.motion.is_some_and(|motion| motion.jolted()) {
        return Listened::Into(home);
    }
    let still = preacher
        .motion
        .is_some_and(|motion| !motion.jolted() && motion.speed == 0);
    if !crate::preach::preaching(&preacher) || !still {
        return Listened::Into(home);
    }
    let countdown = person.countdown;
    if let Some(person) = thing.person.as_mut() {
        person.countdown -= 1;
    }
    if countdown < 0 {
        let drawn = world.random.next();
        if drawn % world.rules.converts_one_in == 1 {
            return if convert(world, thing, &preacher) {
                Listened::Gone
            } else {
                Listened::On
            };
        }
        let every = world.rules.listens_for;
        let spread = every >> 3;
        let mut turns = every;
        if spread != 0 {
            let drawn = (world.random.next() % spread as u32) as i16;
            turns += drawn - spread / 2;
        }
        if let Some(person) = thing.person.as_mut() {
            person.countdown = turns;
        }
    }
    match person.stage {
        stage::TO_FIND_A_PLACE => {
            let offset = preacher.pos.delta_to(thing.pos);
            match nearest(world, &preacher, offset) {
                None => {
                    set_stage(thing, stage::THERE);
                    crate::fights::stop(thing);
                }
                Some(index) => {
                    let (dx, dz) = place(index);
                    if let Some(person) = thing.person.as_mut() {
                        person.activity = index;
                    }
                    crate::people::go_to(world, thing, preacher.pos.offset(dx, dz));
                    set_stage(thing, stage::GOING);
                }
            }
        }
        stage::GOING if thing.age & 1 == 0 => {
            let (dx, dz) = apart(person.goal, thing.pos);
            if dx < NEAR && dz < NEAR {
                let index = person.activity;
                if !free(world, preacher.id, index) {
                    set_stage(thing, stage::TO_FIND_A_PLACE);
                    return Listened::On;
                }
                let (dx, dz) = place(index);
                let at = preacher.pos.offset(dx, dz);
                thing.height = world.land.height_at(at);
                thing.pos = at;
                set_stage(thing, stage::THERE);
                crate::fights::stop(thing);
            }
        }
        stage::THERE => {
            set_stage(thing, stage::LISTENING);
            let (dx, dz) = thing.pos.delta_to(preacher.pos);
            let angle = bearing(dx, dz);
            crate::routes::give_up(&mut world.routes, thing);
            if let Some(motion) = thing.motion.as_mut() {
                motion.turns_at_once = false;
                motion.aim = Aim::Facing(angle & 0x7ff);
                motion.re_aim = true;
            }
        }
        stage::LISTENING if thing.age & 0xf == 0 => {
            if world.random.next() & 1 == 0 {
                set_stage(thing, stage::CHEERING);
                let twice = kind == PersonKind::Firewarrior;
                if let Some(person) = thing.person.as_mut() {
                    person.anim = CHEERING;
                    person.frame = 0;
                    person.frame_held = true;
                    person.settling = CHEERING_FRAMES * if twice { 2 } else { 1 };
                }
            }
        }
        stage::CHEERING => {
            let mut cheered = false;
            if let Some(person) = thing.person.as_mut() {
                person.settling = person.settling.wrapping_sub(1);
                if person.settling as i8 <= 0 {
                    person.stage = stage::CHEERED;
                    person.anim = CHEERING;
                    person.frame = CHEERING_FRAMES - 1;
                    person.frame_held = true;
                    cheered = true;
                }
            }
            // Done cheering, it puts down the wood it carries.
            if cheered {
                crate::wood::lay_down(world, thing);
            }
        }
        _ => {}
    }
    Listened::On
}

/// A preacher converts one listening to him (in `0x4d83b0`); whether it
/// is to go. A ghost is only to go. Unless his tribe has
/// [`MOST_PEOPLE`] already, one of the same kind is made in his tribe
/// where it stands, facing as it did, sent towards the preacher, [`CONVERTED_GO`] from him
/// in a drawn direction (to the yard, if a building stands there), to
/// rest in the middle of that cell, walking, and is to walk back to its
/// tribe first when it next looks for something to do; a halo is made
/// over it, heard as it is made (sound 5). (The tribe it was of counts
/// it lost, the player is told, and a computer player's preacher may be
/// given a task: not ported. Flag `0x1000000` of `0x14` is set on the
/// one made: not ported.)
fn convert(world: &mut World, thing: &Thing, preacher: &Thing) -> bool {
    let ThingClass::Person(kind) = thing.class else {
        return false;
    };
    if thing.person.is_some_and(|person| person.ghost) {
        return true;
    }
    let Some(tribe) = preacher.tribe else {
        return false;
    };
    if crate::census::everyone(world, tribe) >= MOST_PEOPLE {
        return false;
    }
    let Some(made) = crate::people::make(world, kind, tribe, thing.pos, thing.angle) else {
        return false;
    };
    let way = (world.random.next() & (CONVERTED_WAYS as u32 - 1)) as i32;
    let (dx, dz) = round(CONVERTED_GO, CONVERTED_WAYS, way);
    let to = crate::huts::rest_at(world, preacher.pos.offset(dx, dz));
    if let Some(mut one) = world.things.get(made).cloned() {
        crate::people::go_to(world, &mut one, to);
        if let Some(person) = one.person.as_mut() {
            person.rest = crate::people::cell_middle(to);
            person.go_back = true;
        }
        crate::fights::walk(world, &mut one);
        world.things.put_back(one);
    }
    if crate::convert::halo(world, None, thing.pos, Some(made)) {
        crate::sounds::at(world, thing.pos, crate::convert::CONVERTED);
    }
    true
}

fn set_stage(thing: &mut Thing, to: u8) {
    if let Some(person) = thing.person.as_mut() {
        person.stage = to;
    }
}
