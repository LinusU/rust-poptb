//! A spy's order to sabotage a building (kind 15, `0x439d30`). The order
//! keeps the middle of a half cell; the building is whatever has taken
//! that cell. The spy walks to a spot by the building's door, crouches
//! there looking about, sets its charge (a mark, effect model 29, that
//! lies a while), steps back and sets the building alight, and waits.
//! Seen by someone of the tribe it looks like, it loses its disguise.

use pop_world::thing::{Aim, Effect, effect};
use pop_world::{Thing, ThingClass, ThingId, Tribe, World, WorldPos};

use crate::{build, fights, huts, motion, queue};

/// How long the charge a spy lays lies.
const CHARGE_LIES: i16 = 0x40;
/// How far out before the spy it is laid.
const CHARGE_OUT: i32 = 0x50;

mod stage {
    pub const GOING: u8 = 0;
    pub const CROUCHING: u8 = 1;
    pub const SETTING: u8 = 2;
    pub const BACKING: u8 = 3;
    pub const WAITING: u8 = 4;
}

/// How near the spot it has to come, along each axis.
const THERE: i32 = 0xc;
/// How long it crouches, how long setting the charge takes (what it is
/// shown doing, `0x4d4040` with row `0x65`, as long as it is drawn: seen,
/// not worked out), how long it steps back and how long it waits.
const CROUCHING: i16 = 10;
const SETTING: i16 = 24;
const BACKING: i16 = 8;
const WAITING: i16 = 0x18;

/// How far either way of the building's front it looks as it crouches.
const LOOKS_ASIDE: i32 = 0x155;

/// The footprint cell that is the door's (flag `0x20`).
const DOOR: u8 = 0x20;

/// Which attribute of the building's tribe's player is the chance in a
/// hundred that a spy is found out as it waits.
const FINDS_SPIES: usize = 0x28;

/// A turn under the order. Whether it is done: at once, when nothing
/// has taken the cell.
pub(crate) fn turn(world: &mut World, thing: &mut Thing, at: WorldPos) -> bool {
    let (cx, cz) = at.cell();
    let Some(building) = world
        .land
        .taken_by(cx as i32, cz as i32)
        .filter(|&id| world.things.get(id).is_some())
    else {
        return true;
    };
    let Some(person) = thing.person else {
        return true;
    };
    match person.stage {
        stage::GOING => {
            if take_entered(thing) {
                fights::walk(world, thing);
                let spot = door_spot(world, building).unwrap_or(thing.pos);
                crate::people::go_to(world, thing, spot);
                if thing.motion.is_some_and(|motion| motion.no_way) {
                    if let Some(motion) = thing.motion.as_mut() {
                        motion.no_way = false;
                    }
                    if let Some(it) = world.things.get(building) {
                        let rest = huts::rest_after(world, it);
                        crate::people::go_to(world, thing, rest);
                    }
                }
            }
            if at_goal(thing) {
                to_stage(thing, stage::CROUCHING);
            }
            false
        }
        stage::CROUCHING => {
            let begun = take_entered(thing);
            if begun {
                fights::stop(thing);
                set_countdown(thing, CROUCHING);
            }
            if count_down(thing) >= 1 {
                if thing.age & 3 == 0 || begun {
                    let ahead = toward_front(world, thing, building);
                    let aside = if thing.age & 4 == 0 {
                        -LOOKS_ASIDE
                    } else {
                        LOOKS_ASIDE
                    };
                    face(world, thing, (ahead + aside) & 0x7ff);
                }
            } else {
                to_stage(thing, stage::SETTING);
            }
            if seen(world, thing) {
                own_looks(thing);
            }
            false
        }
        stage::SETTING => {
            if take_entered(thing) {
                face(world, thing, toward_front(world, thing, building));
                set_countdown(thing, SETTING);
            }
            if count_down(thing) <= 0 {
                let ahead = toward_front(world, thing, building);
                let spot = queue::moved(thing.pos, ahead, CHARGE_OUT);
                lay_charge(world, thing.tribe, spot);
                // The spy is heard as it lays it.
                crate::sounds::at(world, thing.pos, CHARGE_LAID);
                to_stage(thing, stage::BACKING);
            }
            if seen(world, thing) {
                own_looks(thing);
            }
            false
        }
        stage::BACKING => {
            if take_entered(thing) {
                if let Some(person) = thing.person.as_mut() {
                    person.fresh = true;
                }
                set_countdown(thing, BACKING);
            }
            if build::stepped_back(world, thing) {
                face(world, thing, toward_front(world, thing, building));
                crate::blaze::strike(world, building, thing.tribe);
                to_stage(thing, stage::WAITING);
            }
            false
        }
        stage::WAITING => {
            if take_entered(thing) {
                set_countdown(thing, WAITING);
                fights::stop(thing);
                face(world, thing, toward_front(world, thing, building));
                found_out(world, thing, building);
                if let Some(person) = thing.person.as_mut() {
                    person.invisible = 0;
                }
            }
            count_down(thing) <= 0
        }
        _ => false,
    }
}

