//! Fighting: a tribe's people watch for enemies about them and are told
//! to fight there. See "Fighting" in `docs/original-engine.md`.

use pop_world::thing::unseen;
use pop_world::{
    Aim, Entering, Fight, Order, PersonKind, State, Thing, ThingClass, ThingId, Tribe, World,
    WorldPos,
};

use crate::build::{go_straight, near, turn_at_once};
use crate::motion::{bearing, stride};
use crate::people::{enter, go_to};
use crate::{melee, routes};

/// A person watches on the turns whose age has none of these bits, by
/// [`PersonKind`] (`0x2b` of the people table's row).
const WATCH_EVERY: [u8; 8] = [3, 3, 3, 1, 3, 3, 3, 3];

/// How far about it a person watches, in half cells, by [`PersonKind`]:
/// with nothing to do, and under an order that it watches less for
/// (`0x14` and `0x15` of the people table's row).
const REACH: [[i32; 2]; 8] = [
    [0, 0],
    [5, 1],
    [5, 1],
    [3, 1],
    [0, 0],
    [11, 5],
    [3, 1],
    [7, 7],
];

/// What an enemy seen is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Seen {
    Person,
    Building,
}

/// Whether a person in the state watches for enemies: not in those with
/// flag `0x40` of their row at `0x5a6f79`.
fn watches_in(state: State) -> bool {
    !matches!(
        state.0,
        2 | 3
            | 5
            | 6
            | 9
            | 11
            | 14
            | 15
            | 16
            | 20
            | 22..=29
            | 31
            | 36..=42
            | 44
    )
}

/// Whether a person in the state may be seen as an enemy: not in 23,
/// nor in those with flag `0x400` of their row (dying among them).
fn seen_in(state: State) -> bool {
    !matches!(state.0, 3 | 23 | 24 | 26 | 27 | 31 | 37 | 39..=42 | 44)
}

/// The kind of order a person is carrying out (`0xa7`): that of its
/// order while under orders, else none. It is set as the order is begun,
/// so one given since the person's turn is not carried out yet.
fn doing(thing: &Thing) -> Option<Order> {
    let person = thing.person?;
    (person.state == State::UNDER_ORDERS && !(person.new_order || person.unbegun))
        .then(|| person.order())
        .flatten()
}

/// How far about it a person watches (`0x51ff60`), in half cells. Under
/// an order it goes by the order's kind; see [`Order::watch_sort`].
///
/// A firewarrior's goes by its height too ([`by_height`]), and is made
/// odd: it is 1 where another's would be 0.
fn reach(thing: &Thing, kind: PersonKind, world: &World) -> i32 {
    let sort = doing(thing).map_or(1, Order::watch_sort);
    let [idle, busy] = REACH[kind as usize];
    let reach = match sort {
        1 => idle,
        2 => busy,
        3 => busy + 2,
        _ => 0,
    };
    if kind == PersonKind::Firewarrior {
        by_height(world, thing, reach) | 1
    } else {
        reach
    }
}

/// How far a firewarrior shoots or watches from its height (`0x5aa558`):
/// so many 256ths of `reach` for each 128 units of it, up to 7; and 4
/// half cells more in a guard tower's cells (`0x40a3f0`).
fn by_height(world: &World, thing: &Thing, reach: i32) -> i32 {
    let height = thing.height as i32;
    let band = ((height + ((height >> 31) & 0x7f)) >> 7).clamp(0, 7);
    let reach = (world.rules.fire_reach_by_height[band as usize] * reach) >> 8;
    if in_a_tower(world, thing) {
        reach + TOWER_REACH
    } else {
        reach
    }
}

/// Whether a firewarrior is near enough a thing to shoot at it
/// (`0x520170`): its reach as it watches with nothing to do, by its
/// height, made odd, in half cells, squared, no less than how far apart
/// their half cells are, squared. (In some mode of the game, bit 2 of
/// `0x89d17c`, it is otherwise: not ported.)
pub(crate) fn within_shot(world: &World, thing: &Thing, at: &Thing) -> bool {
    let reach = by_height(world, thing, REACH[PersonKind::Firewarrior as usize][0]) | 1;
    let half = |pos: WorldPos| ((pos.x >> 8) as u8 & 0xfe, (pos.z >> 8) as u8 & 0xfe);
    crate::ghosts::apart_squared(half(thing.pos), half(at.pos)) <= reach * reach
}

/// How much further a firewarrior shoots and watches from a guard tower.
const TOWER_REACH: i32 = 4;

/// Whether one stands in a guard tower's cells (`0x40a3f0` with 4).
pub(crate) fn in_a_tower(world: &World, thing: &Thing) -> bool {
    let (cx, cz) = thing.pos.cell();
    world
        .land
        .built(cx as i32, cz as i32)
        .and_then(|built| world.things.get(built.building))
        .is_some_and(|it| it.class == ThingClass::Building(pop_world::BuildingKind::GuardTower))
}

/// Whether a person may watch for enemies now (`0x4d44e0`).
fn may_watch(thing: &Thing) -> bool {
    let Some(person) = thing.person else {
        return false;
    };
    let order = matches!(person.state.0, 10 | 33)
        .then(|| person.order())
        .flatten()
        .filter(|_| !person.order_cancelled());
    // Nor does one on an order not to stop for, unless it is a wild man
    // or an angel (flag `0x40` of the order's, with flag 8 of the
    // model's row, `0x5a7091`).
    if order.is_some()
        && person.heedless
        && person.over.is_none()
        && person.at == 0
        && !matches!(
            thing.class,
            ThingClass::Person(PersonKind::Wild | PersonKind::AngelOfDeath)
        )
    {
        return false;
    }
    // One invisible does not, unless it was told to go for a thing (an
    // order of kind `0x1c`).
    let told = matches!(order, Some(Order::AttackThing(_)));
    if !watches_in(person.state) || person.invisible != 0 && !told {
        return false;
    }
    // Nor does one being trained (bit 4 of `0x76`).
    if person.in_training {
        return false;
    }
    // Nor does one off its feet or in the air (flags `0x80000` of `0x0c`
    // and `0x400` of `0x10`).
    if thing
        .motion
        .is_some_and(|motion| motion.lost_footing || motion.airborne)
    {
        return false;
    }
    // One told to fight or to guard already does not look for more; one
    // sent to fight about a cell not while it joins a melee, nor while
    // at a building it beats at it or goes to a prison.
    match order {
        Some(Order::Fight { .. } | Order::Guard { .. }) => false,
        Some(Order::Attack { .. }) => {
            !(person.stage == order_stage::MELEE
                || person.stage == order_stage::BUILDING && matches!(person.activity, 0x2e | 0x35))
        }
        _ => true,
    }
}

/// Takes a person's watch for enemies, at the end of its turn
/// (`0x4d4690`): every few turns one that sees an enemy near is told to
/// fight there, and so is everyone like it in its cell.
pub(crate) fn watch(world: &mut World, thing: &mut Thing) {
    let (ThingClass::Person(kind), Some(tribe)) = (thing.class, thing.tribe) else {
        return;
    };
    let Some(person) = thing.person.as_mut() else {
        return;
    };
    if thing.age & WATCH_EVERY[kind as usize] != 0 && !person.watch_now {
        return;
    }
    person.watch_now = false;
    if reach(thing, kind, world) == 0 || !may_watch(thing) {
        return;
    }
    // A firewarrior looks once it may shoot again, for what it may shoot
    // at. A shaman looks only under a few orders (kinds 4, 19 and 28),
    // for enemy preachers and shamans as a preacher does. A preacher preaching with some listening to him does
    // not look.
    match kind {
        PersonKind::Firewarrior => {
            if thing.person.is_some_and(|person| person.reload == 0) {
                fire_look(world, thing, tribe);
            }
        }
        PersonKind::Shaman => {
            if matches!(
                thing.person.and_then(|person| person.order()),
                Some(Order::Attack { .. } | Order::AttackThing(_) | Order::Follow(_))
            ) {
                preacher_looks(world, thing, tribe);
            }
        }
        PersonKind::Preacher => {
            let heard = thing.person.is_some_and(|person| person.preach.heard);
            if !(heard && crate::preach::preaching(thing)) {
                preacher_looks(world, thing, tribe);
            }
        }
        _ => look_about(world, thing, kind, tribe),
    }
}

/// Looks for an enemy about a person and tells it to fight there
/// (`0x51e5e0`).
fn look_about(world: &mut World, thing: &mut Thing, kind: PersonKind, tribe: Tribe) {
    let Some(person) = thing.person else {
        return;
    };
    let reach = reach(thing, kind, world) / 2 * 2;
    let cell = (
        (thing.pos.x >> 8) as u8 & 0xfe,
        (thing.pos.z >> 8) as u8 & 0xfe,
    );
    // At rest it also looks for buildings.
    let buildings = person.state.looks_up();
    let Some(seen) = search(world, thing, kind, tribe, cell, reach, buildings) else {
        return;
    };
    let order = Order::Fight {
        cell,
        reach: reach as u8,
        buildings,
        building: seen == Seen::Building,
    };
    tell_all(world, thing, tribe, order);
}

/// How a firewarrior looks for an enemy about it (`0x51e9a0`), with
/// [`fire_search`], and is told to fight there with everyone like it in
/// its cell. It does not go after buildings beyond what it sees.
///
/// (From a vehicle under orders of kind 19 or 28 it looks otherwise: not
/// ported.)
fn fire_look(world: &mut World, thing: &mut Thing, tribe: Tribe) {
    let Some(person) = thing.person else {
        return;
    };
    let reach = reach(thing, PersonKind::Firewarrior, world) / 2 * 2;
    let cell = (
        (thing.pos.x >> 8) as u8 & 0xfe,
        (thing.pos.z >> 8) as u8 & 0xfe,
    );
    let buildings = person.state.looks_up();
    let Some(seen) = fire_search(world, thing, tribe, cell, reach, buildings) else {
        return;
    };
    let order = Order::Fight {
        cell,
        reach: reach as u8,
        buildings: false,
        building: seen == Seen::Building,
    };
    tell_all(world, thing, tribe, order);
}

/// Looks through the cells about a firewarrior as [`search`] does
/// (`0x51f470`), for the first enemy person it may shoot at
/// ([`may_shoot`]) who is not listening to a preacher, or with
/// `buildings` an enemy's building or the shape of one it may shoot at,
/// or one of its own being fought at. It looks over the sea as well, and
/// sees no melee for itself.
fn fire_search(
    world: &World,
    thing: &Thing,
    tribe: Tribe,
    (x, z): (u8, u8),
    reach: i32,
    buildings: bool,
) -> Option<Seen> {
    let reach = reach as u8;
    let steps = reach + 1;
    let inside = thing.person.is_some_and(|person| person.inside);
    for row in 0..steps {
        let hz = z.wrapping_sub(reach).wrapping_add(2 * row);
        for column in 0..steps {
            let hx = x.wrapping_sub(reach).wrapping_add(2 * column);
            let (cx, cz) = ((hx >> 1) as i32, (hz >> 1) as i32);
            let enemy = world
                .things
                .in_cell(cx as usize, cz as usize)
                .filter_map(|id| world.things.get(id))
                .any(|other| {
                    is_enemy(world, PersonKind::Firewarrior, tribe, other)
                        && other
                            .person
                            .is_some_and(|their| their.state != crate::preach::LISTENING)
                        && may_shoot(world, thing, other)
                });
            if enemy {
                return Some(Seen::Person);
            }
            if !buildings {
                continue;
            }
            let at = match world.land.built(cx, cz) {
                Some(_) if crate::siege::seen(world, tribe, cx, cz, inside) => {
                    world.land.built(cx, cz).map(|built| built.building)
                }
                Some(_) => None,
                None => crate::siege::shape_seen(world, tribe, cx, cz, inside),
            };
            if at
                .and_then(|id| world.things.get(id))
                .is_some_and(|at| may_shoot(world, thing, at))
            {
                return Some(Seen::Building);
            }
        }
    }
    None
}

/// Tells a person to fight, and everyone like it in its cell the same
/// (`0x520480`): of its model and tribe, in its state, carrying out the
/// same kind of order, not told to fight already.
///
/// An order made for a cell along the shore is for the cell 0x200 out
/// over the water from its middle instead ([`crate::vehicles::off_shore`]).
fn tell_all(world: &mut World, thing: &mut Thing, tribe: Tribe, mut order: Order) {
    let Some(person) = thing.person else {
        return;
    };
    if let Order::Fight { cell, .. } = &mut order {
        let at = WorldPos {
            x: (cell.0 as u16) << 8,
            z: (cell.1 as u16) << 8,
        };
        let to = crate::vehicles::off_shore(world, at);
        *cell = ((to.x >> 8) as u8 & 0xfe, (to.z >> 8) as u8 & 0xfe);
    }
    let doing = doing(thing);
    tell(thing, order);
    let (cx, cz) = thing.pos.cell();
    let others: Vec<ThingId> = world.things.in_cell(cx as usize, cz as usize).collect();
    for id in others {
        if id == thing.id {
            continue;
        }
        let Some(other) = world.things.get_mut(id) else {
            continue;
        };
        let Some(other_person) = other.person else {
            continue;
        };
        if other.class != thing.class
            || other.tribe != Some(tribe)
            || other_person.state != person.state
            || matches!(other_person.order(), Some(Order::Fight { .. }))
            || self::doing(other) != doing
        {
            continue;
        }
        tell(other, order);
    }
}

