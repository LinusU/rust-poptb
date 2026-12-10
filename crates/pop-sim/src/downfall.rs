//! Buildings brought down by the land under them (building state 3).
//!
//! A building whose ground the land has moved too far from where it was
//! kept, or too much of which is under water, comes down: on its next
//! turn those inside come out, and on the one after it is gone. One that
//! stood too far off its ground breaks up into pieces and sends out a
//! wave; one the sea took leaves a ruin that leans and slides toward the
//! sea, sinking as it goes. `docs/original-engine.md` has the details
//! under "Buildings brought down".

use pop_world::tally;
use pop_world::thing::unseen;
use pop_world::{Ruin, ThingClass, ThingId, Tribe, World};

use crate::angel::{apart, ease, side};
use crate::motion::bearing;
use crate::{blaze, build, effects, huts, pieces};

/// Why a building comes down (`0x2d`).
pub(crate) const OFF_ITS_GROUND: u8 = 1;
pub(crate) const UNDER_WATER: u8 = 2;

/// The turns it stands once it is coming down (`0x67`).
const STANDS_FOR: u8 = 2;

/// The turns a ruin lasts (`0xa7`).
const RUIN_LASTS: u8 = 0x50;
/// Once it leans further than this either way it slides.
const LEANS_TO: u16 = 0x38;
/// How fast it slides at most, and how much faster each turn.
const FASTEST_SLIDE: i16 = 0x1a;
const SLIDES_FASTER: i16 = 2;
/// How fast it sinks at most, and how much faster every eighth turn.
const FASTEST_SINK: i16 = 0x14;
const SINKS_FASTER: i16 = 2;
/// How far it turns its heading toward the sea in a turn at most.
const HEADS_ROUND: i16 = 5;
/// How fast it turns at most, how much faster while it turns the way it
/// heads, and how much slower while it does not.
const FASTEST_SPIN: i16 = 0x38;
const SPINS_UP: i16 = 2;
const SPINS_DOWN: i16 = 6;

/// A building comes down (from `0x408080`, which enters state 3 by way
/// of `0x4030c0`): it stands [`STANDS_FOR`] turns, neither finished nor
/// under way nor burning, and loses what shows a vehicle being made, and
/// its smoke.
pub(crate) fn come_down(world: &mut World, id: ThingId, why: u8) {
    let Some(record) = world
        .things
        .get_mut(id)
        .and_then(|thing| thing.building.as_mut())
    else {
        return;
    };
    record.coming_down = Some(why);
    record.unsettled = STANDS_FOR;
    record.under_way = false;
    record.burning = None;
    build::show_on_cells(world, id);
    blaze::no_longer_finished(world, id);
}

/// A turn of a building coming down (`0x406f40`). On the first those
/// inside come out. On the second, one that stood too far off its ground
/// breaks up into pieces, all its faces (`0x407860`), and sends out a
/// wave as Lightning's (model 1, `0x50b6f0`); one the sea took leaves a
/// ruin. Unless more came to it than it holds, its cells are free again
/// (`0x403860`); and it is gone.
///
/// (Not ported: what a guard tower, temple or prison coming down does to its
/// tribe.)
pub(crate) fn turn(world: &mut World, id: ThingId) {
    let Some(record) = world
        .things
        .get_mut(id)
        .and_then(|thing| thing.building.as_mut())
    else {
        return;
    };
    record.unsettled = record.unsettled.wrapping_sub(1);
    let (left, why) = (record.unsettled as i8, record.coming_down);
    if left == 1 {
        everyone_out(world, id);
    }
    if left >= 1 {
        return;
    }
    let Some(thing) = world.things.get(id).cloned() else {
        return;
    };
    match why {
        Some(OFF_ITS_GROUND) => {
            pieces::break_off(world, &thing, pieces::Breaking::All, pieces::How::Flung);
            effects::wave(world, thing.tribe, thing.pos, false, false);
        }
        Some(UNDER_WATER) => fall_in(world, &thing),
        _ => {}
    }
    remove(world, id);
}