/// As it begins to wait, unless its tribe is a computer player's, a draw
/// says whether the building's tribe finds it out (its player's
/// attribute [`FINDS_SPIES`] in a hundred): it loses its disguise.
/// (Not in a game of several players, bit 8 of `0x89c661`.)
fn found_out(world: &mut World, thing: &mut Thing, building: ThingId) {
    let computer = thing
        .tribe
        .is_some_and(|tribe| world.tribes[tribe.index()].player == build::COMPUTER);
    if computer {
        return;
    }
    let draw = world.random.next();
    let chance = world
        .things
        .get(building)
        .and_then(|it| it.tribe)
        .map_or(0, |tribe| {
            world.tribes[tribe.index()].computer.attributes[FINDS_SPIES]
        });
    if draw % 100 < chance as u32 {
        own_looks(thing);
    }
}

/// The sound of a spy laying its charge.
const CHARGE_LAID: u16 = 0x36;

/// Lays the charge, a mark of the spy's tribe on the ground.
fn lay_charge(world: &mut World, tribe: Option<Tribe>, at: WorldPos) {
    let ground = world.land.height_at(at);
    let Some(mark) = world
        .things
        .make(ThingClass::Marker(7, effect::CHARGE), tribe, at)
    else {
        return;
    };
    mark.height = ground;
    mark.effect = Some(Effect::Mark {
        life: CHARGE_LIES,
        shaken: false,
    });
}

/// Whether one of the tribe it looks like, a person not in a building,
/// is in its cell or one of the eight round it (`0x439c30`). It counts
/// itself, so one in its own looks always is.
fn seen(world: &World, thing: &Thing) -> bool {
    let Some(looks) = thing.person.map(|person| person.disguise >> 6) else {
        return false;
    };
    let (cx, cz) = thing.pos.cell();
    for dz in -1..=1i32 {
        for dx in -1..=1i32 {
            let (x, z) = ((cx as i32 + dx) as usize, (cz as i32 + dz) as usize);
            let any = world.things.in_cell(x & 0x7f, z & 0x7f).any(|id| {
                world.things.get(id).is_some_and(|other| {
                    matches!(other.class, ThingClass::Person(_))
                        && other.person.is_some_and(|person| !person.inside)
                        && other
                            .tribe
                            .is_some_and(|tribe| tribe.index() as u8 == looks)
                })
            });
            if any {
                return true;
            }
        }
    }
    false
}

/// It looks like one of its own tribe again (`0x4de7f0`).
pub(crate) fn own_looks(thing: &mut Thing) {
    let own = thing.tribe.map_or(0, Tribe::index) as u8;
    if let Some(person) = thing.person.as_mut() {
        person.disguise = own << 6;
    }
}

/// The way from it to the building's front.
fn toward_front(world: &World, thing: &Thing, building: ThingId) -> i32 {
    let front =
        build::building_front_and_yard(world, building).map_or(thing.pos, |(front, _)| front);
    let (dx, dz) = thing.pos.delta_to(front);
    motion::bearing(dx, dz) & 0x7ff
}