/// How a preacher looks about (`0x51e7b0`), through the cells about him
/// as one of the others does, but over sea as well, with
/// [`preacher_search`]:
///
/// * Seeing an enemy preacher or shaman, he is told to fight about his
///   own cell, as far as he looks, and so is everyone like him in his
///   cell.
/// * Not kneeling or preaching (`0x4df140`), he looks again 2 half
///   cells about, for an enemy follower who is not listening already; if
///   there is one he is told to preach where he stands (kind 32), before
///   his queue.
/// * Else, kneeling or preaching with nobody listening, and having seen
///   one of his own tribe listening to an enemy's preacher (the last
///   so found), he is told to fight about that preacher's cell.
///
/// A shaman looks so too, but only for an enemy preacher or shaman.
fn preacher_looks(world: &mut World, thing: &mut Thing, tribe: Tribe) {
    let Some(person) = thing.person else {
        return;
    };
    let ThingClass::Person(kind) = thing.class else {
        return;
    };
    let preacher = kind == PersonKind::Preacher;
    let reach = reach(thing, kind, world) / 2 * 2;
    let cell = (
        (thing.pos.x >> 8) as u8 & 0xfe,
        (thing.pos.z >> 8) as u8 & 0xfe,
    );
    let preaching = preacher && crate::preach::kneels_or_preaches(thing);
    let lonely = preaching && !person.preach.heard;
    let (seen, listener) = preacher_search(world, tribe, cell, reach, lonely, false);
    let mut fight_at = seen.then_some(cell);
    if !seen {
        if preacher && !preaching {
            let (_, found) = preacher_search(world, tribe, cell, 2, false, true);
            if found.is_some() {
                let here = Order::PreachHere(thing.pos);
                tell(thing, here);
                return;
            }
        }
        let theirs = listener
            .and_then(|id| world.things.get(id))
            .and_then(|one| one.person)
            .and_then(|one| one.work)
            .and_then(|id| world.things.get(id));
        if let Some(preacher) = theirs {
            fight_at = Some((
                (preacher.pos.x >> 8) as u8 & 0xfe,
                (preacher.pos.z >> 8) as u8 & 0xfe,
            ));
        }
    }
    let Some(cell) = fight_at else {
        return;
    };
    let order = Order::Fight {
        cell,
        reach: reach as u8,
        buildings: false,
        building: false,
    };
    tell_all(world, thing, tribe, order);
}

/// A preacher's search (`0x51f030`): from `reach` half cells before his
/// half cell, a cell every two half cells, `reach` and one more of them
/// each way, a row along x after another along z, each cell's things
/// from the head of its list, until one is found.
///
/// Looking for one `to_preach_to`, it is one of a tribe not allied
/// with his (`0x9608b6`), not
/// a preacher or shaman, not listening already, in no fight; it is
/// given. Otherwise it is an enemy (see [`is_enemy`]) in no fight nor
/// vehicle, and whether one
/// was found is given, with, if `lonely`, the last of his own tribe found
/// before it listening to someone, neither a preacher nor a shaman.
fn preacher_search(
    world: &World,
    tribe: Tribe,
    (x, z): (u8, u8),
    reach: i32,
    lonely: bool,
    to_preach_to: bool,
) -> (bool, Option<ThingId>) {
    let reach = reach as u8;
    let steps = reach + 1;
    let mut listener = None;
    for row in 0..steps {
        let hz = z.wrapping_sub(reach).wrapping_add(2 * row);
        for column in 0..steps {
            let hx = x.wrapping_sub(reach).wrapping_add(2 * column);
            let (cx, cz) = ((hx >> 1) as usize, (hz >> 1) as usize);
            for id in world.things.in_cell(cx, cz) {
                let Some(other) = world.things.get(id) else {
                    continue;
                };
                let (ThingClass::Person(kind), Some(theirs)) = (other.class, other.person) else {
                    continue;
                };
                let follower = !matches!(kind, PersonKind::Preacher | PersonKind::Shaman);
                if to_preach_to {
                    if follower
                        && other
                            .tribe
                            .is_some_and(|theirs| !world.allied(theirs, Some(tribe)))
                        && theirs.fight.is_none()
                        && theirs.state != crate::preach::LISTENING
                    {
                        return (true, Some(id));
                    }
                } else if follower {
                    if lonely
                        && other.tribe == Some(tribe)
                        && theirs.state == crate::preach::LISTENING
                    {
                        listener = Some(id);
                    }
                } else if theirs.fight.is_none()
                    && theirs.vehicle.is_none()
                    && is_enemy(world, PersonKind::Preacher, tribe, other)
                {
                    return (true, listener);
                }
            }
        }
    }
    (false, listener)
}

/// Gives a person an order to fight, before its queue (`0x436d00` with
/// place -1, into `0x9b`). It keeps the half cell it is in, plus one, to
/// come back to.
fn tell(thing: &mut Thing, order: Order) {
    let came_from_cell = ((thing.pos.z & 0xfe00) | ((thing.pos.x >> 8) & 0xfe)) + 1;
    let Some(person) = thing.person.as_mut() else {
        return;
    };
    person.give_over(order);
    person.came_from_cell = came_from_cell;
}

/// Looks through the cells about one for an enemy of a tribe's
/// (`0x51eab0`): from `reach` half cells before it, a cell every two
/// half cells, `reach` and one more of them each way, a row along x after
/// another along z, for the first that holds an enemy person, or with
/// `buildings` an enemy's building (see [`crate::siege::seen`]).
fn search(
    world: &World,
    thing: &Thing,
    kind: PersonKind,
    tribe: Tribe,
    (x, z): (u8, u8),
    reach: i32,
    buildings: bool,
) -> Option<Seen> {
    let reach = reach as u8;
    let steps = reach + 1;
    for row in 0..steps {
        let hz = z.wrapping_sub(reach).wrapping_add(2 * row);
        for column in 0..steps {
            let hx = x.wrapping_sub(reach).wrapping_add(2 * column);
            let (cx, cz) = ((hx >> 1) as i32, (hz >> 1) as i32);
            // A melee is seen as an enemy is, whoever is in it: at
            // rest any one, else one not enough are coming for.
            let fighting = world
                .things
                .in_cell(cx as usize, cz as usize)
                .filter_map(|id| world.things.get(id))
                .any(|other| other.melee.is_some_and(|melee| buildings || !melee.beset));
            if fighting {
                return Some(Seen::Person);
            }
            // Nobody is seen out at sea, nor aboard a vehicle.
            if !world.land.is_sea(cx, cz) {
                let enemy = world
                    .things
                    .in_cell(cx as usize, cz as usize)
                    .filter_map(|id| world.things.get(id))
                    .filter(|other| !other.person.is_some_and(|their| their.vehicle.is_some()))
                    .any(|other| {
                        !in_melee(world, other)
                            && is_enemy(world, kind, tribe, other)
                            && !crate::people::passes(thing, other)
                    });
                if enemy {
                    return Some(Seen::Person);
                }
            }
            let inside = thing.person.is_some_and(|person| person.inside);
            if buildings && crate::siege::seen(world, tribe, cx, cz, inside) {
                return Some(Seen::Building);
            }
        }
    }
    None
}

/// Whether a thing is a person in a melee (at `0x9d`): the melee is
/// seen in its place.
fn in_melee(world: &World, thing: &Thing) -> bool {
    thing
        .person
        .and_then(|person| person.fight)
        .and_then(|fight| world.things.get(fight))
        .is_some_and(|fight| fight.melee.is_some())
}

/// What a guard post sees about it (`0x51eab0` for a post): 1 for a
/// melee, 2 for an enemy, 0 for nothing; the first found, from `reach`
/// half cells before its cell along each axis, a cell every two half
/// cells. It sees as one of no kind would: anyone but the angel of
/// death.
pub(crate) fn search_for_post(
    world: &World,
    tribe: Tribe,
    (x, z): (u8, u8),
    (rx, rz): (u8, u8),
) -> u8 {
    for row in 0..rz as u32 + 1 {
        let hz = z.wrapping_sub(rz).wrapping_add(2 * row as u8);
        for column in 0..rx as u32 + 1 {
            let hx = x.wrapping_sub(rx).wrapping_add(2 * column as u8);
            let (cx, cz) = ((hx >> 1) as i32, (hz >> 1) as i32);
            let sea = world.land.is_sea(cx, cz);
            for id in world.things.in_cell(cx as usize, cz as usize) {
                let Some(other) = world.things.get(id) else {
                    continue;
                };
                if other.melee.is_some() {
                    return 1;
                }
                if !sea && !in_melee(world, other) && is_enemy(world, PersonKind::Wild, tribe, other) {
                    return 2;
                }
            }
        }
    }
    0
}

/// Whether one of a tribe's people of a kind sees another as an enemy.
/// While Armageddon is on (flag 2 of `0x89d17c`) a preacher sees anyone,
/// and a firewarrior not shamans.
pub(crate) fn is_enemy(world: &World, kind: PersonKind, tribe: Tribe, other: &Thing) -> bool {
    let (ThingClass::Person(their_kind), Some(person)) = (other.class, other.person) else {
        return false;
    };
    if person.inside || !seen_in(person.state) || person.life < 1 || person.invisible != 0 {
        return false;
    }
    // Wild men are nobody's enemies, nor are allies (`0x9608b6`), nor a
    // spy in the tribe's own colours.
    if other.tribe.is_none()
        || world.allied(tribe, other.tribe)
        || crate::people::looks_like(other, tribe)
    {
        return false;
    }
    let armageddon = world.armageddon.is_some();
    match kind {
        PersonKind::Preacher => {
            armageddon || matches!(their_kind, PersonKind::Preacher | PersonKind::Shaman)
        }
        PersonKind::Firewarrior => !(armageddon && their_kind == PersonKind::Shaman),
        PersonKind::AngelOfDeath => true,
        _ => their_kind != PersonKind::AngelOfDeath,
    }
}

/// The stages of a fight order (`0x2d` under orders).
pub(crate) mod order_stage {
    /// On the way to where it was told to fight, looking for an enemy.
    pub const BEGIN: u8 = 0;
    /// Going to join a melee.
    pub const MELEE: u8 = 1;
    /// Going for an enemy person.
    pub const PERSON: u8 = 2;
    /// Going for an enemy's building.
    pub const BUILDING: u8 = 3;
    /// Going for the shape of an enemy's building, and trampling it.
    pub const SHAPE: u8 = 4;
    pub const TRAMPLE: u8 = 5;
    /// Going for an enemy person who stands among a building's cells.
    pub const AT_BUILDING: u8 = 6;
    /// Failed to join the melee it was at.
    pub const JOINED: u8 = 7;
    /// Going to join a fight its enemy is in.
    pub const JOIN: u8 = 8;
    /// A firewarrior shooting at an enemy person, or at a building.
    pub const SHOOT_PERSON: u8 = 10;
    pub const SHOOT_BUILDING: u8 = 11;
}

/// What a firewarrior shooting is at (`0xa8`).
mod shooting {
    /// Waiting for its shot to land.
    pub const AFTER: u8 = 0x28;
    /// Shooting.
    pub const FIRE: u8 = 0x2c;
    /// Waiting until it may shoot again.
    pub const WAIT: u8 = 0x2d;
}

/// A firewarrior that turned on its shooter finds its feet (`0x4e9160`):
/// it forgets that it did, and if it may shoot the shooter from there,
/// with 2 half cells more, is not waiting to shoot again and is not past
/// saving, it goes to shoot back (state 36). Otherwise it goes on in the
/// state it was in.
pub(crate) fn found_feet_turned_on(world: &mut World, thing: &mut Thing) {
    let Some(person) = thing.person.as_mut() else {
        return;
    };
    person.turned_on = false;
    let (state, reload, target) = (person.state, person.reload, person.target);
    let Some(at) = target.and_then(|by| world.things.get(by)).cloned() else {
        return;
    };
    if !may_shoot_further(world, thing, &at, 2) || reload != 0 {
        return;
    }
    if crate::people::past_saving(state) {
        return;
    }
    enter(world, thing, State::SHOOTING_BACK);
}

/// A firewarrior's turn shooting back at its shooter (state 36,
/// `0x4df220`): it turns to face it, then shoots once, shown shooting,
/// and when that is shown goes to its default state, as it does at once
/// with the shooter gone.
pub(crate) fn shoot_back(world: &mut World, thing: &mut Thing) -> Option<State> {
    let ThingClass::Person(kind) = thing.class else {
        return None;
    };
    let person = thing.person?;
    let at = person.target.and_then(|by| world.things.get(by)).cloned();
    let Some(at) = at else {
        return Some(crate::people::default_state(world, kind));
    };
    match person.stage {
        0 => {
            // It is at shooting from the first.
            thing.person.as_mut()?.shooting = true;
            let (dx, dz) = thing.pos.delta_to(at.pos);
            let way = bearing(dx, dz) & 0x7ff;
            if let Some(motion) = thing.motion.as_mut() {
                motion.aim = Aim::Facing(way);
            }
            turn_at_once(thing, way);
            let person = thing.person.as_mut()?;
            person.stage = 1;
            person.entered = true;
            None
        }
        1 => {
            melee::show(thing, SHOOTING);
            if let Some(motion) = thing.motion.as_mut() {
                motion.speed = 0;
            }
            thing.person.as_mut()?.countdown = SHOOTING_TURNS;
            crate::shots::fire(world, thing, at.pos, at.height, Some(at.id));
            let person = thing.person.as_mut()?;
            person.stage = 2;
            person.entered = true;
            None
        }
        2 => {
            let person = thing.person.as_mut()?;
            person.countdown -= 1;
            (person.countdown <= 0).then(|| crate::people::default_state(world, kind))
        }
        _ => None,
    }
}

/// How a firewarrior is shown shooting (group 15 of `0x5a6d50`).
const SHOOTING: u16 = 56;
/// The turns it shoots for (its drawing's frames), it waits after, and
/// waits at most to shoot again.
const SHOOTING_TURNS: i16 = 5;
const AFTER_SHOT: i16 = 6;
const WAITING_TO_SHOOT: i16 = 0x20;
/// Within this of where it was told to fight along each axis, a
/// firewarrior that may not shoot at what it chose gives up.
const NEAR_ENOUGH_TO_SHOOT: i32 = 0x238;
/// Each step of the line a firewarrior looks along for land in the way,
/// the most steps, and how far above its line the land may rise.
const SIGHT_STEP: i32 = 0x180;
const SIGHT_STEPS: i32 = 16;
const SIGHT_CLEAR: i32 = 0x8c;

