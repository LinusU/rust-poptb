//! Boat and balloon huts, and what their workers do. Those who go into
//! one stay on the map: they walk to the hull and round it, and hammer,
//! and the hut sends them out in turn to fetch wood, until there is
//! enough for the vehicle. See "Boat and balloon huts" in
//! `docs/original-engine.md`.

use pop_world::vehicle::{self, flag};
use pop_world::{
    BuildingKind, Entering, Order, Thing, ThingClass, ThingId, Tribe, Vehicle, VehicleKind, World,
    WorldPos,
};

use crate::build::{self, WoodFor, go_straight, set_off, turn_at_once};
use crate::queue::moved;

/// The stages of going in that are a boat or balloon hut's own, by the
/// original's numbers (`0x2d`).
pub(crate) mod stage {
    /// Just gone in.
    pub const IN: u8 = 10;
    /// At work in it.
    pub const AT_WORK: u8 = 11;
}

/// What one at work in a boat or balloon hut is at, by the original's
/// numbers (`0xa8`).
mod activity {
    /// Sent out for wood: going to the front.
    pub const SENT_OUT: u8 = 0x1f;
    /// Going to the hull.
    pub const TO_HULL: u8 = 0x2f;
    /// Going to somewhere about the hull.
    pub const ROUND_HULL: u8 = 0x30;
    /// Hammering at it.
    pub const HAMMERING: u8 = 0x31;
    /// Out for wood: what fetching it begins with.
    pub const FETCHING: u8 = 2;
}

/// How near the hull one going there has to come, besides the usual
/// `0x38`.
const BY_THE_HULL: i32 = 0x200;
/// How near the front one sent out has to come.
const AT_THE_FRONT: i32 = 0x70;
/// How far about the hull one goes to hammer (`0x24` of the hut's row).
const ROUND_THE_HULL: i32 = 0x80;
/// The least turns one hammers for, and the most more.
const HAMMERS_AT_LEAST: u8 = 0x10;
const HAMMERS_MORE: u32 = 0x1f;
/// The turns of hammering after which the only one in a hut is sent out
/// for wood.
const SENT_OUT_AFTER: i16 = 0x50;

/// The model of what shows a vehicle being made.
const HULL: u8 = 7;

/// How high above the ground those at work in the hut stand (`0x26` of
/// the hut's row).
fn deck(vehicle: VehicleKind) -> i16 {
    match vehicle {
        VehicleKind::Boat => 70,
        VehicleKind::Balloon => 116,
    }
}

/// Where the hull of a hut's vehicle is (`0x409f90`): out from the
/// front, the way the hut faces (a balloon's a quarter turn round), by
/// `0x200` for a boat and `0x500` for a balloon.
fn hull(world: &World, building: ThingId) -> Option<WorldPos> {
    let thing = world.things.get(building)?;
    let ThingClass::Building(kind) = thing.class else {
        return None;
    };
    let (angle, distance) = match kind.makes()? {
        VehicleKind::Boat => (thing.angle, 0x200),
        VehicleKind::Balloon => (thing.angle - 0x200, 0x500),
    };
    let (front, _) = build::building_front_and_yard(world, building)?;
    Some(moved(front, angle & 0x7ff, distance))
}

/// Whether one has come within a reach of where it is going, besides
/// the usual `0x38` on each axis (`0x432da0`).
fn within(thing: &Thing, reach: i32) -> bool {
    thing.person.is_some_and(|person| {
        let (dx, dz) = thing.pos.delta_to(person.goal);
        dx.abs() < reach + 0x38 && dz.abs() < reach + 0x38
    })
}

/// Begins an activity anew.
fn turn_to_part(thing: &mut Thing, activity: u8) {
    if let Some(person) = thing.person.as_mut() {
        person.activity = activity;
        person.fresh = true;
    }
}

/// Whether the activity is new, and if so, that it no longer is.
fn begun(thing: &mut Thing) -> bool {
    let Some(person) = thing.person.as_mut() else {
        return false;
    };
    let fresh = person.fresh;
    person.fresh = false;
    fresh
}

