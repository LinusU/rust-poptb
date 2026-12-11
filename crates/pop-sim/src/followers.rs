//! What a tribe's people do.
//!
//! A follower does what it is told ([`State::UNDER_ORDERS`]). With its
//! orders done it goes to the cell it is to rest in ([`State::TO_REST`])
//! and stands there at ease ([`State::AT_EASE`]): each one in a cell on a
//! spot of its own, looking about now and then.
//!
//! This is the original's, draw for draw, for followers alone in their
//! cells walking over open ground; see "Followers" in
//! `docs/original-engine.md` for what is left out.

use pop_world::person::{reach, stands_alone};
use pop_world::{
    BuildingKind, Order, Pass, PersonKind, SceneryKind, State, Thing, ThingClass, ThingId, World,
    WorldPos,
};

use crate::motion::{self, cosine, sine};
use crate::people::{cell_middle, default_state, face, go_to, settle};
use crate::{build, fetch, fights, groups, huts, rings, routes, site, wood};

/// Within this of where it means to rest, on both axes, one who stands
/// alone stays where it is.
const NEAR_ITS_REST: i32 = 0x238;
/// How close on both axes to its spot counts as being on it.
const ON_THE_SPOT: i32 = 0x30;
/// How near, each way, to where it is going one sent to lay wood down
/// must be to lay it down.
const LAYS_WOOD: i32 = 0x70;
/// Going to a spot nearer than this, it keeps facing as it did.
const A_FEW_STEPS: i32 = 0xd8;
/// How far it looks for a cell to rest in, and for a spot.
const REST_SIGHT: usize = 31;
const SPOT_SIGHT: usize = 16;
/// The spots of a cell.
const SPOTS: u8 = 6;
/// A cell is no place to stand about in if its corners differ by more.
const TOO_UNEVEN: i32 = 384;
/// Turns it stands on reaching its spot before it is at ease.
const SETTLING: i16 = 10;
/// Jolted this far from where it was going, it gives up being at ease.
const KNOCKED_AWAY: i32 = 0x238;
/// How far from its shaman, on both axes, it goes on watching her.
const WATCHING: i32 = 0x937;
/// Turns it watches her before looking whether she is still near.
const A_LOOK: i16 = 0x20;

/// The stages of being at ease.
mod stage {
    pub const CHOOSING: u8 = 0;
    pub const SETTING_OUT: u8 = 1;
    pub const WALKING: u8 = 2;
    pub const ARRIVING: u8 = 3;
    pub const SETTLING: u8 = 4;
    pub const STANDING: u8 = 5;
    pub const TURNING: u8 = 6;
    pub const LOOKING: u8 = 7;
    /// Where one who takes no spot stands instead.
    pub const ALONE: u8 = 8;
    pub const WATCHING: u8 = 9;
    pub const FIDGETING: u8 = 10;
}

fn near(a: WorldPos, b: WorldPos, reach: i32) -> bool {
    // Without regard for the map going round, as the original has it.
    let apart = |a: u16, b: u16| (a as i16 as i32 - b as i16 as i32).abs();
    apart(a.x, b.x) < reach && apart(a.z, b.z) < reach
}

fn same_cell(a: WorldPos, b: WorldPos) -> bool {
    (a.x ^ b.x) & 0xfe00 == 0 && (a.z ^ b.z) & 0xfe00 == 0
}

fn middle_of(cell: (u8, u8)) -> WorldPos {
    WorldPos::new((cell.0 as u16) << 9 | 0x100, (cell.1 as u16) << 9 | 0x100)
}

/// Where a spot is: in the middle of the cell for no spot or for one
/// alone in the cell, else on a circle round it that is wider the more
/// share the cell, the first spot straight along z.
fn spot_at(cell: (u8, u8), slot: u8, sharers: u8) -> WorldPos {
    const RADIUS: [i32; 9] = [0, 0, 80, 100, 120, 130, 140, 150, 160];
    let middle = middle_of(cell);
    if slot == 0 {
        return middle;
    }
    let sharers = if sharers == 0 { SPOTS } else { sharers.min(8) } as i32;
    // (The turn from one spot to the next is a whole number, so the
    // spots do not quite go all the way round.)
    let angle = (slot as i32 - 1) * (2048 / sharers);
    let radius = RADIUS[sharers as usize];
    middle.offset((sine(angle) * radius) >> 16, (cosine(angle) * radius) >> 16)
}

fn own_spot(thing: &Thing) -> Option<WorldPos> {
    let person = thing.person?;
    Some(spot_at(
        person.spot_cell,
        person.spot_slot,
        person.spot_sharers,
    ))
}

/// Whether a cell is one to stand about in (`0x4d55a0`): all land, not
/// the yard of a shape, no building standing on it (flag `0x200`), with
/// no scenery, building or boat in it (a vehicle whose flag 1 at
/// `0x5a794d`, a balloon's, is clear). (The original also keeps off
/// cells with someone at a certain task.)
fn cell_to_stand_in(world: &World, cell: (u8, u8)) -> bool {
    world.land.is_all_land(cell.0 as i32, cell.1 as i32)
        && !world.land.is_yard(cell.0 as i32, cell.1 as i32)
        && !world.land.standing(cell.0 as i32, cell.1 as i32)
        && !world
            .things
            .in_cell(cell.0 as usize, cell.1 as usize)
            .filter_map(|id| world.things.get(id))
            .any(|thing| {
                matches!(
                    thing.class,
                    ThingClass::Building(_)
                        | ThingClass::Scenery(SceneryKind::Tree(_) | SceneryKind::StoneHead)
                        | ThingClass::Vehicle(pop_world::VehicleKind::Boat)
                )
            })
}

/// Whether a spot of a cell can be stood on.
fn spot_to_stand_on(world: &World, spot: WorldPos) -> bool {
    world
        .land
        .spread((spot.x >> 9) as i32, (spot.z >> 9) as i32)
        <= TOO_UNEVEN
        && world.land.is_ground(spot)
}

/// The others who have a spot in a cell, the last to come first.
fn sharers<'a>(world: &'a World, cell: (u8, u8), but: ThingId) -> impl Iterator<Item = &'a Thing> {
    world
        .things
        .in_cell(cell.0 as usize, cell.1 as usize)
        .filter(move |&id| id != but)
        .filter_map(|id| world.things.get(id))
        .filter(move |other| {
            other
                .person
                .is_some_and(|person| person.has_spot && person.spot_cell == cell)
        })
}

/// Whether its spot is still good and nobody else has it.
fn spot_holds(world: &World, thing: &Thing) -> bool {
    let (Some(person), Some(spot)) = (thing.person, own_spot(thing)) else {
        return false;
    };
    cell_to_stand_in(world, person.spot_cell)
        && spot_to_stand_on(world, spot)
        && !sharers(world, person.spot_cell, thing.id).any(|other| {
            other
                .person
                .is_some_and(|other| other.spot_slot == person.spot_slot)
        })
}

