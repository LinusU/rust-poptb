//! A vehicle's own turn (`0x463780`): standing at the shore until its
//! driver means to go, then going the way the driver's route takes it,
//! and coming in to land at its end.
//!
//! Only what a boat does with a driver aboard and nothing in its way is
//! checked; see "Vehicles" in the doc for what is not ported.

use pop_world::vehicle::{self, flag};
use pop_world::{Thing, ThingClass, ThingId, VehicleKind, World, WorldPos};

use crate::motion::bearing;
use crate::vehicles::{lands_fit, seat};

/// The vehicle's states (`0x2c`).
const STANDING: u8 = 1;
const AFLOAT: u8 = 2;
const GOING: u8 = 3;
const FLYING: u8 = 4;
const ADRIFT: u8 = 7;
const BEACHED: u8 = 8;
const SINKING: u8 = 5;
const RISING: u8 = 6;

/// Of a boat's row of the movement table (12, at `0x5a7b94`): its top
/// speed, and its least.
const TOP_SPEED: i16 = 110;
const LEAST_SPEED: i16 = 12;

/// How far apart the vehicle's heading and the way to the driver's next
/// place may be before it slows to a quarter (`0x466a20`).
const SHARP_TURN: i32 = 0x38;

/// How near the next place of the route a vehicle has to come for its
/// driver to go on to the one after (`0x4eadc0`), and to the last.
const NEAR_PLACE: i32 = 0xe0;
const NEAR_LAST: i32 = 0x240;

/// How near the last place the vehicle begins to come in to land there.
const LANDING_NEAR: i32 = 0x280;

/// How far past the place it lands at it steers, out from the shore.
const LANDING_REACH: i32 = 0x110;

/// How far a vehicle that is not at the middle of a cell it may stop in
/// moves towards one each turn (`0x466fc0`).
const SETTLE_STEP: i32 = 12;

/// The vehicle's turn.
pub(crate) fn turn(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let (ThingClass::Vehicle(kind), Some(record)) = (thing.class, thing.vehicle) else {
        return;
    };
    if record.kept != 0
        && let Some(record) = record_of(world, id)
    {
        record.kept -= 1;
    }
    // A balloon's going anywhere is not ported: it stays where it is.
    if kind == VehicleKind::Balloon
        && !matches!(record.state, STANDING | AFLOAT | FLYING | ADRIFT | RISING)
    {
        return;
    }
    let moved = fly(world, id);
    match record.state {
        STANDING | AFLOAT => stand(world, id),
        GOING => go(world, id),
        FLYING => fly_on(world, id),
        ADRIFT => drift(world, id),
        BEACHED => beached(world, id),
        SINKING => {
            sink(world, id);
            return;
        }
        RISING => {
            rise(world, id);
            return;
        }
        _ => {}
    }
    bob(world, id);
    look_round(world, id, moved);
    if kind == VehicleKind::Balloon {
        hover(world, id);
    }
    if let Some(record) = record_of(world, id) {
        record.thrown = false;
        record.shaken = false;
    }
}

/// Everyone aboard a wrecked or beached vehicle gets out (`0x463370`,
/// `0x464710`), the first
/// seat taken first, towards the place by it to get out at
/// (`0x466190`): each is to rest in the middle of the cell it is in, or
/// of the yard of a building there, with no spot, and takes up its
/// order again on its next turn.
fn put_out(world: &mut World, id: ThingId) {
    let place = crate::vehicles::place_by(world, id).0;
    loop {
        let Some(aboard) = world
            .things
            .get(id)
            .and_then(|thing| thing.vehicle)
            .filter(|record| record.got_in != 0)
            .and_then(|record| record.aboard.into_iter().flatten().next())
        else {
            return;
        };
        let Some(mut person) = world.things.get(aboard).cloned() else {
            return;
        };
        if !crate::vehicles::get_out(world, &mut person, id, place) {
            return;
        }
        let rest = crate::huts::rest_at(world, person.pos);
        if let Some(record) = person.person.as_mut() {
            record.rest = WorldPos::new((rest.x & 0xfe00) + 0x100, (rest.z & 0xfe00) + 0x100);
            record.spot_slot = 0;
            record.spot_sharers = 0;
            record.new_order = true;
        }
        world.things.put_back(person);
    }
}

/// The least life a beached vehicle is given.
const BEACHED_LIFE: i16 = 0xa0;
/// How far a beached vehicle's lean comes back a turn, and the lean it
/// comes to either way.
const SETTLES_BY: u16 = 8;
const LEANS_TO: u16 = 0x200;

/// A turn of a beached vehicle (state 8, `0x4648a0`): jolted, it is kept
/// on the ground; on land all over its lean settles towards upright or
/// lying on its side, else it is in its own state again.
fn beached(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    let ThingClass::Vehicle(kind) = thing.class else {
        return;
    };
    let Some(record) = thing.vehicle.as_mut() else {
        return;
    };
    if record.shaken {
        thing.height = thing.height.max(world.land.height_at(thing.pos));
    }
    let (cx, cz) = thing.pos.cell();
    if !world.land.is_all_land(cx as i32, cz as i32) {
        set_state(world, id, own_state(kind));
        return;
    }
    let lean = record.lean;
    if lean != 0 && lean < LEANS_TO {
        record.lean = lean + SETTLES_BY;
    } else if (0x800 - LEANS_TO + 1..0x800).contains(&lean) {
        record.lean = lean - SETTLES_BY;
    }
    record.lean &= 0x7ff;
}

/// How far a sinking vehicle goes down a turn, how far it tips, to at
/// most a little past this, and how deep it goes before it is gone.
const SINKS_BY: i16 = 8;
const TIPS_BY: u16 = 8;
const TIPS_TO: u16 = 0x18d;
const GONE_AT: i16 = -0xc0;

/// A turn of a wrecked vehicle (state 5, `0x463780`): on the water it
/// tips and goes down until it is gone; on land it breaks up.
fn sink(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    if world.land.is_set_up_ground(thing.pos) {
        let thing = thing.clone();
        break_up(world, &thing);
        return;
    }
    if let Some(record) = thing.vehicle.as_mut()
        && record.tipped <= TIPS_TO
    {
        record.tipped += TIPS_BY;
    }
    thing.height -= SINKS_BY;
    if thing.height <= GONE_AT {
        world.things.remove(id);
    }
}

/// How fast a wrecked balloon rises, and how high it goes before it
/// breaks up.
const RISES_AT: i16 = 0x50;
const BREAKS_AT: i16 = 0x400;

/// A turn of a wrecked balloon (state 6, `0x463780`): it rises, and high
/// enough breaks up as a vehicle wrecked on land does.
fn rise(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    thing.height += RISES_AT;
    if thing.height >= BREAKS_AT {
        let thing = thing.clone();
        break_up(world, &thing);
    }
}

/// The sounds of a boat and a balloon breaking up.
const BOAT_BREAKS: u16 = 0x4d;
const BALLOON_BREAKS: u16 = 0x4c;
/// The sounds of a boat and a balloon going on their way.
const BOAT_GOING: u16 = 0x4f;
const BALLOON_GOING: u16 = 0x4e;

/// The models a boat and a balloon are drawn with.
const BOAT_MODEL: usize = 143;
const BALLOON_MODEL: usize = 144;

/// A wrecked vehicle breaks up into the faces of its model (`0x407860`),
/// gently if it was wrecked beached, sends out a wave as a building
/// brought down does, heard as it goes (a boat `0x4d`, a balloon `0x4c`,
/// by flag 1 of its row at `0x5a794d`), and is gone.
fn break_up(world: &mut World, thing: &Thing) {
    let ThingClass::Vehicle(kind) = thing.class else {
        return;
    };
    let model = match kind {
        pop_world::VehicleKind::Boat => BOAT_MODEL,
        pop_world::VehicleKind::Balloon => BALLOON_MODEL,
    };
    let how = if thing
        .vehicle
        .is_some_and(|record| record.flags & 0x40_0000 != 0)
    {
        crate::pieces::How::Gently
    } else {
        crate::pieces::How::Flung
    };
    crate::pieces::break_up(world, thing, model, how);
    crate::effects::wave(world, thing.tribe, thing.pos, false, false);
    let sound = match kind {
        pop_world::VehicleKind::Boat => BOAT_BREAKS,
        pop_world::VehicleKind::Balloon => BALLOON_BREAKS,
    };
    crate::sounds::at(world, thing.pos, sound);
    world.things.remove(thing.id);
}

