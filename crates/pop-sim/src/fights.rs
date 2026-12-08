//! Fighting: a tribe's people watch for enemies about them and are told
//! to fight there. See "Fighting" in `docs/original-engine.md`.

use pop_world::{Order, PersonKind, State, Thing, ThingClass, ThingId, Tribe, World};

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
/// order while under orders, else none.
fn doing(thing: &Thing) -> Option<Order> {
    let person = thing.person?;
    (person.state == State::UNDER_ORDERS)
        .then(|| person.order())
        .flatten()
}

/// How far about it a person watches (`0x51ff60`), in half cells. Under
/// an order it goes by the order's kind; see [`Order::watch_sort`].
fn reach(thing: &Thing, kind: PersonKind) -> i32 {
    let sort = doing(thing).map_or(1, Order::watch_sort);
    let [idle, busy] = REACH[kind as usize];
    match sort {
        1 => idle,
        2 => busy,
        3 => busy + 2,
        _ => 0,
    }
}

/// Whether a person may watch for enemies now (`0x4d44e0`).
fn may_watch(thing: &Thing) -> bool {
    let Some(person) = thing.person else {
        return false;
    };
    if !watches_in(person.state) {
        return false;
    }
    let order = matches!(person.state.0, 10 | 33)
        .then(|| person.order())
        .flatten()
        .filter(|_| !person.order_cancelled());
    // One told to fight already does not look for more.
    !matches!(order, Some(Order::Fight { .. }))
}

/// Takes a person's watch for enemies, at the end of its turn
/// (`0x4d4690`): every few turns one that sees an enemy near is told to
/// fight there, and so is everyone like it in its cell.
pub(crate) fn watch(world: &mut World, thing: &mut Thing) {
    let (ThingClass::Person(kind), Some(tribe)) = (thing.class, thing.tribe) else {
        return;
    };
    if thing.age & WATCH_EVERY[kind as usize] != 0 {
        return;
    }
    if reach(thing, kind) == 0 || !may_watch(thing) {
        return;
    }
    // Preachers, firewarriors and shamans look for enemies in their own
    // ways; not ported.
    if matches!(
        kind,
        PersonKind::Preacher | PersonKind::Firewarrior | PersonKind::Shaman
    ) {
        return;
    }
    look_about(world, thing, kind, tribe);
}

/// Looks for an enemy about a person and tells it to fight there
/// (`0x51e5e0`).
fn look_about(world: &mut World, thing: &mut Thing, kind: PersonKind, tribe: Tribe) {
    let Some(person) = thing.person else {
        return;
    };
    let reach = reach(thing, kind) / 2 * 2;
    let cell = ((thing.pos.x >> 8) as u8 & 0xfe, (thing.pos.z >> 8) as u8 & 0xfe);
    // At rest it also looks for buildings.
    let buildings = person.state.looks_up();
    let Some(seen) = search(world, kind, tribe, cell, reach, buildings) else {
        return;
    };
    let order = Order::Fight {
        cell,
        reach: reach as u8,
        buildings,
        building: seen == Seen::Building,
    };
    let doing = doing(thing);
    if let Some(person) = thing.person.as_mut() {
        tell(person, order);
    }
    // Everyone like it in its cell is told the same (`0x520480`).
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
        if let Some(person) = other.person.as_mut() {
            tell(person, order);
        }
    }
}

/// Gives a person an order to fight, before its queue (`0x436d00` with
/// place -1, into `0x9b`). Here it takes the place it is at.
fn tell(person: &mut pop_world::Person, order: Order) {
    person.new_order = true;
    let at = person.at as usize;
    person.queue(at, order);
}

/// Looks through the cells about one for an enemy of a tribe's
/// (`0x51eab0`): from `reach` half cells before it, a cell every two
/// half cells, `reach` and one more of them each way, a row along x after
/// another along z, for the first that holds an enemy person, or with
/// `buildings` an enemy's building.
fn search(
    world: &World,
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
            // Nobody is seen out at sea.
            if !world.land.is_sea(cx, cz) {
                let enemy = world
                    .things
                    .in_cell(cx as usize, cz as usize)
                    .filter_map(|id| world.things.get(id))
                    .any(|other| is_enemy(kind, tribe, other));
                if enemy {
                    return Some(Seen::Person);
                }
            }
            if buildings
                && let Some(built) = world.land.built(cx, cz)
                && built.tribe.is_some_and(|owner| owner != tribe)
            {
                return Some(Seen::Building);
            }
        }
    }
    None
}

/// Whether one of a tribe's people of a kind sees another as an enemy.
fn is_enemy(kind: PersonKind, tribe: Tribe, other: &Thing) -> bool {
    let (ThingClass::Person(their_kind), Some(person)) = (other.class, other.person) else {
        return false;
    };
    if person.inside || !seen_in(person.state) || person.life < 1 {
        return false;
    }
    // Wild men are nobody's enemies, and there are no alliances.
    if other.tribe.is_none_or(|theirs| theirs == tribe) {
        return false;
    }
    match kind {
        PersonKind::Preacher => matches!(their_kind, PersonKind::Preacher | PersonKind::Shaman),
        PersonKind::Firewarrior | PersonKind::AngelOfDeath => true,
        _ => their_kind != PersonKind::AngelOfDeath,
    }
}