/// Finds it a spot: the nearest cell to stand about in round where it
/// rests, the cell in front of it first, and the first of that cell's
/// spots that nobody has.
fn choose_spot(world: &World, thing: &mut Thing) -> bool {
    let (Some(person), Some(motion)) = (thing.person, thing.motion) else {
        return false;
    };
    let (cx, cz) = person.rest.cell();
    for (dx, dz) in rings::cells_from(motion.heading, 0, SPOT_SIGHT) {
        let cell = (
            (cx as i32 + dx).rem_euclid(128) as u8,
            (cz as i32 + dz).rem_euclid(128) as u8,
        );
        if !cell_to_stand_in(world, cell) {
            continue;
        }
        for slot in 1..=SPOTS {
            if !spot_to_stand_on(world, spot_at(cell, slot, 0)) {
                continue;
            }
            let mut there = 1;
            let mut taken = false;
            for other in sharers(world, cell, thing.id) {
                there += 1;
                if other.person.is_some_and(|other| other.spot_slot == slot) {
                    taken = true;
                    break;
                }
            }
            if !taken {
                let person = thing.person.as_mut().expect("checked above");
                person.spot_cell = cell;
                person.spot_slot = slot;
                person.spot_sharers = (there == 1) as u8;
                return true;
            }
        }
    }
    false
}

/// Has everyone with a spot in a cell agree on how many they are. If
/// someone had it wrong, the spots are counted through without gaps and
/// all are told to find their places again.
fn count_sharers(world: &mut World, me: &mut Thing, cell: (u8, u8)) {
    let there: Vec<ThingId> = world
        .things
        .in_cell(cell.0 as usize, cell.1 as usize)
        .filter(|&id| {
            let thing = if id == me.id {
                Some(&*me)
            } else {
                world.things.get(id)
            };
            thing.is_some_and(|thing| {
                !matches!(thing.class, ThingClass::Person(kind) if stands_alone(kind))
                    && thing.person.is_some_and(|person| {
                        person.has_spot && person.spot_slot != 0 && person.spot_cell == cell
                    })
            })
        })
        .collect();
    let count = there.len() as u8;
    let mut renumbered = [0u8; 16];
    let mut wrong = false;
    for &id in &there {
        let person = if id == me.id {
            me.person
        } else {
            world.things.get(id).and_then(|thing| thing.person)
        };
        let Some(person) = person else { continue };
        renumbered[person.spot_slot as usize] = person.spot_slot;
        wrong |= person.spot_sharers != count;
    }
    if !wrong {
        return;
    }
    let count = count.min(SPOTS);
    for slot in 1..=SPOTS as usize {
        if renumbered[slot] == 0 {
            for later in slot + 1..=SPOTS as usize {
                renumbered[later] = renumbered[later].wrapping_sub(1);
            }
        }
    }
    for (place, &id) in there.iter().enumerate() {
        let person = if id == me.id {
            me.person.as_mut()
        } else {
            world
                .things
                .get_mut(id)
                .and_then(|thing| thing.person.as_mut())
        };
        let Some(person) = person else { continue };
        person.respot = true;
        if place as u8 >= count {
            person.spot_slot = 0;
            person.spot_sharers = 0;
        } else {
            person.spot_slot = renumbered[person.spot_slot as usize] & 0xf;
            person.spot_sharers = count;
        }
    }
}

/// Going into a state that takes it away, a person gives up its spot,
/// and those it shared the cell with close up. (They do not when it only
/// goes back under orders with none in its queue, as when it is to fight
/// first.) One who stands alone has
/// none to give up.
pub(crate) fn leave_spot(world: &mut World, thing: &mut Thing, state: State) {
    let alone = matches!(thing.class, ThingClass::Person(kind) if stands_alone(kind));
    let Some(person) = thing.person.as_mut() else {
        return;
    };
    if alone || !person.has_spot || !state.leaves_spot() {
        return;
    }
    person.has_spot = false;
    let cell = person.spot_cell;
    // Only the queue is looked at, not an order before it (`0x4d47d0`).
    let queued = person.orders[person.at as usize % person.orders.len()].is_some();
    if state != State::UNDER_ORDERS || queued {
        count_sharers(world, thing, cell);
    }
}

/// Every eighth turn of hers a shaman has one of her people near her turn
/// and watch her: the first found standing at ease in the cells round
/// hers, gone through from the one at -x, +z round by +x, and her own
/// cell last.
pub fn draw_a_look(world: &mut World, shaman: &Thing) {
    const ROUND: [(i32, i32); 9] = [
        (-1, 1),
        (0, 1),
        (1, 1),
        (1, 0),
        (1, -1),
        (0, -1),
        (-1, -1),
        (-1, 0),
        (0, 0),
    ];
    if shaman.age & 7 != 0 {
        return;
    }
    let (cx, cz) = shaman.pos.cell();
    let watcher = ROUND.iter().find_map(|&(dx, dz)| {
        let (x, z) = (
            (cx as i32 + dx).rem_euclid(128) as usize,
            (cz as i32 + dz).rem_euclid(128) as usize,
        );
        world.things.in_cell(x, z).find(|&id| {
            world.things.get(id).is_some_and(|other| {
                id != shaman.id
                    && other.tribe == shaman.tribe
                    && matches!(other.class, ThingClass::Person(_))
                    && other.person.is_some_and(|person| {
                        person.state == State::AT_EASE
                            && matches!(
                                person.stage,
                                stage::STANDING | stage::LOOKING | stage::ALONE
                            )
                    })
            })
        })
    });
    let Some(watcher) = watcher.and_then(|id| world.things.get_mut(id)) else {
        return;
    };
    let (dx, dz) = watcher.pos.delta_to(shaman.pos);
    if let (Some(person), Some(motion)) = (watcher.person.as_mut(), watcher.motion.as_mut()) {
        person.stage = stage::WATCHING;
        person.entered = true;
        face(motion, motion::bearing(dx, dz));
    }
}

/// Cancels every order about a thing that is gone (`0x436db0`), early in
/// each turn: building a shape, say, that has been given up; and an
/// order to worship a stone head that sinks (in state 12).
pub fn cancel_orders(world: &mut World) {
    let gone: Vec<(ThingId, ThingId)> = world
        .things
        .iter()
        .filter_map(|thing| Some((thing.id, thing.person?)))
        .flat_map(|(id, person)| {
            person
                .orders
                .into_iter()
                .flatten()
                .map(move |order| (id, order))
        })
        .filter_map(|(id, order)| Some((id, (order, order.about()?))))
        .filter(|&(_, (order, about))| {
            world.things.get(about).is_none_or(|thing| {
                matches!(order, Order::Worship(_)) && thing.head.is_some_and(|head| head.sinking)
            })
        })
        .map(|(id, (_, about))| (id, about))
        .collect();
    for (id, about) in gone {
        if let Some(person) = world
            .things
            .get_mut(id)
            .and_then(|thing| thing.person.as_mut())
        {
            person.cancel_about(about);
        }
    }
}