/// How far down it bobs on each turn after someone lands in it or
/// leaves it, from the second.
const BOBS: [i16; 3] = [0x10, 8, 4];

/// Someone landed in it or left it: it bobs down a little more each
/// turn, set on the water again on its next (`0x466be0`), and on the
/// fourth turn a boat on the water splashes (type 7, model `0x41`).
fn bob(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    let boat = thing.class == ThingClass::Vehicle(VehicleKind::Boat);
    let Some(record) = thing.vehicle.as_mut() else {
        return;
    };
    if record.bob == 0 {
        return;
    }
    record.flags |= flag::NEW;
    record.bob = record.bob.wrapping_add(1);
    let bob = record.bob;
    if bob == 5 {
        record.bob = 0;
    }
    if let Some(down) = BOBS.get((bob as usize).wrapping_sub(2)) {
        thing.height -= down;
    }
    let (at, height) = (thing.pos, thing.height);
    if bob == 4 && boat && height <= 0 {
        crate::effects::splash(world, None, (at, height));
    }
}

fn record_of(world: &mut World, id: ThingId) -> Option<&mut vehicle::Vehicle> {
    world.things.get_mut(id)?.vehicle.as_mut()
}

/// States 1 and 2: it stands where it is until its driver means to go.
fn stand(world: &mut World, id: ThingId) {
    // Jolted, it is set on the water again too.
    if let Some(record) = record_of(world, id)
        && record.shaken
    {
        record.flags |= flag::NEW;
    }
    if let Some(record) = record_of(world, id)
        && record.flags & flag::NEW != 0
    {
        record.flags &= !flag::NEW;
        step(world, id);
        if let Some(record) = record_of(world, id) {
            record.flags |= flag::GOT_IN;
        }
    }
    if let Some(record) = record_of(world, id) {
        record.until_off = (record.until_off - 1).max(0);
    }
    wait_for_driver(world, id);
    face_the_shore(world, id);
}

/// How many rings about a vehicle it looks for someone walking to get in.
const COMING_RINGS: usize = 6;
/// How many more turns a vehicle waits for someone walking to get in.
const WAIT_FOR_COMING: i16 = 20;

/// Whether someone is walking to get into a vehicle that has a seat left
/// (`0x465c50`): anyone in the cells within 6 rings of it that are not
/// sea all over, of the side of the first aboard if anyone is (its tribe,
/// one allied with it, or of no tribe), walking a route that, for a
/// balloon, goes to a vehicle, and for a boat is partly over water and
/// still has the boat's cell to come.
fn someone_coming(world: &World, id: ThingId) -> bool {
    let Some(thing) = world.things.get(id) else {
        return false;
    };
    let (ThingClass::Vehicle(kind), Some(record)) = (thing.class, thing.vehicle) else {
        return false;
    };
    if record.got_in as usize >= vehicle::seats(kind) {
        return false;
    }
    // The tribe of the first aboard, if anyone has got in.
    let side = (record.got_in != 0).then(|| {
        record.aboard[0]
            .and_then(|first| world.things.get(first))
            .and_then(|first| first.tribe)
    });
    let (cx, cz) = ((thing.pos.x >> 9) as i32, (thing.pos.z >> 9) as i32);
    crate::rings::cells_from(0, 0, COMING_RINGS).any(|(dx, dz)| {
        let (x, z) = ((cx + dx).rem_euclid(128), (cz + dz).rem_euclid(128));
        !world.land.is_set_up_sea(x, z)
            && world
                .things
                .in_cell(x as usize, z as usize)
                .filter_map(|other| world.things.get(other))
                .any(|other| {
                    let of_side = match (side, other.tribe) {
                        (Some(Some(first)), Some(other)) => world.allied(first, Some(other)),
                        _ => true,
                    };
                    let Some(motion) = other.motion.filter(|motion| motion.route != 0) else {
                        return false;
                    };
                    let Some(route) = world.routes.get(motion.route) else {
                        return false;
                    };
                    of_side
                        && if kind == VehicleKind::Balloon {
                            route.to_vehicle
                        } else {
                            route.afloat != 0
                                && route
                                    .places
                                    .iter()
                                    .skip(motion.route_at as usize)
                                    .any(|place| place.cell() == (cx, cz))
                        }
                })
    })
}

/// Once the driver means to go (has a speed and is not fidgeting), and
/// has had a while to settle in, the vehicle goes too (`0x463e80`), but
/// for waiting 20 turns more while someone is walking to get in
/// ([`someone_coming`]).
fn wait_for_driver(world: &mut World, id: ThingId) {
    let going = driver(world, id).is_some_and(|driver| {
        world.things.get(driver).is_some_and(|thing| {
            thing.motion.is_some_and(|motion| motion.speed != 0)
                && thing.person.is_some_and(|person| person.fidgeting == 0)
        })
    });
    let coming = going
        && world
            .things
            .get(id)
            .and_then(|thing| thing.vehicle)
            .is_some_and(|record| record.until_off == 0)
        && someone_coming(world, id);
    if going && let Some(record) = record_of(world, id) {
        if record.until_off != 0 {
            record.until_off -= 1;
        } else if coming {
            record.until_off = WAIT_FOR_COMING;
        } else {
            // Its going state (`0x5a7943`): a balloon's is 4.
            let balloon = world.things.get(id).map(|thing| thing.class)
                == Some(ThingClass::Vehicle(VehicleKind::Balloon));
            set_state(world, id, if balloon { FLYING } else { GOING });
        }
    }
    if let Some(record) = record_of(world, id)
        && record.flags & flag::GOT_IN != 0
    {
        record.flags &= !flag::GOT_IN;
        seat(world, id);
    }
}

/// Every 32nd turn of its own, one standing still settles into a cell it
/// may stop in and turns to face the land (`0x466d90`).
fn face_the_shore(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let Some(record) = thing.vehicle else {
        return;
    };
    if thing.age & 0x1f != 0 {
        return;
    }
    if record.speed != 0 {
        if let Some(record) = record_of(world, id) {
            record.speed = 0;
        }
        return;
    }
    let mut moved = settle(world, id);
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    let way = crate::vehicles::shore_way(
        crate::vehicles::world_shore(&world.land, thing.pos),
        thing.angle & 0x7ff,
    );
    if thing.angle != way {
        moved = true;
        let short = short_way(thing.angle, way);
        thing.angle = if short.abs() >= 12 {
            (thing.angle + short.signum() * 11) & 0x7ff
        } else {
            way
        };
    }
    if moved {
        seat(world, id);
    }
}

/// State 3: it goes the way its driver's route takes it (`0x463f20`).
fn go(world: &mut World, id: ThingId) {
    let Some(record) = record_of(world, id) else {
        return;
    };
    if record.flags & flag::NEW != 0 {
        record.flags &= !flag::NEW;
        step(world, id);
        if let Some(record) = record_of(world, id) {
            record.flags |= flag::GOT_IN;
        }
    }
    let Some(record) = record_of(world, id) else {
        return;
    };
    record.until_off = (record.until_off - 1).max(0);
    let mut held_back_over = false;
    if record.holding_back != 0 {
        record.holding_back -= 1;
        held_back_over = record.holding_back == 0;
    }
    let driver = driver(world, id);
    let driving = driver
        .and_then(|driver| world.things.get(driver))
        .and_then(|thing| thing.motion)
        .map_or(0, |motion| motion.speed);
    if let Some(driver) = driver
        && held_back_over
        && driving != 0
        && let Some(motion) = world
            .things
            .get_mut(driver)
            .and_then(|thing| thing.motion.as_mut())
    {
        motion.asks_again = true;
    }
    let speed = world
        .things
        .get(id)
        .and_then(|thing| thing.vehicle)
        .map_or(0, |record| record.speed);
    if driving != 0 || speed >= 2 {
        // Those aboard are shown as they go (`0x4d3ea0`; not kept).
        throttle(world, id, driver, driving);
        step(world, id);
        // It is heard as it goes, while it is not sounding.
        if let Some(thing) = world.things.get(id).cloned() {
            crate::sounds::going_on(world, &thing, BOAT_GOING, 0x40);
        }
    } else {
        stop_or_settle(world, id);
    }
    seat(world, id);
}

