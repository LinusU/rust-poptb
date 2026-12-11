//! A shaman held in a prison (state 42).
//!
//! As a level is loaded each shaman is sent to make her site, and a
//! level's script may ask for its player's shaman to be so again (`0xa5`,
//! `0x419880`); one standing on a prison's cell is held in it instead. She is taken in (`0x4e2770`) and paces about inside
//! (`0x4e2870`): she stands, walks a little way about the prison's
//! middle, stands again, and walks to its edge, over and over.
//!
//! (Bit 2 of the prison's `0x9c`, which has her go to the edge and stand
//! there only, is never set by the game; stages 4 and 5, for when the
//! prison is gone, are not ported.)

use pop_world::{
    BuildingKind, Entering, PersonKind, State, Thing, ThingClass, ThingId, Tribe, World, WorldPos,
};

use crate::armageddon::look;
use crate::motion::bearing;

/// The state of one held in a prison.
pub const HELD: State = State(42);

/// How far from the prison's middle she paces about, and how far she
/// goes to its edge (`0x5a77f0`, `0x5a77ee`).
const PACE: i32 = 200;
const EDGE: i32 = 360;
/// How near the place she paces to counts as there (`0x432da0` with 6
/// and 6), and the edge (along both axes).
const PACED: i32 = 12;
const AT_EDGE: i32 = 0xc;

/// What `0xaf` does for a tribe (`0x419880`): its shaman, standing on a
/// prison's cell, is held in it, unless she is past saving; the tribe
/// then makes no site of its own and the cells about its site are
/// nobody's. (Otherwise she is sent to make her site anew: not ported.)
pub(crate) fn hold_shaman(world: &mut World, tribe: Tribe) {
    let Some(shaman) = crate::spells::shaman(world, tribe) else {
        return;
    };
    let Some(mut thing) = world.things.get(shaman).cloned() else {
        return;
    };
    let (cx, cz) = thing.pos.cell();
    let Some(prison) = world
        .land
        .built(cx as i32, cz as i32)
        .map(|built| built.building)
        .filter(|&id| is_prison(world, id))
    else {
        return;
    };
    // One past saving (as one held already is) is left as it is.
    if !thing
        .person
        .is_some_and(|person| crate::people::past_saving(person.state))
    {
        hold(world, &mut thing, prison, true);
        world.things.put_back(thing);
    }
    no_site(world, tribe);
}

/// The loader's site orders (`0x419880`) for the shamans that stand on a
/// prison's cell: she is given none, and is held in it instead. (Her
/// speed was drawn as she was loaded, as entering the state draws it.)
pub fn hold_loaded(world: &mut World) {
    let prisons: Vec<(ThingId, Vec<(i32, i32)>)> = world
        .things
        .iter()
        .filter(|thing| !thing.dormant && is_prison(world, thing.id))
        .map(|thing| (thing.id, crate::build::building_cells(world, thing.id)))
        .collect();
    let shamans: Vec<ThingId> = world
        .things
        .iter()
        .filter(|thing| !thing.dormant && thing.class == ThingClass::Person(PersonKind::Shaman))
        .map(|thing| thing.id)
        .collect();
    for shaman in shamans {
        let Some(mut thing) = world.things.get(shaman).cloned() else {
            continue;
        };
        let (cx, cz) = thing.pos.cell();
        let Some(&(prison, _)) = prisons
            .iter()
            .find(|(_, cells)| cells.contains(&(cx as i32, cz as i32)))
        else {
            continue;
        };
        let tribe = thing.tribe;
        hold(world, &mut thing, prison, false);
        world.things.put_back(thing);
        if let Some(tribe) = tribe {
            no_site(world, tribe);
        }
    }
}

/// The tribe makes no site of its own, and the cells about its site are
/// nobody's (`0x44ff80`).
pub(crate) fn no_site(world: &mut World, tribe: Tribe) {
    let state = &mut world.tribes[tribe.index()];
    state.no_site = true;
    let site = state.site;
    crate::site::mark(&mut world.land, site, None);
}

fn is_prison(world: &World, id: ThingId) -> bool {
    world
        .things
        .get(id)
        .is_some_and(|thing| thing.class == ThingClass::Building(BuildingKind::Prison))
}

/// Going into state 42 (`0x4d2740`, `0x4e2770`): past saving, no longer
/// picked, it works at the prison of its cell and may go about its
/// cells; the prison takes it in, though it may still move, and its
/// orders are let go. A new speed is drawn if `draw`.
fn hold(world: &mut World, thing: &mut Thing, prison: ThingId, draw: bool) {
    crate::people::enter_drawn(world, thing, HELD, draw);
    thing.selected = false;
    if let Some(motion) = thing.motion.as_mut() {
        motion.turns_at_once = true;
        motion.slows_to_stop = true;
        motion.entering = Entering::Its;
    }
    if let Some(person) = thing.person.as_mut() {
        person.work = Some(prison);
    }
    crate::huts::take_in(world, thing, prison);
    if let Some(person) = thing.person.as_mut() {
        person.dropping_all();
        person.orders = [None; pop_world::person::ORDERS];
        person.at = 0;
    }
    if let Some(motion) = thing.motion.as_mut() {
        motion.held = false;
    }
}