/// One in a vehicle beginning an order, cancelled or not, has the
/// vehicle no longer taken to be sent home (`0x432df0`, flag `0x200` of
/// its `0x92`).
fn unsend_vehicle(world: &mut World, thing: &Thing) {
    if let Some(record) = thing
        .person
        .and_then(|person| person.vehicle)
        .and_then(|vehicle| world.things.get_mut(vehicle))
        .and_then(|vehicle| vehicle.vehicle.as_mut())
    {
        record.flags &= !pop_world::vehicle::flag::SENT;
    }
}

/// One that found no way as it began an order stops trying for now
/// (state 33, `0x432260`), its route given up (`0x4d9580`).
fn no_way(world: &mut World, thing: &mut Thing) -> Option<State> {
    if !thing.motion?.no_way {
        return None;
    }
    routes::give_up(&mut world.routes, thing);
    Some(crate::stuck::STUCK)
}

/// Where one stopped short of carrying out its order, cancelled or with
/// no way there, is to rest (`0x432590`), by the order's kind: for those
/// flagged `0x100` (a builder, or one sent to worship, to pray, to go for
/// a thing or to get out) where it was to rest anyway; for those flagged
/// `0x20` at the order's place (`0x4389c0`), or by the yard of a
/// building that stands there (`0x432520`); for the rest where it
/// stands, or by the building it stands in.
fn rest_when_stopped(world: &World, thing: &Thing, order: Order) -> Option<WorldPos> {
    let half = |(x, z): (u8, u8)| WorldPos::new(u16::from(x) << 8, u16::from(z) << 8);
    let place = match order {
        Order::Build(_)
        | Order::Dismantle(_)
        | Order::Worship(_)
        | Order::Pray(_)
        | Order::AttackThing(_)
        | Order::GetOut(_) => return None,
        Order::Walk(to) | Order::Patrol(to) | Order::LayWood(to) | Order::MakeSite(to) => to,
        Order::Fight { cell, .. } | Order::Attack { cell, .. } | Order::Guard { cell, .. } => {
            half(cell)
        }
        Order::Find(discovery) => world.things.get(discovery).map_or(thing.pos, |at| at.pos),
        _ => return Some(huts::rest_after(world, thing)),
    };
    Some(huts::rest_at(world, place))
}

/// Whether an order keeps one to its feet (flag `0x40000` of its kind's
/// row at `0x5a7dca`).
fn keeps_to_foot(order: Order) -> bool {
    matches!(order, Order::Guard { .. } | Order::Patrol(_))
}