/// A balloon's turn going (state 4, `0x4641d0`): as a boat's, but it
/// steps as a balloon does, the driver taking it on, and comes down in
/// a cell a balloon may stop in.
fn fly_on(world: &mut World, id: ThingId) {
    let Some(record) = record_of(world, id) else {
        return;
    };
    if record.holding_back != 0 {
        record.holding_back -= 1;
    }
    if record.flags & flag::NEW != 0 {
        record.flags &= !flag::NEW;
        step(world, id);
        if let Some(record) = record_of(world, id) {
            record.flags |= flag::GOT_IN;
        }
    }
    let Some(record) = record_of(world, id) else {
        return;
    };
    record.until_off = (record.until_off - 1).max(0);
    let driver = driver(world, id);
    let driving = driver
        .and_then(|driver| world.things.get(driver))
        .and_then(|thing| thing.motion)
        .map_or(0, |motion| motion.speed);
    let speed = world
        .things
        .get(id)
        .and_then(|thing| thing.vehicle)
        .map_or(0, |record| record.speed);
    if driving == 0 && speed <= 1 {
        if let Some(record) = record_of(world, id) {
            record.velocity = [0; 3];
        }
        stop_or_settle(world, id);
    } else {
        // Those aboard are shown as they go (`0x4d3ea0`; not kept).
        throttle(world, id, driver, driving);
        balloon_step(world, id);
        if driving != 0
            && let Some(driver) = driver
        {
            take_on(world, id, driver);
        }
        // It is heard as it goes, while it is not sounding.
        if let Some(thing) = world.things.get(id).cloned() {
            crate::sounds::going_on(world, &thing, BALLOON_GOING, 0x40);
        }
    }
    seat(world, id);
}

/// How much a balloon turns a turn at most (`0x5a7b90` of its row).
const BALLOON_TURNS_BY: i32 = 170;

/// How long a balloon is held back after it nearly runs into another.
const BALLOON_HELD_BACK: u8 = 9;

/// A balloon's step (`0x4e89a0`). Driven, it goes on the way it is
/// heading, held back if another balloon is in the cell it comes to; out
/// of the cell of the driver's next place it turns towards that, at most
/// so far a turn. Held back, it slows and swings aside, away from the
/// other balloon or any way, and goes that way. Not driven, it goes on
/// only into a cell it may be in, or stops. Then it rises or falls.
fn balloon_step(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let Some(record) = thing.vehicle else {
        return;
    };
    let (mut at, angle) = (thing.pos, thing.angle);
    let speed = record.speed as i32;
    if speed >= 2 {
        let driver = record.aboard[0].filter(|&driver| world.things.get(driver).is_some());
        if let Some(driver) = driver {
            let next = world
                .things
                .get(driver)
                .and_then(|thing| thing.motion)
                .map_or(at, |motion| motion.waypoint);
            if record.holding_back == 0 {
                let (dx, dz) = at.delta_to(next);
                let towards = bearing(dx, dz) & 0x7ff;
                if record.flags & flag::FROM_HUT == 0 {
                    at = crate::angel::along(at, record.heading, speed);
                    let in_way = in_way(world, id, at) != Way::Clear;
                    if let Some(record) = record_of(world, id)
                        && in_way
                    {
                        record.holding_back = BALLOON_HELD_BACK;
                        record.flags |= SWERVES;
                    }
                    world.things.move_to(id, at);
                }
                if (next.x ^ at.x) & 0xfe00 != 0 || (next.z ^ at.z) & 0xfe00 != 0 {
                    let off = short_way(angle, towards);
                    let turn = off.signum() * off.abs().min(BALLOON_TURNS_BY);
                    let angle = (angle + turn) & 0x7ff;
                    if let Some(thing) = world.things.get_mut(id) {
                        thing.angle = angle;
                        if let Some(record) = thing.vehicle.as_mut() {
                            record.heading = angle;
                        }
                    }
                }
            }
            let record = world.things.get(id).and_then(|thing| thing.vehicle);
            if let Some(mut record) = record
                && record.holding_back != 0
            {
                if record.flags & SWERVES != 0 {
                    record.flags &= !SWERVES;
                    record.speed = (record.speed as i32 * 24 / 32) as i16;
                    let (cx, cz) = at.cell();
                    let other = world
                        .things
                        .in_cell(cx, cz)
                        .filter(|&other| other != id)
                        .filter_map(|other| world.things.get(other))
                        .find(|other| {
                            other.class == ThingClass::Vehicle(VehicleKind::Balloon)
                                && other.vehicle.is_some_and(|other| other.holding_back == 0)
                        })
                        .map(|other| other.pos);
                    let pos = world.things.get(id).map_or(at, |thing| thing.pos);
                    let way = match other {
                        Some(other) => {
                            let (dx, dz) = other.delta_to(pos);
                            let away = bearing(dx, dz) & 0x7ff;
                            if world.random.next() & 1 != 0 {
                                away + 0x100
                            } else {
                                away - 0x100
                            }
                        }
                        None => (world.random.next() & 0x7ff) as i32,
                    };
                    record.swing = (way & 0x7ff) as i16;
                }
                let to = crate::angel::along(at, record.swing as i32 & 0x7ff, record.speed as i32);
                if let Some(thing) = world.things.get_mut(id) {
                    thing.vehicle = Some(record);
                }
                world.things.move_to(id, to);
            }
        } else {
            let to = crate::angel::along(at, record.heading, speed);
            let (cx, cz) = to.cell();
            if crate::vehicles::fits(world, id, VehicleKind::Balloon, cx as i32, cz as i32) {
                world.things.move_to(id, to);
            } else if let Some(record) = record_of(world, id) {
                record.speed = 0;
            }
        }
    }
    rise_or_fall(world, id);
}

/// A balloon nearly run into another swings aside (flag `0x8_0000`).
const SWERVES: u32 = 0x8_0000;

/// How near the driver's next place a balloon is to be for the driver
/// to see to its coming down there (`0x4eb9a0`).
const COMES_DOWN_NEAR: i32 = 0x40f;

/// The driver takes the balloon on (`0x4eb9a0`): within reach of its
/// next place, one under an order of its player (a walk or a boarding,
/// for the shaman a walk, an attack, a fight or going for a thing: flag
/// `0x800_0000` of `0x10`) has it come in to land there if it may be
/// there, else moves the place to
/// the nearest one it may be at, or failing that has all aboard take up
/// their orders again; any other gets out towards its goal.
fn take_on(world: &mut World, id: ThingId, driver: ThingId) {
    if let Some(record) = record_of(world, id) {
        record.flags &= !flag::LANDING;
    }
    let Some(pos) = world.things.get(id).map(|thing| thing.pos) else {
        return;
    };
    let Some(person) = world.things.get(driver).cloned() else {
        return;
    };
    let (Some(motion), Some(record)) = (person.motion, person.person) else {
        return;
    };
    // The two are compared as signed numbers, the long way round for a
    // pair on either side of the middle of the map.
    let apart = |a: u16, b: u16| (i32::from(a as i16) - i32::from(b as i16)).abs();
    let (dx, dz) = (
        apart(pos.x, motion.waypoint.x),
        apart(pos.z, motion.waypoint.z),
    );
    if dx > COMES_DOWN_NEAR || dz > COMES_DOWN_NEAR {
        return;
    }
    // The flag is set as an order begins whose kind has flag `0x4000`
    // (for the shaman, `0x10_0000`) in its row of `0x5a7dc4` (at
    // `0x432df0`): a walk or a boarding; for the shaman a walk, an
    // attack, a fight or going for a thing. It is taken to be set while
    // such an order is held.
    use pop_world::person::Order;
    let commanded = match person.class {
        ThingClass::Person(pop_world::PersonKind::Shaman) => matches!(
            record.order(),
            Some(
                Order::Walk(_) | Order::Attack { .. } | Order::Fight { .. } | Order::AttackThing(_)
            )
        ),
        _ => matches!(record.order(), Some(Order::Walk(_) | Order::Board(..))),
    };
    if !commanded {
        let mut person = person;
        crate::vehicles::get_out(world, &mut person, id, record.goal);
        world.things.put_back(person);
        return;
    }
    let (cx, cz) = motion.waypoint.cell();
    if crate::vehicles::fits(world, id, VehicleKind::Balloon, cx as i32, cz as i32) {
        if let Some(record) = record_of(world, id) {
            record.flags |= flag::LANDING;
        }
        return;
    }
    match crate::vehicles::place_for(world, id, VehicleKind::Balloon, record.goal, None) {
        Ok(place) => {
            if let Some(motion) = world
                .things
                .get_mut(driver)
                .and_then(|thing| thing.motion.as_mut())
            {
                motion.waypoint = place;
            }
        }
        Err(_) => {
            let aboard = world
                .things
                .get(id)
                .and_then(|thing| thing.vehicle)
                .map(|record| record.aboard)
                .unwrap_or_default();
            for one in aboard.into_iter().flatten() {
                if let Some(person) = world
                    .things
                    .get_mut(one)
                    .and_then(|thing| thing.person.as_mut())
                {
                    person.new_order = true;
                }
            }
        }
    }
}