/// A turn of one at work in a boat or balloon hut (`0x4da5b0`). Whether
/// it is done there: only once the hut is gone.
pub(crate) fn work(world: &mut World, thing: &mut Thing, building: ThingId) -> bool {
    let Some(vehicle) = world
        .things
        .get(building)
        .and_then(|target| match target.class {
            ThingClass::Building(kind) if target.building.is_some() => kind.makes(),
            _ => None,
        })
    else {
        return true;
    };
    let Some(person) = thing.person else {
        return true;
    };
    match person.moving_up {
        0 => {
            if person.anew {
                if let Some(person) = thing.person.as_mut() {
                    person.anew = false;
                    person.countdown = 0;
                }
                turn_to_part(thing, activity::TO_HULL);
                if let Some(motion) = thing.motion.as_mut() {
                    motion.entering = Entering::Finished;
                }
            }
            if let Some(person) = thing.person.as_mut() {
                person.perch = deck(vehicle);
            }
            at_the_hull(world, thing, building);
        }
        1 => {
            if person.anew {
                if let Some(person) = thing.person.as_mut() {
                    person.anew = false;
                    person.perch = 0;
                }
                turn_to_part(thing, activity::FETCHING);
                if let Some(motion) = thing.motion.as_mut() {
                    motion.entering = Entering::No;
                }
            }
            if let Some(wood_for) = WoodFor::building(world, building)
                && build::fetch_wood(world, thing, &wood_for)
                && let Some(person) = thing.person.as_mut()
            {
                person.moving_up = 0;
                person.anew = true;
            }
        }
        _ => {}
    }
    false
}

/// A turn of one at work on the hull, or sent out from it.
fn at_the_hull(world: &mut World, thing: &mut Thing, building: ThingId) {
    let Some(person) = thing.person else {
        return;
    };
    let even = thing.age & 1 == 0;
    match person.activity {
        activity::SENT_OUT => {
            if begun(thing) {
                set_off(world, thing);
                if let Some((front, _)) = build::building_front_and_yard(world, building) {
                    go_straight(world, thing, front);
                }
            }
            if even
                && within(thing, AT_THE_FRONT - 0x38)
                && let Some(person) = thing.person.as_mut()
            {
                person.moving_up = 1;
                person.anew = true;
            }
        }
        activity::TO_HULL => {
            if begun(thing) {
                set_off(world, thing);
                if let Some(at) = hull(world, building) {
                    go_straight(world, thing, at);
                }
            }
            if even && within(thing, BY_THE_HULL) {
                turn_to_part(thing, activity::ROUND_HULL);
            }
        }
        activity::ROUND_HULL => {
            if begun(thing)
                && let Some(at) = hull(world, building)
            {
                let angle = (world.random.next() & 0x7ff) as i32;
                go_straight(world, thing, moved(at, angle, ROUND_THE_HULL));
                turn_at_once(thing, angle);
            }
            if even && within(thing, 0x38) {
                turn_to_part(thing, activity::HAMMERING);
            }
        }
        activity::HAMMERING => {
            if begun(thing) {
                if let Some(motion) = thing.motion.as_mut() {
                    motion.speed = 0;
                }
                let turns = (world.random.next() & HAMMERS_MORE) as u8 + HAMMERS_AT_LEAST;
                if let Some(person) = thing.person.as_mut() {
                    person.settling = turns;
                }
            }
            let Some(person) = thing.person.as_mut() else {
                return;
            };
            person.countdown += 1;
            person.settling = person.settling.wrapping_sub(1);
            if person.settling == 0 {
                turn_to_part(thing, activity::TO_HULL);
            }
        }
        _ => {}
    }
}