/// What going into a state sets up, for the states of followers.
pub fn begin(world: &mut World, thing: &mut Thing, state: State) -> Option<State> {
    let ThingClass::Person(kind) = thing.class else {
        return None;
    };
    match state {
        State::UNDER_ORDERS => {
            let order = thing.person?.order()?;
            thing.person.as_mut()?.unbegun = false;
            // It has not yet found there is no way (`0x432260`).
            thing.motion.as_mut()?.no_way = false;
            let speed = world.rules.roll_speed_for(
                kind,
                thing.person.is_some_and(|person| person.bloodlust != 0),
                &mut world.random,
            );
            // It is no longer taken to be among a building's cells
            // (`0x4e9b40`).
            thing.motion.as_mut()?.among = false;
            // A cancelled order is not begun: it forgets what it knew of
            // going round things, its work and its task, and is let go on
            // its next turn (`0x432df0`).
            if thing.person?.order_cancelled() {
                let motion = thing.motion.as_mut()?;
                motion.speed = speed;
                motion.slows_to_stop = true;
                settle(motion);
                let person = thing.person.as_mut()?;
                person.settling = 0;
                person.stage = 0;
                person.entered = true;
                person.activity = 0;
                person.fresh = true;
                person.work = None;
                huts::leave_for_order(world, thing);
                unsend_vehicle(world, thing);
                return no_way(world, thing);
            }
            let motion = thing.motion.as_mut()?;
            motion.speed = speed;
            motion.slows_to_stop = true;
            motion.going_round = false;
            motion.re_aim = true;
            motion.detour = 0;
            motion.blocked = 0;
            let person = thing.person.as_mut()?;
            person.groups = order.walks_in_groups();
            person.keeps_to_foot = keeps_to_foot(order);
            person.until_group = groups::SETTLING;
            person.activity = 0;
            person.fresh = true;
            // (The same bit, `0x100` of `0x76`, is what a guard's turn
            // begins anew with, and `0xa9`, cleared, what it does, and
            // how far about him a preacher preaches.)
            person.guard.anew = true;
            person.guard.doing = 0;
            person.moving_up = 0;
            person.settling = 0;
            // Under orders it finds its way, but one sent to fight
            // (flag `0x1000` of the order's kind) only once it takes it
            // up.
            thing.motion.as_mut()?.finds_way = !matches!(
                order,
                Order::Fight { .. } | Order::Guard { .. } | Order::Attack { .. }
            );
            // Beginning to fetch wood, one lays down what it carries
            // (`0x4d58c0`), but for one just taken off fetching. Beginning
            // any order forgets that.
            if matches!(order, Order::Fetch(..)) && !thing.person?.had_fetch {
                crate::wood::lay_down(world, thing);
            }
            thing.person.as_mut()?.had_fetch = false;
            match order {
                Order::Walk(to)
                | Order::Patrol(to)
                | Order::Fetch(to, _)
                | Order::LayWood(to)
                | Order::Preach(to)
                | Order::PreachHere(to) => go_to(world, thing, to),
                Order::Build(shape)
                | Order::Enter(shape)
                | Order::Dismantle(shape)
                | Order::Board(shape, _)
                | Order::Worship(shape)
                | Order::Pray(shape)
                | Order::Follow(shape) => thing.person.as_mut()?.target = Some(shape),
                // Sent to go for a thing, it is to rest in the middle of
                // the thing's cell, or of the yard of a building there,
                // as the order begins (case 8 of `0x432df0`). A spy gone
                // after is found out.
                // Sent to find a discovery, it walks to it, to the yard
                // of a building on its cell (`0x432961`).
                Order::Find(discovery) => {
                    let at = world.things.get(discovery).map_or(thing.pos, |at| at.pos);
                    go_to(world, thing, huts::rest_at(world, at));
                }
                Order::AttackThing(target) => {
                    let at = world.things.get(target).map_or(thing.pos, |at| at.pos);
                    let rest = cell_middle(huts::rest_at(world, at));
                    if let Some(them) = world.things.get_mut(target) {
                        crate::people::unmask(them);
                    }
                    let person = thing.person.as_mut()?;
                    person.target = Some(target);
                    person.rest = rest;
                    person.spot_slot = 0;
                    person.spot_sharers = 0;
                }
                // Told to preach from a building, he is put at its front
                // there and then, as high as he was, and is counted
                // among those who follow the shaman, as the order to
                // follow her is (`0x432df0`).
                Order::PreachFrom(to) => {
                    if let Some(building) = huts::in_building(world, thing) {
                        if let Some((front, _)) =
                            crate::build::building_front_and_yard(world, building)
                        {
                            thing.pos = front;
                        }
                    }
                    if let Some(tribe) = thing.tribe {
                        let state = &mut world.tribes[tribe.index()];
                        state.followers += 1;
                        state.followers_changed = true;
                    }
                    go_to(world, thing, to);
                }
                // Told to follow the shaman, it is counted among those
                // who do (case 9 of `0x432df0`).
                Order::Escort(shaman) => {
                    let person = thing.person.as_mut()?;
                    person.target = Some(shaman);
                    person.stage = 0;
                    if let Some(tribe) = thing.tribe {
                        let state = &mut world.tribes[tribe.index()];
                        state.followers += 1;
                        state.followers_changed = true;
                    }
                }
                Order::Guard { .. } => crate::guard::begin(world, thing, order),
                // Sent to attack, it makes for the corner of the order's
                // cell (flag `0x800` of the order's kind, `0x432df0`).
                Order::Attack { cell: (x, z), .. } => {
                    let corner = WorldPos::new(((x & 0xfe) as u16) << 8, ((z & 0xfe) as u16) << 8);
                    go_to(world, thing, corner);
                }
                Order::MakeSite(_)
                | Order::Fight { .. }
                | Order::Disguise(_)
                | Order::Sabotage(_)
                | Order::GetOut(_) => {}
            }
            huts::leave_for_order(world, thing);
            unsend_vehicle(world, thing);
            no_way(world, thing)
        }
        State::TO_REST => {
            // In a vehicle it rests there (`0x4d6f90`).
            if thing.person?.vehicle.is_some() {
                return Some(State::IN_VEHICLE);
            }
            let rest = thing.person?.rest;
            if stands_alone(kind)
                && near(rest, thing.pos, NEAR_ITS_REST)
                && free_to_rest(world, cell_middle(thing.pos))
            {
                // One who stands alone rests where it is, if that is
                // near where it meant to.
                thing.motion.as_mut()?.speed = 0;
                thing.person.as_mut()?.rest = thing.pos;
            } else {
                // The nearest cell to where it means to rest that can be
                // stood about in.
                let (cx, cz) = rest.cell();
                let free = rings::cells(0, REST_SIGHT)
                    .map(|(dx, dz)| {
                        WorldPos::cell_center(
                            (cx as i32 + dx).rem_euclid(128) as usize,
                            (cz as i32 + dz).rem_euclid(128) as usize,
                        )
                    })
                    .find(|&middle| free_to_rest(world, middle));
                if let Some(free) = free {
                    thing.person.as_mut()?.rest = free;
                }
                let rest = thing.person?.rest;
                go_to(world, thing, rest);
            }
            // One that has gone into a building is inside it instead.
            if thing.person?.inside {
                return Some(State::INSIDE);
            }
            // A preacher is told to preach where he rests, his other
            // orders taken away, kept to it unless held for a task.
            if kind == PersonKind::Preacher {
                let person = thing.person.as_mut()?;
                person.give(Order::Preach(person.rest));
                person.kept = person.held == 0;
                settle(thing.motion.as_mut()?);
                return Some(default_state(world, kind));
            }
            // Already in the cell it is going to, and not fidgeting, it
            // is at ease at once.
            (thing.person?.fidgeting == 0 && same_cell(thing.pos, thing.person?.goal))
                .then_some(State::AT_EASE)
        }
        State::INSIDE => huts::begin_inside(world, thing),
        State::IN_VEHICLE => {
            thing.person.as_mut()?.has_spot = true;
            thing.motion.as_mut()?.speed = 0;
            routes::give_up(&mut world.routes, thing);
            None
        }
        State::MELEE | State::FIGHTING => {
            fights::begin(world, thing);
            None
        }
        // At ease, its route is given up (`0x4d7330`, `0x4ea460`).
        State::AT_EASE => {
            let person = thing.person.as_mut()?;
            person.has_spot = true;
            if stands_alone(kind) {
                person.stage = stage::ALONE;
                thing.motion.as_mut()?.speed = 0;
            }
            routes::give_up(&mut world.routes, thing);
            None
        }
        _ => None,
    }
}

/// Whether the cell a place is in is free to rest in (`0x518200`): on
/// land, none of its four quarters too steep, with no building.
pub(crate) fn free_to_rest(world: &World, at: WorldPos) -> bool {
    free_to_rest_on(world, at, false)
}

/// [`free_to_rest`], but with `shore` also a cell part land and part sea
/// (`0x518200` with 1).
pub(crate) fn free_to_rest_on(world: &World, at: WorldPos, shore: bool) -> bool {
    let (cx, cz) = at.cell();
    let corner = WorldPos::new(at.x & 0xfe00, at.z & 0xfe00);
    let land = if shore {
        world.land.land_corners(cx as i32, cz as i32) != 0
    } else {
        world.land.is_all_land(cx as i32, cz as i32)
    };
    land
        && [(0, 0), (256, 0), (0, 256), (256, 256)]
            .iter()
            .all(|&(dx, dz)| !world.land.is_too_steep(corner.offset(dx, dz), Pass::ANY))
        // Not where a building stands, or one is being built. (The
        // buildings a level begins with do not mark their cells yet,
        // so for them it is the building itself that is looked for.)
        && world.land.built(cx as i32, cz as i32).is_none()
        && !world
            .things
            .in_cell(cx, cz)
            .filter_map(|id| world.things.get(id))
            .any(|thing| matches!(thing.class, ThingClass::Building(_)))
}

/// What a follower does in a turn, after the walking step. Gives the
/// state it is to go into next, if any.
pub fn turn(world: &mut World, thing: &mut Thing) -> Option<State> {
    match thing.person?.state {
        State::UNDER_ORDERS => under_orders(world, thing),
        crate::stuck::STUCK => crate::stuck::turn(world, thing),
        State::TO_REST => {
            let (person, motion) = (thing.person?, thing.motion?);
            // Jolted, or held up on the way, it looks whether it can
            // still rest where it meant to, and if not starts over.
            if (motion.jolted() || (thing.age & 0xf == 0 && motion.going_round))
                && !free_to_rest(world, person.rest)
            {
                thing.person.as_mut()?.new_order = true;
            }
            // Not while it is still shown fidgeting.
            (person.fidgeting == 0 && same_cell(thing.pos, person.goal)).then_some(State::AT_EASE)
        }
        State::AT_EASE => at_ease(world, thing),
        State::MELEE | State::FIGHTING => fights::in_fight(world, thing),
        State::TO_CAST => crate::spells::going_to_cast(world, thing),
        State::CASTING => crate::spells::casting(world, thing),
        State::INSIDE => {
            huts::inside(world, thing);
            None
        }
        _ => None,
    }
}