/// With no one driving it on and barely moving: at the middle of a cell
/// it may stop in, it stops and stands; otherwise it moves towards one.
fn stop_or_settle(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let at = thing.pos;
    let middle = at.x & 0x1ff == 0x100 && at.z & 0x1ff == 0x100;
    let (cx, cz) = at.cell();
    let kind = match thing.class {
        ThingClass::Vehicle(kind) => kind,
        _ => return,
    };
    let fits = match kind {
        VehicleKind::Boat => lands_fit(world, id, cx as i32, cz as i32),
        VehicleKind::Balloon => crate::vehicles::balloon_fits(world, id, cx as i32, cz as i32),
    };
    if middle && fits {
        if let Some(record) = record_of(world, id) {
            record.speed = 0;
        }
        set_state(world, id, own_state(kind));
    } else {
        settle(world, id);
    }
}

/// The vehicle's speed (`0x466a20`): held back after nearly running into
/// another, it slows; with a driver who means to go it gathers way up to
/// the top speed (a balloon a quarter of it while it turns sharply
/// towards the driver's next place); with none it slows to a stop.
fn throttle(world: &mut World, id: ThingId, driver: Option<ThingId>, driving: i32) {
    let waypoint = driver
        .and_then(|driver| world.things.get(driver))
        .and_then(|thing| thing.motion)
        .map(|motion| motion.waypoint);
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    let (pos, angle) = (thing.pos, thing.angle);
    let ThingClass::Vehicle(kind) = thing.class else {
        return;
    };
    let Some(record) = thing.vehicle.as_mut() else {
        return;
    };
    let mut top = TOP_SPEED;
    if record.holding_back != 0 {
        record.speed = (record.speed as i32 * 24 / 32) as i16;
        record.speed = record.speed.max(LEAST_SPEED / 2);
    } else if driving != 0 {
        if kind == VehicleKind::Balloon
            && let Some(waypoint) = waypoint
        {
            let (dx, dz) = pos.delta_to(waypoint);
            if short_way(angle, bearing(dx, dz) & 0x7ff).abs() >= SHARP_TURN {
                top /= 4;
            }
        }
        let speed = record.speed;
        if top != speed {
            if speed < 10 {
                record.speed = 10;
            } else if top <= speed {
                record.speed = ((speed as i32 * 22) / 32) as i16;
                record.speed = record.speed.max(top);
            } else {
                record.speed = ((speed as i32 * 56) / 32) as i16;
                record.speed = record.speed.min(top);
            }
        }
    } else if record.speed >= 2 {
        record.speed = ((record.speed as i32 * 22) / 32) as i16;
        if record.speed <= 5 {
            record.speed = 1;
        }
    }
}

/// The vehicle's step (`0x4e7fb0`): along its heading at its speed, the
/// heading turning towards where the driver's route goes next, the way it
/// faces following more slowly; it leans as the two differ. Coming in to
/// land it steers to just off the shore where it lands and turns its back
/// to it. Then its height is the ground's (the sea's).
fn step(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    if thing.class == ThingClass::Vehicle(VehicleKind::Balloon) {
        rise_or_fall(world, id);
        return;
    }
    let Some(record) = thing.vehicle else {
        return;
    };
    let speed = record.speed as i32;
    if speed >= 2 {
        match record.aboard[0] {
            Some(driver) => drive(world, id, driver),
            None => drift_step(world, id),
        }
    }
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    if thing.vehicle.is_some_and(|record| record.velocity[1] == 0) {
        thing.height = world.land.height_at(thing.pos);
    }
}

/// How high over the ground a balloon keeps, and over a cell with a
/// tree or a building standing in it (flags `0x202`), by its row at
/// `0x5a7947` and `0x5a7945` (`0x466cf0`).
const FLIES_AT: i32 = 200;
const FLIES_OVER_AT: i32 = 560;

/// How far a balloon rises and falls at most in a turn, by its row at
/// `0x5a7b94` (`0x5a7b9a`, `0x5a7ba2`).
const RISES_BY: i32 = 22;
const FALLS_BY: i32 = 16;

/// How high a balloon would keep over a place (`0x466cf0`).
fn flies_at(world: &World, at: WorldPos) -> i32 {
    let (cx, cz) = at.cell();
    let over = world.land.standing(cx as i32, cz as i32)
        || world
            .things
            .in_cell(cx, cz)
            .filter_map(|id| world.things.get(id))
            .any(|thing| {
                matches!(
                    thing.class,
                    ThingClass::Scenery(pop_world::SceneryKind::Tree(_))
                )
            });
    world.land.height_at(at) as i32 + if over { FLIES_OVER_AT } else { FLIES_AT }
}

/// A balloon's step up or down (`0x4e8f00`): towards the height it
/// keeps over where it is, or going, the most it keeps over three steps
/// ahead along its heading, as far as it may in a turn. Held back from
/// it, it steps again next turn; there, it forgets it came from a hut.
fn rise_or_fall(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let Some(record) = thing.vehicle else {
        return;
    };
    let (pos, height) = (thing.pos, thing.height as i32);
    let wanted = if record.flags & flag::FROM_HUT != 0 || record.speed == 0 {
        flies_at(world, pos)
    } else {
        let along = record.speed as i32 * 2;
        let way = record.heading & 0x7ff;
        let mut at = pos;
        let mut wanted = 0;
        for _ in 0..3 {
            at = WorldPos::new(
                at.x.wrapping_add(((crate::motion::sine(way) * along) >> 16) as u16),
                at.z.wrapping_add(((crate::motion::cosine(way) * along) >> 16) as u16),
            );
            wanted = wanted.max(flies_at(world, at));
        }
        wanted
    };
    if wanted == height {
        return;
    }
    let off = wanted - height;
    let most = if off >= 1 { RISES_BY } else { FALLS_BY };
    let held = most < off.abs();
    let by = off.abs().min(most) * off.signum();
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    thing.height = (height + by) as i16;
    let Some(record) = thing.vehicle.as_mut() else {
        return;
    };
    if held {
        record.flags |= flag::NEW;
    } else {
        record.flags &= !flag::FROM_HUT;
    }
}

/// A balloon not wrecked or beached hovers (`0x463780`): by its age it
/// goes up for 16 turns, a little more each turn to the eighth and then
/// less, and down for 16, and those aboard with it.
fn hover(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    let Some(record) = thing.vehicle else {
        return;
    };
    if record.flags & 0x1_0000 != 0 {
        return;
    }
    let part = (thing.age & 0xf) as i16;
    let by = if part >= 9 { 16 - part } else { part } / 2;
    let by = if thing.age & 0x10 != 0 { -by } else { by };
    thing.height += by;
    let seats = vehicle::seats(VehicleKind::Balloon);
    for aboard in record.aboard[..seats].iter().flatten() {
        if let Some(aboard) = world.things.get_mut(*aboard) {
            aboard.height += by;
        }
    }
}

/// A step with no one aboard: on the way it faces (or, coming in to
/// land, out from the shore there), unless something is in its way.
fn drift_step(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    let (pos, angle) = (thing.pos, thing.angle);
    let Some(record) = thing.vehicle.as_mut() else {
        return;
    };
    record.swung = 0;
    record.heading = if record.flags & flag::LANDING != 0 {
        crate::vehicles::shore_way(
            crate::vehicles::world_shore(&world.land, record.landing),
            angle,
        )
    } else {
        angle
    };
    let to = crate::angel::along(pos, record.heading, record.speed as i32);
    if matches!(in_way(world, id, to), Way::Clear) {
        world.things.move_to(id, to);
    }
}