/// A boat or balloon hut's turn (`0x406600`): with fewer than half of
/// those inside out for wood, the first of the others is sent out; the
/// only one inside is sent out once it has hammered for a while.
pub(crate) fn turn(world: &mut World, id: ThingId, kind: BuildingKind) {
    let Some(vehicle) = kind.makes() else {
        return;
    };
    // What showed the vehicle being made may be gone.
    let hull = world.things.get(id).and_then(|thing| thing.building?.hull);
    if hull.is_some_and(|hull| world.things.get(hull).is_none())
        && let Some(record) = world
            .things
            .get_mut(id)
            .and_then(|thing| thing.building.as_mut())
    {
        record.hull = None;
    }
    let Some(record) = world.things.get(id).and_then(|thing| thing.building) else {
        return;
    };
    let inside: Vec<ThingId> = record
        .inside
        .iter()
        .flatten()
        .copied()
        .filter(|&person| world.things.get(person).is_some())
        .collect();
    let out = |world: &World, person: ThingId| {
        world
            .things
            .get(person)
            .and_then(|thing| thing.person)
            .is_some_and(|person| person.moving_up != 0)
    };
    let first_idle = inside.iter().copied().find(|&person| !out(world, person));
    let send = match inside.len() {
        0 => None,
        1 => first_idle.filter(|&person| {
            world
                .things
                .get(person)
                .and_then(|thing| thing.person)
                .is_some_and(|person| person.countdown >= SENT_OUT_AFTER)
        }),
        count => {
            let away = inside.iter().filter(|&&person| out(world, person)).count();
            first_idle.filter(|_| away < count.div_ceil(2))
        }
    };
    if let Some(person) = send
        && let Some(thing) = world.things.get_mut(person)
    {
        turn_to_part(thing, activity::SENT_OUT);
    }
    // With some wood in and some at work on it, the vehicle being made
    // shows (with only one inside it does not).
    if inside.len() >= 2 && first_idle.is_some() && record.sprog != 0 && record.hull.is_none() {
        show_hull(world, id, vehicle);
    }
    // With wood enough, the first of those not out for wood takes the
    // vehicle out.
    if let Some(driver) = first_idle
        && record.sprog >= world.rules.vehicle_wood[vehicle as usize]
        && let Some(at) = way_out(world, id)
    {
        if let Some(record) = world
            .things
            .get_mut(id)
            .and_then(|thing| thing.building.as_mut())
        {
            record.sprog = 0;
        }
        launch(world, id, vehicle, driver, at);
        // A computer player's hut then lets everyone in it go, and they
        // let go of their orders (`0x407490`, `0x436ca0`).
        let tribe = world.things.get(id).and_then(|thing| thing.tribe);
        if tribe.is_some_and(|tribe| world.tribes[tribe.index()].player == COMPUTER) {
            let inside = world
                .things
                .get(id)
                .and_then(|thing| thing.building)
                .map(|record| record.inside)
                .unwrap_or_default();
            crate::huts::put_everyone_out(world, id);
            for person in inside.into_iter().flatten() {
                let Some(mut thing) = world.things.get(person).cloned() else {
                    continue;
                };
                crate::guard::let_go(world, &thing);
                if let Some(person) = thing.person.as_mut() {
                    forget_orders(person);
                }
                world.things.put_back(thing);
            }
        }
    }
}

/// Who plays a tribe when it is a computer player (`0xc1f`).
const COMPUTER: u8 = 1;

/// One lets go of all its orders (`0x436ca0`): its queue and what it is
/// told to do over it are empty, from the first place.
pub(crate) fn forget_orders(person: &mut pop_world::Person) {
    person.orders = [None; pop_world::person::ORDERS];
    person.at = 0;
    person.over = None;
    person.over_cancelled = false;
    person.cancelled = 0;
}

