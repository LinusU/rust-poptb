//! What the guard towers watch (`0x502090`): a tower with someone inside
//! watches the cells round it, as far as that one sees and further the
//! higher the tower stands. The player hears an alarm while one of
//! another tribe is where its towers watch (`0x4da2a0`, `0x4f0e00`), and
//! a spy disguised as a tribe whose tower has a spy inside is found out
//! where that tower watches.

use pop_world::person::{Order, State};
use pop_world::{BuildingKind, PersonKind, Thing, ThingClass, ThingId, Tribe, Watch, World};

use crate::rings;

/// The alarm of someone where the player's towers watch.
const INTRUDER: u16 = 0x23;
/// The turns the alarm is kept after the last time someone was seen.
const KEPT: i32 = 0x60;
/// The player, the tribe at this machine.
const PLAYER: Tribe = Tribe::Blue;

/// Marks again the cells every manned tower watches (`0x502090`, after
/// the census). The original does it only for the tribes one of whose
/// towers someone went into or out of, or that was pulled down
/// (`0x96eace`); every turn comes to the same, but for a tower's height
/// changing in between.
pub(crate) fn mark(world: &mut World) {
    let mut watch = std::mem::take(&mut world.watch);
    watch.by.fill(0);
    watch.spies.fill(0);
    watch.warriors.fill(0);
    for tower in world.things() {
        let (ThingClass::Building(BuildingKind::GuardTower), Some(tribe), Some(record)) =
            (tower.class, tower.tribe, tower.building)
        else {
            continue;
        };
        // Only the first place counts (`0x5a7378`, 1).
        let Some(inside) = record.inside[0].and_then(|id| world.things.get(id)) else {
            continue;
        };
        let ThingClass::Person(kind) = inside.class else {
            continue;
        };
        let reach = reach(world, tower, kind);
        if reach <= 0 {
            continue;
        }
        let bit = 1 << tribe.index();
        let spy = if kind == PersonKind::Spy { bit } else { 0 };
        let warrior = if kind == PersonKind::Warrior { bit } else { 0 };
        let (cx, cz) = tower.pos.cell();
        for (dx, dz) in rings::cells(0, reach as usize) {
            let cell = Watch::at((
                (cx as i32 + dx).rem_euclid(128) as usize,
                (cz as i32 + dz).rem_euclid(128) as usize,
            ));
            watch.by[cell] |= bit;
            watch.spies[cell] |= spy;
            watch.warriors[cell] |= warrior;
        }
    }
    world.watch = watch;
}

/// How many rings a tower watches with one of a kind inside (`0x40b450`):
/// the kind's own, and that much more for every 2048 of the tower's
/// height.
fn reach(world: &World, tower: &Thing, kind: PersonKind) -> i32 {
    let sees = world.rules.watches[kind as usize];
    let higher = tower.height as i32 * 64 * 50 / 100;
    sees + ((higher * sees) >> 16)
}

/// At the end of a person's turn, on every 16th turn of its own
/// (`0x4da2a0`): one of a tribe neither the player's nor allied to it,
/// where the player's towers watch, sets off the alarm, unless it is a
/// spy disguised as the player's own that no spy of the player's watches,
/// or it is listening to a preacher, fighting, or set on by enough. Then
/// a spy disguised as a tribe whose tower with a spy inside watches where
/// it is, if not invisible, is found out.
pub(crate) fn seen(world: &mut World, thing: &mut Thing) {
    let (ThingClass::Person(kind), Some(tribe), Some(person)) =
        (thing.class, thing.tribe, thing.person)
    else {
        return;
    };
    if thing.age & 0xf != 0 {
        return;
    }
    let cell = thing.pos.cell();
    let at = Watch::at(cell);
    if world.watch.intruder != Some(thing.id) {
        if person.state == State(23) {
            return;
        }
        let watched = world.watch.by[at] & 1 << PLAYER.index() != 0;
        if tribe != PLAYER
            && watched
            && !matches!(person.state, State::MELEE | State::FIGHTING)
            && !world.allied(PLAYER, Some(tribe))
        {
            let disguise = person.disguise;
            let as_player = kind == PersonKind::Spy
                && disguise & 0x3f == 0
                && (disguise >> 6) as usize == PLAYER.index();
            let unmasked = !as_player || world.watch.spies[at] & 1 << PLAYER.index() != 0;
            if unmasked && !person.beset {
                world.watch.intruder = Some(thing.id);
                world.watch.intruder_kept = KEPT;
                world.watch.intruder_cell = Some(cell);
            }
        }
    }
    found_out(world, thing, tribe, at);
}