/// The middle of the prison's cell.
fn middle(prison: &Thing) -> WorldPos {
    WorldPos::new(prison.pos.x & 0xfe00 | 0x100, prison.pos.z & 0xfe00 | 0x100)
}

/// A turn held in a prison (`0x4e2870`), by stage:
///
/// * 0: standing, for 16 to 47 turns drawn; then 1.
/// * 1: walking slowly (a quarter of a drawn speed), for 64 to 191
///   turns drawn, to a place [`PACE`] from the prison's middle the way of
///   an angle drawn; there, on through the middle as far again; then 2.
/// * 2: standing as at 0; then 3.
/// * 3: walking (a drawn speed and five eighths more) to a place
///   [`EDGE`] from the middle, one of the four ways drawn; there, she
///   turns at once to face away from the middle and stands; then 0.
pub(crate) fn turn(world: &mut World, thing: &mut Thing) -> Option<State> {
    let prison = thing
        .person
        .and_then(|person| person.work)
        .and_then(|work| world.things.get(work))
        .filter(|prison| matches!(prison.class, ThingClass::Building(_)))
        .map(middle);
    let Some(middle) = prison else {
        // (Stages 4 and 5, out of a prison that is gone: not ported.)
        return None;
    };
    let person = thing.person?;
    let fresh = person.entered;
    if fresh && let Some(person) = thing.person.as_mut() {
        person.entered = false;
    }
    match person.stage {
        0 | 2 => {
            if fresh {
                if let Some(motion) = thing.motion.as_mut() {
                    motion.speed = 0;
                }
                crate::armageddon::show(thing, look::STAND);
                let wait = (world.random.next() & 0x1f) as i16 + 0x10;
                if let Some(person) = thing.person.as_mut() {
                    person.countdown = wait;
                }
            }
            if counted_down(thing) {
                next_stage(thing, if person.stage == 0 { 1 } else { 3 });
            }
        }
        1 => {
            let mut way = None;
            if fresh {
                crate::build::set_off(world, thing);
                crate::armageddon::show(thing, look::WALK);
                if let Some(motion) = thing.motion.as_mut() {
                    motion.speed /= 4;
                }
                let wait = (world.random.next() & 0x7f) as i16 + 0x40;
                if let Some(person) = thing.person.as_mut() {
                    person.countdown = wait;
                }
                way = Some(world.random.next() as i32);
            } else if within(thing, PACED) {
                let (dx, dz) = thing.pos.delta_to(middle);
                way = Some(bearing(dx, dz));
            }
            if let Some(way) = way {
                let to = crate::angel::along(middle, way & 0x7ff, PACE);
                crate::build::go_straight(world, thing, to);
            }
            if counted_down(thing) {
                next_stage(thing, 2);
            }
        }
        3 => {
            if fresh {
                crate::build::set_off(world, thing);
                crate::armageddon::show(thing, look::WALK);
                if let Some(motion) = thing.motion.as_mut() {
                    motion.speed = motion.speed * 13 / 8;
                }
                let way = ((world.random.next() & 3) << 9) as i32;
                let to = crate::angel::along(middle, way, EDGE);
                crate::build::go_straight(world, thing, to);
            }
            if within(thing, AT_EDGE) {
                next_stage(thing, 0);
                let (dx, dz) = middle.delta_to(thing.pos);
                let angle = bearing(dx, dz) & 0x7ff;
                crate::routes::give_up(&mut world.routes, thing);
                if let Some(motion) = thing.motion.as_mut() {
                    motion.aim = pop_world::Aim::Facing(angle);
                    motion.speed = 0;
                    motion.re_aim = true;
                }
                crate::armageddon::show(thing, look::STAND);
            }
        }
        _ => {}
    }
    None
}

/// Counts its countdown down; whether it is out.
fn counted_down(thing: &mut Thing) -> bool {
    let Some(person) = thing.person.as_mut() else {
        return false;
    };
    person.countdown -= 1;
    person.countdown <= 0
}

/// Goes on to a stage, newly begun.
fn next_stage(thing: &mut Thing, stage: u8) {
    if let Some(person) = thing.person.as_mut() {
        person.stage = stage;
        person.entered = true;
    }
}

/// Whether it is within a reach of where it is going, along both axes.
fn within(thing: &Thing, reach: i32) -> bool {
    thing.person.is_some_and(|person| {
        let (dx, dz) = thing.pos.delta_to(person.goal);
        dx.abs() < reach && dz.abs() < reach
    })
}