/// A building is removed (`0x403820`, by way of `0x4ef180`): unless more
/// came to it than it holds, it is pulled down first.
///
/// Whoever damaged it last has it counted (`0x41b550`).
pub(crate) fn remove(world: &mut World, id: ThingId) {
    count_razed(world, id);
    if world
        .things
        .get(id)
        .and_then(|thing| thing.building)
        .is_some_and(|record| !record.crowded)
    {
        pull_down(world, id);
    }
    world.things.remove(id);
}

/// Counts a building gone for whoever damaged it last (`0xaf`), if
/// anyone did.
pub(crate) fn count_razed(world: &mut World, id: ThingId) {
    let by = world
        .things
        .get(id)
        .and_then(|thing| thing.building)
        .and_then(|record| record.burned_by);
    if let Some(by) = by {
        world.tallies[by.index()][tally::BUILDINGS_RAZED] += 1;
    }
}

/// Counts a building lost to its own tribe, as one burned or worn away
/// is.
pub(crate) fn count_lost(world: &mut World, id: ThingId) {
    if let Some(tribe) = world.things.get(id).and_then(|thing| thing.tribe) {
        world.tallies[tribe.index()][tally::BUILDINGS_LOST] += 1;
    }
}

/// Those inside a building come out of it, one at a time (`0x407490`).
pub(crate) fn everyone_out(world: &mut World, id: ThingId) {
    let Some(record) = world.things.get(id).and_then(|thing| thing.building) else {
        return;
    };
    for person in record.inside.into_iter().flatten() {
        let Some(mut thing) = world.things.get(person).cloned() else {
            continue;
        };
        huts::leave(world, &mut thing, id);
        world.things.put_back(thing);
    }
}

/// A building is pulled down (`0x403860`): it no longer marks the land
/// its tribe may build on, those inside come out, its cells are free
/// again (`0x403a00`, modes 0 and 4), and its shape, what shows a vehicle
/// being made, its smoke and its add-on are gone.
fn pull_down(world: &mut World, id: ThingId) {
    if let Some(building) = world.things.get(id).cloned() {
        crate::territory::pulled_down(world, &building);
    }
    everyone_out(world, id);
    for (cx, cz) in build::building_cells(world, id) {
        world.land.set_built(cx, cz, None);
        world.land.take(cx, cz, None);
        world.land.mark_standing(cx, cz, false);
        world.land.mark_moved_under(cx, cz, false);
    }
    let Some(record) = world.things.get(id).and_then(|thing| thing.building) else {
        return;
    };
    // A shape goes as a shape does (`0x4ba410`): its search for wood
    // ends, and its cells are free.
    if let Some(shape) = record.shape
        && let Some(site) = world.things.get(shape).and_then(|thing| thing.shape)
    {
        build::take_away(world, shape, &site);
    }
    for thing in [record.shape, record.hull, record.smoke, record.add_on]
        .into_iter()
        .flatten()
    {
        world.things.remove(thing);
    }
}

/// What is left of a building the sea took (type 10, model 19, set up
/// at `0x500d1b`), where it stood: its model, angle and corner, and the
/// rest of its record from `0x68` on, of which the ruin reads how far it
/// leans and, where it keeps how many of its cells voted for the way to
/// the sea, the building's add-on.
fn fall_in(world: &mut World, building: &pop_world::Thing) {
    let (ThingClass::Building(kind), Some(record)) = (building.class, building.building) else {
        return;
    };
    let model = kind.model(building.tribe.map_or(0, Tribe::index), building.look) as u16;
    let Some(thing) = world.things.make(
        ThingClass::Marker(10, unseen::RUIN),
        building.tribe,
        building.pos,
    ) else {
        return;
    };
    thing.angle = building.angle;
    thing.height = building.height;
    thing.ruin = Some(Ruin {
        model,
        corner: record.corner,
        left: RUIN_LASTS,
        stage: 0,
        tilt: [0; 2],
        heading: 0,
        facing: 0,
        speed: 0,
        sinking: 0,
        spin: 0,
        spin_way: 0,
        way: 0,
        votes: record.add_on.map_or(0, |add_on| add_on.0 as i16),
    });
}