/// What one going to join a melee is at (`0xa8`).
mod joining {
    /// Going to it.
    pub const GOING: u8 = 0x22;
    /// Going to wait by it.
    pub const TO_WAIT: u8 = 0x26;
    /// Waiting by it, looking away and looking on.
    pub const LOOKING_AWAY: u8 = 0x27;
    pub const LOOKING_ON: u8 = 0x28;
}

/// How going to join a melee ends for the turn.
enum Joining {
    Going,
    GaveUp,
    Join(ThingId),
}

/// How near a melee one goes to join it.
const MELEE_NEAR: i32 = 0xe0;
/// Within this of a melee along both, one that has no place in it goes
/// to wait by it.
const WAIT_NEAR: i32 = 0x1f8;
/// Within this of the place to wait at along both, one is at it.
const AT_WAIT: i32 = 0x70;

/// A turn of going to join a melee (case 1 of `0x51a2a0`): it goes to
/// the melee and joins it if it has a place for it. If not, it goes to
/// wait by it, and there stands looking on and now and then away, until
/// one it waits with has gone or joined, when it goes for it again.
/// Taking too long, or finding no way, or the melee gone, it gives up,
/// one fewer coming for it.
fn to_melee(world: &mut World, thing: &mut Thing) -> Joining {
    let person = thing.person.unwrap();
    let Some(melee) = person
        .work
        .and_then(|id| world.things.get(id))
        .filter(|melee| melee.melee.is_some())
        .cloned()
    else {
        return Joining::GaveUp;
    };
    let count = melee.melee.unwrap().count;
    if person.entered {
        let person = thing.person.as_mut().unwrap();
        person.target = Some(melee.id);
        person.entered = false;
        person.activity = joining::GOING;
        person.fresh = true;
        person.settling = count;
    }
    // Whether it goes for it again when the melee's numbers change.
    let mut recount = true;
    let mut how = Joining::Going;
    let mut give_up = false;
    match thing.person.unwrap().activity {
        joining::GOING => {
            if thing.person.unwrap().fresh {
                let person = thing.person.as_mut().unwrap();
                person.countdown = 0x40;
                person.settling = count;
            }
            recount = false;
            match approach(world, thing, MELEE_NEAR) {
                Approach::There => {
                    if melee::slot(world, &melee, thing) != 0 {
                        how = Joining::Join(melee.id);
                    } else {
                        set_joining(thing, joining::TO_WAIT);
                    }
                }
                Approach::GaveUp => give_up = true,
                Approach::Going => {
                    let person = thing.person.unwrap();
                    if near(person.goal, thing.pos, WAIT_NEAR)
                        && melee::slot(world, &melee, thing) == 0
                    {
                        set_joining(thing, joining::TO_WAIT);
                    }
                    if count != person.settling && melee::slot(world, &melee, thing) == 0 {
                        give_up = true;
                    }
                }
            }
        }
        joining::TO_WAIT => {
            if thing.person.unwrap().fresh {
                thing.person.as_mut().unwrap().countdown = 0x40;
                approach(world, thing, 0);
            }
            let person = thing.person.as_mut().unwrap();
            person.countdown -= 1;
            if person.countdown != 0 {
                let spot = melee::waiting_spot(world, &melee, thing);
                go_straight(world, thing, spot);
                let airborne = thing.motion.is_some_and(|motion| motion.airborne);
                if near(spot, thing.pos, AT_WAIT) && !airborne {
                    world.things.move_to(thing.id, spot);
                    thing.pos = spot;
                    thing.height = world.land.height_at(spot);
                    stop(thing);
                    set_joining(thing, joining::LOOKING_ON);
                }
            } else {
                give_up = true;
            }
        }
        joining::LOOKING_AWAY | joining::LOOKING_ON => {
            let activity = thing.person.unwrap().activity;
            if thing.person.unwrap().fresh {
                thing.person.as_mut().unwrap().fresh = false;
                let (dx, dz) = thing.pos.delta_to(melee.pos);
                let mut way = bearing(dx, dz) & 0x7ff;
                if activity == joining::LOOKING_AWAY {
                    way = (way + 0x400) & 0x7ff;
                }
                turn_at_once(thing, way);
                thing.person.as_mut().unwrap().countdown = 0x10;
                stop(thing);
            }
            let (next, every, spread) = if activity == joining::LOOKING_ON {
                (joining::LOOKING_AWAY, 1, 0x71)
            } else {
                (joining::LOOKING_ON, 3, 0x11c)
            };
            if thing.age & every == 0 {
                let draw = (world.random.next() % spread) as i32;
                let heading = thing.motion.unwrap().heading;
                let way = (heading - spread as i32 / 2 + draw) & 0xffff;
                routes::give_up(&mut world.routes, thing);
                let motion = thing.motion.as_mut().unwrap();
                motion.aim = Aim::Facing(way);
                motion.re_aim = true;
            }
            fidget(world, thing, 0x20);
            let person = thing.person.as_mut().unwrap();
            person.countdown -= 1;
            if person.countdown == 0 {
                set_joining(thing, next);
            }
            if thing.age & 7 == 0 {
                let spot = melee::waiting_spot(world, &melee, thing);
                if !near(spot, thing.pos, AT_WAIT) {
                    set_joining(thing, joining::TO_WAIT);
                }
            }
        }
        _ => {}
    }
    if recount && count != thing.person.unwrap().settling {
        set_joining(thing, joining::GOING);
    }
    if give_up {
        if let Some(fight) = world
            .things
            .get_mut(melee.id)
            .and_then(|melee| melee.melee.as_mut())
        {
            fight.beset = false;
            fight.attackers = fight.attackers.saturating_sub(1);
        }
        how = Joining::GaveUp;
    }
    how
}

/// Sets one going to join a melee at something new.
fn set_joining(thing: &mut Thing, activity: u8) {
    let person = thing.person.as_mut().unwrap();
    person.activity = activity;
    person.fresh = true;
}

/// The stages of one in a fight (`0x2d` in state 29).
mod stage {
    /// Going to the front of the building where it is fought.
    pub const TO_FRONT: u8 = 1;
    /// Waiting at its front for the other.
    pub const AT_FRONT: u8 = 2;
    /// The one set on is shoved off the building's cells.
    pub const SHOVE: u8 = 3;
    /// Standing to take it.
    pub const STAND: u8 = 4;
    /// Running at the other.
    pub const CHARGE: u8 = 5;
    /// Swinging at the other.
    pub const SWING: u8 = 6;
    /// Knocked back by a swing.
    pub const KNOCKED: u8 = 7;
    /// Running at the other again, to close with it.
    pub const CLOSE: u8 = 8;
}

/// The first frames of what people are shown doing (`0x33`), as the
/// fights go by them: standing, walking or running, the idle ones they
/// fidget with, a swing and being knocked back.
pub(crate) mod anim {
    use pop_world::PersonKind;

    pub const STAND: u16 = 0x30;
    pub const WALK: u16 = 0x28;

    /// What the shaman is shown doing in place of what a follower is,
    /// by the groups of `0x5a6d50`: standing and walking (0 and 1), a
    /// thrust and being struck (8 and 9), a swing and being knocked back
    /// (10 and 11), and a blow (16). Anything else is shown as given.
    pub fn of(kind: PersonKind, look: u16) -> u16 {
        if kind != PersonKind::Shaman {
            return look;
        }
        match look {
            STAND | STRUCK | KNOCKED => 0x1a8,
            WALK => 0x268,
            THRUST | SWING => 0x1c8,
            BLOW => 0x228,
            _ => look,
        }
    }

    /// Standing, by kind.
    pub fn stand(kind: PersonKind) -> u16 {
        of(kind, STAND)
    }

    /// Walking or running, by kind.
    pub fn walk(kind: PersonKind) -> u16 {
        of(kind, WALK)
    }

    /// How many frames a swing has, by kind.
    pub fn swing_turns(kind: PersonKind) -> i16 {
        if kind == PersonKind::Shaman {
            4
        } else {
            SWING_TURNS
        }
    }
    pub const IDLE: [u16; 3] = [0x30, 0x50, 0xd0];
    pub const FIDGETS: [u16; 3] = [0x180, 0x188, 0x190];
    /// How many turns each fidget takes: its frames, each shown once
    /// (see [`super::shown_for`]).
    pub const FIDGET_TURNS: [u8; 3] = [8, 9, 7];
    pub const SWING: u16 = 0x78;
    pub const KNOCKED: u16 = 0x80;
    /// Hand to hand: a thrust, being struck and a blow.
    pub const THRUST: u16 = 0x68;
    pub const STRUCK: u16 = 0x70;
    pub const BLOW: u16 = 0xc8;
    /// Off its feet, by kind: in the air, and fallen on the ground. (The
    /// angel of death has none; it is shown as the others are.)
    pub const FLYING: [u16; 8] = [0xf8, 0x98, 0x98, 0x98, 0x98, 0x98, 0x1e8, 0x98];
    pub const FALLEN: [u16; 8] = [0xf8, 0x128, 0x128, 0x128, 0x128, 0x128, 0x248, 0x128];
    /// How many turns a swing takes: its frames, each shown once; and
    /// lying fallen, which one off its feet swings as. (How many frames
    /// flying through the air has is not known; taken as as many.)
    pub const SWING_TURNS: i16 = 6;
    pub const FALLEN_TURNS: i16 = 4;
}

/// How near the place it goes for must be to the one set on, and to it,
/// to come to blows (`0x439850` with `0xe0`).
const CLOSE_ENOUGH: i32 = 0xe0;

/// How near one running at another must come to it.
const AT_HAND: i32 = 0x13a;

/// How far apart two places are along x and along z, as the original
/// takes them: from one coordinate to the other with no wrapping round.
fn apart(a: WorldPos, b: WorldPos) -> (i32, i32) {
    let along = |a: u16, b: u16| (a as i16 as i32 - b as i16 as i32).abs();
    (along(a.x, b.x), along(a.z, b.z))
}

/// Whether two places are within a reach of each other, along both.
fn within(a: WorldPos, b: WorldPos, reach: i32) -> bool {
    let (dx, dz) = apart(a, b);
    dx < reach && dz < reach
}

/// The integer square root as the original works it out (`0x586000`):
/// a guess from the highest bit set, then Newton's steps until they no
/// longer go down.
pub(crate) fn square_root(n: u32) -> u32 {
    const GUESSES: [u32; 32] = [
        1, 2, 2, 4, 5, 8, 0xb, 0x10, 0x16, 0x20, 0x2d, 0x40, 0x5a, 0x80, 0xb5, 0x100, 0x16a, 0x200,
        0x2d4, 0x400, 0x5a8, 0x800, 0xb50, 0x1000, 0x16a0, 0x2000, 0x2d41, 0x4000, 0x5a82, 0x8000,
        0xb504, 0xffff,
    ];
    if n == 0 {
        return 0;
    }
    let mut guess = GUESSES[31 - n.leading_zeros() as usize];
    loop {
        let other = n / guess;
        if other as i32 >= guess as i32 {
            return guess;
        }
        guess = (guess + other) >> 1;
    }
}

/// How far apart two places are (`0x4503f0`), the shorter way round.
pub(crate) fn distance(a: WorldPos, b: WorldPos) -> u32 {
    let (dx, dz) = a.delta_to(b);
    square_root((dx * dx + dz * dz) as u32)
}

/// The middle of the cell an order names in half cells.
pub(crate) fn middle((x, z): (u8, u8)) -> WorldPos {
    WorldPos::new(((x & 0xfe) as u16 + 1) << 8, ((z & 0xfe) as u16 + 1) << 8)
}

/// Whether a person is about where it was told to fight (`0x438af0`):
/// within the order's reach of the middle of its cell, and a cell more.
fn in_area(world: &World, thing: &Thing, kind: PersonKind, cell: (u8, u8), reach: u8) -> bool {
    let reach = if reach == 0 {
        self::reach(thing, kind, world)
    } else {
        reach as i32 + 1
    };
    within(
        thing.pos,
        area_middle(thing, middle(cell)),
        (reach + 1) * 0x200 + 0x38,
    )
}

/// Where one under an order to fight judges whether it is there from:
/// where it is going, if it made for a building's yard, else the place.
fn area_middle(thing: &Thing, place: WorldPos) -> WorldPos {
    match thing.person {
        Some(person) if person.to_yard => person.goal,
        _ => place,
    }
}

/// The stage before going for anything, under an order to go for a
/// thing (kind 28, `0x51a2a0`). Newly at it, it makes for the thing, or
/// for the yard of a building it stands among (`0x51c110`). Then on that
/// turn and every fourth it keeps after it ([`chase`]); it is done once
/// the thing is gone. Near it, it goes for it ([`choose_thing`]). What it
/// returns, if it is to end its turn there: whether it is done.
fn begin_after(
    world: &mut World,
    thing: &mut Thing,
    kind: PersonKind,
    target: ThingId,
    gives_up_order: bool,
) -> Option<bool> {
    let entered = thing.person?.entered;
    if entered {
        thing.motion.as_mut()?.entering = Entering::No;
        let person = thing.person.as_mut()?;
        person.shooting = false;
        person.entered = false;
        let (to, yard) = match world.things.get(target) {
            Some(at) => {
                let (cx, cz) = at.pos.cell();
                match world
                    .land
                    .built(cx as i32, cz as i32)
                    .and_then(|built| crate::build::building_yard(world, built.building))
                {
                    Some(yard) => (yard, true),
                    None => (at.pos, false),
                }
            }
            None => (thing.pos, false),
        };
        thing.person.as_mut()?.to_yard = yard;
        go_to(world, thing, to);
        if !near_thing(world, thing, kind, target) {
            walk(world, thing);
        }
    }
    thing.motion.as_mut()?.finds_way = true;
    thing.person.as_mut()?.groups = true;
    if entered || thing.age & 3 == 0 {
        if !chase(world, thing, target) {
            return Some(true);
        }
        if near_thing(world, thing, kind, target) {
            match choose_thing(world, kind, target) {
                Some(chosen) => {
                    if go_for(world, thing, chosen) {
                        let person = thing.person.as_mut()?;
                        person.stage = order_stage::BEGIN;
                        person.entered = true;
                        return Some(gives_up_order);
                    }
                }
                None => return Some(true),
            }
        }
    }
    (thing.person?.stage == order_stage::BEGIN).then_some(false)
}