/// Has it face a way there and then, its route given up (as `0x40a980`
/// does for a building's front).
fn face(world: &mut World, thing: &mut Thing, angle: i32) {
    crate::routes::give_up(&mut world.routes, thing);
    if let Some(motion) = thing.motion.as_mut() {
        motion.heading = angle;
        motion.aim = Aim::Facing(angle);
        motion.re_aim = true;
        thing.angle = if motion.faces_backwards {
            (angle + 0x400) & 0x7ff
        } else {
            angle
        };
    }
}

/// The spot a spy makes for by a building (`0x40a6b0`): in the cell of
/// its door (the first of its footprint's cells with [`DOOR`], by rows),
/// or else of its yard, on the edge of that cell that faces the
/// building's front, 0x20 in from it.
fn door_spot(world: &World, building: ThingId) -> Option<WorldPos> {
    let thing = world.things.get(building)?;
    let ThingClass::Building(kind) = thing.class else {
        return None;
    };
    let corner = thing.building?.corner;
    let tribe = thing.tribe.map_or(0, Tribe::index);
    let print = world
        .shapes
        .footprint(kind, tribe, thing.look, thing.angle)?;
    let first = (
        ((corner.x >> 8) as u8 & 0xfe).wrapping_sub(print.origin.0),
        ((corner.z >> 8) as u8 & 0xfe).wrapping_sub(print.origin.1),
    );
    let (front, yard) = build::building_front_and_yard(world, building)?;
    let mut cell = None;
    'rows: for row in 0..print.depth {
        for column in 0..print.width {
            let says = print.cells[row as usize * print.width as usize + column as usize];
            if says & DOOR != 0 {
                cell = Some((
                    first.0.wrapping_add(2 * column) >> 1,
                    first.1.wrapping_add(2 * row) >> 1,
                ));
                break 'rows;
            }
        }
    }
    let (cx, cz) = cell.unwrap_or_else(|| {
        let (cx, cz) = yard.cell();
        (cx as u8, cz as u8)
    });
    let middle = WorldPos::new(((cx as u16) << 9) + 0x100, ((cz as u16) << 9) + 0x100);
    let (dx, dz) = middle.delta_to(front);
    let side = ((motion::bearing(dx, dz) & 0x7ff) + 0x100 & 0x600) >> 9;
    let (x, z) = match side {
        0 => (0x100, 0x1e0),
        1 => (0x1e0, 0x100),
        2 => (0x100, 0x20),
        _ => (0x20, 0x100),
    };
    Some(WorldPos::new(
        ((cx as u16) << 9) + x,
        ((cz as u16) << 9) + z,
    ))
}

/// Whether it is within [`THERE`] of where it goes, along both axes.
fn at_goal(thing: &Thing) -> bool {
    let Some(person) = thing.person else {
        return false;
    };
    let along = |a: u16, b: u16| (a as i16 as i32 - b as i16 as i32).abs();
    along(person.goal.x, thing.pos.x) < THERE && along(person.goal.z, thing.pos.z) < THERE
}

/// Whether the stage has just begun, which it no longer has after.
fn take_entered(thing: &mut Thing) -> bool {
    let Some(person) = thing.person.as_mut() else {
        return false;
    };
    std::mem::replace(&mut person.entered, false)
}

fn to_stage(thing: &mut Thing, to: u8) {
    if let Some(person) = thing.person.as_mut() {
        person.stage = to;
        person.entered = true;
    }
}

fn set_countdown(thing: &mut Thing, turns: i16) {
    if let Some(person) = thing.person.as_mut() {
        person.countdown = turns;
    }
}

/// Takes a turn off the countdown, and says what is left.
fn count_down(thing: &mut Thing) -> i16 {
    let Some(person) = thing.person.as_mut() else {
        return 0;
    };
    person.countdown -= 1;
    person.countdown
}