/// A spy is found out where a tower of the tribe it is disguised as, with
/// a spy inside, watches (`0x4da45a`).
fn found_out(world: &World, thing: &mut Thing, tribe: Tribe, at: usize) {
    if thing.class != ThingClass::Person(PersonKind::Spy)
        || world.watch.by[at] & !(1 << tribe.index()) & 0xf == 0
    {
        return;
    }
    let Some(person) = thing.person.as_mut() else {
        return;
    };
    for watcher in 0..Tribe::ALL.len() {
        if world.watch.spies[at] & 1 << watcher == 0 {
            continue;
        }
        let looks = if person.disguise & 0x3f != 0 {
            tribe.index()
        } else {
            (person.disguise >> 6) as usize
        };
        if looks == watcher && person.invisible == 0 {
            person.disguise = (tribe.index() as u8) << 6;
        }
    }
}

/// The alarm (`0x4f0e00`, after the towers are marked): forgotten once
/// the one seen is gone, dying, fighting or listening to a preacher, or
/// after [`KEPT`] turns; while kept, heard every 32nd turn, or four times
/// in 32 turns where a warrior of the player's watches its cell.
pub(crate) fn alarm(world: &mut World) {
    let turn = world.tick + 1;
    let watch = &mut world.watch;
    if let Some(id) = watch.intruder {
        let gone = world.things.get(id).is_none_or(|thing| {
            thing.person.is_some_and(|person| {
                matches!(person.state, State(23) | State::MELEE | State::FIGHTING)
            })
        });
        if gone {
            forget(watch);
        }
    }
    if watch.intruder_kept != 0 {
        watch.intruder_kept -= 1;
        if watch.intruder_kept <= 0 {
            forget(watch);
        }
    }
    let Some(cell) = watch.intruder_cell else {
        return;
    };
    let warrior = watch.warriors[Watch::at(cell)] & 1 << PLAYER.index() != 0;
    let heard = if warrior {
        (0..4).any(|quarter| (turn + 4 * quarter) & 0x1f == 0)
    } else {
        turn & 0x1f == 0
    };
    if heard {
        crate::sounds::everywhere(world, INTRUDER);
    }
}

/// The alarm is forgotten (`0x4f0de0`).
fn forget(watch: &mut Watch) {
    watch.intruder = None;
    watch.intruder_cell = None;
    watch.intruder_kept = 0;
}

/// The tribe's guard towers call their people to arms (packet `0x7c`,
/// `0x40bce0`, each of its buildings in turn by `0x40bd20`).
pub(crate) fn call_to_arms(world: &mut World, tribe: Tribe) {
    let towers: Vec<_> = world
        .things()
        .filter(|thing| {
            thing.tribe == Some(tribe)
                && thing.class == ThingClass::Building(BuildingKind::GuardTower)
        })
        .map(|thing| thing.id)
        .collect();
    for tower in towers {
        call_from(world, tribe, tower);
    }
}

/// The order kinds one under orders keeps to when its tower calls (flag
/// `0x80` of the kind's row at `0x5a7dcc`): fighting, worshipping and
/// preaching.
fn keeps_to(order: Order) -> bool {
    matches!(
        order,
        Order::Attack { .. }
            | Order::Fight { .. }
            | Order::Worship(_)
            | Order::AttackThing(_)
            | Order::PreachFrom(_)
            | Order::PreachHere(_)
            | Order::Pray(_)
    )
}