/// How far from a thing gone after one keeps to its route there.
const CHASE_NEAR: i32 = 0x438;

/// Keeps after a thing (`0x51bf10`). Whether it is still there to go
/// after: not once it is gone or has no life left, nor, the way to it not
/// found, once it is in a vehicle. Every fourth turn: where it stands
/// among a building's cells it makes for the yard, if not already making
/// for that cell; else, far from it, it is sent to it anew if where it
/// is going is far from it too, and near it, it heads straight for it.
/// (The way to it not found and it in the air or off the land, the
/// original goes on otherwise, at stage `0xc`: not ported.)
fn chase(world: &mut World, thing: &mut Thing, target: ThingId) -> bool {
    let Some(at) = world.things.get(target).cloned() else {
        return false;
    };
    if at.person.is_some_and(|person| person.life <= 0) {
        return false;
    }
    if thing.age & 3 == 0 {
        let (cx, cz) = at.pos.cell();
        let yard = world
            .land
            .built(cx as i32, cz as i32)
            .map(|built| crate::build::building_yard(world, built.building));
        let goal = thing.person.map_or(thing.pos, |person| person.goal);
        match yard {
            Some(yard) => {
                if let Some(yard) = yard
                    && ((goal.x ^ yard.x) & 0xfe00 != 0 || (goal.z ^ yard.z) & 0xfe00 != 0)
                {
                    go_to(world, thing, yard);
                }
            }
            None => {
                let (dx, dz) = apart(at.pos, thing.pos);
                if dx >= CHASE_NEAR || dz >= CHASE_NEAR {
                    let (gx, gz) = apart(goal, at.pos);
                    if gx >= CHASE_NEAR || gz >= CHASE_NEAR {
                        go_to(world, thing, at.pos);
                    }
                } else {
                    go_straight(world, thing, at.pos);
                }
            }
        }
    }
    if thing.motion.is_some_and(|motion| motion.no_way)
        && at.person.is_some_and(|person| person.vehicle.is_some())
    {
        routes::give_up(&mut world.routes, thing);
        if let Some(motion) = thing.motion.as_mut() {
            motion.no_way = false;
        }
        return false;
    }
    true
}

/// Whether one going after a thing is near enough it to go for it
/// (`0x438af0`): within its reach of the thing, or of where it is going
/// if it made for a building's yard, and a cell more.
fn near_thing(world: &World, thing: &Thing, kind: PersonKind, target: ThingId) -> bool {
    let place = world.things.get(target).map_or(thing.pos, |at| at.pos);
    let reach = self::reach(thing, kind, world);
    within(
        thing.pos,
        area_middle(thing, place),
        (reach + 1) * 0x200 + 0x38,
    )
}

/// What one going after a thing goes for (`0x51c3c0` for kind 28): a
/// building itself; a person, or the melee it is in (a fight between
/// two is no melee: it goes for the person). A preacher goes for none
/// but preachers.
fn choose_thing(world: &World, kind: PersonKind, target: ThingId) -> Option<Chosen> {
    let at = world.things.get(target)?;
    match at.class {
        ThingClass::Building(_) => Some(Chosen::Building(target)),
        ThingClass::Person(their) => {
            if kind == PersonKind::Preacher && their != PersonKind::Preacher {
                return None;
            }
            let melee = |id| world.things.get(id).is_some_and(|fight| fight.melee.is_some());
            match at.person?.fight.filter(|&fight| melee(fight)) {
                Some(fight) => Some(Chosen::Melee(fight)),
                None => Some(Chosen::Person(target)),
            }
        }
        _ => None,
    }
}

/// How a person is shown as it goes into a state (`0x4d3ea0`): in a
/// fight standing, otherwise walking or standing as it moves or not.
/// One off its feet is shown so ([`off_its_feet`]). (Some states have
/// poses of their own; not ported, as only a fight goes by what it is
/// shown doing.)
pub(crate) fn pose(thing: &mut Thing) {
    let ThingClass::Person(kind) = thing.class else {
        return;
    };
    if let Some(off) = off_its_feet(thing, kind) {
        if let Some(person) = thing.person.as_mut() {
            person.anim = off;
        }
        return;
    }
    let (Some(person), Some(motion)) = (thing.person.as_mut(), thing.motion) else {
        return;
    };
    person.anim = if matches!(person.state, State::MELEE | State::FIGHTING) || motion.speed == 0 {
        anim::stand(kind)
    } else {
        anim::walk(kind)
    };
}

/// Stops a person where it stands (`0x4d4ee0`), shown standing, or off
/// its feet so ([`off_its_feet`]).
pub(crate) fn stop(thing: &mut Thing) {
    if let Some(motion) = thing.motion.as_mut() {
        motion.speed = 0;
    }
    let ThingClass::Person(kind) = thing.class else {
        return;
    };
    let off = off_its_feet(thing, kind);
    if let Some(person) = thing.person.as_mut() {
        person.anim = off.unwrap_or(anim::stand(kind));
    }
}

/// How one off its feet is shown (`0x4d3ff0`, `0x4d4ee0` and the like): flying
/// through the air (group 12 of `0x5a6d50`), or on the ground fallen
/// (group 2), and then no longer back to front. `None` for one on its
/// feet.
pub(crate) fn off_its_feet(thing: &mut Thing, kind: PersonKind) -> Option<u16> {
    let motion = thing.motion.as_mut()?;
    if !motion.lost_footing {
        return None;
    }
    Some(if motion.airborne {
        anim::FLYING[kind as usize]
    } else {
        motion.faces_backwards = false;
        anim::FALLEN[kind as usize]
    })
}

/// Sets a person walking at a newly drawn speed (`0x4d4f40`).
pub(crate) fn walk(world: &mut World, thing: &mut Thing) {
    let ThingClass::Person(kind) = thing.class else {
        return;
    };
    let speed = world.rules.roll_speed_for(
        kind,
        thing.person.is_some_and(|person| person.bloodlust != 0),
        &mut world.random,
    );
    set_going(thing, kind, speed);
}

/// Sets a person going at a speed, shown walking or running; or off its
/// feet, shown flying through the air (group 12 of `0x5a6d50`), or on
/// the ground fallen (group 2), no longer back to front (`0x4d4f40`,
/// `0x4d5010`).
fn set_going(thing: &mut Thing, kind: PersonKind, speed: i32) {
    let off = off_its_feet(thing, kind);
    if let (Some(motion), Some(person)) = (thing.motion.as_mut(), thing.person.as_mut()) {
        motion.speed = speed;
        person.anim = off.unwrap_or(anim::walk(kind));
    }
}

/// Sets a person running at a newly drawn speed (`0x4d5010`).
fn run(world: &mut World, thing: &mut Thing) {
    let ThingClass::Person(kind) = thing.class else {
        return;
    };
    let speed = world.rules.roll_run(kind, &mut world.random);
    set_going(thing, kind, speed);
}

/// Has one standing about fidget now and then (`0x4d4da0`): one in
/// `every` turns, drawn, it does something idle for a while. One not
/// shown idle is shown first as it is: off its feet so
/// ([`off_its_feet`]), otherwise walking or standing as it moves or not.
pub(crate) fn fidget(world: &mut World, thing: &mut Thing, every: u32) {
    let ThingClass::Person(kind) = thing.class else {
        return;
    };
    if thing
        .person
        .is_some_and(|person| !anim::IDLE.contains(&person.anim))
    {
        let off = off_its_feet(thing, kind);
        let moving = thing.motion.is_some_and(|motion| motion.speed != 0);
        if let Some(person) = thing.person.as_mut() {
            person.anim = off.unwrap_or(if moving {
                anim::walk(kind)
            } else {
                anim::stand(kind)
            });
        }
        return;
    }
    let Some(person) = thing.person.as_mut() else {
        return;
    };
    if world.random.next().is_multiple_of(every) {
        let which = (world.random.next() % 3) as usize;
        person.anim = anim::FIDGETS[which];
        person.fidgeting = shown_for(thing.class, anim::FIDGET_TURNS[which] as i16) as u8;
    }
}

/// How many turns one shows something for that has so many frames: one
/// a turn, but a firewarrior shows each twice (its drawings are of speed
/// row 18, the second half of each of their entries at `0x5a6858`, which
/// `0x5a6afb` slows by 1).
pub(crate) fn shown_for(class: ThingClass, frames: i16) -> i16 {
    if class == ThingClass::Person(PersonKind::Firewarrior) {
        frames * 2
    } else {
        frames
    }
}

/// Has a person face a way there and then, with its aim the same way.
pub(crate) fn face_now(thing: &mut Thing, angle: i32) {
    turn_at_once(thing, angle);
    if let Some(motion) = thing.motion.as_mut() {
        motion.aim = Aim::Facing(angle);
        motion.re_aim = true;
    }
}