/// A turn of a ruin (`0x503550`). It counts down, and once its time is up
/// it is gone (counting what is left of others first, `0x89ce61`: not
/// ported). Otherwise each cell of its footprint, and round those it
/// keeps clear of trees the eight about it too, that is sea votes for the
/// eighth of a turn it lies in from the ruin's front; each eighth counts
/// its votes and those of the two beside it, and the most is the way it
/// heads, unless all its own cells are sea or it had as many votes last
/// turn, when it heads as it did.
///
/// On its first turn it heads that way and leans a first step; it turns
/// the way that way lies from where it faces, or, if it faces that way or
/// away from it, by its age. Once it leans more than [`LEANS_TO`] it
/// slides, faster each turn, its corner and all. Every turn it sinks,
/// faster every eighth, turns its heading toward the sea, spins faster
/// while that is the way it turns and slower while not, the other way
/// once it stops, and leans a step further the way it heads.
pub fn ruin_turn(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let Some(mut ruin) = thing.ruin else {
        return;
    };
    let (age, angle, pos) = (thing.age, thing.angle, thing.pos);
    ruin.left = ruin.left.wrapping_sub(1);
    if ruin.left as i8 <= 0 {
        world.things.remove(id);
        return;
    }
    let way = sea_way(world, &ruin, angle);
    let mut ruin_way = ruin.way;
    if let Some((way, votes)) = way {
        if ruin.votes != votes {
            ruin_way = way;
        }
        ruin.way = ruin_way;
        ruin.votes = votes;
    }
    let toward = ruin_way << 8;
    let fold = |tilt: u16| if tilt > 0x200 { 0x800 - tilt } else { tilt };
    if fold(ruin.tilt[0]) > LEANS_TO || fold(ruin.tilt[1]) > LEANS_TO {
        ruin.stage = 2;
    }
    if ruin.stage == 0 {
        ruin.heading = toward;
        ruin.facing = toward;
        ruin.speed = 0;
        ruin.stage = 1;
        ruin.sinking = 1;
        ruin.spin = 0;
        ruin.spin_way = side(toward as i32, angle) as i16;
        if ruin.spin_way == 0 || apart(ruin.facing as i32, angle) >= 0x400 {
            ruin.spin_way = if age & 1 == 0 { -1 } else { 1 };
        }
        ruin.tilt = lean(ruin.heading, ruin.tilt);
        set(world, id, ruin);
        return;
    }
    if ruin.stage == 2 {
        ruin.speed = (ruin.speed + SLIDES_FASTER).clamp(0, FASTEST_SLIDE);
        let (heading, speed) = (ruin.heading as i32, ruin.speed as i32);
        ruin.corner = crate::angel::along(ruin.corner, heading, speed);
        world
            .things
            .move_to(id, crate::angel::along(pos, heading, speed));
    }
    ruin.facing = toward;
    if age & 7 == 0 {
        ruin.sinking = (ruin.sinking + SINKS_FASTER).clamp(0, FASTEST_SINK);
    }
    ruin.heading = ease(ruin.heading as i32, toward as i32, HEADS_ROUND) as i16;
    let with = side(ruin.heading as i32, angle) >= 1;
    if with == (ruin.spin_way >= 1) {
        ruin.spin += SPINS_UP;
    } else {
        ruin.spin -= SPINS_DOWN;
    }
    if ruin.spin <= 0 {
        ruin.spin_way = -ruin.spin_way;
        ruin.spin = ruin.spin.max(0);
    }
    ruin.spin = ruin.spin.min(FASTEST_SPIN);
    ruin.tilt = lean(ruin.heading, ruin.tilt);
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    thing.height -= ruin.sinking;
    thing.angle = (ruin.spin as i32 * ruin.spin_way as i32 + angle) & 0x7ff;
    thing.ruin = Some(ruin);
}

fn set(world: &mut World, id: ThingId, ruin: Ruin) {
    if let Some(thing) = world.things.get_mut(id) {
        thing.ruin = Some(ruin);
    }
}