/// How near a vehicle is to be to where one aboard walks.
const AFLOAT_NEAR: i32 = 0x160;

/// Whether one aboard a vehicle and sent to walk is there (`0x4336c0`):
/// the vehicle near its goal, taken to the middle of its cell for the
/// driver, or for a goal on a cell of the sea as last set up. `None` for
/// one not aboard.
fn afloat_at(world: &World, thing: &Thing) -> Option<bool> {
    let person = thing.person?;
    let vehicle = world.things.get(person.vehicle?)?;
    let driving = vehicle
        .vehicle
        .is_some_and(|record| record.aboard[0] == Some(thing.id));
    let (cx, cz) = person.goal.cell();
    let goal = if driving || world.land.is_set_up_sea(cx as i32, cz as i32) {
        cell_middle(person.goal)
    } else {
        person.goal
    };
    let (dx, dz) = vehicle.pos.delta_to(goal);
    Some(dx.abs() <= AFLOAT_NEAR && dz.abs() <= AFLOAT_NEAR)
}

/// A turn of doing what it was told.
fn under_orders(world: &mut World, thing: &mut Thing) -> Option<State> {
    let ThingClass::Person(kind) = thing.class else {
        return None;
    };
    // With nothing to do it goes to rest in the cell it is in, or by the
    // building it stands in.
    let Some(order) = thing.person?.order() else {
        let rest = cell_middle(huts::rest_after(world, thing));
        let person = thing.person.as_mut()?;
        person.rest = rest;
        person.spot_slot = 0;
        person.spot_sharers = 0;
        // With the game over it may celebrate instead (`0x4e32a0`).
        return Some(if crate::celebrate::joins(world, thing.tribe) {
            State::CELEBRATING
        } else {
            State::TO_REST
        });
    };
    let cancelled = thing.person?.order_cancelled();
    // One that found no way where the order sends it stops trying for
    // now (bit `0x10` of `0x13`): it is to rest as with the order
    // cancelled, but keeps the order, and with its route given up looks
    // for a way now and then (state 33, `0x4d9580`), unless past saving.
    if !cancelled && thing.motion?.no_way {
        if let Some(rest) = rest_when_stopped(world, thing, order) {
            let person = thing.person.as_mut()?;
            person.rest = cell_middle(rest);
            person.spot_slot = 0;
            person.spot_sharers = 0;
        }
        if crate::people::past_saving(thing.person?.state) {
            return None;
        }
        routes::give_up(&mut world.routes, thing);
        return Some(crate::stuck::STUCK);
    }
    // Every eighth turn of its age the order is asked again.
    if !cancelled && thing.age & 7 == 0 {
        thing.person.as_mut()?.keeps_to_foot = keeps_to_foot(order);
    }
    let (place, done) = match order {
        // A cancelled one is done with.
        _ if cancelled => (rest_when_stopped(world, thing, order), true),
        // Whether it is there yet is only looked at every fourth turn.
        // Done, it rests where it was sent, or by the yard of a building
        // that stands there (flag `0x20` of the kind, `0x432520`).
        // Patrolling, it walks so too, and there the first glimmer in
        // the cell counts its turns afresh.
        Order::Walk(to) | Order::Patrol(to) => {
            let there = thing.age & 3 == 0
                && match afloat_at(world, thing).filter(|_| matches!(order, Order::Walk(_))) {
                    Some(there) => there,
                    None => {
                        let (dx, dz) = thing.pos.delta_to(to);
                        dx.abs() < reach(kind) && dz.abs() < reach(kind)
                    }
                };
            if there && matches!(order, Order::Patrol(_)) {
                crate::glimmer::patrolled(world, thing.pos);
            }
            (Some(huts::rest_at(world, to)), there)
        }
        Order::MakeSite(at) => (Some(huts::rest_at(world, at)), site::make(world, thing, at)),
        // On an even turn, near enough to where it is going, it lays its
        // wood down and is done (`0x432590`); it rests as after a walk.
        Order::LayWood(to) => {
            let goal = thing.person?.goal;
            let (dx, dz) = thing.pos.delta_to(goal);
            let there = thing.age & 1 == 0 && dx.abs() < LAYS_WOOD && dz.abs() < LAYS_WOOD;
            if there {
                crate::wood::lay_down(world, thing);
            }
            (Some(huts::rest_at(world, to)), there)
        }
        // Where a builder rests afterwards is settled as it builds.
        Order::Build(shape) => (None, build::work(world, thing, shape)),
        // Where one dismantling rests is settled as it begins.
        Order::Dismantle(building) => (None, crate::dismantle::turn(world, thing, building)),
        // Done, it rests where it stands, or by the building it stands
        // in.
        Order::Fetch(at, _) => {
            let done = fetch::turn(world, thing, at);
            (done.then(|| huts::rest_after(world, thing)), done)
        }
        // Done, it rests where it stands, or by the building it is in.
        Order::Enter(building) => {
            let done = huts::go_in(world, thing, building);
            (done.then(|| huts::rest_after(world, thing)), done)
        }
        // It gets out there and then, and rests where it lands, or by the
        // yard of a building there (flag `0x100` of the kind, `0x435550`).
        Order::GetOut(to) => (crate::vehicles::get_out_toward(world, thing, to), true),
        // Done, it rests where it stands, or by the building it stands
        // in.
        Order::Board(vehicle, cell) => {
            let done = crate::vehicles::board_order(world, thing, vehicle, cell);
            (done.then(|| huts::rest_after(world, thing)), done)
        }
        // Done, it rests where the order said (flag `0x100` of the
        // kind).
        Order::Worship(head) => (None, crate::heads::worship(world, thing, head)),
        Order::Pray(_) => (None, crate::vaults::pray(world, thing)),
        // Done once the discovery is found (its `0x7a` set), it rests in
        // the cell of the place (flag `0x20` of the kind).
        Order::Find(discovery) => {
            let at = world.things.get(discovery).map(|at| at.pos);
            let found = world
                .things
                .get(discovery)
                .and_then(|it| it.discovery)
                .is_none_or(|record| record.until_given != 0);
            (at.map(|at| huts::rest_at(world, at)), found)
        }
        // Done, he rests where he stands, or by the building he stands
        // in.
        Order::Preach(at) | Order::PreachFrom(at) | Order::PreachHere(at) => {
            let here = matches!(order, Order::PreachHere(_));
            let done = crate::preach::preach(world, thing, at, here);
            (done.then(|| huts::rest_after(world, thing)), done)
        }
        // A spy disguises itself there and then, and rests where it
        // stands, or by the building it stands in (`0x432590`).
        // (In a vehicle, the vehicle is shown as the tribe's too: not
        // ported.)
        Order::Disguise(tribe) => {
            crate::people::disguise(world, thing, tribe);
            (Some(huts::rest_after(world, thing)), true)
        }
        // Done, it rests where it stands, or by the building it stands
        // in.
        Order::Sabotage(at) => {
            let done = crate::sabotage::turn(world, thing, at);
            (done.then(|| huts::rest_after(world, thing)), done)
        }
        // Done, it rests in the cell it was sent to, or by the yard of a
        // building that stands there (flag `0x20` of the kind).
        // A guard is never done.
        Order::Guard { .. } => (None, crate::guard::order_turn(world, thing, order)),
        Order::Fight { cell: (x, z), .. } | Order::Attack { cell: (x, z), .. } => {
            let done = fights::order_turn(world, thing, order);
            let at = WorldPos::new((x as u16) << 8, (z as u16) << 8);
            (done.then(|| huts::rest_at(world, at)), done)
        }
        Order::AttackThing(_) => {
            let done = fights::order_turn(world, thing, order);
            (done.then(|| huts::rest_after(world, thing)), done)
        }
        // Done, it rests where it stands, or by the building it stands
        // in.
        Order::Escort(shaman) => {
            let done = crate::escort::keep_up(world, thing, shaman);
            (done.then(|| huts::rest_after(world, thing)), done)
        }
        Order::Follow(target) => {
            let done = crate::follow::turn(world, thing, target);
            (done.then(|| huts::rest_after(world, thing)), done)
        }
    };
    // One whose order was cancelled does not look for company first.
    if thing.person?.groups && !cancelled {
        groups::seek(world, thing);
    }
    if !done {
        return None;
    }
    // With the order done it is no longer kept for work, it is in no
    // group any more, and it rests in the cell it was sent to
    // (`0x432590`, `0x4366b0`).
    if let Some(person) = thing.person.as_mut() {
        person.kept = false;
    }
    groups::leave(thing, &world.rules, &mut world.random);
    // An order let go takes with it what it came to know of (`0x4364d0`).
    if let Some(Order::Fetch(_, Some(marker))) = thing.person?.order() {
        world.things.remove(marker);
    }
    let person = thing.person.as_mut()?;
    let mut more = person.next_order();
    // With none left, one told to fight before its queue goes back to
    // the building it was at.
    if !more {
        more = come_back(world, thing);
    }
    let person = thing.person.as_mut()?;
    if let Some(rest) = place {
        person.rest = cell_middle(rest);
        person.spot_slot = 0;
        person.spot_sharers = 0;
    }
    // With another order in its queue it begins that there and then,
    // and stays under orders.
    // It forgets what it knew of going round things, and its work, and
    // the order's first stage is just begun (`0x432df0`).
    // (Begun so, and not by going into the state, `0x432260`, what it
    // was settling to is kept.)
    if more {
        person.stage = 0;
        person.entered = true;
        person.work = None;
        let settling = person.settling;
        if let Some(motion) = thing.motion.as_mut() {
            settle(motion);
        }
        let state = begin(world, thing, State::UNDER_ORDERS);
        if let Some(person) = thing.person.as_mut() {
            person.settling = settling;
        }
        return state;
    }
    // With the game over it may celebrate instead.
    Some(if crate::celebrate::joins(world, thing.tribe) {
        State::CELEBRATING
    } else {
        State::TO_REST
    })
}