/// Takes a person's turn under an order to fight (`0x51a2a0`). Whether
/// it is done with the order.
///
/// One guarding (kind 11, while it fights), and one sent to fight about
/// a cell (kind 19), take the same turn but for two things: finding none
/// about where it was told it is done at once, without looking about
/// itself, and it does not now and then look in its own cell for one to
/// go for instead.
pub(crate) fn order_turn(world: &mut World, thing: &mut Thing, order: Order) -> bool {
    let after = match order {
        Order::AttackThing(target) => Some(target),
        _ => None,
    };
    let (cell, reach, buildings, building, guarding) = match order {
        Order::AttackThing(_) => ((0, 0), 0, false, false, true),
        Order::Fight {
            cell,
            reach,
            buildings,
            building,
        } => (cell, reach, buildings, building, false),
        Order::Guard { cell, reach, .. } | Order::Attack { cell, reach } => {
            (cell, reach.0, false, false, true)
        }
        _ => return true,
    };
    let reaches = match order {
        Order::Guard { reach, .. } | Order::Attack { reach, .. } => reach,
        _ => (reach, reach),
    };
    let ThingClass::Person(kind) = thing.class else {
        return true;
    };
    if let Some(target) = after
        && thing
            .person
            .is_some_and(|person| person.stage == order_stage::BEGIN)
    {
        let gives_up_order = kind == PersonKind::Firewarrior;
        if let Some(done) = begin_after(world, thing, kind, target, gives_up_order) {
            return done;
        }
    }
    let Some(person) = thing.person else {
        return true;
    };
    let mut done = false;
    // A firewarrior gives up the order as it gives up what it went for,
    // unless it was sent to fight about a cell (`0x51a2a0`).
    let gives_up_order = kind == PersonKind::Firewarrior && !matches!(order, Order::Attack { .. });
    let motion = thing.motion.as_mut().unwrap();
    motion.finds_way = true;
    // Newly at a stage, it goes into no building, and is not at
    // shooting.
    if person.entered {
        motion.entering = Entering::No;
        thing.person.as_mut().unwrap().shooting = false;
    }
    if person.stage == order_stage::BEGIN && after.is_none() {
        let mut look = thing.age & 3 == 0;
        if person.entered {
            look = true;
            thing.person.as_mut().unwrap().entered = false;
            // A firewarrior told to fight (kind 21) is sent nowhere: it
            // looks about it from where it stands. (Under other orders
            // it draws its speed otherwise, `0x89d178`: not ported.)
            let stays = kind == PersonKind::Firewarrior && matches!(order, Order::Fight { .. });
            if !stays {
                let (to, yard) = make_for(world, thing, cell, reaches);
                if !yard {
                    // Looking for a spot is the path routines' work.
                    world.walker = Some(thing.id);
                }
                thing.person.as_mut().unwrap().to_yard = yard;
                go_to(world, thing, to);
                if !in_area(world, thing, kind, cell, reach) {
                    walk(world, thing);
                }
            }
        }
        thing.person.as_mut().unwrap().groups = true;
        if look && in_area(world, thing, kind, cell, reach) {
            // Failing any about where it was told, it looks about itself.
            let own = own_cell(thing);
            let around = (self::reach(thing, kind, world) & 0xfe) as u8;
            // A firewarrior sent to fight about a cell looks at
            // buildings there too.
            let building = building
                || kind == PersonKind::Firewarrior && matches!(order, Order::Attack { .. });
            // A firewarrior aboard a vehicle told to fight (kind 21)
            // looks where it was told only for the angel of death,
            // shamans and firewarriors (`0x51a2a0`).
            let aboard = kind == PersonKind::Firewarrior
                && matches!(order, Order::Fight { .. })
                && person.vehicle.is_some();
            let found = choose(world, thing, kind, cell, reach, buildings, building, aboard)
                .or_else(|| {
                    (!guarding)
                        .then(|| choose(world, thing, kind, own, around, false, false, false))?
                });
            match found {
                Some(target) => {
                    if go_for(world, thing, target) {
                        let person = thing.person.as_mut().unwrap();
                        person.stage = order_stage::BEGIN;
                        person.entered = true;
                        return gives_up_order;
                    }
                }
                None => done = true,
            }
        }
        if thing.person.unwrap().stage == order_stage::BEGIN {
            return done;
        }
    }
    // Now and then it looks for one in its own cell to go for instead.
    if thing.age & 3 == 0
        && !guarding
        && let Some(target) = choose(world, thing, kind, own_cell(thing), 0, false, false, false)
        && go_for(world, thing, target)
    {
        let person = thing.person.as_mut().unwrap();
        person.stage = order_stage::BEGIN;
        person.entered = true;
        return gives_up_order;
    }
    let person = thing.person.unwrap();
    if matches!(
        person.stage,
        order_stage::SHOOT_PERSON | order_stage::SHOOT_BUILDING
    ) {
        let target = person.work;
        if target.is_none_or(|target| shoot(world, thing, target, person.stage)) {
            // Begun anew, it is no longer at shooting.
            let person = thing.person.as_mut().unwrap();
            person.stage = order_stage::BEGIN;
            person.entered = true;
            person.shooting = false;
            return gives_up_order;
        }
        return done;
    }
    let person = thing.person.unwrap();
    if person.stage == order_stage::MELEE {
        match to_melee(world, thing) {
            Joining::Going => {}
            Joining::GaveUp => {
                let person = thing.person.as_mut().unwrap();
                person.stage = order_stage::BEGIN;
                person.entered = true;
            }
            Joining::Join(id) => {
                if !melee::join(world, thing, id) {
                    thing.person.as_mut().unwrap().stage = order_stage::JOINED;
                }
            }
        }
        return done;
    }
    if matches!(person.stage, order_stage::SHAPE | order_stage::TRAMPLE) {
        if !crate::siege::at_shape(world, thing, person.stage) {
            let person = thing.person.as_mut().unwrap();
            person.stage = order_stage::BEGIN;
            person.entered = true;
        }
        return done;
    }
    if person.stage == order_stage::BUILDING {
        match crate::siege::turn(world, thing) {
            crate::siege::Siege::Going => {}
            crate::siege::Siege::GiveUp => {
                let person = thing.person.as_mut().unwrap();
                person.stage = order_stage::BEGIN;
                person.entered = true;
            }
            crate::siege::Siege::SetOn(out) => start(world, thing, out, Setting::LetOut),
        }
        return done;
    }
    let target = person
        .work
        .and_then(|id| world.things.get(id))
        .filter(|target| target.person.is_some());
    let mut give_up = true;
    let mut set_on = None;
    let mut on_building = false;
    if let Some(target) = target.cloned()
        && target.tribe != thing.tribe
        && target.person.is_some_and(|their| their.life > 0)
    {
        let their = target.person.unwrap();
        match person.stage {
            order_stage::PERSON => {
                give_up = false;
                let mut look = thing.age & 3 == 0;
                if person.entered {
                    let person = thing.person.as_mut().unwrap();
                    person.target = Some(target.id);
                    person.countdown = 0x40;
                    person.entered = false;
                    look = true;
                }
                // Every fourth turn it looks whether the one it goes for
                // stands among a building's cells, to go for it there.
                let (cx, cz) = target.pos.cell();
                if let Some(built) = look
                    .then(|| world.land.built(cx as i32, cz as i32))
                    .flatten()
                {
                    let person = thing.person.as_mut().unwrap();
                    person.stage = order_stage::AT_BUILDING;
                    person.entered = true;
                    person.target = Some(built.building);
                    return done;
                }
                let mut join = false;
                match approach(world, thing, CLOSE_ENOUGH) {
                    Approach::There => match their.fight {
                        Some(fight) if is_fight(world, fight) => join = true,
                        Some(_) => give_up = true,
                        None => set_on = Some(target.id),
                    },
                    Approach::Going => {
                        let goal = thing.person.unwrap().goal;
                        join = their.fight.is_some() && within(goal, thing.pos, 0x118);
                    }
                    Approach::GaveUp => give_up = true,
                }
                if join {
                    let person = thing.person.as_mut().unwrap();
                    person.stage = order_stage::JOIN;
                    person.entered = true;
                }
            }
            order_stage::JOIN => {
                give_up = false;
                if person.entered {
                    let person = thing.person.as_mut().unwrap();
                    person.countdown = 8;
                    person.fresh = false;
                    person.entered = false;
                    thing.motion.as_mut().unwrap().speed = 0;
                }
                fidget(world, thing, 8);
                let mut again = !their.fight.is_some_and(|fight| is_fight(world, fight));
                if waited(world, thing) {
                    again = true;
                }
                if again {
                    let own = own_cell(thing);
                    let around = (self::reach(thing, kind, world) & 0xfe) as u8;
                    match choose(world, thing, kind, own, around, false, false, false) {
                        Some(next) => give_up = go_for(world, thing, next),
                        None => give_up = true,
                    }
                }
            }
            order_stage::AT_BUILDING if their.fight.is_none() => {
                give_up = false;
                match at_building(world, thing, &target) {
                    AtBuilding::Going => {}
                    AtBuilding::SetOn => {
                        set_on = Some(target.id);
                        on_building = true;
                    }
                    AtBuilding::Left => {
                        let person = thing.person.as_mut().unwrap();
                        person.stage = order_stage::PERSON;
                        person.entered = true;
                    }
                    AtBuilding::GaveUp => give_up = true,
                }
            }
            // Fights at vehicles: not ported.
            _ => {}
        }
    }
    if give_up {
        // Begun anew, it is no longer at shooting.
        let person = thing.person.as_mut().unwrap();
        person.stage = order_stage::BEGIN;
        person.entered = true;
        person.shooting = false;
        return done || gives_up_order;
    }
    if let Some(defender) = set_on {
        let mode = if on_building {
            Setting::AtBuilding
        } else {
            Setting::Open
        };
        start(world, thing, defender, mode);
    }
    done
}

/// Where one under an order to fight first makes for (`0x51c110`): the
/// middle of the order's cell, or, where it may not stand, of the
/// nearest cell about it where it may (rings 0 to 16, mode 2 of
/// `0x49a2f0`). Where buildings stand on every cell about it, as far as
/// the order reaches either way, the yard of the building on the first
/// of them, at the least x and z; then it judges whether it is there by
/// where it is going (flag `0x80000` of `0x10`). Whether that is so.
fn make_for(
    world: &World,
    thing: &Thing,
    (x, z): (u8, u8),
    (reach_x, reach_z): (u8, u8),
) -> (WorldPos, bool) {
    let (cx, cz) = ((x >> 1) as i32, (z >> 1) as i32);
    let (first_x, first_z) = (
        (x.wrapping_sub(reach_x) >> 1) as i32,
        (z.wrapping_sub(reach_z) >> 1) as i32,
    );
    let open = (0..=reach_z as i32).any(|j| {
        (0..=reach_x as i32).any(|i| world.land.built(first_x + i, first_z + j).is_none())
    });
    if !open {
        if let Some(yard) = world
            .land
            .taken_by(first_x, first_z)
            .and_then(|building| crate::build::building_yard(world, building))
        {
            return (yard, true);
        }
        return (middle((x, z)), true);
    }
    if !shut(world, thing, cx, cz) {
        return (middle((x, z)), false);
    }
    let to = crate::rings::cells_from(0, 0, 16)
        .map(|(dx, dz)| ((cx + dx).rem_euclid(128), (cz + dz).rem_euclid(128)))
        .find(|&(cx, cz)| !shut(world, thing, cx, cz))
        .map_or(middle((x, z)), |(cx, cz)| {
            middle(((cx * 2) as u8, (cz * 2) as u8))
        });
    (to, false)
}

/// How steep a cell may be, from its lowest corner to its highest, for
/// one to make for it (`0x5aa450`).
const STEEPEST: i32 = 0x180;

/// Whether one may not make for a cell (`0x518070`), as one who goes
/// into no building: a building stands on it, but for the one it is
/// among the cells of itself; or the cell is too steep or not land all
/// over. (Its flag 4 stops it too, and one who may go into buildings
/// judges them otherwise; not ported.)
fn shut(world: &World, thing: &Thing, cx: i32, cz: i32) -> bool {
    if let Some(built) = world.land.built(cx, cz) {
        let (own_x, own_z) = thing.pos.cell();
        let among = thing
            .motion
            .is_some_and(|motion| motion.among)
            .then(|| world.land.built(own_x as i32, own_z as i32))
            .flatten();
        return among.is_none_or(|own| own.building != built.building);
    }
    rough(world, cx, cz)
}

/// Whether the ground of a cell is too steep to make for, or not land
/// all over.
pub(crate) fn rough(world: &World, cx: i32, cz: i32) -> bool {
    let corners =
        [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(i, j)| world.land.height(cx + i, cz + j) as i32);
    let spread = corners.iter().max().unwrap() - corners.iter().min().unwrap();
    spread > STEEPEST || !world.land.is_all_land(cx, cz)
}

/// How going for one at a building ends for the turn.
enum AtBuilding {
    Going,
    /// Both stand among its cells: it sets on the other there.
    SetOn,
    /// The other has left them.
    Left,
    GaveUp,
}

/// Goes for an enemy person who stands among a building's cells
/// (`0x51a2a0`, stage 6): standing among them too, it sets on it at
/// once; else it goes to the building's yard, and there sets on it if
/// it is still among them.
fn at_building(world: &mut World, thing: &mut Thing, target: &Thing) -> AtBuilding {
    let person = thing.person.unwrap();
    let Some(building) = person.target.and_then(|id| world.things.get(id)).cloned() else {
        return AtBuilding::GaveUp;
    };
    let taken = |at: WorldPos| {
        let (cx, cz) = at.cell();
        world.land.taken_by(cx as i32, cz as i32)
    };
    let theirs = taken(target.pos);
    if person.entered {
        let mine = taken(thing.pos);
        let person = thing.person.as_mut().unwrap();
        person.entered = false;
        if mine == Some(building.id) && theirs == Some(building.id) {
            return AtBuilding::SetOn;
        }
        person.fresh = true;
        person.countdown = 0x40;
        person.activity = crate::siege::step::TO_YARD;
    }
    let person = thing.person.as_mut().unwrap();
    person.countdown -= 1;
    if person.countdown < 0 {
        return AtBuilding::GaveUp;
    }
    // It goes as one working at the building.
    person.work = Some(building.id);
    let there = crate::siege::to_yard(world, thing, &building);
    thing.person.as_mut().unwrap().work = Some(target.id);
    match there {
        false => AtBuilding::Going,
        true if theirs == Some(building.id) => AtBuilding::SetOn,
        true => AtBuilding::Left,
    }
}

/// The cell a person stands in, in half cells as orders name them.
fn own_cell(thing: &Thing) -> (u8, u8) {
    (
        (thing.pos.x >> 8) as u8 & 0xfe,
        (thing.pos.z >> 8) as u8 & 0xfe,
    )
}

/// Whether a thing is a fight between two.
fn is_fight(world: &World, id: ThingId) -> bool {
    world
        .things
        .get(id)
        .is_some_and(|thing| thing.fight.is_some())
}

/// Has a person go for what it chose (`0x520300`, and what comes before).
///
/// A firewarrior goes to shoot at a person or a building instead, facing
/// it: if it may shoot it from where it stands it stops there; if not it
/// walks on, unless it is within [`NEAR_ENOUGH_TO_SHOOT`] of where it was
/// told to fight, when it gives up. Whether it gives up.
fn go_for(world: &mut World, thing: &mut Thing, chosen: Chosen) -> bool {
    let firewarrior = thing.class == ThingClass::Person(PersonKind::Firewarrior);
    let (stage, target) = match chosen {
        Chosen::Melee(id) => (order_stage::MELEE, id),
        Chosen::Person(id) if firewarrior => (order_stage::SHOOT_PERSON, id),
        Chosen::Person(id) => (order_stage::PERSON, id),
        Chosen::Building(id) if firewarrior => (order_stage::SHOOT_BUILDING, id),
        Chosen::Building(id) => (order_stage::BUILDING, id),
        Chosen::Shape(id) => (order_stage::SHAPE, id),
    };
    if let Some(person) = thing.person.as_mut() {
        person.stage = stage;
        person.entered = true;
        person.work = Some(target);
        person.groups = false;
    }
    if !firewarrior {
        walk(world, thing);
        return false;
    }
    let Some(at) = world.things.get(target).cloned() else {
        walk(world, thing);
        return false;
    };
    let (dx, dz) = thing.pos.delta_to(at.pos);
    turn_at_once(thing, bearing(dx, dz) & 0x7ff);
    if may_shoot(world, thing, &at) {
        stop(thing);
        let here = thing.pos;
        go_to(world, thing, here);
        return false;
    }
    let goal = thing.person.map_or(thing.pos, |person| person.goal);
    let apart = |a: u16, b: u16| (a as i16 as i32 - b as i16 as i32).abs();
    if apart(goal.x, thing.pos.x) < NEAR_ENOUGH_TO_SHOOT
        && apart(goal.z, thing.pos.z) < NEAR_ENOUGH_TO_SHOOT
    {
        return true;
    }
    walk(world, thing);
    false
}

/// Whether a firewarrior may shoot at a thing from where it stands
/// (`0x51f990`): within its reach of it along each axis (of a
/// building's front), and with no land in the way. Its reach is
/// what it watches with nothing to do ([`REACH`], the byte at
/// `0x5a71a4`) by its height ([`by_height`]), made odd, in half cells,
/// and `0x38` more. The way is looked along in steps of
/// [`SIGHT_STEP`], at most [`SIGHT_STEPS`], from it to the thing and
/// its height: land more than [`SIGHT_CLEAR`] above the line at any step
/// is in the way.
///
/// (In some mode of the game, bit 2 of `0x89d17c`, it is not ported.)
fn may_shoot(world: &World, thing: &Thing, at: &Thing) -> bool {
    may_shoot_further(world, thing, at, 0)
}