/// The eighth of a turn most of the sea about a ruin lies in, and how
/// many votes it had; none if all its own cells are sea, or none of its
/// cells voted.
fn sea_way(world: &World, ruin: &Ruin, angle: i32) -> Option<(i16, i16)> {
    let quarter = (angle as i16 as i32 / 0x200) as usize & 3;
    let model = world.shapes.models.game_model(ruin.model as usize)?;
    let print = world
        .shapes
        .footprints
        .get(model.footprints[quarter] as usize)?;
    // Its front (`0x404420`), in the middle of its cell.
    let front = ruin.corner.offset(
        print.front.0 as i8 as i32 * 64 - print.origin.0 as i32 * 256,
        print.front.1 as i8 as i32 * 64 - print.origin.1 as i32 * 256,
    );
    let middle = |along: u16| (along & 0xfe00).wrapping_add(0x100);
    let front = (middle(front.x), middle(front.z));
    let origin = (
        ((ruin.corner.x >> 8) as u8 & 0xfe).wrapping_sub(print.origin.0),
        ((ruin.corner.z >> 8) as u8 & 0xfe).wrapping_sub(print.origin.1),
    );
    let mut votes = [0i32; 8];
    let (mut own, mut own_sea) = (0, 0);
    for row in 0..print.depth {
        for column in 0..print.width {
            let says = print.cells[row as usize * print.width as usize + column as usize];
            if says & 5 == 0 {
                continue;
            }
            own += 1;
            let (x, z) = (
                origin.0.wrapping_add(2 * column) & 0xfe,
                origin.1.wrapping_add(2 * row) & 0xfe,
            );
            // Round a cell kept clear of trees, the first looked at is
            // that back along x and on along z, not its own.
            let round: &[(i8, i8)] = if says & 4 != 0 {
                &[
                    (-2, 2),
                    (0, 2),
                    (2, 2),
                    (2, 0),
                    (2, -2),
                    (0, -2),
                    (-2, -2),
                    (-2, 0),
                    (0, 0),
                ]
            } else {
                &[(0, 0)]
            };
            for (index, &(dx, dz)) in round.iter().enumerate() {
                let (x, z) = (x.wrapping_add(dx as u8), z.wrapping_add(dz as u8));
                // Sea by its cell as last set up (flag 2 of its kind's
                // row at `0x5aa328`).
                if !world.land.is_set_up_sea((x >> 1) as i32, (z >> 1) as i32) {
                    continue;
                }
                if index == 0 {
                    own_sea += 1;
                }
                let dx = ((x as u16 + 1) << 8).wrapping_sub(front.0) as i16 as i32;
                let dz = ((z as u16 + 1) << 8).wrapping_sub(front.1) as i16 as i32;
                let eighth = (((bearing(dx, dz) & 0x7ff) + 0x80) & 0x700) >> 8;
                votes[eighth as usize] += 1;
            }
        }
    }
    if own <= own_sea {
        return None;
    }
    let mut best = (0, 0);
    for eighth in 0..8 {
        let count = votes[(eighth + 7) & 7] + votes[eighth] + votes[(eighth + 1) & 7];
        if best.1 < count {
            best = (eighth as i16, count);
        }
    }
    if best.1 == 0 {
        return Some((ruin.way, 0));
    }
    Some((best.0, best.1 as i16))
}

/// A ruin leans a step further the way it heads (`0x503e60`), up to
/// `0x271` either way.
fn lean(heading: i16, tilt: [u16; 2]) -> [u16; 2] {
    let (x, z): (i32, i32) = match (heading as u16) >> 8 {
        0 => (2, 0),
        1 => (1, -1),
        2 => (0, -2),
        3 => (-1, -1),
        4 => (-2, 0),
        5 => (-1, 1),
        6 => (0, 2),
        7 => (1, 1),
        _ => (0, 0),
    };
    let step = |tilt: u16, by: i32| {
        let tilt = (tilt as i32 + by * 8) as u16 & 0x7ff;
        if tilt > 0x400 {
            tilt.max(0x58e)
        } else {
            tilt.min(0x271)
        }
    };
    [step(tilt[0], x), step(tilt[1], z)]
}