/// A guard tower with a warrior first inside calls to arms (`0x40bd20`):
/// it looks through the cells it watches (as [`mark`]) for an enemy of
/// the warrior's on land and in no vehicle ([`crate::fights::is_enemy`]).
/// Seeing one, the tribe's people in those cells but the warrior, and
/// those inside its buildings that have taken those cells, are told to
/// go and fight about the tower's yard (order 19 by `0x438730`, the
/// reach twice the tower's less 4), before their queue (`0x436d00` with
/// place -1), dropping what they were doing: each standing about, at
/// rest, inside or the like (flag `0x10` of the state's row at
/// `0x5a6f7a`), or under an order but one to fight, worship or preach.
/// (The original also passes over one with flag `0x800000` or `0x10000`
/// of `0x0c`, or seen through by `0x416d70`, or in state 23 or one with
/// flag 4 of that row; and an order with flag 1 of its second byte
/// counts as none. None of these is seen.)
fn call_from(world: &mut World, tribe: Tribe, tower: ThingId) {
    let Some(thing) = world.things.get(tower) else {
        return;
    };
    let Some(warrior) = thing
        .building
        .and_then(|record| record.inside[0])
        .and_then(|id| world.things.get(id))
        .filter(|inside| inside.class == ThingClass::Person(PersonKind::Warrior))
    else {
        return;
    };
    let warrior = warrior.id;
    let reach = reach(world, thing, PersonKind::Warrior);
    if reach <= 0 {
        return;
    }
    let (cx, cz) = thing.pos.cell();
    let cells: Vec<(i32, i32)> = rings::cells(0, reach as usize)
        .map(|(dx, dz)| {
            (
                (cx as i32 + dx).rem_euclid(128),
                (cz as i32 + dz).rem_euclid(128),
            )
        })
        .collect();
    let seen = cells.iter().any(|&(x, z)| {
        !world.land.is_sea(x, z)
            && world
                .things
                .in_cell(x as usize, z as usize)
                .filter_map(|id| world.things.get(id))
                .any(|other| {
                    other.tribe != Some(tribe)
                        && !other.person.is_some_and(|their| their.vehicle.is_some())
                        && crate::fights::is_enemy(world, PersonKind::Warrior, tribe, other)
                })
    });
    if !seen {
        return;
    }
    let Some((_, yard)) = crate::build::building_front_and_yard(world, tower) else {
        return;
    };
    let wide = (reach as u8).wrapping_mul(2).wrapping_sub(4);
    let order = Order::Attack {
        cell: ((yard.x >> 8) as u8 & 0xfe, (yard.z >> 8) as u8 & 0xfe),
        reach: (wide, wide),
    };
    let mut called = Vec::new();
    for &(x, z) in &cells {
        for id in world.things.in_cell(x as usize, z as usize) {
            if let Some(one) = world.things.get(id)
                && one.tribe == Some(tribe)
                && one.person.is_some()
                && id != warrior
            {
                called.push(id);
            }
        }
        if let Some(record) = world
            .land
            .taken_by(x, z)
            .and_then(|id| world.things.get(id))
            .filter(|building| building.tribe == Some(tribe))
            .and_then(|building| building.building)
        {
            called.extend(record.inside.iter().flatten().filter(|&&id| id != warrior));
        }
    }
    called.sort_by_key(|id| id.0);
    called.dedup();
    for id in called {
        let Some(person) = world.things.get_mut(id).and_then(|one| one.person.as_mut()) else {
            continue;
        };
        let state = person.state;
        let goes = matches!(
            state.0,
            1 | 4 | 10 | 11 | 12 | 13 | 14 | 17 | 18 | 19 | 21 | 30 | 33 | 35 | 36 | 43
        ) && !(state.0 == 10 && person.order().is_some_and(keeps_to));
        if goes {
            person.give_over(order);
        }
    }
}