/// Where a vehicle comes out of its hut: the middle of the first cell of
/// the hut's footprint that is marked for it (bit `0x10`), laid out from
/// the corner the hut was placed by.
fn way_out(world: &World, hut: ThingId) -> Option<WorldPos> {
    let thing = world.things.get(hut)?;
    let ThingClass::Building(kind) = thing.class else {
        return None;
    };
    let tribe = thing.tribe.map_or(0, Tribe::index);
    let print = world
        .shapes
        .footprint(kind, tribe, thing.look, thing.angle)?;
    let corner = thing.building?.corner;
    let x = ((corner.x >> 8) as u8 & 0xfe).wrapping_sub(print.origin.0);
    let z = ((corner.z >> 8) as u8 & 0xfe).wrapping_sub(print.origin.1);
    (0..print.depth)
        .flat_map(|row| (0..print.width).map(move |column| (row, column)))
        .find(|&(row, column)| {
            print.cells[row as usize * print.width as usize + column as usize] & 0x10 != 0
        })
        .map(|(row, column)| {
            let x = x.wrapping_add(2 * column) & 0xfe;
            let z = z.wrapping_add(2 * row) & 0xfe;
            WorldPos::new((x as u16 + 1) << 8, (z as u16 + 1) << 8)
        })
}

/// How far from the middle of a cell a boat lies, out over the water.
const OFF_THE_SHORE: i32 = 0xa2;
/// How far off a boat's first destination is looked for when there is
/// none nearer.
const SENT_OFF: i32 = 0xc00;
/// How many rings of cells are looked through for a place for a
/// vehicle.
const PLACE_RINGS: usize = 16;
/// How many places for a boat are tried for a way there before it is
/// given up.
const TRIES: usize = 4;
/// How many rings of cells round a hut that sends out a vehicle are no
/// longer shallows (`0x40b6d0`).
const CLEARED_RINGS: usize = 4;

/// A hut sends out the vehicle it has made (`0x406600`): the shallows
/// about the hut are cleared, and it comes out where the hut's footprint
/// says, on the ground; what showed it being made goes; the one who takes it out
/// leaves the hut, gets in at the first seat and is sent off. Its
/// destination is the nearest place for the vehicle it finds a way to
/// (`0x464ae0`), else a place a little way out the way the hut faces,
/// or the nearest open sea or shallows to it (`0x464ce0`).
fn launch(world: &mut World, hut: ThingId, kind: VehicleKind, driver: ThingId, at: WorldPos) {
    let Some((tribe, facing, standing)) = world
        .things
        .get(hut)
        .map(|thing| (thing.tribe, thing.angle, thing.pos))
    else {
        return;
    };
    for (dx, dz) in crate::rings::cells_from(0, 0, CLEARED_RINGS) {
        let (cx, cz) = standing.cell();
        world.land.clear_shallows(cx as i32 + dx, cz as i32 + dz);
    }
    let Some(id) = set_up(world, kind, tribe, at, true) else {
        return;
    };
    if let Some(hull) = world
        .things
        .get_mut(hut)
        .and_then(|thing| thing.building.as_mut())
        .and_then(|record| record.hull.take())
    {
        world.things.remove(hull);
    }
    world.things.move_to(id, at);
    let ground = world.land.height_at(at);
    if let Some(thing) = world.things.get_mut(id) {
        thing.height = ground;
        thing.angle = (shore_way(world_shore(&world.land, at), thing.angle) + 0x400) & 0x7ff;
        if let Some(record) = thing.vehicle.as_mut() {
            record.heading = thing.angle;
            record.flags |= flag::FROM_HUT | flag::NEW;
        }
    }
    let Some(mut person) = world.things.get(driver).cloned() else {
        return;
    };
    crate::huts::leave(world, &mut person, hut);
    board(world, &mut person, id);
    if let Some(record) = person.person.as_mut() {
        record.fidgeting = 0;
        // Its work at the hut is over (the bit stays in the original,
        // but means nothing out of the hut).
        record.anew = false;
    }
    world.things.put_back(person);
    seat(world, id);
    let Some(mut person) = world.things.get(driver).cloned() else {
        return;
    };
    let to = match place_for(world, id, kind, at, Some(&mut person)) {
        Ok(to) => to,
        Err(_) => {
            let out = crate::queue::moved(at, facing & 0x7ff, SENT_OFF);
            sea_or_shallows(world, id, out)
        }
    };
    let to = walk_to(world, to);
    crate::guard::let_go(world, &person);
    if let Some(record) = person.person.as_mut() {
        record.give(Order::Walk(to));
        record.new_order = true;
    }
    world.things.put_back(person);
}