/// [`may_shoot`], with so many half cells more (`0x51f990`'s third
/// number, 2 for 1).
fn may_shoot_further(world: &World, thing: &Thing, at: &Thing, more: i32) -> bool {
    let cells = by_height(world, thing, REACH[PersonKind::Firewarrior as usize][0]);
    let reach = ((cells | 1) + more) * 0x200 / 2 + 0x38;
    let place = match at.class {
        ThingClass::Building(_) => {
            crate::build::building_front_and_yard(world, at.id).map_or(at.pos, |(front, _)| front)
        }
        _ => at.pos,
    };
    let apart = |a: u16, b: u16| (a as i16 as i32 - b as i16 as i32).abs();
    if apart(place.x, thing.pos.x) >= reach || apart(place.z, thing.pos.z) >= reach {
        return false;
    }
    let far = distance(thing.pos, at.pos) as i32;
    let (dx, dz) = thing.pos.delta_to(at.pos);
    let way = bearing(dx, dz) & 0x7ff;
    let steps = (far / SIGHT_STEP).clamp(1, SIGHT_STEPS);
    let step = far / steps;
    let rise = (at.height as i32 - thing.height as i32) / steps;
    let (sx, sz) = (
        (crate::motion::sine(way) * step) >> 16,
        (crate::motion::cosine(way) * step) >> 16,
    );
    let (mut x, mut z, mut height) = (thing.pos.x, thing.pos.z, thing.height as i32);
    for _ in 0..steps {
        x = x.wrapping_add(sx as u16);
        z = z.wrapping_add(sz as u16);
        height += rise;
        if height + SIGHT_CLEAR < world.land.height_at(WorldPos::new(x, z)) as i32 {
            return false;
        }
    }
    true
}

/// A firewarrior's turn shooting at what it went for (stages 10 and 11
/// of `0x51a2a0`). Whether it gives up: when what it shoots at is gone,
/// a person dead, a building its own tribe's, or it may not shoot at it
/// from where it is.
///
/// * Newly at the stage, if it may shoot it waits to shoot again; but
///   if its wait is over it shoots, stopped and facing what it shoots
///   at there and then.
/// * Shooting ([`shooting::FIRE`]), newly: it is shown shooting, the
///   other firewarriors of its tribe in its cell wait 0, 1, 2 ... turns
///   more in the order of the cell's list, it stops, and it shoots
///   ([`crate::shots::fire`]), keeping the second shot. For
///   [`SHOOTING_TURNS`] turns it is at it, then it waits after.
/// * Waiting after ([`shooting::AFTER`]), shown shooting, for
///   [`AFTER_SHOT`] turns, or until its shot is gone; then it lowers its
///   arms (`0x518390`) and gives up, to look again.
/// * Waiting to shoot again ([`shooting::WAIT`]), for
///   [`WAITING_TO_SHOOT`] turns at most: once its wait is over it gives
///   up, to look again.
///
/// (Shooting from a vehicle, `0x9f`, and bit `0x200` of `0x76` as it
/// shoots are not ported.)
fn shoot(world: &mut World, thing: &mut Thing, target: ThingId, stage: u8) -> bool {
    let Some(at) = world.things.get(target).cloned() else {
        return true;
    };
    let gone = if stage == order_stage::SHOOT_PERSON {
        !at.person.is_some_and(|their| their.life > 0)
    } else {
        !matches!(at.class, ThingClass::Building(_)) || at.tribe == thing.tribe
    };
    if gone {
        return true;
    }
    let person = thing.person.unwrap();
    if person.entered {
        thing.person.as_mut().unwrap().entered = false;
        if !may_shoot(world, thing, &at) {
            return true;
        }
        let mut activity = shooting::WAIT;
        if person.reload == 0 {
            if let Some(motion) = thing.motion.as_mut() {
                motion.speed = 0;
            }
            let (dx, dz) = thing.pos.delta_to(at.pos);
            let way = bearing(dx, dz) & 0x7ff;
            if let Some(motion) = thing.motion.as_mut() {
                motion.aim = Aim::Facing(way);
            }
            turn_at_once(thing, way);
            activity = shooting::FIRE;
        }
        let person = thing.person.as_mut().unwrap();
        person.fresh = true;
        person.activity = activity;
    }
    let person = thing.person.unwrap();
    match person.activity {
        shooting::FIRE => {
            thing.person.as_mut().unwrap().shooting = true;
            if person.fresh {
                thing.person.as_mut().unwrap().fresh = false;
                melee::show(thing, SHOOTING);
                let (cx, cz) = thing.pos.cell();
                let others: Vec<ThingId> = world
                    .things
                    .in_cell(cx, cz)
                    .filter(|&id| id != thing.id)
                    .collect();
                let mut more = 0u8;
                for id in others {
                    if let Some(other) = world.things.get_mut(id)
                        && other.class == ThingClass::Person(PersonKind::Firewarrior)
                        && other.tribe == thing.tribe
                        && let Some(their) = other.person.as_mut()
                    {
                        their.reload = their.reload.wrapping_sub(more);
                        more = more.wrapping_add(1);
                    }
                }
                if let Some(motion) = thing.motion.as_mut() {
                    motion.speed = 0;
                }
                thing.person.as_mut().unwrap().countdown = SHOOTING_TURNS;
                let shot = crate::shots::fire(world, thing, at.pos, at.height, Some(target));
                thing.person.as_mut().unwrap().target = shot;
            }
            keep_shot(world, thing);
            let person = thing.person.as_mut().unwrap();
            if person.countdown != 0 {
                person.countdown -= 1;
                if person.countdown == 0 {
                    person.activity = shooting::AFTER;
                    person.fresh = true;
                }
            }
            false
        }
        shooting::AFTER => {
            if person.fresh {
                thing.person.as_mut().unwrap().fresh = false;
                melee::show(thing, SHOOTING);
                thing.person.as_mut().unwrap().countdown = AFTER_SHOT;
            }
            keep_shot(world, thing);
            let person = thing.person.as_mut().unwrap();
            if person.countdown != 0 {
                person.countdown -= 1;
            }
            if person.target.is_none() || person.countdown <= 0 {
                lower(world, thing);
                return true;
            }
            false
        }
        shooting::WAIT => {
            let person = thing.person.as_mut().unwrap();
            if std::mem::take(&mut person.fresh) {
                person.countdown = WAITING_TO_SHOOT;
            }
            person.countdown -= 1;
            person.countdown <= 0 || person.reload == 0
        }
        _ => false,
    }
}

/// A firewarrior forgets its shot once it is gone.
fn keep_shot(world: &World, thing: &mut Thing) {
    if let Some(person) = thing.person.as_mut()
        && person
            .target
            .is_some_and(|shot| world.things.get(shot).is_none())
    {
        person.target = None;
    }
}

/// A firewarrior done shooting (`0x518390`) stops and fidgets. Aboard
/// a vehicle it is no longer at shooting, and stands, to be seated
/// again ([`GOT_IN`]).
///
/// [`GOT_IN`]: pop_world::vehicle::flag::GOT_IN
///
/// (In a guard tower it is shown otherwise: not ported.)
fn lower(world: &mut World, thing: &mut Thing) {
    if let Some(motion) = thing.motion.as_mut() {
        motion.speed = 0;
    }
    if let Some(vehicle) = thing.person.and_then(|person| person.vehicle) {
        if let Some(record) = world
            .things
            .get_mut(vehicle)
            .and_then(|vehicle| vehicle.vehicle.as_mut())
        {
            record.flags |= pop_world::vehicle::flag::GOT_IN;
        }
        if let Some(person) = thing.person.as_mut() {
            person.shooting = false;
        }
        stop(thing);
        return;
    }
    fidget(world, thing, 8);
}

/// How going for one ends for the turn.
enum Approach {
    Going,
    There,
    GaveUp,
}

/// Goes for the one a person sets on (`0x439850`): newly begun, it sets
/// off for it facing it; it keeps after it as it moves off, and gives up
/// when its countdown runs out or it finds no way.
fn approach(world: &mut World, thing: &mut Thing, near: i32) -> Approach {
    let target = thing
        .person
        .and_then(|person| person.target)
        .and_then(|id| world.things.get(id))
        .map(|target| target.pos);
    if thing.person.is_some_and(|person| person.fresh) {
        thing.person.as_mut().unwrap().fresh = false;
        // It may go onto the cells of the building where what it goes
        // for stands.
        thing.motion.as_mut().unwrap().entering = Entering::Target;
        walk(world, thing);
        if let Some(to) = target {
            go_to(world, thing, to);
            let (dx, dz) = thing.pos.delta_to(to);
            turn_at_once(thing, bearing(dx, dz) & 0x7ff);
        }
        thing.motion.as_mut().unwrap().slows_to_stop = true;
    }
    let mut how = Approach::GaveUp;
    if let Some(to) = target {
        let person = thing.person.as_mut().unwrap();
        person.countdown -= 1;
        if person.countdown != 0 {
            if !within(person.goal, to, near / 2 + 0x38) {
                go_to(world, thing, to);
            }
            let goal = thing.person.unwrap().goal;
            how = if within(goal, thing.pos, near + 0x38) {
                Approach::There
            } else {
                Approach::Going
            };
        }
    }
    let motion = thing.motion.as_mut().unwrap();
    if motion.no_way {
        motion.no_way = false;
        how = Approach::GaveUp;
    }
    how
}

/// Waits where it is (`0x4391a0`): every 32 turns it looks another way,
/// drawn. Whether its countdown has run out.
fn waited(world: &mut World, thing: &mut Thing) -> bool {
    if thing.person.is_some_and(|person| person.fresh) {
        thing.person.as_mut().unwrap().fresh = false;
        stop(thing);
    }
    if thing.age & 0x1f == 0 {
        let angle = (world.random.next() & 0x7ff) as i32;
        routes::give_up(&mut world.routes, thing);
        let motion = thing.motion.as_mut().unwrap();
        motion.aim = Aim::Facing(angle);
        motion.re_aim = true;
    }
    let person = thing.person.as_mut().unwrap();
    person.countdown -= 1;
    person.countdown == 0
}

/// What one chooses to go for.
#[derive(Debug, Clone, Copy)]
enum Chosen {
    /// A melee to join.
    Melee(ThingId),
    /// An enemy person.
    Person(ThingId),
    /// An enemy's building.
    Building(ThingId),
    /// The shape of an enemy's building.
    Shape(ThingId),
}

/// Chooses what to go for about a place (`0x51c4c0`): of the enemy
/// people there not fighting hand to hand, and the melees, in bands by
/// how much further they are than the nearest (`0x200` a band), the
/// first in the nearest band, a melee it could join before a person,
/// that not enough are coming for already; failing any, the first of
/// them. Failing those, a melee it cannot join that not enough are coming
/// for, or with `any_melee` any. It counts as one more coming for what
/// it chose. People off the ground, or aboard a vehicle, are passed
/// over. (Buildings, and what
/// is in them, are not ported.)
///
/// A firewarrior `aboard` a vehicle chooses only among the angel of
/// death, shamans and firewarriors (see [`fire_chooses`]).
#[allow(clippy::too_many_arguments)]
fn choose(
    world: &mut World,
    thing: &Thing,
    kind: PersonKind,
    (x, z): (u8, u8),
    reach: u8,
    any_melee: bool,
    buildings: bool,
    aboard: bool,
) -> Option<Chosen> {
    let tribe = thing.tribe?;
    if kind == PersonKind::Preacher {
        return preacher_chooses(world, thing, tribe, (x, z), reach);
    }
    if kind == PersonKind::Firewarrior {
        let chosen = fire_chooses(world, thing, tribe, (x, z), reach, buildings, aboard)?;
        mark_chosen(world, chosen, true);
        return Some(chosen);
    }
    let mut found: Vec<(ThingId, u32)> = Vec::new();
    'cells: for row in 0..=reach {
        let hz = z.wrapping_sub(reach).wrapping_add(2 * row);
        for column in 0..=reach {
            let hx = x.wrapping_sub(reach).wrapping_add(2 * column);
            let (cx, cz) = ((hx >> 1) as usize, (hz >> 1) as usize);
            for id in world.things.in_cell(cx, cz) {
                let Some(other) = world.things.get(id) else {
                    continue;
                };
                let in_melee = other
                    .person
                    .and_then(|person| person.fight)
                    .is_some_and(|fight| !is_fight(world, fight));
                // One off the ground, or aboard a vehicle, is passed
                // over.
                let airborne = other.motion.is_some_and(|motion| motion.airborne)
                    || other.person.is_some_and(|person| person.vehicle.is_some());
                if other.melee.is_some()
                    || (is_enemy(world, kind, tribe, other)
                        && !crate::people::passes(thing, other)
                        && !in_melee
                        && !airborne)
                {
                    found.push((id, distance(thing.pos, other.pos)));
                    if found.len() >= 64 {
                        break 'cells;
                    }
                }
            }
            // An enemy's building there, once.
            if buildings
                && let Some(built) = world.land.built(cx as i32, cz as i32)
                && built.tribe.is_some_and(|owner| owner != tribe)
                && !found.iter().any(|&(id, _)| id == built.building)
                && let Some(building) = world.things.get(built.building)
            {
                found.push((built.building, distance(thing.pos, building.pos)));
                if found.len() >= 64 {
                    break 'cells;
                }
            }
            // Or the shape of one laid out there, once.
            let inside = thing.person.is_some_and(|person| person.inside);
            if buildings
                && let Some(shape) =
                    crate::siege::shape_seen(world, tribe, cx as i32, cz as i32, inside)
                && !found.iter().any(|&(id, _)| id == shape)
                && let Some(site) = world.things.get(shape)
            {
                found.push((shape, distance(thing.pos, site.pos)));
                if found.len() >= 64 {
                    break 'cells;
                }
            }
        }
    }
    // Sorted by how far, those as far kept in the order found.
    found.sort_by_key(|&(_, far)| far);
    let nearest = found.first().map_or(0, |&(_, far)| far);
    let mut joinable = Vec::new();
    let mut people = Vec::new();
    let mut full = Vec::new();
    let mut standing = Vec::new();
    let mut shapes = Vec::new();
    for &(id, far) in &found {
        let band = (far - nearest) >> 9;
        let other = world.things.get(id).unwrap();
        if other.building.is_some() {
            standing.push((id, band));
        } else if other.shape.is_some() {
            shapes.push((id, band));
        } else if other.melee.is_none() {
            people.push((id, band));
        } else if melee::slot(world, other, thing) != 0 {
            joinable.push((id, band));
        } else {
            full.push((id, band));
        }
    }
    let fire = kind == PersonKind::Firewarrior;
    let beset = |id: ThingId| {
        world
            .things
            .get(id)
            .is_some_and(|other| match (other.melee, other.person) {
                (Some(melee), _) => !fire && melee.beset,
                (_, Some(person)) if fire => person.beset_by_fire,
                (_, Some(person)) => person.beset,
                _ => crate::siege::beset(other, fire),
            })
    };
    let chosen =
        if !joinable.is_empty() || !people.is_empty() || !standing.is_empty() || !shapes.is_empty()
        {
            let last = found.last().map_or(0, |&(_, far)| (far - nearest) >> 9);
            let first = |pick: &dyn Fn(ThingId) -> bool| {
                (0..=last).find_map(|band| {
                    let melee = joinable.iter().find(|&&(id, at)| at == band && pick(id));
                    let person = people.iter().find(|&&(id, at)| at == band && pick(id));
                    let building = standing.iter().find(|&&(id, at)| at == band && pick(id));
                    let shape = shapes.iter().find(|&&(id, at)| at == band && pick(id));
                    melee
                        .map(|&(id, _)| Chosen::Melee(id))
                        .or(person.map(|&(id, _)| Chosen::Person(id)))
                        .or(building.map(|&(id, _)| Chosen::Building(id)))
                        .or(shape.map(|&(id, _)| Chosen::Shape(id)))
                })
            };
            first(&|id| !beset(id)).or_else(|| first(&|_| true))?
        } else {
            let id = full
                .iter()
                .find(|&&(id, _)| !beset(id))
                .or(full.first().filter(|_| any_melee))?
                .0;
            Chosen::Melee(id)
        };
    mark_chosen(world, chosen, fire);
    Some(chosen)
}