/// A step with someone at the helm.
fn drive(world: &mut World, id: ThingId, driver: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let Some(mut record) = thing.vehicle else {
        return;
    };
    let (pos, age) = (thing.pos, thing.age);
    let landing = record.flags & flag::LANDING != 0;
    let in_cell = landing && record.flags & flag::IN_LANDING_CELL != 0;
    if record.swung != 0 && age & 7 == 0 {
        record.swung -= 1;
    }
    if record.asked_lately != 0 {
        record.asked_lately -= 1;
    }
    let mut speed = record.speed as i32;
    let ahead = |speed: i32| crate::angel::along(pos, record.heading, speed);
    let leaves_cell = |to: WorldPos| {
        (record.landing.x ^ to.x) & 0xfe00 != 0 || (record.landing.z ^ to.z) & 0xfe00 != 0
    };
    let mut to = ahead(speed);
    let mut blocked = in_way(world, id, to);
    if in_cell && blocked == Way::Clear && leaves_cell(to) {
        blocked = Way::Land;
    }
    let mut swung = false;
    if blocked == Way::Clear {
        record.swing = 0;
    } else {
        if blocked == Way::Vehicle && record.holding_back == 0 {
            record.swung = 0;
            record.swing = 0;
        }
        let mut now = blocked;
        while now == Way::Land && speed > 0 {
            speed /= 2;
            to = ahead(speed);
            now = in_way(world, id, to);
            if in_cell && now == Way::Clear && leaves_cell(to) {
                now = Way::Land;
            }
        }
        if in_cell {
            record.swing = 0;
            record.speed = speed as i16;
        } else if record.swing == 0 {
            // Looks for a way round, a sixteenth to one side and the
            // other, then two, and so on.
            let angle = world.things.get(id).map_or(0, |thing| thing.angle);
            record.heading = angle;
            let mut side = 1;
            let mut tries = 0;
            let mut way;
            loop {
                tries += 1;
                way = ((tries / 2) * side * 0x80 + angle) & 0x7ff;
                let past = crate::angel::along(to, way, record.speed as i32);
                if in_way(world, id, past) == Way::Clear || tries >= 16 {
                    break;
                }
                side = -side;
            }
            let towards = if way == record.heading {
                1
            } else {
                -short_way(way, record.heading).signum()
            };
            record.swing = (towards * 0x44) as i16;
            record.speed = (record.speed as i32 * 24 / 32) as i16;
            if blocked == Way::Vehicle {
                record.swung = 0;
                record.holding_back = 0xc;
                if distance_squared(pos, record.landing) <= 0x1000 {
                    record.holding_back = 0x26;
                }
            }
        }
    }
    world.things.move_to(id, to);
    let waypoint = world
        .things
        .get(driver)
        .and_then(|thing| thing.motion)
        .map_or(to, |motion| motion.waypoint);
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    if record.swing != 0 {
        record.heading = (record.heading + record.swing as i32) & 0x7ff;
        thing.angle = record.heading;
        if record.holding_back == 0
            && record.asked_lately == 0
            && (record.swung == 0 || record.swung >= 25)
        {
            record.swung = 0;
            swung = true;
        }
        record.swung = record.swung.wrapping_add(1);
    } else {
        let (target, face) = if landing {
            let shore = crate::vehicles::world_shore(&world.land, record.landing);
            let mut way = crate::vehicles::shore_way(shore, record.heading) & 0x7ff;
            let target = crate::angel::along(record.landing, way, LANDING_REACH);
            if shore.is_none() {
                way = (way + 0xaa) & 0x7ff;
            }
            (target, Some(way))
        } else {
            (waypoint, None)
        };
        let (dx, dz) = to.delta_to(target);
        let towards = bearing(dx, dz) & 0x7ff;
        if towards != record.heading {
            let short = short_way(record.heading, towards);
            let most = if landing {
                0x4f
            } else {
                (short.abs() * 7 / 32).max(0x11)
            };
            record.heading = (record.heading + short.signum() * short.abs().min(most)) & 0x7ff;
        }
        let towards = face.unwrap_or(towards);
        if towards != thing.angle {
            let short = short_way(thing.angle, towards);
            let most = if landing {
                0x38
            } else {
                (short.abs() * 10 / 32).max(0xb)
            };
            thing.angle = (thing.angle + short.signum() * short.abs().min(most)) & 0x7ff;
        }
    }
    if thing.angle != record.heading && record.speed != 0 {
        let short = short_way(record.heading, thing.angle);
        let lean = (short.abs() / 2).clamp(0, 0xaa);
        record.lean = ((short.signum() * lean) & 0x7ff) as u16;
    }
    thing.vehicle = Some(record);
    if swung {
        if let Some(record) = record_of(world, id) {
            record.asked_lately = 0x20;
        }
        for person in record.aboard.into_iter().flatten() {
            if let Some(motion) = world
                .things
                .get_mut(person)
                .and_then(|thing| thing.motion.as_mut())
                .filter(|motion| motion.route != 0)
            {
                motion.asks_again = true;
            }
        }
    } else {
        follow(world, driver, id);
    }
}

/// What a step would run into (`0x517b10`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    Clear,
    /// Land all over the cell.
    Land,
    /// Another vehicle going its way, close by.
    Vehicle,
}

fn in_way(world: &World, id: ThingId, to: WorldPos) -> Way {
    let (cx, cz) = to.cell();
    // A balloon is kept only from a cell with another balloon in it that
    // is not itself held back (`0x517e50`).
    if world.things.get(id).map(|thing| thing.class)
        == Some(ThingClass::Vehicle(VehicleKind::Balloon))
    {
        let other = world.things.in_cell(cx, cz).any(|other| {
            other != id
                && world.things.get(other).is_some_and(|other| {
                    other.class == ThingClass::Vehicle(VehicleKind::Balloon)
                        && other.vehicle.is_some_and(|record| record.holding_back == 0)
                })
        });
        return if other { Way::Vehicle } else { Way::Clear };
    }
    let (cx, cz) = (cx as i32, cz as i32);
    if world.land.land_corners(cx, cz) == 4 {
        return Way::Land;
    }
    for dz in -1..=1 {
        for dx in -1..=1 {
            let (x, z) = ((cx + dx).rem_euclid(128), (cz + dz).rem_euclid(128));
            let near = world.things.in_cell(x as usize, z as usize).any(|other| {
                other != id
                    && world.things.get(other).is_some_and(|thing| {
                        thing.class == ThingClass::Vehicle(VehicleKind::Boat)
                            && thing
                                .vehicle
                                .is_some_and(|record| record.holding_back == 0 && record.speed >= 2)
                            && distance_squared(to, thing.pos) <= 0x24000
                    })
            });
            if near {
                return Way::Vehicle;
            }
        }
    }
    Way::Clear
}

fn distance_squared(a: WorldPos, b: WorldPos) -> i32 {
    let (dx, dz) = a.delta_to(b);
    dx * dx + dz * dz
}

/// The shorter way from one angle to another, -0x400 to 0x400.
fn short_way(from: i32, to: i32) -> i32 {
    let mut way = (to - from) & 0x7ff;
    if way > 0x400 {
        way -= 0x800;
    }
    way
}

/// Who drives it: the one in the first seat, the first of the others
/// moving up to it if it is empty (`0x466760`, `0x4668b0`). Those gone
/// from it are let go. The first aboard with an order of its own, other
/// than to get into this vehicle (or a shaman in state 38), takes the
/// helm, changing seats with the one in the first; with no route, it
/// asks the way.
fn driver(world: &mut World, id: ThingId) -> Option<ThingId> {
    let aboard = world.things.get(id)?.vehicle?.aboard;
    let mut fidgeting = false;
    for (seat, person) in aboard.iter().enumerate() {
        let Some(person) = *person else {
            continue;
        };
        match world.things.get(person).and_then(|thing| thing.person) {
            Some(record) => fidgeting |= record.fidgeting != 0,
            None => {
                let record = record_of(world, id)?;
                record.aboard[seat] = None;
                record.got_in = record.got_in.wrapping_sub(1);
            }
        }
    }
    let record = record_of(world, id)?;
    if fidgeting {
        record.flags |= flag::GOT_IN;
    }
    if record.got_in == 0 {
        return None;
    }
    if record.aboard[0].is_none()
        && let Some(seat) = record.aboard[1..].iter().position(Option::is_some)
    {
        record.aboard[0] = record.aboard[seat + 1].take();
    }
    let aboard = record.aboard;
    let own_order = |person: ThingId| {
        world.things.get(person).is_some_and(|thing| {
            let Some(record) = thing.person else {
                return false;
            };
            let shaman = thing.class == ThingClass::Person(pop_world::PersonKind::Shaman)
                && record.state == pop_world::State(38);
            let order = record.order().filter(|&order| {
                !matches!(order, pop_world::Order::Board(vehicle, _) if record.vehicle == Some(vehicle))
            });
            order.is_some() || shaman
        })
    };
    let helm = aboard
        .iter()
        .position(|&person| person.is_some_and(own_order));
    if let Some(seat) = helm.filter(|&seat| seat != 0) {
        let record = record_of(world, id)?;
        record.aboard.swap(0, seat);
        let driver = record.aboard[0];
        if let Some(motion) = driver
            .and_then(|driver| world.things.get_mut(driver))
            .and_then(|thing| thing.motion.as_mut())
            .filter(|motion| motion.route == 0)
        {
            motion.asks_again = true;
        }
        return driver;
    }
    aboard[0]
}