/// Where an order to walk somewhere has one go (`0x438730`, kind 3):
/// into a cell along the shore, 0x200 out over the water from its
/// middle; into a building's cell, to its yard.
fn walk_to(world: &World, at: WorldPos) -> WorldPos {
    let (cx, cz) = at.cell();
    let (cx, cz) = (cx as i32, cz as i32);
    let mut to = at;
    if matches!(world.land.land_corners(cx, cz), 1..=3) {
        to = out_to_sea(&world.land, crate::people::cell_middle(at), 0x200);
    }
    if world.land.standing(cx, cz)
        && let Some(yard) = world
            .land
            .built(cx, cz)
            .and_then(|built| crate::build::building_yard(world, built.building))
    {
        to = yard;
    }
    to
}

/// The way from the water to the land in a cell as it was last set up,
/// or `otherwise` where there is no shore (`0x465580`).
pub(crate) fn shore_way(shore: Option<pop_world::Shore>, otherwise: i32) -> i32 {
    shore.map_or(otherwise & 0x7ff, |shore| {
        (shore.towards_water + 0x400) & 0x7ff
    })
}

/// The shore of the cell a place is in, as it was last set up.
pub(crate) fn world_shore(land: &pop_world::Land, at: WorldPos) -> Option<pop_world::Shore> {
    let (cx, cz) = at.cell();
    land.set_up_shore(cx as i32, cz as i32)
}

/// Moves a place out over the water of its cell as it was last set up
/// (`0x4ec630`); where there is no shore, the last eighth of a turn.
fn out_to_sea(land: &pop_world::Land, at: WorldPos, far: i32) -> WorldPos {
    let way = world_shore(land, at).map_or(0x700, |shore| shore.towards_water);
    crate::angel::along(at, way, far)
}

/// Makes a vehicle for a tribe and sets it up (`0x4631b0`, `0x463ba0`):
/// it stands on the ground of the nearest place for it, facing out over
/// the water there, whole, waiting. One a hut makes is marked so.
pub(crate) fn set_up(
    world: &mut World,
    kind: VehicleKind,
    tribe: Option<Tribe>,
    at: WorldPos,
    by_hut: bool,
) -> Option<ThingId> {
    let id = world.things.make(ThingClass::Vehicle(kind), tribe, at)?.id;
    let at = place_for(world, id, kind, at, None).unwrap_or_else(|at| at);
    world.things.move_to(id, at);
    let ground = world.land.height_at(at);
    let angle = shore_way(world_shore(&world.land, at), 0);
    let life = world.rules.vehicle_life[kind as usize];
    let thing = world.things.get_mut(id)?;
    thing.height = ground;
    thing.angle = angle;
    thing.vehicle = Some(Vehicle {
        state: 1,
        flags: if by_hut { flag::MADE_BY_HUT } else { 0 } | flag::SET_UP | flag::LOOK_ROUND,
        life,
        last_in: tribe,
        ..Vehicle::default()
    });
    Some(id)
}

/// Whether a vehicle may be in a cell (`0x464f90`): one nobody else's
/// building stands on, with no other vehicle in it, and for a boat
/// shallows along a shore. (Cells with flag 4 are not for one either;
/// not kept.)
pub(crate) fn fits(world: &World, id: ThingId, kind: VehicleKind, cx: i32, cz: i32) -> bool {
    if world.land.standing(cx, cz) {
        return false;
    }
    let other = world
        .things
        .in_cell(cx.rem_euclid(128) as usize, cz.rem_euclid(128) as usize)
        .any(|other| {
            other != id
                && world
                    .things
                    .get(other)
                    .is_some_and(|thing| matches!(thing.class, ThingClass::Vehicle(_)))
        });
    match kind {
        VehicleKind::Boat => {
            !other
                && world.land.is_shallows(cx, cz)
                && matches!(world.land.land_corners(cx, cz), 1 | 2)
        }
        // (Nor where scenery fills the cell, flag 2; not kept.)
        VehicleKind::Balloon => !other,
    }
}