/// One whose orders have run out and who was told to fight before its
/// queue looks at the half cell it was in then (`0x43d0e0`): where a
/// building of its tribe's stands there, other than one it is in, it is
/// told, by the game, to go into it if it is finished, or to help build
/// it if not, if its kind may. It forgets the half cell either way. Says
/// whether it was told. (One that came out of a vehicle is first sent
/// back into it, `0x43d2f0`; not ported.)
fn come_back(world: &mut World, thing: &mut Thing) -> bool {
    let ThingClass::Person(kind) = thing.class else {
        return false;
    };
    let Some(person) = thing.person.as_mut() else {
        return false;
    };
    let came_from = std::mem::take(&mut person.came_from_cell);
    if came_from == 0 {
        return false;
    }
    let (person, half) = (*person, came_from - 1);
    let (cx, cz) = ((half & 0xfe) as i32 >> 1, (half >> 9) as i32);
    let Some(id) = world.land.taken_by(cx, cz) else {
        return false;
    };
    let Some(building) = world.things.get(id) else {
        return false;
    };
    let in_it = building
        .building
        .is_some_and(|record| record.inside.contains(&Some(thing.id)));
    if building.tribe != thing.tribe || person.inside && in_it {
        return false;
    }
    let finished = world.land.built(cx, cz).is_some()
        && building.building.is_some_and(|record| !record.under_way);
    // Who may take each (the order kinds' table at `0x5a7dc4`): anyone
    // but a wild man or the angel of death may go in, ghosts too; only a
    // brave, and no ghost, builds.
    let (order, may) = if finished {
        (
            Order::Enter(id),
            !matches!(kind, PersonKind::Wild | PersonKind::AngelOfDeath),
        )
    } else {
        (Order::Build(id), kind == PersonKind::Brave && !person.ghost)
    };
    if !may {
        return false;
    }
    let order = crate::dismantle::meant(world, order);
    let person = thing.person.as_mut().unwrap();
    person.queue(0, order);
    person.at = 0;
    true
}