/// The vehicle goes into a state (`0x463370`).
/// The state a vehicle is set up in, its own (`0x5a7942`).
fn own_state(kind: VehicleKind) -> u8 {
    match kind {
        VehicleKind::Boat => STANDING,
        VehicleKind::Balloon => AFLOAT,
    }
}

fn set_state(world: &mut World, id: ThingId, state: u8) {
    if matches!(state, SINKING | RISING | BEACHED) {
        put_out(world, id);
    }
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    let angle = thing.angle;
    // A balloon at rest is set at the height it keeps over the ground.
    if state == AFLOAT {
        thing.height = (world.land.height_at(thing.pos) as i32 + FLIES_AT) as i16;
    }
    let Some(record) = thing.vehicle.as_mut() else {
        return;
    };
    record.state = state;
    record.flags &= !0x1_0000;
    match state {
        STANDING => {
            record.speed = 0;
            record.holding_back = 0;
            record.flags &= !(flag::LANDING | flag::IN_LANDING_CELL);
            record.flags |= flag::LOOK_ROUND;
        }
        AFLOAT => record.speed = 0,
        FLYING => record.heading = angle,
        GOING => {
            record.swing = 0;
            record.flags &= !(flag::LANDING | flag::IN_LANDING_CELL);
            record.heading = if record.flags & flag::SET_UP != 0 {
                record.flags &= !flag::SET_UP;
                angle
            } else {
                (angle + 0x400) & 0x7ff
            };
        }
        // Wrecked it stops, and those aboard get out (`0x463370`).
        SINKING | RISING => {
            record.speed = 0;
            record.flags |= 0x1_0000;
        }
        // Beached it stops, those aboard get out, and it is given a
        // little life of its own, and a lean if it had none (`0x464710`).
        BEACHED => {
            record.speed = 0;
            record.flags |= 0x1_0000;
            record.life = BEACHED_LIFE + (world.random.next() & 0x7f) as i16;
            if record.lean == 0 {
                record.lean = if world.random.next() & 1 == 0 {
                    0xffff
                } else {
                    1
                };
            }
            record.lean &= 0x7ff;
        }
        _ => {}
    }
    // Standing or going, it is raised to the ground (`0x463750`).
    if matches!(state, STANDING | GOING) {
        let ground = world.land.height_at(thing.pos);
        thing.height = thing.height.max(ground);
    }
}

/// Moves a vehicle that stands still towards the middle of a cell it may
/// stop in (`0x466fc0`), `SETTLE_STEP` at a time: its own, if it may,
/// else the nearest within 16 rings. Whether it moved.
fn settle(world: &mut World, id: ThingId) -> bool {
    let Some(thing) = world.things.get(id) else {
        return false;
    };
    let at = thing.pos;
    let place = if thing.class == ThingClass::Vehicle(VehicleKind::Balloon) {
        crate::vehicles::balloon_place(world, id, at).unwrap_or(at)
    } else {
        landing_place(world, id, at).unwrap_or(at)
    };
    let middle = WorldPos::new((place.x & 0xfe00) + 0x100, (place.z & 0xfe00) + 0x100);
    if at == middle {
        return false;
    }
    let (dx, dz) = at.delta_to(middle);
    let to = if dx.abs() > SETTLE_STEP || dz.abs() > SETTLE_STEP {
        crate::angel::along(at, bearing(dx, dz) & 0x7ff, SETTLE_STEP)
    } else {
        middle
    };
    if let Some(record) = record_of(world, id) {
        record.flags |= flag::NEW;
    }
    world.things.move_to(id, to);
    true
}

/// The place a vehicle may come to rest in (`0x4651b0`): where it is, if
/// its cell will do, else the middle of the nearest cell that will,
/// within 16 rings.
fn landing_place(world: &World, id: ThingId, at: WorldPos) -> Option<WorldPos> {
    let (cx, cz) = at.cell();
    let (cx, cz) = (cx as i32, cz as i32);
    if lands_fit(world, id, cx, cz) {
        return Some(at);
    }
    crate::rings::cells_from(0, 0, 16)
        .map(|(dx, dz)| ((cx + dx).rem_euclid(128), (cz + dz).rem_euclid(128)))
        .find(|&(x, z)| lands_fit(world, id, x, z))
        .map(|(x, z)| WorldPos::new(((x * 2 + 1) << 8) as u16, ((z * 2 + 1) << 8) as u16))
}

/// Every turn: while it has someone aboard or is moving it keeps its
/// life; every 64th turn of its own it looks round (`0x463cb0`). (Going
/// to pieces once it has none left, being beached, and being left
/// empty, are not ported.)
fn look_round(world: &mut World, id: ThingId, moved: bool) {
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    let ThingClass::Vehicle(kind) = thing.class else {
        return;
    };
    let life = world.rules.vehicle_life[kind as usize];
    let (age, pos) = (thing.age, thing.pos);
    let Some(record) = thing.vehicle.as_mut() else {
        return;
    };
    if record.life == 0 {
        return;
    }
    record.life -= 1;
    if record.life < 1 {
        // Wrecked, a boat sinks, a balloon rises.
        if record.state == BEACHED {
            record.flags |= 0x40_0000;
        }
        let state = match kind {
            VehicleKind::Boat => SINKING,
            VehicleKind::Balloon => RISING,
        };
        set_state(world, id, state);
        return;
    }
    if record.speed != 0 || record.got_in != 0 {
        record.life = life;
    }
    if record.flags & 0x2_0000 != 0 {
        return;
    }
    let stirred = moved || record.thrown || record.shaken;
    if age & 0x3f == 0 || stirred {
        record.flags |= flag::LOOK_ROUND;
    }
    let (state, flags, got_in) = (record.state, record.flags, record.got_in);
    if flags & flag::LOOK_ROUND != 0
        && state != ADRIFT
        && state != BEACHED
        && got_in == 0
        && !at_rest(world, id)
    {
        set_state(world, id, ADRIFT);
    }
    let state = world
        .things
        .get(id)
        .and_then(|thing| thing.vehicle)
        .map_or(state, |record| record.state);
    let (cx, cz) = pos.cell();
    if (stirred || age & 0xf == 0)
        && kind == VehicleKind::Boat
        && state != BEACHED
        && world.land.is_all_land(cx as i32, cz as i32)
    {
        set_state(world, id, BEACHED);
    }
}

/// Whether a vehicle is at rest where those aboard may get out
/// (`0x465650`): without flag `0x10000`, going slower than it can, a
/// boat in a cell part land, a balloon in one part land or land all over
/// with no building on it. (Cells with flags 4 or `0x10_0000` do not
/// count; not kept.)
pub(crate) fn at_rest(world: &World, id: ThingId) -> bool {
    let Some(thing) = world.things.get(id) else {
        return false;
    };
    let (ThingClass::Vehicle(kind), Some(record)) = (thing.class, thing.vehicle) else {
        return false;
    };
    let (cx, cz) = thing.pos.cell();
    let (cx, cz) = (cx as i32, cz as i32);
    let corners = world.land.land_corners(cx, cz);
    let fits = match kind {
        VehicleKind::Boat => (1..=3).contains(&corners),
        VehicleKind::Balloon => corners >= 1 && !world.land.standing(cx, cz),
    };
    // (A balloon's top speed, of row 13, is a boat's.)
    record.flags & 0x1_0000 == 0 && fits && record.speed < TOP_SPEED
}