/// The nearest place for a vehicle (`0x464ae0`): where it is, if it may
/// be there, else the middle of the nearest cell it may be in, rings 0 to
/// 16 about it. With someone to take it there, a boat's place is one he
/// finds a way to, from where the vehicle is, the way he would go to
/// what lies off it; after four without, none. A boat lies off the
/// middle of its place, out over the water. `Err` with the place itself
/// with none found.
pub(crate) fn place_for(
    world: &mut World,
    id: ThingId,
    kind: VehicleKind,
    at: WorldPos,
    mut driver: Option<&mut Thing>,
) -> Result<WorldPos, WorldPos> {
    let (cx, cz) = at.cell();
    let (cx, cz) = (cx as i32, cz as i32);
    let boat = kind == VehicleKind::Boat;
    let mut found = None;
    if fits(world, id, kind, cx, cz) {
        found = Some(at);
    } else {
        let from = world.things.get(id).map_or(at, |thing| thing.pos);
        let mut tries = 0;
        for (dx, dz) in crate::rings::cells_from(0, 0, PLACE_RINGS) {
            let (x, z) = ((cx + dx).rem_euclid(128), (cz + dz).rem_euclid(128));
            if !fits(world, id, kind, x, z) {
                continue;
            }
            let middle = WorldPos::new(((x * 2 + 1) << 8) as u16, ((z * 2 + 1) << 8) as u16);
            let Some(driver) = driver.as_deref_mut().filter(|_| boat) else {
                found = Some(middle);
                break;
            };
            let off = out_to_sea(&world.land, middle, OFF_THE_SHORE);
            let off = out_to_sea(&world.land, off, 0x200);
            if crate::routes::try_way_from(world, driver, from, off) {
                found = Some(middle);
                break;
            }
            tries += 1;
            if tries >= TRIES {
                break;
            }
        }
    }
    match found {
        Some(place) if boat => Ok(out_to_sea(&world.land, place, OFF_THE_SHORE)),
        Some(place) => Ok(place),
        None => Err(at),
    }
}

/// The nearest open sea or shallows a vehicle may be in, to send one to
/// (`0x464ce0`): the place itself, else the middle of the nearest cell,
/// rings 0 to 16 about it; else the place itself.
fn sea_or_shallows(world: &World, id: ThingId, at: WorldPos) -> WorldPos {
    let fits = |cx: i32, cz: i32| {
        if world.land.standing(cx, cz) {
            return false;
        }
        let other = world
            .things
            .in_cell(cx.rem_euclid(128) as usize, cz.rem_euclid(128) as usize)
            .any(|other| {
                other != id
                    && world
                        .things
                        .get(other)
                        .is_some_and(|thing| matches!(thing.class, ThingClass::Vehicle(_)))
            });
        !other
            && match world.land.land_corners(cx, cz) {
                0 => true,
                1 | 2 => world.land.is_shallows(cx, cz),
                _ => false,
            }
    };
    let (cx, cz) = at.cell();
    let (cx, cz) = (cx as i32, cz as i32);
    if fits(cx, cz) {
        return at;
    }
    crate::rings::cells_from(0, 0, PLACE_RINGS)
        .map(|(dx, dz)| ((cx + dx).rem_euclid(128), (cz + dz).rem_euclid(128)))
        .find(|&(x, z)| fits(x, z))
        .map_or(at, |(x, z)| {
            WorldPos::new(((x * 2 + 1) << 8) as u16, ((z * 2 + 1) << 8) as u16)
        })
}