/// A turn of standing at ease.
fn at_ease(world: &mut World, thing: &mut Thing) -> Option<State> {
    let ThingClass::Person(kind) = thing.class else {
        return None;
    };
    let age = thing.age;
    let person = thing.person.as_mut()?;
    // A ghost does not grow idle (`0x4d73fe`), nor one held to a task.
    if !person.ghost && person.held == 0 {
        person.idle = person.idle.wrapping_add(1);
    }
    let motion = thing.motion?;
    // Jolted, it does nothing this turn, and if that took it far from
    // where it was going it is no longer at ease.
    if motion.jolted() {
        return (!near(thing.pos, person.goal, KNOCKED_AWAY)).then_some(person.came_from);
    }

    if person.stage == stage::CHOOSING {
        if person.spot_slot != 0 && spot_holds(world, thing) {
            thing.person.as_mut()?.stage = stage::SETTING_OUT;
        } else if choose_spot(world, thing) {
            let there = near(own_spot(thing)?, thing.pos, ON_THE_SPOT);
            thing.person.as_mut()?.stage = if there {
                stage::ARRIVING
            } else {
                stage::SETTING_OUT
            };
        } else {
            // Nowhere to stand: it waits a while where it is.
            return Some(State::WAITING);
        }
    }
    let mut busy = false;
    if thing.person?.stage == stage::SETTING_OUT {
        let spot = own_spot(thing)?;
        thing.person.as_mut()?.stage = stage::WALKING;
        let speed = world.rules.roll_speed_for(
            kind,
            thing.person.is_some_and(|person| person.bloodlust != 0),
            &mut world.random,
        );
        let pos = thing.pos;
        let motion = thing.motion.as_mut()?;
        motion.turns_at_once = true;
        motion.slows_to_stop = true;
        motion.speed = speed;
        motion.facing_held = near(spot, pos, A_FEW_STEPS);
        go_to(world, thing, spot);
    }
    if thing.person?.stage == stage::WALKING {
        busy = true;
        let next = if !spot_holds(world, thing) {
            stage::CHOOSING
        } else if near(own_spot(thing)?, thing.pos, ON_THE_SPOT) {
            stage::ARRIVING
        } else {
            stage::WALKING
        };
        thing.person.as_mut()?.stage = next;
        if next != stage::WALKING {
            let motion = thing.motion.as_mut()?;
            if let pop_world::Aim::Facing(_) = motion.aim {
                motion.aim = pop_world::Aim::Facing(motion.heading);
            }
            thing.angle = shown(motion.heading, motion.faces_backwards);
            motion.facing_held = false;
            motion.turns_at_once = false;
            motion.slows_to_stop = false;
        }
    }
    match thing.person?.stage {
        stage::ARRIVING | stage::SETTLING => {
            if thing.person?.stage == stage::ARRIVING {
                // Put exactly on its spot, and if it knows it shares the
                // cell, turned to the middle of it.
                let spot = own_spot(thing)?;
                let person = thing.person.as_mut()?;
                person.stage = stage::SETTLING;
                person.countdown = SETTLING;
                let (cell, in_a_ring) = (person.spot_cell, person.spot_sharers >= 2);
                thing.pos = spot;
                thing.height = world.land.height_at(spot);
                thing.motion.as_mut()?.speed = 0;
                if in_a_ring {
                    go_to(world, thing, middle_of(cell));
                    let motion = thing.motion?;
                    thing.angle = shown(motion.heading, motion.faces_backwards);
                }
            }
            busy = true;
            let person = thing.person.as_mut()?;
            person.countdown -= 1;
            if person.countdown == 0 {
                person.entered = true;
                person.stage = stage::STANDING;
                let cell = person.spot_cell;
                // Settled, it puts down the wood it carries.
                wood::lay_down(world, thing);
                count_sharers(world, thing, cell);
            }
        }
        stage::STANDING => {
            busy = true;
            let person = thing.person.as_mut()?;
            person.entered = false;
            // Now and then it looks to one side, and less often fidgets.
            if age & 0x1f == 0 {
                if world.random.next() & 0x1f >= 0x13 {
                    person.stage = stage::TURNING;
                    person.entered = true;
                }
                if world.random.next() & 0x3f >= 0x3d {
                    person.stage = stage::FIDGETING;
                    person.entered = true;
                }
            }
        }
        stage::TURNING | stage::LOOKING => {
            busy = true;
            let (person, motion) = (thing.person.as_mut()?, thing.motion.as_mut()?);
            if person.stage == stage::TURNING {
                person.stage = stage::LOOKING;
                let turns = (world.random.next() % 0x1c) as i16 + 4;
                person.countdown = turns;
                let side = if turns & 1 == 0 { -0x300 } else { 0x300 };
                face(motion, (motion.heading + side) & 0x7ff);
                motion.turns_at_once = true;
            }
            person.countdown -= 1;
            if person.countdown == 0 {
                person.stage = stage::STANDING;
                person.entered = true;
                let cell = person.spot_cell;
                motion.turns_at_once = false;
                go_to(world, thing, middle_of(cell));
            }
        }
        stage::WATCHING => {
            let shaman = thing
                .tribe
                .and_then(|tribe| crate::spells::shaman(world, tribe))
                .and_then(|id| world.things.get(id))
                .map(|shaman| shaman.pos);
            let pos = thing.pos;
            let (person, motion) = (thing.person.as_mut()?, thing.motion.as_mut()?);
            if person.entered {
                person.entered = false;
                person.countdown = A_LOOK;
            }
            if age & 3 == 0
                && let Some(shaman) = shaman
            {
                let (dx, dz) = pos.delta_to(shaman);
                face(motion, motion::bearing(dx, dz));
            }
            person.countdown -= 1;
            if person.countdown == 0 {
                let still_near = shaman.is_some_and(|shaman| {
                    let apart = |a: u16, b: u16| (a as i16 as i32 - b as i16 as i32).abs();
                    apart(shaman.x, pos.x) <= WATCHING && apart(shaman.z, pos.z) <= WATCHING
                });
                if still_near {
                    person.countdown = A_LOOK;
                } else {
                    person.stage = stage::STANDING;
                    person.entered = true;
                }
            }
        }
        stage::ALONE => {
            let person = thing.person.as_mut()?;
            if person.entered {
                person.entered = false;
                thing.motion.as_mut()?.speed = 0;
                wood::lay_down(world, thing);
            }
        }
        stage::FIDGETING => {
            let person = thing.person.as_mut()?;
            if person.entered {
                person.entered = false;
                // A warrior or a firewarrior only fidgets when it knows
                // of nobody else in its cell.
                let fidgets = match kind {
                    PersonKind::Brave => true,
                    PersonKind::Warrior | PersonKind::Firewarrior => person.spot_sharers <= 1,
                    _ => false,
                };
                if fidgets {
                    person.countdown = world.rules.fidget[kind as usize] + 1;
                } else if !matches!(kind, PersonKind::Warrior | PersonKind::Firewarrior) {
                    person.countdown = 0;
                }
            }
            person.countdown -= 1;
            if person.countdown < 1 {
                person.countdown = 0;
                person.stage = stage::STANDING;
                person.entered = true;
            }
        }
        _ => {}
    }
    let person = thing.person.as_mut()?;
    if busy && age & 3 == 0 && person.respot {
        person.stage = stage::SETTING_OUT;
        person.respot = false;
    }
    None
}

/// How long one stands idle before it looks for something to do, and
/// what its count of idle turns is put back to when it finds nothing.
const BORED: u16 = 0x100;
const STILL_BORED: u16 = 0x80;
/// How far, in cells, a building site may be for a brave standing idle
/// to join it of its own accord: for a human player's tribe, and for the
/// computer's.
const JOINS_WITHIN: i32 = 0x10;
const COMPUTER_JOINS_WITHIN: i32 = 0x30;
/// Who plays a tribe: the computer.
const COMPUTER: u8 = 1;