/// Of a boat's row of the movement table (12, at `0x5a7b9c`): how fast
/// it may be thrown along x or z, and up or down; how much faster it
/// falls each turn; how much slower it is thrown along the ground each
/// turn on land all over, elsewhere, and in the air.
const THROWN_ALONG: i16 = 0xc0;
const THROWN_UP: i16 = 0x200;
const FALL: i16 = 0x28;
const ON_LAND: i16 = 100;
const ON_WATER: i16 = 18;
const IN_THE_AIR: i16 = 2;

/// Thrown slower than this up, it does not leave the ground but slides.
const LEAVES_THE_GROUND: i16 = 0x50;

/// A vehicle that has been thrown flies (`0x4ebec0`), first of all in
/// its turn: thrown anew, it starts spinning, the faster the harder it
/// was thrown, with a draw from the game's seed; it turns by its spin,
/// which slows. Thrown too low to leave the ground, the ground pushes it
/// downhill (`0x4ebc20`). It moves by how fast it is thrown, no lower
/// than the ground, and falls faster; coming down it stops falling. On
/// the ground it slows, harder on land all over, where it spins slower
/// too; in the air a little. Scraping along the ground on an even turn,
/// not just come down, it raises dust on land and spray on the sea. It is
/// then to take a step and to look round. Whether it flew.
fn fly(world: &mut World, id: ThingId) -> bool {
    let Some(thing) = world.things.get(id) else {
        return false;
    };
    let Some(mut record) = thing.vehicle else {
        return false;
    };
    let (mut pos, mut angle, mut height) = (thing.pos, thing.angle, thing.height);
    let (age, tribe) = (thing.age, thing.tribe);
    if record.velocity == [0; 3] && record.spin == 0 {
        return false;
    }
    let [mut x, mut y, mut z] = record.velocity.map(|along| along as i32);
    if record.thrown_anew {
        record.thrown_anew = false;
        let hardest = z.abs().max(x.abs());
        let draw = world.random.next();
        let mut spin = hardest * 0x155 / THROWN_ALONG as i32 + (draw % 0xaa) as i32;
        if spin & 1 != 0 {
            spin = -spin;
        }
        record.spin = spin as i16;
        if y >= LEAVES_THE_GROUND as i32 {
            record.flags &= !flag::THROWN_LOW;
        } else {
            record.flags |= flag::THROWN_LOW;
        }
    }
    angle = (angle + record.spin as i32) & 0x7ff;
    record.spin = (record.spin as i32 * 0x1c / 32) as i16;
    let low = record.flags & flag::THROWN_LOW != 0;
    if low {
        let (down_x, down_z) = crate::motion::downhill(&world.land, pos);
        x += down_x;
        z += down_z;
    }
    let along = THROWN_ALONG as i32;
    x = x.clamp(-along, along);
    z = z.clamp(-along, along);
    y = y.clamp(-(THROWN_UP as i32), THROWN_UP as i32);
    pos = pos.offset(x, z);
    let ground = world.land.height_at(pos);
    height = ((height as i32 + y) as i16).max(ground);
    y -= FALL as i32;
    let came_down = y != 0 && height <= ground;
    if came_down {
        height = ground;
        y = 0;
    }
    let (cx, cz) = pos.cell();
    let on_land = world.land.is_all_land(cx as i32, cz as i32);
    let slowing = if height <= ground {
        if on_land {
            record.spin = (record.spin as i32 * 16 / 32) as i16;
            ON_LAND
        } else {
            ON_WATER
        }
    } else {
        IN_THE_AIR
    } as i32;
    if low {
        height = ground;
    }
    let scrapes = height <= ground && x != 0 && z != 0 && !came_down && age & 1 == 0;
    let slowed = |along: i32| {
        if along.abs() < slowing {
            0
        } else if along >= 1 {
            along - slowing
        } else {
            along + slowing
        }
    };
    record.velocity = [slowed(x) as i16, y as i16, slowed(z) as i16];
    record.flags |= flag::NEW | flag::LOOK_ROUND;
    world.things.move_to(id, pos);
    if let Some(thing) = world.things.get_mut(id) {
        thing.angle = angle;
        thing.height = height;
        thing.vehicle = Some(record);
    }
    if scrapes {
        if on_land {
            crate::quake::throw_debris(world, tribe, pos, height);
        } else {
            crate::effects::splash(world, tribe, (pos, height));
        }
    }
    true
}

/// Empty and adrift (state 7, `0x464480`). It takes a step when it has
/// been moved, as one standing does. Then, with nobody aboard, it picks
/// a place to drift to: the nearest it may lie in, as when it is made,
/// for `0x80` turns, else somewhere `0x1000` off, a draw from the
/// game's seed, for `0x40`. It drifts there slowly (8) until the time is
/// up, when it picks again; by the shore near the place it stands (state
/// 1).
fn drift(world: &mut World, id: ThingId) {
    if let Some(record) = record_of(world, id)
        && record.flags & flag::NEW != 0
    {
        record.flags &= !flag::NEW;
        step(world, id);
        if let Some(record) = record_of(world, id) {
            record.flags |= flag::GOT_IN;
        }
    }
    let Some(record) = record_of(world, id) else {
        return;
    };
    if record.until_off != 0 {
        record.until_off -= 1;
    }
    let mut stands = record.got_in != 0;
    if !stands && !record.drifting {
        let pos = world
            .things
            .get(id)
            .map_or(WorldPos::default(), |thing| thing.pos);
        let balloon = world.things.get(id).map(|thing| thing.class)
            == Some(ThingClass::Vehicle(VehicleKind::Balloon));
        let place = if balloon {
            crate::vehicles::balloon_place(world, id, pos).ok_or(pos)
        } else {
            crate::vehicles::place_for(world, id, VehicleKind::Boat, pos, None)
        };
        let (to, until) = match place {
            Ok(to) => (to, 0x80),
            Err(_) => {
                let way = (world.random.next() & 0x7ff) as i32;
                (crate::angel::along(pos, way, 0x1000), 0x40)
            }
        };
        if let Some(record) = record_of(world, id) {
            record.drift_to = to;
            record.until_off = until;
            record.flags &= !flag::LOOK_ROUND;
            record.drifting = true;
            record.drifts_anew = true;
        }
        return;
    }
    if !stands {
        let Some(record) = record_of(world, id) else {
            return;
        };
        if record.drifts_anew {
            record.speed = 8;
            record.drifts_anew = false;
        }
        record.until_off -= 1;
        if record.until_off <= 0 {
            record.drifting = false;
            record.drifts_anew = true;
            return;
        }
        let Some(thing) = world.things.get_mut(id) else {
            return;
        };
        let pos = thing.pos;
        let Some(record) = thing.vehicle.as_mut() else {
            return;
        };
        let (dx, dz) = pos.delta_to(record.drift_to);
        record.heading = bearing(dx, dz) & 0x7ff;
        let to = crate::angel::along(pos, record.heading, record.speed as i32);
        let drift_to = record.drift_to;
        if matches!(in_way(world, id, to), Way::Clear) {
            world.things.move_to(id, to);
        }
        let pos = world.things.get(id).map_or(pos, |thing| thing.pos);
        let (dx, dz) = pos.delta_to(drift_to);
        stands = at_rest(world, id) && dx.abs() < 0x50 && dz.abs() < 0x50;
    }
    if stands && let Some(ThingClass::Vehicle(kind)) = world.things.get(id).map(|thing| thing.class)
    {
        set_state(world, id, own_state(kind));
    }
}

/// The driver goes on along its route as the vehicle comes near each
/// place (`0x4eadc0`, for one in a vehicle). Near the last over the
/// water before the land, or the last of all, the vehicle comes in to
/// land at its middle; at the last, once it is a cell it may land in
/// (`0x4650d0`), the route is done with. Near a place on land, those
/// aboard get out, towards the next place if that is on land too, else
/// that one (or the place by the vehicle, where they may not rest
/// there), on their way along the route. (A route with no places is
/// taken to be over the water.)
fn follow(world: &mut World, driver: ThingId, id: ThingId) {
    let Some(mut thing) = world.things.get(driver).cloned() else {
        return;
    };
    follow_with(world, &mut thing, id);
    world.things.put_back(thing);
}