/// A person gets into a vehicle, at its first free seat (`0x4657d0`):
/// it is off the ground and held there, and the vehicle is its tribe's.
/// (What it is shown doing changes too.)
fn board(world: &mut World, person: &mut Thing, id: ThingId) {
    let Some(vehicle) = world.things.get_mut(id) else {
        return;
    };
    let ThingClass::Vehicle(kind) = vehicle.class else {
        return;
    };
    let Some(record) = vehicle.vehicle.as_mut() else {
        return;
    };
    let Some(seat) = record.aboard[..vehicle::seats(kind)]
        .iter()
        .position(Option::is_none)
    else {
        return;
    };
    record.flags &= !flag::EMPTY;
    record.aboard[seat] = Some(person.id);
    record.flags |= flag::GOT_IN;
    record.until_off = 7;
    record.got_in = record.got_in.wrapping_add(1);
    record.last_in = person.tribe;
    vehicle.tribe = person.tribe;
    if let Some(motion) = person.motion.as_mut() {
        motion.airborne = true;
        motion.held = true;
    }
    if let Some(record) = person.person.as_mut() {
        record.vehicle = Some(id);
    }
}

/// Whether a vehicle may come to rest in a cell (`0x4651b0`): one no
/// building stands on, with no other vehicle in it, and, unless someone
/// is aboard, not of open sea. (Nor where scenery fills the cell, flag 2;
/// not kept.)
pub(crate) fn lands_fit(world: &World, id: ThingId, cx: i32, cz: i32) -> bool {
    if world.land.standing(cx, cz) {
        return false;
    }
    let other = world
        .things
        .in_cell(cx.rem_euclid(128) as usize, cz.rem_euclid(128) as usize)
        .any(|other| {
            other != id
                && world
                    .things
                    .get(other)
                    .is_some_and(|thing| matches!(thing.class, ThingClass::Vehicle(_)))
        });
    let manned = world
        .things
        .get(id)
        .and_then(|thing| thing.vehicle)
        .is_some_and(|record| record.got_in != 0);
    !other && (manned || world.land.land_corners(cx, cz) != 0)
}

/// Those in a vehicle are put in their seats (`0x465ea0`), facing the
/// way it does, and one turning to a way turns to that.
pub(crate) fn seat(world: &mut World, id: ThingId) {
    let Some(vehicle) = world.things.get(id) else {
        return;
    };
    let (ThingClass::Vehicle(kind), Some(record)) = (vehicle.class, vehicle.vehicle) else {
        return;
    };
    let (at, height, angle) = (vehicle.pos, vehicle.height, vehicle.angle);
    for (index, person) in record.aboard[..vehicle::seats(kind)].iter().enumerate() {
        let Some(person) = *person else {
            continue;
        };
        let (side, along, up) = vehicle::seat(kind, index);
        let place = crate::angel::along(at, angle, along);
        let place = crate::angel::along(place, angle + 0x200, side);
        world.things.move_to(person, place);
        let Some(thing) = world.things.get_mut(person) else {
            continue;
        };
        thing.height = height + up;
        thing.angle = angle;
        if let Some(motion) = thing.motion.as_mut() {
            // One turning to a way turns to the vehicle's.
            if let pop_world::Aim::Facing(_) = motion.aim {
                motion.aim = pop_world::Aim::Facing(angle);
            }
            motion.heading = angle;
            motion.held = true;
        }
    }
}

/// Puts up what shows the vehicle being made (type 6, model 7), at the
/// hull, standing as high as those at work on it.
fn show_hull(world: &mut World, id: ThingId, vehicle: VehicleKind) {
    let Some(at) = hull(world, id) else {
        return;
    };
    let Some(shown) = world.things.make(ThingClass::Marker(6, HULL), None, at) else {
        return;
    };
    shown.height = deck(vehicle);
    let shown = shown.id;
    if let Some(record) = world
        .things
        .get_mut(id)
        .and_then(|thing| thing.building.as_mut())
    {
        record.hull = Some(shown);
    }
}