/// What is chosen is set on by one more (`0x51fe40`): by fire, or by
/// hand, when three set on it at once.
fn mark_chosen(world: &mut World, chosen: Chosen, fire: bool) {
    match chosen {
        Chosen::Melee(id) => count_coming(world, id),
        Chosen::Building(id) | Chosen::Shape(id) => crate::siege::count_coming(world, id, fire),
        Chosen::Person(id) => {
            let Some(person) = world
                .things
                .get_mut(id)
                .and_then(|thing| thing.person.as_mut())
            else {
                return;
            };
            if fire {
                person.attacked_for = 0x30;
                person.beset_by_fire = true;
            } else if !person.beset {
                person.attackers = person.attackers.wrapping_add(1);
                person.attacked_for = 0x30;
                if person.attackers >= 3 {
                    person.beset = true;
                }
            }
        }
    }
}

/// What a firewarrior chooses to shoot at about a place (`0x51d0b0`, from
/// `0x51c3c0`), through the cells about it as [`choose`] goes, the first
/// 64 found: enemy people it may shoot at ([`may_shoot`]), not listening
/// to a preacher, never a melee; and with `buildings` (an order of kind
/// 19, or one with flag 2, a building seen) an enemy's building in a cell
/// of theirs, or the shape of one, that it may shoot at, once each.
///
/// The nearest person within `0x480` it takes. Otherwise, by how far,
/// the first of the angel of death, shamans, firewarriors, people in
/// vehicles, other people, buildings and shapes that no other
/// firewarrior is set on yet, or failing that the first of them at all.
///
/// With `aboard` it takes only the first three (bit 1 of its last
/// argument). (People in vehicles are told apart by flag `0x2000000` of
/// `0x10`, which is not ported.)
fn fire_chooses(
    world: &World,
    thing: &Thing,
    tribe: Tribe,
    (x, z): (u8, u8),
    reach: u8,
    buildings: bool,
    aboard: bool,
) -> Option<Chosen> {
    let inside = thing.person.is_some_and(|person| person.inside);
    let mut found: Vec<(ThingId, u32)> = Vec::new();
    'cells: for row in 0..=reach {
        let hz = z.wrapping_sub(reach).wrapping_add(2 * row);
        for column in 0..=reach {
            let hx = x.wrapping_sub(reach).wrapping_add(2 * column);
            let (cx, cz) = ((hx >> 1) as usize, (hz >> 1) as usize);
            for id in world.things.in_cell(cx, cz) {
                let Some(other) = world.things.get(id) else {
                    continue;
                };
                if is_enemy(world, PersonKind::Firewarrior, tribe, other)
                    && other
                        .person
                        .is_some_and(|their| their.state != crate::preach::LISTENING)
                    && may_shoot(world, thing, other)
                {
                    found.push((id, distance(thing.pos, other.pos)));
                    if found.len() >= 64 {
                        break 'cells;
                    }
                }
            }
            if !buildings {
                continue;
            }
            let (cx, cz) = (cx as i32, cz as i32);
            let at = match world.land.built(cx, cz) {
                Some(built) => built
                    .tribe
                    .filter(|&owner| owner != tribe && !world.allied(tribe, Some(owner)))
                    .map(|_| built.building),
                None => crate::siege::shape_seen(world, tribe, cx, cz, inside).filter(|&id| {
                    world
                        .things
                        .get(id)
                        .is_some_and(|site| !world.allied(tribe, site.tribe))
                }),
            };
            if let Some(id) = at
                && let Some(at) = world.things.get(id)
                && may_shoot(world, thing, at)
                && !found.iter().any(|&(seen, _)| seen == id)
            {
                found.push((id, distance(thing.pos, at.pos)));
                if found.len() >= 64 {
                    break 'cells;
                }
            }
        }
    }
    found.sort_by_key(|&(_, far)| far);
    let kind_of = |id: ThingId| world.things.get(id).map(|other| other.class);
    if let Some(&(id, _)) = found
        .iter()
        .take_while(|&&(_, far)| far <= 0x480)
        .find(|&&(id, _)| matches!(kind_of(id), Some(ThingClass::Person(_))))
    {
        return Some(Chosen::Person(id));
    }
    // Which it goes for first, from 0.
    let rank = |id: ThingId| -> Option<u8> {
        let other = world.things.get(id)?;
        let rank = match other.class {
            ThingClass::Person(PersonKind::AngelOfDeath) => 0,
            ThingClass::Person(PersonKind::Shaman) => 1,
            ThingClass::Person(PersonKind::Firewarrior) => 2,
            ThingClass::Person(_) if other.person.is_some_and(|their| their.vehicle.is_some()) => 4,
            ThingClass::Person(_) => 5,
            _ if other.building.is_some() => 6,
            _ if other.shape.is_some() => 7,
            _ => return None,
        };
        (!aboard || rank <= 2).then_some(rank)
    };
    let beset = |id: ThingId| {
        world
            .things
            .get(id)
            .is_some_and(|other| match other.person {
                Some(person) => person.beset_by_fire,
                None => crate::siege::beset(other, true),
            })
    };
    let first = |free: bool| {
        (0..8).find_map(|which| {
            found
                .iter()
                .find(|&&(id, _)| rank(id) == Some(which) && !(free && beset(id)))
                .map(|&(id, _)| id)
        })
    };
    let id = first(true).or_else(|| first(false))?;
    let other = world.things.get(id)?;
    Some(if other.building.is_some() {
        Chosen::Building(id)
    } else if other.shape.is_some() {
        Chosen::Shape(id)
    } else {
        Chosen::Person(id)
    })
}

/// What a preacher chooses to go for about a place (`0x51ce50`, from
/// `0x51c3c0`): the nearest enemy preacher or shaman there, not off the
/// ground, in a fight nor in a vehicle, the first of equals. Nobody counts
/// him coming.
fn preacher_chooses(
    world: &World,
    thing: &Thing,
    tribe: Tribe,
    (x, z): (u8, u8),
    reach: u8,
) -> Option<Chosen> {
    let mut nearest = None;
    let mut best = 0xfff_ffff;
    for row in 0..=reach {
        let hz = z.wrapping_sub(reach).wrapping_add(2 * row);
        for column in 0..=reach {
            let hx = x.wrapping_sub(reach).wrapping_add(2 * column);
            let (cx, cz) = ((hx >> 1) as usize, (hz >> 1) as usize);
            for id in world.things.in_cell(cx, cz) {
                let Some(other) = world.things.get(id) else {
                    continue;
                };
                let preaches = matches!(
                    other.class,
                    ThingClass::Person(PersonKind::Preacher | PersonKind::Shaman)
                );
                let airborne = other.motion.is_some_and(|motion| motion.airborne);
                let taken_up = other
                    .person
                    .is_some_and(|person| person.fight.is_some() || person.vehicle.is_some());
                if !preaches
                    || airborne
                    || taken_up
                    || !is_enemy(world, PersonKind::Preacher, tribe, other)
                {
                    continue;
                }
                let far = crate::melee::distance_squared(thing.pos, other.pos);
                if far < best {
                    best = far;
                    nearest = Some(id);
                }
            }
        }
    }
    nearest.map(Chosen::Person)
}

/// One more is coming to join a melee: once there are as many coming as
/// four and the middle's strength in braves, it is beset.
fn count_coming(world: &mut World, id: ThingId) {
    let Some(melee) = world.things.get(id).and_then(|thing| thing.melee) else {
        return;
    };
    let Some(ThingClass::Person(middle)) = melee
        .middle
        .and_then(|middle| world.things.get(middle))
        .map(|middle| middle.class)
    else {
        return;
    };
    let strength = &world.rules.fight_damage;
    let enough = strength[middle as usize] / strength[PersonKind::Brave as usize] + 4;
    let melee = world.things.get_mut(id).unwrap().melee.as_mut().unwrap();
    if melee.attackers as i32 >= enough {
        melee.beset = true;
    } else {
        melee.attacked_for = 0x20;
        melee.attackers = melee.attackers.wrapping_add(1);
    }
}

/// Lets a person forget, little by little, those who set on it
/// (`0x51fed0`), at the start of its turn.
pub(crate) fn forget_attackers(thing: &mut Thing) {
    let age = thing.age;
    let Some(person) = thing.person.as_mut() else {
        return;
    };
    if !person.beset {
        return;
    }
    if age & 1 == 0 {
        if person.attackers != 0 {
            person.attackers -= 1;
        } else {
            person.beset = false;
            person.beset_by_fire = false;
        }
    }
    if person.attacked_for != 0 {
        person.attacked_for -= 1;
        if person.attacked_for == 0 {
            person.attackers = 0;
            person.beset = false;
            person.beset_by_fire = false;
        }
    }
}

/// How one sets on another (the mode of `0x51e150`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Setting {
    /// In the open (0).
    Open,
    /// One let out of a building to fight (1).
    LetOut,
    /// One standing among a building's cells (2).
    AtBuilding,
}

/// One sets on another (`0x51e150`): the fight between them is made
/// where the other is, and both are in it. The one set on stops and
/// stands to take it, and the other runs at it. The fight takes its
/// first turn there and then.
///
/// At a building (mode 2), the one set on stands among its cells: the
/// fight is the building's too, and both begin by going to its front.
/// Let out of a building to fight (mode 1), the one set on is first
/// shoved off its cells.
pub(crate) fn start(world: &mut World, attacker: &mut Thing, defender: ThingId, mode: Setting) {
    let at_building = mode != Setting::Open;
    let Some(mut other) = world.things.get(defender).cloned() else {
        return;
    };
    if other.person.is_none_or(|person| person.fight.is_some()) {
        return;
    }
    let class = ThingClass::Marker(10, unseen::FIGHT);
    let (cx, cz) = other.pos.cell();
    let building = at_building
        .then(|| world.land.taken_by(cx as i32, cz as i32))
        .flatten();
    let Some(fight) = world.things.make(class, None, other.pos) else {
        return;
    };
    fight.fight = Some(Fight {
        attacker: Some(attacker.id),
        defender: Some(defender),
        building,
        tribes: [attacker.tribe, other.tribe],
    });
    fight.height = other.height;
    let id = fight.id;
    world.things.set_dormant(id, true);
    for one in [&mut *attacker, &mut other] {
        // It keeps which building it may go into.
        let entering = one.motion.map(|motion| motion.entering);
        enter(world, one, State::FIGHTING);
        if let (Some(motion), Some(entering)) = (one.motion.as_mut(), entering) {
            motion.entering = entering;
        }
        one.person.as_mut().unwrap().fight = Some(id);
    }
    if at_building {
        for one in [&mut *attacker, &mut other] {
            let person = one.person.as_mut().unwrap();
            person.stage = if mode == Setting::LetOut {
                stage::SHOVE
            } else {
                stage::TO_FRONT
            };
            person.entered = true;
        }
    } else {
        let person = attacker.person.as_mut().unwrap();
        person.stage = stage::CHARGE;
        person.entered = true;
        let person = other.person.as_mut().unwrap();
        person.stage = stage::STAND;
        person.entered = true;
        stop(&mut other);
    }
    world.things.put_back(other);
    turn(world, id, Some(attacker));
}

/// Puts a person into the fight it was set on, or set on in
/// (`0x518480`, entering state 29), or into a melee (`0x5184e0`, state
/// 25): on the ground, slowing to a stop, turning at once.
pub(crate) fn begin(world: &World, thing: &mut Thing) {
    thing.height = world.land.height_at(thing.pos);
    if let Some(motion) = thing.motion.as_mut() {
        motion.airborne = false;
        motion.slows_to_stop = true;
        motion.turns_at_once = true;
    }
    if let Some(person) = thing.person.as_mut() {
        person.stage = 0;
        person.entered = true;
    }
    crate::people::unmask(thing);
}