/// At the end of its turn, a follower of a tribe who has stood idle long
/// enough looks for something to do (`0x4d9bd0`): a brave for a building
/// site of its tribe's to work on, which it is then sent to as if its
/// player had sent it, kept for it (bit 1 of `0x14`). Finding nothing,
/// it looks again 128 turns on. A
/// shaman does not look, nor a spy of a human player's tribe.
///
/// One sent back towards its tribe (flag `0x40000` at `0x10`) first walks
/// back, if it is far. One of a computer player's people last looks for
/// a hut of its tribe's to go into, and is sent into it the same way.
pub(crate) fn look_for_work(world: &mut World, thing: &mut Thing) {
    let (ThingClass::Person(kind), Some(tribe), Some(person)) =
        (thing.class, thing.tribe, thing.person)
    else {
        return;
    };
    let unoccupied = matches!(
        person.state,
        State::WAITING | State::STROLLING | State(13) | State::TO_REST | State(18) | State::AT_EASE
    );
    if kind == PersonKind::Shaman || !unoccupied || person.idle < BORED {
        return;
    }
    let computer = world.tribes[tribe.index()].player == COMPUTER;
    if kind == PersonKind::Spy && !computer {
        return;
    }
    if person.go_back {
        if let Some(person) = thing.person.as_mut() {
            person.go_back = false;
        }
        if let Some(to) = way_back(world, thing, tribe) {
            groups::leave(thing, &world.rules, &mut world.random);
            if let Some(person) = thing.person.as_mut() {
                person.kept = true;
                person.give(Order::Walk(to));
                person.new_order = true;
            }
            return;
        }
    }
    if kind == PersonKind::Brave
        && let Some(site) = site_to_join(world, thing, tribe, computer)
    {
        groups::leave(thing, &world.rules, &mut world.random);
        if let Some(person) = thing.person.as_mut() {
            person.kept = true;
            person.give(Order::Build(site));
            person.new_order = true;
        }
        return;
    }
    if computer && let Some(home) = home_to_go_into(world, thing, tribe) {
        groups::leave(thing, &world.rules, &mut world.random);
        if let Some(person) = thing.person.as_mut() {
            person.kept = true;
            person.give(Order::Enter(home));
            person.new_order = true;
        }
        return;
    }
    if let Some(person) = thing.person.as_mut() {
        person.idle = STILL_BORED;
    }
}

/// How far, in cells, a hut may be for one of a computer player's people
/// standing idle to go into it: 16, squared.
const GOES_IN_WITHIN: i32 = 0x100;

/// The hut of a computer player's that one of its people standing idle
/// goes into (`0x4d9bd0`, `0x43b180`): the first of its tribe's buildings
/// that is a hut (one its people count as at home in, flag `0x20` of the
/// row at `0x5a7270`, but a guard tower), finished, with room in it (by
/// the row at `0x5a7248`), within [`GOES_IN_WITHIN`] (in whole cells each
/// way, the short way round, squared and added, `0x49c720`).
fn home_to_go_into(world: &World, thing: &Thing, tribe: pop_world::Tribe) -> Option<ThingId> {
    let half = |at: u16| ((at >> 8) as u8) & 0xfe;
    let apart = |a: u8, b: u8| {
        let d = (a as i32 - b as i32).abs();
        let d = if d >= 0x81 { 0x100 - d } else { d };
        (d >> 1) * (d >> 1)
    };
    let (x, z) = (half(thing.pos.x), half(thing.pos.z));
    crate::ideas::buildings_of(world, tribe)
        .into_iter()
        .find(|building| {
            let ThingClass::Building(kind) = building.class else {
                return false;
            };
            let Some(holds) = crate::busy::home(kind) else {
                return false;
            };
            let Some(record) = building.building else {
                return false;
            };
            kind != BuildingKind::GuardTower
                && !record.under_way
                && record.people_inside() < holds as usize
                && apart(x, half(building.pos.x)) + apart(z, half(building.pos.z)) <= GOES_IN_WITHIN
        })
        .map(|building| building.id)
}

/// How far from its tribe one sent back must be for it to walk back:
/// 16 cells, squared.
const FAR_FROM_HOME: i32 = 0x100;

/// Where one sent back towards its tribe walks to (`0x4d9f00`): with a
/// guard tower of its tribe's finished (`0xb85`), the yard of the
/// nearest of its towers (the first of equals, finished or not); else the
/// corner of the half cell of the tribe's reincarnation site. It walks
/// there only if that is 16 cells away or more (each way the short way
/// round, in whole cells, `0x49c720`).
fn way_back(world: &World, thing: &Thing, tribe: pop_world::Tribe) -> Option<WorldPos> {
    let half = |at: u16| ((at >> 8) as u8) & 0xfe;
    let apart = |a: u8, b: u8| {
        let d = (a as i32 - b as i32).abs();
        let d = if d >= 0x81 { 0x100 - d } else { d };
        (d >> 1) * (d >> 1)
    };
    let (x, z) = (half(thing.pos.x), half(thing.pos.z));
    let far = |at: WorldPos| apart(x, half(at.x)) + apart(z, half(at.z));
    let tower = BuildingKind::GuardTower;
    let towers = world.tribes[tribe.index()].finished[tower.number() as usize] != 0;
    let nearest = towers
        .then(|| {
            crate::ideas::buildings_of(world, tribe)
                .into_iter()
                .filter(|building| building.class == ThingClass::Building(tower))
                .fold(None::<(i32, ThingId)>, |best, building| {
                    let d = far(building.pos);
                    match best {
                        Some((least, _)) if least <= d => best,
                        _ => Some((d, building.id)),
                    }
                })
        })
        .flatten();
    let to = match nearest.and_then(|(_, id)| crate::build::building_yard(world, id)) {
        Some(yard) => yard,
        None => world.tribes[tribe.index()].site,
    };
    let to = WorldPos::new((half(to.x) as u16) << 8, (half(to.z) as u16) << 8);
    (far(to) >= FAR_FROM_HOME).then_some(to)
}

/// The building site of a tribe's that one of its braves standing idle
/// would join: the newest within reach that has fewer workers than its
/// kind lets one join, and whose building, if it has one, is still
/// under way. Those on their way to it are not counted as its workers.
fn site_to_join(
    world: &World,
    thing: &Thing,
    tribe: pop_world::Tribe,
    computer: bool,
) -> Option<ThingId> {
    let reach = if computer {
        COMPUTER_JOINS_WITHIN
    } else {
        JOINS_WITHIN
    };
    let (cx, cz) = thing.pos.cell();
    let apart = |a: usize, b: usize| {
        let d = a.abs_diff(b) as i32;
        d.min(128 - d)
    };
    world.things.turn_order().into_iter().find(|&id| {
        let Some(site) = world.things.get(id) else {
            return false;
        };
        let Some(shape) = site.shape else {
            return false;
        };
        if site.tribe != Some(tribe)
            || shape.worker_count >= shape.kind.plan().joined_below
            || shape
                .building
                .and_then(|building| world.things.get(building)?.building)
                .is_some_and(|building| !building.under_way)
        {
            return false;
        }
        let (x, z) = site.pos.cell();
        let (dx, dz) = (apart(cx, x), apart(cz, z));
        dx * dx + dz * dz <= reach * reach
    })
}

/// The angle a person is shown at for a heading.
fn shown(heading: i32, backwards: bool) -> i32 {
    if backwards {
        (heading + 0x400) & 0x7ff
    } else {
        heading
    }
}