/// As [`follow`], for the driver taken out of the world: given a route,
/// the driver has it followed at once (`0x4e9e80`), so the vehicle is no
/// longer coming in to land where the last one ended.
pub(crate) fn follow_with(world: &mut World, driver: &mut Thing, id: ThingId) {
    let Some(motion) = driver.motion else {
        return;
    };
    if motion.route == 0 {
        return;
    }
    let Some(route) = world.routes.get(motion.route) else {
        return;
    };
    let at = motion.route_at as usize;
    let count = route.places.len();
    let last = at + 1 >= count;
    let afloat = |at: usize| at >= count || route.afloat >> at & 1 != 0;
    let next_on_land = !last && !afloat(at + 1);
    let place = route.places.get(at).unwrap_or(&route.from).cell_middle();
    let next = route
        .places
        .get(at + 1)
        .map(|quarter| quarter.cell_middle());
    let route_slot = motion.route;
    // (A balloon, whose driver in the original has no route, is not
    // ported: it does not land on the way.)
    let boat = world
        .things
        .get(id)
        .is_some_and(|thing| thing.class == ThingClass::Vehicle(VehicleKind::Boat));
    if boat && !afloat(at) {
        if let Some(vehicle) = world.things.get_mut(id)
            && let Some(record) = vehicle.vehicle.as_mut()
        {
            record.flags &= !(flag::LANDING | flag::IN_LANDING_CELL);
        }
        let Some(vehicle) = world.things.get(id) else {
            return;
        };
        let (dx, dz) = vehicle.pos.delta_to(place);
        if dx.abs() > NEAR_LAST || dz.abs() > NEAR_LAST {
            return;
        }
        let out = match next.filter(|_| next_on_land) {
            Some(next) => next,
            None => place,
        };
        let out = if crate::followers::free_to_rest(world, out) {
            out
        } else {
            crate::vehicles::place_by(world, id).0
        };
        get_out_on_the_way(world, driver, id, route_slot, out);
        return;
    }
    // Coming in to land, near the last place over the water.
    let landing = last || boat && next_on_land;
    let Some(vehicle) = world.things.get_mut(id) else {
        return;
    };
    let (from, age) = (vehicle.pos, vehicle.age);
    let Some(record) = vehicle.vehicle.as_mut() else {
        return;
    };
    record.flags &= !(flag::LANDING | flag::IN_LANDING_CELL);
    let (dx, dz) = from.delta_to(place);
    if landing && dx.abs() <= LANDING_NEAR && dz.abs() <= LANDING_NEAR {
        record.landing = place;
        record.flags |= flag::LANDING;
        if (from.x ^ place.x) & 0xfe00 == 0 && (from.z ^ place.z) & 0xfe00 == 0 {
            record.flags |= flag::IN_LANDING_CELL;
        }
    }
    let near = if landing { NEAR_LAST } else { NEAR_PLACE };
    let (cx, cz) = place.cell();
    let lands = |world: &World| lands_at(world, id, cx as i32, cz as i32);
    if dx.abs() > near || dz.abs() > near {
        // Asking the way again to somewhere else it may land is not
        // checked.
        if landing && age & 3 == 0 && !lands(world) {
            ask_again(world, id, driver);
        }
        return;
    }
    if last && !lands(world) {
        ask_again(world, id, driver);
        return;
    }
    let (Some(motion), Some(person)) = (driver.motion.as_mut(), driver.person.as_mut()) else {
        return;
    };
    match next {
        Some(next) => {
            motion.route_at += 1;
            motion.waypoint = next;
        }
        None => {
            world.routes.leave(motion.route);
            motion.route = 0;
            motion.route_at = 0;
            person.goal = place;
            motion.waypoint = place;
        }
    }
    motion.aim = pop_world::thing::Aim::Point(motion.waypoint);
    motion.re_aim = true;
    if next.is_some() {
        let (route, at, waypoint) = (motion.route, motion.route_at, motion.waypoint);
        keep_in_step(world, driver.id, id, route, at, waypoint);
    }
}

/// Those aboard on the driver's route are kept as far along it as the
/// driver, steering for the same place (`0x4eadc0`).
fn keep_in_step(
    world: &mut World,
    driver: ThingId,
    id: ThingId,
    route: u16,
    at: u8,
    waypoint: WorldPos,
) {
    let aboard = world
        .things
        .get(id)
        .and_then(|thing| thing.vehicle)
        .map_or([None; vehicle::MOST_SEATS], |record| record.aboard);
    for person in aboard.into_iter().flatten() {
        if person == driver {
            continue;
        }
        if let Some(motion) = world
            .things
            .get_mut(person)
            .and_then(|thing| thing.motion.as_mut())
            .filter(|motion| motion.route == route)
        {
            motion.route_at = at;
            motion.waypoint = waypoint;
            motion.aim = pop_world::thing::Aim::Point(waypoint);
            motion.re_aim = true;
        }
    }
}

/// Those aboard get out on their way along a route, the driver taken
/// out of the world: each goes on to the next place, steering for where
/// they get out, and gets out towards it; one on another route asks the
/// way again. (Those aboard flagged `0x8000000` of `0x0c`, let go
/// instead, are not ported.)
fn get_out_on_the_way(
    world: &mut World,
    driver: &mut Thing,
    id: ThingId,
    route: u16,
    out: WorldPos,
) {
    let on_the_way = |motion: &mut pop_world::thing::Motion| {
        motion.route_at += 1;
        motion.waypoint = out;
        motion.aim = pop_world::thing::Aim::Point(out);
        motion.re_aim = true;
    };
    if let Some(motion) = driver.motion.as_mut() {
        on_the_way(motion);
    }
    let route_at = driver.motion.map_or(0, |motion| motion.route_at);
    let aboard = |world: &World| {
        world
            .things
            .get(id)
            .and_then(|thing| thing.vehicle)
            .map_or([None; vehicle::MOST_SEATS], |record| record.aboard)
    };
    for person in aboard(world).into_iter().flatten() {
        if person == driver.id {
            continue;
        }
        if let Some(motion) = world
            .things
            .get_mut(person)
            .and_then(|thing| thing.motion.as_mut())
            .filter(|motion| motion.route == route)
        {
            on_the_way(motion);
            motion.route_at = route_at;
        }
    }
    loop {
        let mut got_out = false;
        for person in aboard(world).into_iter().flatten() {
            if person == driver.id {
                if driver.motion.is_some_and(|motion| motion.route == route) {
                    got_out |= crate::vehicles::get_out(world, driver, id, out);
                } else if let Some(motion) = driver.motion.as_mut() {
                    motion.asks_again = true;
                }
                continue;
            }
            let Some(mut thing) = world.things.get(person).cloned() else {
                continue;
            };
            if thing.motion.is_some_and(|motion| motion.route == route) {
                got_out |= crate::vehicles::get_out(world, &mut thing, id, out);
            } else if let Some(motion) = thing.motion.as_mut() {
                motion.asks_again = true;
            }
            world.things.put_back(thing);
        }
        if !got_out {
            break;
        }
    }
}

/// Everyone aboard asks the way again, the driver taken out of the
/// world too.
fn ask_again(world: &mut World, id: ThingId, driver: &mut Thing) {
    if let Some(motion) = driver.motion.as_mut() {
        motion.asks_again = true;
    }
    let aboard = world
        .things
        .get(id)
        .and_then(|thing| thing.vehicle)
        .map_or([None; vehicle::MOST_SEATS], |record| record.aboard);
    for person in aboard.into_iter().flatten() {
        if let Some(motion) = world
            .things
            .get_mut(person)
            .and_then(|thing| thing.motion.as_mut())
        {
            motion.asks_again = true;
        }
    }
}

/// Whether a balloon with none yet in mind may come down in a cell
/// (`0x465440`): one no building stands on, with no vehicle in it, with
/// land at one corner or more.
pub(crate) fn balloon_lands_at(world: &World, cx: i32, cz: i32) -> bool {
    !world.land.standing(cx, cz)
        && world.land.land_corners(cx, cz) >= 1
        && !world
            .things
            .in_cell(cx.rem_euclid(128) as usize, cz.rem_euclid(128) as usize)
            .any(|other| {
                world
                    .things
                    .get(other)
                    .is_some_and(|thing| matches!(thing.class, ThingClass::Vehicle(_)))
            })
}

/// Whether a vehicle may land in a cell (`0x4650d0`): one no building
/// stands on, with no other vehicle in it, of open sea or of shallows
/// with one or two corners near land.
pub(crate) fn lands_at(world: &World, id: ThingId, cx: i32, cz: i32) -> bool {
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
    if other {
        return false;
    }
    match world.land.land_corners(cx, cz) {
        0 => true,
        4 => false,
        corners => world.land.is_shallows(cx, cz) && corners != 3,
    }
}