/// What a person in a fight does in its own turn (`0x518560`): while the
/// fight lasts nothing, after it it goes back to its kind's default
/// state.
pub(crate) fn in_fight(world: &World, thing: &Thing) -> Option<State> {
    let ThingClass::Person(kind) = thing.class else {
        return None;
    };
    let fight = thing.person?.fight;
    if fight.is_some_and(|fight| world.things.get(fight).is_some()) {
        return None;
    }
    Some(crate::people::default_state(world, kind))
}

/// Takes the fights' turns (`0x518630` for each in the list at
/// `0x89035c`), after the groups' and before the things': the oldest
/// first.
pub fn turns(world: &mut World) {
    let fights: Vec<ThingId> = world
        .things
        .turn_order()
        .into_iter()
        .rev()
        .filter(|&id| is_fight(world, id))
        .collect();
    // A melee a fight comes to waits for the next turn to take its own.
    let melees = melee::all(world);
    for id in fights {
        turn(world, id, None);
    }
    melee::turns(world, melees);
}

/// A fight's turn (`0x518630`): the one who set on the other runs at it
/// and swings, and the other stands, is knocked back, and stands again;
/// then they close and fight hand to hand. When either is no longer in
/// the fight, or they are of a tribe, it is over. One of the two may be
/// in the middle of its own turn, and so out of the world: `me`.
fn turn(world: &mut World, id: ThingId, mut me: Option<&mut Thing>) {
    let Some(fight) = world.things.get(id).and_then(|thing| thing.fight) else {
        return;
    };
    let take = |world: &World, of: Option<ThingId>, me: &Option<&mut Thing>| -> Option<Thing> {
        let of = of?;
        match me {
            Some(me) if me.id == of => Some((**me).clone()),
            _ => world.things.get(of).cloned(),
        }
        .filter(|thing| thing.person.is_some())
    };
    let mut attacker = take(world, fight.attacker, &me);
    let mut defender = take(world, fight.defender, &me);
    let mut over = true;
    let mut close = false;
    if let (Some(a), Some(d)) = (attacker.as_mut(), defender.as_mut())
        && a.tribe != d.tribe
    {
        over = !take_turns(world, a, d, fight.building, &mut close);
    }
    if over || close {
        for one in [attacker.as_mut(), defender.as_mut()].into_iter().flatten() {
            one.person.as_mut().unwrap().fight = None;
        }
        world.things.remove(id);
    }
    // Closing, they fight hand to hand.
    if close && let (Some(a), Some(d)) = (attacker.as_mut(), defender.as_mut()) {
        melee::start(world, a, d);
    }
    for one in [attacker, defender].into_iter().flatten() {
        match me.as_deref_mut() {
            Some(me) if me.id == one.id => *me = one,
            _ => world.things.put_back(one),
        }
    }
}

/// The two in a fight take their turns in it, the one who set on the
/// other first. Whether the fight goes on; `close` says they come to
/// fight hand to hand.
/// The sound of a blow landing in a fight.
const BLOW: u16 = 0xd;

fn take_turns(
    world: &mut World,
    attacker: &mut Thing,
    defender: &mut Thing,
    building: Option<ThingId>,
    close: &mut bool,
) -> bool {
    for which in 0..2 {
        let (one, other) = if which == 0 {
            (&mut *attacker, &mut *defender)
        } else {
            (&mut *defender, &mut *attacker)
        };
        if one.person.unwrap().state != State::FIGHTING {
            return false;
        }
        let other_pos = other.pos;
        let other_stage = other.person.unwrap().stage;
        let person = one.person.unwrap();
        let mut swings = false;
        if (stage::TO_FRONT..=stage::SHOVE).contains(&person.stage) {
            let Some(building) = building
                .and_then(|id| world.things.get(id))
                .filter(|building| building.building.is_some())
                .cloned()
            else {
                return false;
            };
            one.person.as_mut().unwrap().work = Some(building.id);
            match person.stage {
                stage::TO_FRONT => {
                    if person.entered {
                        let person = one.person.as_mut().unwrap();
                        person.entered = false;
                        person.activity = crate::siege::step::TO_FRONT;
                        person.fresh = true;
                        person.countdown = 100;
                    }
                    one.motion.as_mut().unwrap().finds_way = false;
                    let person = one.person.as_mut().unwrap();
                    person.countdown -= 1;
                    if person.countdown < 0 {
                        return false;
                    }
                    if crate::siege::to_front(world, one, &building) {
                        let person = one.person.as_mut().unwrap();
                        person.stage = stage::AT_FRONT;
                        person.entered = true;
                    }
                }
                stage::AT_FRONT => {
                    if person.entered {
                        let person = one.person.as_mut().unwrap();
                        person.entered = false;
                        person.activity = WAITING;
                        person.fresh = true;
                        person.countdown = 100;
                        if let Some((front, _)) =
                            crate::build::building_front_and_yard(world, building.id)
                        {
                            one.pos = front;
                            one.height = world.land.height_at(front);
                        }
                    }
                    if waited(world, one) {
                        return false;
                    }
                    if other_stage == stage::AT_FRONT {
                        for thing in [&mut *one, &mut *other] {
                            let person = thing.person.as_mut().unwrap();
                            person.stage = stage::SHOVE;
                            person.entered = true;
                        }
                    }
                }
                // The one set on is shoved, in its own turn.
                _ if which == 1 => shove(world, one, other, &building),
                _ => {}
            }
            continue;
        }
        match person.stage {
            stage::STAND => {
                if person.entered {
                    let person = one.person.as_mut().unwrap();
                    person.entered = false;
                    person.countdown = 0x28;
                    stop(one);
                    let (dx, dz) = one.pos.delta_to(other_pos);
                    let angle = bearing(dx, dz) & 0x7ff;
                    routes::give_up(&mut world.routes, one);
                    let motion = one.motion.as_mut().unwrap();
                    motion.aim = Aim::Facing(angle);
                    motion.re_aim = true;
                }
                fidget(world, one, 8);
                if one.person.unwrap().countdown <= 0 {
                    return false;
                }
            }
            stage::CHARGE | stage::CLOSE => {
                if person.entered {
                    let person = one.person.as_mut().unwrap();
                    person.entered = false;
                    person.countdown = 0x28;
                    run(world, one);
                }
                go_straight(world, one, other_pos);
                let person = one.person.as_mut().unwrap();
                person.countdown -= 1;
                if person.countdown <= 0 {
                    return false;
                }
                // Fights quick, they close as soon as it gets there.
                if within(other_pos, one.pos, AT_HAND + 1) {
                    if world.quick_fights {
                        *close = true;
                    } else if other_stage == stage::STAND {
                        if person.stage == stage::CLOSE {
                            *close = true;
                        } else {
                            swings = true;
                        }
                    }
                }
            }
            stage::SWING => {
                if person.entered {
                    let person = one.person.as_mut().unwrap();
                    person.entered = false;
                    // Shown swinging, or off its feet, for as many
                    // frames as what it is shown doing has.
                    crate::melee::show(one, anim::SWING);
                    let frames = if one.person.unwrap().anim == anim::of(kind_of(one), anim::SWING)
                    {
                        anim::swing_turns(kind_of(one))
                    } else {
                        anim::FALLEN_TURNS
                    };
                    let person = one.person.as_mut().unwrap();
                    person.countdown = shown_for(one.class, frames);
                    one.motion.as_mut().unwrap().speed = 0;
                    let (dx, dz) = one.pos.delta_to(other_pos);
                    face_now(one, bearing(dx, dz) & 0x7ff);
                    routes::give_up(&mut world.routes, one);
                }
                let person = one.person.as_mut().unwrap();
                person.countdown -= 1;
                if person.countdown == 2 {
                    let theirs = defender_of(which, one, other);
                    theirs.stage = stage::KNOCKED;
                    theirs.entered = true;
                }
                let person = one.person.as_mut().unwrap();
                if person.countdown <= 0 {
                    person.stage = stage::CLOSE;
                    person.entered = true;
                    // The blow is heard as the swing ends.
                    crate::sounds::at(world, one.pos, BLOW);
                }
            }
            stage::KNOCKED => {
                if person.entered {
                    let knocked = anim::of(kind_of(one), anim::KNOCKED);
                    let person = one.person.as_mut().unwrap();
                    person.entered = false;
                    person.countdown = 2;
                    person.anim = knocked;
                    let motion = one.motion.as_mut().unwrap();
                    motion.thrown = true;
                    motion.lost_footing = true;
                    motion.knocked = true;
                    motion.fight_knock = true;
                    let (dx, dz) = one.pos.delta_to(other_pos);
                    let angle = bearing(dx, dz) & 0x7ff;
                    face_now(one, angle);
                    routes::give_up(&mut world.routes, one);
                    let way = world.random.next();
                    let force = world.random.next();
                    let angle = (angle + (way % 0x2aa) as i32 + 0x2ab) & 0x7ff;
                    push(world, one, (force % 100 + 100) as i32, angle);
                }
                let lost_footing = one.motion.unwrap().lost_footing;
                let person = one.person.as_mut().unwrap();
                if person.countdown >= 1 {
                    person.countdown -= 1;
                    if person.countdown == 0 {
                        stop(one);
                    }
                } else if !lost_footing {
                    person.stage = stage::STAND;
                    person.entered = true;
                }
            }
            // Fights at buildings: not ported.
            _ => return false,
        }
        // The one who set on the other swings at it, reached standing.
        if swings {
            let theirs = attacker_of(which, one, other);
            theirs.stage = stage::SWING;
            theirs.entered = true;
        }
    }
    true
}

/// What one waiting at a building's front for the other is at (`0xa8`).
const WAITING: u8 = 4;

/// How hard the one set on at a building is first shoved, and how long
/// before the other runs at it.
const SHOVE_FORCE: u8 = 100;
const SHOVE_TURNS: i16 = 6;

/// The one set on at a building is shoved off its cells, the other
/// going to its yard to wait (`0x518630`, stage 3): newly begun, the one
/// set on faces from the front to the yard, backwards; while it stands
/// among the building's cells it is knocked off its feet and pushed on
/// that way, less hard each turn. A few turns on the other runs at it,
/// and back on its feet the one set on stands to take it.
fn shove(world: &mut World, defender: &mut Thing, attacker: &mut Thing, building: &Thing) {
    if defender.person.unwrap().entered {
        defender.person.as_mut().unwrap().entered = false;
        let Some((front, yard)) = crate::build::building_front_and_yard(world, building.id) else {
            return;
        };
        for one in [&mut *attacker, &mut *defender] {
            one.motion.as_mut().unwrap().entering = Entering::Its;
        }
        go_straight(world, attacker, yard);
        stop(attacker);
        defender.motion.as_mut().unwrap().faces_backwards = true;
        let (dx, dz) = front.delta_to(yard);
        turn_at_once(defender, bearing(dx, dz) & 0x7ff);
        let person = defender.person.as_mut().unwrap();
        person.countdown = SHOVE_TURNS;
        person.settling = SHOVE_FORCE;
        defender.motion.as_mut().unwrap().speed = 0;
    }
    let (cx, cz) = defender.pos.cell();
    if world.land.built(cx as i32, cz as i32).is_some() {
        let motion = defender.motion.as_mut().unwrap();
        motion.lost_footing = true;
        motion.knocked = true;
        motion.fight_knock = true;
        defender.person.as_mut().unwrap().anim = anim::of(kind_of(defender), anim::KNOCKED);
        defender.motion.as_mut().unwrap().faces_backwards = true;
        let force = defender.person.unwrap().settling as i32;
        let heading = defender.motion.unwrap().heading;
        push(world, defender, force, heading);
        let person = defender.person.as_mut().unwrap();
        if person.settling >= 40 {
            person.settling = (person.settling as i32 * 12 / 16).max(30) as u8;
        }
    }
    let charge = |attacker: &mut Thing| {
        attacker.motion.as_mut().unwrap().entering = Entering::No;
        let person = attacker.person.as_mut().unwrap();
        person.stage = stage::CHARGE;
        person.entered = true;
    };
    let person = defender.person.as_mut().unwrap();
    if person.countdown != 0 {
        person.countdown -= 1;
        if person.countdown == 0 {
            charge(attacker);
        }
    }
    if !defender.motion.unwrap().lost_footing {
        if defender.person.unwrap().countdown != 0 {
            charge(attacker);
        }
        let motion = defender.motion.as_mut().unwrap();
        motion.entering = Entering::No;
        motion.faces_backwards = false;
        let person = defender.person.as_mut().unwrap();
        person.stage = stage::STAND;
        person.entered = true;
    }
}

/// The person of the one who set on the other, of the two taking a turn.
fn attacker_of<'a>(
    which: usize,
    one: &'a mut Thing,
    other: &'a mut Thing,
) -> &'a mut pop_world::Person {
    let thing = if which == 0 { one } else { other };
    thing.person.as_mut().unwrap()
}

/// The person of the one set on, of the two taking a turn.
fn defender_of<'a>(
    which: usize,
    one: &'a mut Thing,
    other: &'a mut Thing,
) -> &'a mut pop_world::Person {
    attacker_of(1 - which, one, other)
}

/// Pushes a person off the way of an angle (`0x4e93f0`), the harder
/// downhill.
pub(crate) fn push(world: &World, thing: &mut Thing, force: i32, angle: i32) {
    let (along_x, along_z) = stride(&world.land, thing.pos, force, angle);
    if let Some(motion) = thing.motion.as_mut() {
        motion.velocity[0] += along_x;
        motion.velocity[2] += along_z;
    }
}

/// The kind of a person, a brave if it is something else.
fn kind_of(thing: &Thing) -> PersonKind {
    match thing.class {
        ThingClass::Person(kind) => kind,
        _ => PersonKind::Brave,
    }
}
