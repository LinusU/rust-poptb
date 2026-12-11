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
    person.dropping_all();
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
///
/// A balloon comes out where its hull was being made, as high above the
/// ground as it was built (the `i16` at `0x5a724e` of the hut's row),
/// and is sent to the nearest place for it to a point `0xc00` off, the
/// way drawn.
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
    let balloon = kind == VehicleKind::Balloon;
    let at = match hull(world, hut) {
        Some(hull) if balloon => hull,
        _ => at,
    };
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
        thing.height = if balloon {
            ground + deck(kind)
        } else {
            ground
        };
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
        // Its work at the hut is over. (The driver of a balloon keeps
        // the bit.)
        record.anew &= balloon;
    }
    world.things.put_back(person);
    seat(world, id);
    let Some(mut person) = world.things.get(driver).cloned() else {
        return;
    };
    let to = if balloon {
        let way = (world.random.next() & 0x7ff) as i32;
        let out = crate::queue::moved(at, way, SENT_OFF);
        place_for(world, id, kind, out, None).unwrap_or_else(|out| out)
    } else {
        match place_for(world, id, kind, at, Some(&mut person)) {
            Ok(to) => to,
            Err(_) => {
                let out = crate::queue::moved(at, facing & 0x7ff, SENT_OFF);
                sea_or_shallows(world, id, out)
            }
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
pub(crate) fn walk_to(world: &World, at: WorldPos) -> WorldPos {
    let (cx, cz) = at.cell();
    let (cx, cz) = (cx as i32, cz as i32);
    let mut to = off_shore(world, at);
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

/// Where an order has one go in a cell along the shore (`0x438730`,
/// unless its kind has flag `0x10000`): 0x200 out over the water from
/// the cell's middle. Elsewhere, the place itself.
pub(crate) fn off_shore(world: &World, at: WorldPos) -> WorldPos {
    let (cx, cz) = at.cell();
    if matches!(world.land.land_corners(cx as i32, cz as i32), 1..=3) {
        out_to_sea(&world.land, crate::people::cell_middle(at), 0x200)
    } else {
        at
    }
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

/// How far above the ground a balloon waits: entering its first state
/// (2, `0x463370`) puts it there (the `i16` at `0x5a7947` of its row).
const BALLOON_WAITS: i16 = 200;

/// The vehicles a level puts down are set up as one made is
/// (`0x4631b0`, from the loader): each goes to the nearest place for it
/// ([`place_for`]), on the ground there (a balloon [`BALLOON_WAITS`]
/// above it), facing out over the water.
pub fn set_up_loaded(world: &mut World) {
    let loaded: Vec<(ThingId, VehicleKind, WorldPos)> = world
        .things
        .iter()
        .filter_map(|thing| match thing.class {
            ThingClass::Vehicle(kind) => Some((thing.id, kind, thing.pos)),
            _ => None,
        })
        .collect();
    for (id, kind, at) in loaded {
        let at = place_for(world, id, kind, at, None).unwrap_or_else(|at| at);
        world.things.move_to(id, at);
        let ground = world.land.height_at(at);
        let angle = shore_way(world_shore(&world.land, at), 0);
        let life = world.rules.vehicle_life[kind as usize];
        if let Some(thing) = world.things.get_mut(id) {
            thing.height = match kind {
                VehicleKind::Balloon => ground + BALLOON_WAITS,
                VehicleKind::Boat => ground,
            };
            thing.angle = angle;
            thing.vehicle = Some(fresh(kind, thing.tribe, life, false));
        }
    }
}

/// The record of a vehicle newly set up (`0x463370`): a boat in state 1,
/// looking round at once, a balloon in state 2.
fn fresh(kind: VehicleKind, tribe: Option<Tribe>, life: i16, by_hut: bool) -> Vehicle {
    let balloon = kind == VehicleKind::Balloon;
    Vehicle {
        state: if balloon { 2 } else { 1 },
        flags: if by_hut { flag::MADE_BY_HUT } else { 0 }
            | flag::SET_UP
            | if balloon { 0 } else { flag::LOOK_ROUND },
        life,
        last_in: tribe,
        ..Vehicle::default()
    }
}

/// Makes a vehicle for a tribe and sets it up (`0x4631b0`, `0x463ba0`):
/// it stands on the ground of the nearest place for it, facing out over
/// the water there, whole, waiting in its own state (`0x5a7942`): a boat
/// in state 1, looking round at once, a balloon in state 2, over the
/// ground at the height it keeps (`0x463370`). One a hut makes is
/// marked so.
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
    let balloon = kind == VehicleKind::Balloon;
    let thing = world.things.get_mut(id)?;
    thing.height = if balloon {
        ground + BALLOON_WAITS
    } else {
        ground
    };
    thing.angle = angle;
    thing.vehicle = Some(fresh(kind, tribe, life, by_hut));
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

/// Whether a balloon may stop in a cell (`0x4651b0`, `0x4641d0`): no
/// building on it, no tree in it, no other vehicle and, unless someone
/// is aboard, some land. (Cells with flag 4 are not for one either; not
/// kept.)
pub(crate) fn balloon_fits(world: &World, id: ThingId, cx: i32, cz: i32) -> bool {
    let aboard = world
        .things
        .get(id)
        .and_then(|thing| thing.vehicle)
        .is_some_and(|record| record.got_in != 0);
    let (x, z) = (cx.rem_euclid(128), cz.rem_euclid(128));
    let mut things = world
        .things
        .in_cell(x as usize, z as usize)
        .filter_map(|other| world.things.get(other));
    !world.land.standing(x, z)
        && (aboard || !world.land.is_set_up_sea(x, z))
        && !things.any(|thing| {
            (thing.id != id && matches!(thing.class, ThingClass::Vehicle(_)))
                || matches!(
                    thing.class,
                    ThingClass::Scenery(pop_world::SceneryKind::Tree(_))
                )
        })
}

/// The nearest place for a balloon to drift to (`0x4651b0`): the middle
/// of the nearest cell, rings 0 to 16 about it, with no building on it,
/// no tree in it, no other vehicle and, unless someone is aboard, some
/// land. (Cells with flag 4 are not for one either; not kept.) `None`
/// if the cell it is in is such a cell already, or none is found.
pub(crate) fn balloon_place(world: &World, id: ThingId, at: WorldPos) -> Option<WorldPos> {
    let fits = |cx: i32, cz: i32| balloon_fits(world, id, cx, cz);
    let (cx, cz) = at.cell();
    let (cx, cz) = (cx as i32, cz as i32);
    if fits(cx, cz) {
        return None;
    }
    crate::rings::cells_from(0, 0, PLACE_RINGS)
        .map(|(dx, dz)| (cx + dx, cz + dz))
        .find(|&(x, z)| fits(x, z))
        .map(|(x, z)| {
            WorldPos::new(
                ((x.rem_euclid(128) * 2 + 1) << 8) as u16,
                ((z.rem_euclid(128) * 2 + 1) << 8) as u16,
            )
        })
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

/// How a person is shown getting into a vehicle (`0x4d4040` with the
/// rows of `0x5a6dce`, or with wood `0x5a6d98`, then `0x5a6858`), and
/// for how many turns, a firewarrior twice as many
/// ([`crate::fights::shown_for`]): a shaman alike either way. (Only one
/// with nothing carried has been seen; the turns are taken to be the
/// same for all.)
const GETS_IN: u16 = 96;
const GETS_IN_CARRYING: u16 = 80;
const SHAMAN_GETS_IN: u16 = 424;
const GETTING_IN: i16 = 4;
const SHAMAN_GETTING_IN: i16 = 5;

/// How long one is shown getting in or out, the turns of its animation:
/// carrying wood, it has but one.
fn getting_in_for(class: ThingClass, wood: i16) -> u8 {
    let frames = match class {
        ThingClass::Person(pop_world::PersonKind::Shaman) => SHAMAN_GETTING_IN,
        _ if wood != 0 => 1,
        _ => GETTING_IN,
    };
    crate::fights::shown_for(class, frames) as u8
}

/// How near one is to come to a balloon to get in: `0x38` more than the
/// `i16` at `0x5a7949` of its row, as far out as the place to get in by.
const BALLOON_REACH: i32 = BY_BALLOON + 0x38;
/// How near to the place by a boat one is to come to get in.
const BOAT_REACH: i32 = 0x137;
/// How far apart, squared in half cells, a vehicle may have gone from
/// where it was when one was told to go into it.
const GONE_FAR: i32 = 100;
/// How far a place to get in by is out from a vehicle not by the shore,
/// and how far the next tried are: a boat's and a balloon's.
const BY_BOAT: (i32, i32) = (0x200, 0x300);
const BY_BALLOON: i32 = 0x400;

/// How far apart two half cells are, squared, each way the short way
/// round (`0x450590`).
pub(crate) fn half_cells_apart(a: u16, b: u16) -> i32 {
    let along = |a: u8, b: u8| {
        let d = (b as i32 - a as i32).abs();
        if d >= 0x81 { 0x100 - d } else { d }
    };
    let (x, z) = (
        along(a as u8, b as u8),
        along((a >> 8) as u8, (b >> 8) as u8),
    );
    x * x + z * z
}

/// Whether a person may get into a vehicle (`0x4666f0`): it is not full,
/// at rest, and empty or driven by one of the person's tribe. (Nor with
/// flag `0x10000`.)
pub(crate) fn may_board(world: &World, id: ThingId, person: &Thing) -> bool {
    let Some(vehicle) = world.things.get(id) else {
        return false;
    };
    let (Some(record), ThingClass::Vehicle(kind)) = (vehicle.vehicle, vehicle.class) else {
        return false;
    };
    if record.flags & 0x1_0000 != 0
        || record.got_in as usize >= vehicle::seats(kind)
        || !crate::drive::at_rest(world, id)
    {
        return false;
    }
    record.got_in == 0
        || record.aboard[0]
            .and_then(|driver| world.things.get(driver))
            .is_some_and(|driver| driver.tribe == person.tribe)
}

/// The place by a vehicle to get in or out at (`0x466190`), and whether
/// it is one free to rest in. By the shore, a corner of its cell on the
/// land side, as the cell was last set up; otherwise out from it the way
/// it faces. Failing that, out from it each eighth of a turn on in
/// turn, further; failing all, where it is.
pub(crate) fn place_by(world: &World, id: ThingId) -> (WorldPos, bool) {
    let Some(vehicle) = world.things.get(id) else {
        return (WorldPos::default(), false);
    };
    let balloon = vehicle.class == ThingClass::Vehicle(VehicleKind::Balloon);
    let pos = vehicle.pos;
    let mut angle = vehicle.angle;
    let first = match world_shore(&world.land, pos) {
        Some(shore) => {
            let (x, z) = (pos.x & 0xfe00, pos.z & 0xfe00);
            let (dx, dz): (i32, i32) = match shore.towards_water >> 8 & 7 {
                1 => (-0x80, -0x80),
                2 => (-0x80, 0x100),
                3 => (-0x80, 0x280),
                4 => (0x100, 0x280),
                5 => (0x280, 0x280),
                6 | 7 => (0x280, 0x100),
                _ => (0x100, -0x80),
            };
            let dz = if shore.towards_water >> 8 & 7 == 7 {
                -0x80
            } else {
                dz
            };
            angle = shore_way(Some(shore), 0);
            WorldPos::new(x.wrapping_add(dx as u16), z.wrapping_add(dz as u16))
        }
        None => moved(pos, angle, if balloon { BY_BALLOON } else { BY_BOAT.0 }),
    };
    if crate::followers::free_to_rest_on(world, first, true) {
        return (first, true);
    }
    for _ in 0..7 {
        angle = (angle + 0x100) & 0x7ff;
        let next = moved(pos, angle, if balloon { BY_BALLOON } else { BY_BOAT.1 });
        if crate::followers::free_to_rest_on(world, next, true) {
            return (next, true);
        }
    }
    (pos, false)
}

/// A turn of going into a vehicle (order kind `0x16`, `0x435160`).
/// Whether it is done: the vehicle gone, gone far from where it was, one
/// not to get into, or got into, once it is in its seat. One of a human
/// player's already in a vehicle of its kind is done too. First it walks
/// to the place by it ([`place_by`]), or for a balloon on land fit to
/// rest on, to the balloon itself; near enough it gets in, and those of
/// a human player's give up their other orders to go into vehicles of
/// the kind (`0x43dc20`). (One aboard another vehicle changes into it
/// when near: not ported.)
pub(crate) fn board_order(world: &mut World, thing: &mut Thing, id: ThingId, cell: u16) -> bool {
    let done = board_turn(world, thing, id, cell);
    if done && let Some(motion) = thing.motion.as_mut() {
        motion.speed = 0;
    }
    done
}

fn board_turn(world: &mut World, thing: &mut Thing, id: ThingId, cell: u16) -> bool {
    let Some(vehicle) = world.things.get(id) else {
        return true;
    };
    let ThingClass::Vehicle(kind) = vehicle.class else {
        return true;
    };
    let vehicle_pos = vehicle.pos;
    let here = ((vehicle_pos.z & 0xff00) | (vehicle_pos.x >> 8)) & 0xfffe;
    if half_cells_apart(cell, here) >= GONE_FAR {
        return true;
    }
    let Some(person) = thing.person else {
        return true;
    };
    let human = thing
        .tribe
        .is_some_and(|tribe| world.tribes[tribe.index()].player != 1);
    if human
        && person
            .vehicle
            .and_then(|aboard| world.things.get(aboard))
            .is_some_and(|aboard| aboard.class == ThingClass::Vehicle(kind))
    {
        return true;
    }
    if !may_board(world, id, thing) {
        return true;
    }
    let balloon = kind == VehicleKind::Balloon;
    if person.entered {
        thing.person.as_mut().unwrap().entered = false;
        crate::fights::walk(world, thing);
        let to = if balloon && crate::followers::free_to_rest_on(world, vehicle_pos, true) {
            vehicle_pos
        } else {
            place_by(world, id).0
        };
        crate::people::go_to(world, thing, to);
    }
    let person = thing.person.unwrap();
    let near = if balloon {
        let (dx, dz) = thing.pos.delta_to(vehicle_pos);
        dx.abs() < BALLOON_REACH && dz.abs() < BALLOON_REACH
    } else {
        let (dx, dz) = thing.pos.delta_to(person.goal);
        dx.abs() <= BOAT_REACH && dz.abs() <= BOAT_REACH
    };
    if near && person.vehicle.is_none() && person.fidgeting == 0 {
        board(world, thing, id);
        if human {
            give_up_boarding(world, thing, kind);
        }
    }
    let person = thing.person.unwrap();
    person.vehicle == Some(id) && person.fidgeting == 0
}

/// One of a human player's that got into a vehicle gives up the other
/// orders in its queue to go into one of the kind (`0x43dc20`).
fn give_up_boarding(world: &World, thing: &mut Thing, kind: VehicleKind) {
    let Some(person) = thing.person.as_mut() else {
        return;
    };
    let at = person.at as usize % pop_world::person::ORDERS;
    for step in 1..pop_world::person::ORDERS {
        let place = (at + step) % pop_world::person::ORDERS;
        if let Some(Order::Board(other, _)) = person.orders[place]
            && world.things.get(other).map(|thing| thing.class) == Some(ThingClass::Vehicle(kind))
        {
            person.orders[place] = None;
        }
    }
}

/// A person gets into a vehicle, at its first free seat (`0x4657d0`):
/// it is off the ground and held there, and the vehicle is its tribe's.
/// It is shown getting in for a few turns. (Flags `0x80` of `0x76`,
/// `0x2000000` of `0x10` for a balloon, and taking up the driver's route
/// for one not in the first seat, are not ported.) Whether it got in.
pub(crate) fn board(world: &mut World, person: &mut Thing, id: ThingId) -> bool {
    let Some(vehicle) = world.things.get_mut(id) else {
        return false;
    };
    let ThingClass::Vehicle(kind) = vehicle.class else {
        return false;
    };
    let Some(record) = vehicle.vehicle.as_mut() else {
        return false;
    };
    let Some(seat) = record.aboard[..vehicle::seats(kind)]
        .iter()
        .position(Option::is_none)
    else {
        return false;
    };
    record.flags &= !flag::SENT;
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
        record.anim = match person.class {
            ThingClass::Person(pop_world::PersonKind::Shaman) => SHAMAN_GETS_IN,
            _ if record.wood != 0 => GETS_IN_CARRYING,
            _ => GETS_IN,
        };
        record.fidgeting = getting_in_for(person.class, record.wood);
    }
    if seat != 0 {
        take_up_drivers_route(world, person, id);
    }
    true
}

/// How far out towards where it is sent one getting out lands.
const GETS_OUT_AT: i32 = 0x300;
/// How hard one getting out is flung out, and up.
const FLUNG_OUT: i32 = 0xa0;
const FLUNG_UP: i32 = 0x3c;

/// One told to get out of the vehicle it is in towards a place
/// (`0x435550`): it means to land `0x300` out from where it is towards
/// the place, or where that cell is not free to rest in, at the place by
/// the vehicle (`0x466190`), and gets out (`0x4659d0`). Gives where it is
/// then to rest: where it means to land, or by the yard of a building
/// there. `None` for one in no vehicle.
pub(crate) fn get_out_toward(
    world: &mut World,
    thing: &mut Thing,
    to: WorldPos,
) -> Option<WorldPos> {
    let id = thing.person?.vehicle?;
    world.things.get(id)?.vehicle?;
    let (dx, dz) = thing.pos.delta_to(to);
    let way = crate::motion::bearing(dx, dz) & 0x7ff;
    let out = moved(thing.pos, way, GETS_OUT_AT);
    let place = if crate::followers::free_to_rest(world, out) {
        out
    } else {
        place_by(world, id).0
    };
    get_out(world, thing, id, place);
    Some(crate::huts::rest_at(world, place))
}

/// One aboard gets out of a vehicle towards a place (`0x4659d0`): it is
/// let go, in the air, flung out that way at `0xa0` and up at `0x3c`,
/// with a walking speed drawn anew, and shown getting out as it is shown
/// getting in, for as long. The vehicle bobs, has those aboard put in
/// their seats again, and with the first seat left empty and others
/// aboard, the next one sitting moves up to it.
pub(crate) fn get_out(
    world: &mut World,
    person: &mut Thing,
    id: ThingId,
    toward: WorldPos,
) -> bool {
    let Some(vehicle) = world.things.get_mut(id) else {
        return false;
    };
    let ThingClass::Vehicle(kind) = vehicle.class else {
        return false;
    };
    let Some(record) = vehicle.vehicle.as_mut() else {
        return false;
    };
    if record.got_in == 0 {
        return false;
    }
    let Some(seat) = record.aboard[..vehicle::seats(kind)]
        .iter()
        .position(|&aboard| aboard == Some(person.id))
    else {
        return false;
    };
    record.got_in -= 1;
    record.aboard[seat] = None;
    record.flags |= flag::GOT_IN;
    record.bob = 2;
    record.last_in = person.tribe;
    if record.got_in != 0
        && seat == 0
        && let Some(next) = record.aboard[1..].iter().position(Option::is_some)
    {
        record.aboard[0] = record.aboard[next + 1].take();
    }
    let ThingClass::Person(kind) = person.class else {
        return true;
    };
    let Some(record) = person.person.as_mut() else {
        return true;
    };
    record.vehicle = None;
    record.out_of_vehicle = true;
    let bloodlust = record.bloodlust != 0;
    record.anim = match kind {
        pop_world::PersonKind::Shaman => SHAMAN_GETS_IN,
        _ if record.wood != 0 => GETS_IN_CARRYING,
        _ => GETS_IN,
    };
    record.fidgeting = getting_in_for(person.class, record.wood);
    let speed = world
        .rules
        .roll_speed_for(kind, bloodlust, &mut world.random);
    let (dx, dz) = person.pos.delta_to(toward);
    let way = crate::motion::bearing(dx, dz) & 0x7ff;
    let Some(motion) = person.motion.as_mut() else {
        return true;
    };
    motion.airborne = true;
    motion.held = false;
    motion.speed = speed;
    motion.velocity = [
        (crate::motion::sine(way) * FLUNG_OUT) >> 16,
        FLUNG_UP,
        (crate::motion::cosine(way) * FLUNG_OUT) >> 16,
    ];
    true
}

/// How near where the driver is going one getting in behind it is to be
/// going, along each axis, to take up the driver's route.
const SAME_WAY: i32 = 0x1b7;

/// One getting in behind the driver (`0x4668b0`, the first aboard moving
/// up to the first seat if it is empty), with a route of its own other
/// than the driver's and going near where the driver is, gives up its
/// route and takes up the driver's, as far along it as the driver is
/// (`0x4ea460`, `0x4ea3b0`), even if the driver has none.
fn take_up_drivers_route(world: &mut World, person: &mut Thing, id: ThingId) {
    let Some(record) = world
        .things
        .get_mut(id)
        .and_then(|thing| thing.vehicle.as_mut())
    else {
        return;
    };
    if record.aboard[0].is_none()
        && let Some(seat) = record.aboard[1..].iter().position(Option::is_some)
    {
        record.aboard[0] = record.aboard[seat + 1].take();
    }
    let Some(driver) = record.aboard[0].filter(|&driver| driver != person.id) else {
        return;
    };
    let Some(driver) = world.things.get(driver) else {
        return;
    };
    let (Some(theirs), Some(goal)) = (driver.motion, driver.person.map(|record| record.goal))
    else {
        return;
    };
    let (Some(mine), Some(my_goal)) = (person.motion, person.person.map(|record| record.goal))
    else {
        return;
    };
    let (dx, dz) = (
        goal.x as i16 as i32 - my_goal.x as i16 as i32,
        goal.z as i16 as i32 - my_goal.z as i16 as i32,
    );
    if mine.route == 0 || theirs.route == mine.route || dx.abs() > SAME_WAY || dz.abs() > SAME_WAY {
        return;
    }
    crate::routes::give_up(&mut world.routes, person);
    world.routes.join(theirs.route);
    if let Some(motion) = person.motion.as_mut() {
        motion.route = theirs.route;
        motion.route_at = theirs.route_at;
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
/// way it does, and one turning to a way turns to that; but one at
/// shooting keeps its way.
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
        let seat_height = height as i32 + up as i32;
        let Some(thing) = world.things.get(person) else {
            continue;
        };
        let getting_in = thing.person.map_or(0, |person| person.fidgeting) as i32;
        let (place, up) = if getting_in != 0 {
            // One still getting in comes a share of the way to its seat
            // and turns a share of the way to the vehicle's facing,
            // leaping as it goes, and is on the ground again half way.
            if let Some(record) = world
                .things
                .get_mut(id)
                .and_then(|thing| thing.vehicle.as_mut())
            {
                record.flags |= flag::GOT_IN;
            }
            let Some(thing) = world.things.get_mut(person) else {
                continue;
            };
            let (dx, dz) = thing.pos.delta_to(place);
            let way = crate::motion::bearing(dx, dz) & 0x7ff;
            let far = crate::fights::distance(thing.pos, place) as i32;
            let to = moved(thing.pos, way, far / getting_in);
            let rise = (seat_height - thing.height as i32) / getting_in;
            let leap = match getting_in {
                1 => 0x28,
                2 | 3 => 100,
                4 => 0x14,
                _ => 0,
            };
            if let Some(motion) = thing.motion.as_mut() {
                let turn = crate::angel::apart(angle, motion.heading) / getting_in
                    * crate::angel::side(angle, motion.heading);
                let facing = (turn + motion.heading) & 0x7ff;
                if let pop_world::Aim::Facing(_) = motion.aim {
                    motion.aim = pop_world::Aim::Facing(facing);
                }
                motion.heading = facing;
                thing.angle = if motion.faces_backwards {
                    (facing + 0x400) & 0x7ff
                } else {
                    facing
                };
                if getting_in == 3 {
                    motion.airborne = false;
                }
            }
            if getting_in <= 1
                && let Some(record) = world
                    .things
                    .get_mut(id)
                    .and_then(|thing| thing.vehicle.as_mut())
            {
                record.bob = 1;
            }
            (to, seat_height + rise + leap)
        } else {
            let Some(thing) = world.things.get_mut(person) else {
                continue;
            };
            // One at shooting keeps its way.
            if !thing.person.is_some_and(|person| person.shooting) {
                thing.angle = angle;
                if let Some(motion) = thing.motion.as_mut() {
                    // One turning to a way turns to the vehicle's.
                    if let pop_world::Aim::Facing(_) = motion.aim {
                        motion.aim = pop_world::Aim::Facing(angle);
                    }
                    motion.heading = angle;
                }
            }
            (place, seat_height)
        };
        world.things.move_to(person, place);
        let Some(thing) = world.things.get_mut(person) else {
            continue;
        };
        thing.height = up as i16;
        if let Some(motion) = thing.motion.as_mut() {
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

/// Those aboard a vehicle are let out (`0x440514`): the first aboard, or
/// as many as it seats, one after another. Each lets go of its orders
/// (`0x436ca0`) and gets out at the place by the vehicle, if that is one
/// free to rest in (`0x466c80`); else it stays aboard. (Whose the vehicle
/// is is not asked. The `0xa1` each has cleared is not kept.)
pub(crate) fn unload(world: &mut World, id: ThingId, all: bool) {
    let Some(ThingClass::Vehicle(kind)) = world.things.get(id).map(|thing| thing.class) else {
        return;
    };
    let times = if all { vehicle::seats(kind) } else { 1 };
    for _ in 0..times {
        let Some(record) = world.things.get(id).and_then(|thing| thing.vehicle) else {
            return;
        };
        if record.got_in == 0 {
            continue;
        }
        let Some(mut person) = record.aboard[0].and_then(|first| world.things.get(first).cloned())
        else {
            continue;
        };
        crate::guard::let_go(world, &person);
        if let Some(record) = person.person.as_mut() {
            forget_orders(record);
        }
        let (place, free) = place_by(world, id);
        if free {
            get_out(world, &mut person, id, place);
        }
        world.things.put_back(person);
    }
}
