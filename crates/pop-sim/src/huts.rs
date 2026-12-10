//! The turn of a finished building, and people going into one. Of the
//! building's turn so far only what a hut does: calling its braves in
//! (`0x4055f0`), and making more (`0x404c80`).
//! See "The finished hut" under "Building" in `docs/original-engine.md`.

use pop_world::thing::effect;
use pop_world::{
    Aim, BuildingKind, Entering, Order, PersonKind, Quarter, State, Thing, ThingClass, ThingId,
    Tribe, World, WorldPos,
};

use crate::build::{
    THERE, building_front_and_yard, building_yard, go_straight, near, set_off, turn_to,
};
use crate::motion::{cosine, sine};
use crate::people::{self, cell_middle, go_to};
use crate::{
    blaze, build, census, downfall, effects, groups, pieces, queue, routes, train, vehicles, wood,
};

/// A hut looks for braves to call in every this many turns of its own.
const CALLS_EVERY: u8 = 16;
/// How far beyond its yard the cells it looks in lie, at a quarter turn
/// from the way it faces.
const BEYOND_THE_YARD: i32 = 0x200;
/// A brave is called in only once it has stood at ease longer than this.
const IDLE_ENOUGH: u16 = 0x10;
/// A hut comes nearer to growing every this many turns of its own, by
/// this much for each one inside.
const GROWS_EVERY: u8 = 16;
const GROWTH: i16 = 8;
/// How far a hut comes before it grows (`0x36` of its row: the same for
/// every hut).
const GROWN: i16 = 2400;
/// A hut short of wood to grow sends for some every this many turns of
/// its own.
const SENDS_EVERY: u8 = 128;
/// A hut comes nearer to making a brave every this many turns of its
/// own, by this much and as much again for each one inside.
const SPROGS_EVERY: u8 = 4;
const SPROG_STEP: i16 = 2;
/// How far short of making a brave a hut is when it is finished.
pub(crate) const SPROG_HEAD_START: i32 = 0x36;

/// The cells a hut looks in for braves, round the one beyond its yard,
/// in the order it looks: the ring of eight from the cell before and to
/// the left, and that cell itself last.
const AROUND: [(i32, i32); 9] = [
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

/// How many people a building holds (the byte at `0x20` of the
/// building's row, `0x5a7228`).
pub(crate) fn room(kind: BuildingKind) -> usize {
    match kind {
        BuildingKind::SmallHut => 3,
        BuildingKind::MediumHut | BuildingKind::BoatHut => 4,
        BuildingKind::LargeHut => 5,
        // The rows say 5 for the temple and the trainers, but in the game
        // they hold 1 (whatever sets that has not been found).
        BuildingKind::Temple
        | BuildingKind::SpyTrainer
        | BuildingKind::WarriorTrainer
        | BuildingKind::FirewarriorTrainer
        | BuildingKind::GuardTower
        | BuildingKind::Prison => 1,
        BuildingKind::BalloonHut => 6,
        BuildingKind::VaultOfKnowledge => 0,
    }
}

/// The states a person may be called in from: those of having nothing
/// to do (flag 8 of the state's row, `0x5a6f79`).
pub(crate) fn free(state: State) -> bool {
    matches!(state.0, 1 | 13 | 17 | 18 | 19 | 21 | 30)
}

/// A finished building's turn.
pub fn turn(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let ThingClass::Building(kind) = thing.class else {
        return;
    };
    let age = thing.age;
    if let Some(record) = world
        .things
        .get_mut(id)
        .and_then(|thing| thing.building.as_mut())
    {
        // Every 32 turns of its age it may let one out to fight again
        // (`0x403280`).
        if age & 0x1f == 0 {
            record.lets_out = true;
        }
        record.next_in = record.next_in.saturating_sub(1);
    }
    build::set_ground(world, id);
    build::keep_ground(world, id);
    blaze::catch_fire(world, id);
    forget_the_coming(world, id);
    if let Some(thing) = world.things.get_mut(id) {
        crate::siege::forget(thing);
    }
    crate::siege::look_over(world, id);
    fall(world, id);
    wear(world, id, kind, age);
    // Those who no longer belong in the line at its door are taken out
    // of it (bit 8 at `0x49` of the row).
    if takes_one_at_a_time(kind)
        && let Some(mut me) = world.things.get(id).cloned()
        && queue::any_strayed(world, &me, id)
    {
        queue::tidy(world, &mut me, id);
    }
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let Some(record) = thing.building else {
        return;
    };
    // Riding on an island coming up (state 6), that is all it does.
    if thing.riding.is_some() {
        crate::atlantis::ride(world, id);
        return;
    }
    if record.coming_down.is_some() {
        downfall::turn(world, id);
        return;
    }
    if record.vault.is_some_and(|vault| vault.emptied.is_some()) {
        crate::vaults::emptied_turn(world, id);
        return;
    }
    if record.burning.is_some() {
        blaze::turn(world, id);
        return;
    }
    if !record.finished() {
        return;
    }
    if kind.trains().is_some() {
        train::turn(world, id, kind);
    } else if kind.makes().is_some() {
        vehicles::turn(world, id, kind);
    } else if kind.is_hut() {
        if age % CALLS_EVERY == 0 {
            call_in(world, id, kind);
        }
        grow(world, id, kind);
        sprog(world, id, kind);
    } else if kind == BuildingKind::GuardTower && age % CALLS_EVERY == 0 {
        call_to_tower(world, id, kind);
    }
    if age % SMOKES_EVERY == 0 {
        smoke(world, id);
    }
}

/// How often a damaged building mends, in turns of its own.
const MENDS_EVERY: u8 = 4;

/// How much damage a building bears before it loses wood (`0x5a7256` of
/// its row): the vault of knowledge has none there, and is never worn.
pub(crate) fn bears(kind: BuildingKind) -> Option<i16> {
    match kind {
        BuildingKind::VaultOfKnowledge => None,
        BuildingKind::Prison => Some(22000),
        _ => Some(2000),
    }
}

/// How much a falling building is damaged each turn: this much, and up
/// to [`FALLS_MORE`] more.
const FALLS_BY: i16 = 0x18;
const FALLS_MORE: u32 = 0x7f;

/// A building of a beaten tribe is damaged more every turn (`0x403432`),
/// until it is worn away.
fn fall(world: &mut World, id: ThingId) {
    if !world
        .things
        .get(id)
        .and_then(|thing| thing.building.as_ref())
        .is_some_and(|record| record.falling)
    {
        return;
    }
    let more = (world.random.next() & FALLS_MORE) as i16 + FALLS_BY;
    if let Some(record) = world
        .things
        .get_mut(id)
        .and_then(|thing| thing.building.as_mut())
    {
        record.damage = record.damage.wrapping_add(more);
    }
}

/// A damaged building mends by one every fourth turn of its own, and
/// damaged as much as it bears, it loses wood (`0x4092a0`): it has its
/// shape again, holding all the wood it takes (and a finished one is
/// under way again; the prison's keeps no wood), and the shape loses a
/// log. If that takes it down a stage, those inside come out if it was
/// at stage 3 or more, it is scorched at one of its places to burn, and
/// the faces that stage no longer shows break off, gently. The shape
/// then sends nobody for wood for a while, the damage it bore is taken
/// off, and with no wood left the building and its shape are gone.
/// Still at stage 1 or more, it is heard losing it (sound `0x34`). (The
/// shape is also marked as burned by the tribe that damaged the
/// building, `0xa0`: not ported.)
fn wear(world: &mut World, id: ThingId, kind: BuildingKind, age: u8) {
    let Some(record) = world
        .things
        .get_mut(id)
        .and_then(|thing| thing.building.as_mut())
    else {
        return;
    };
    if age % MENDS_EVERY == 0 && record.damage != 0 {
        record.damage -= 1;
    }
    let Some(bears) = bears(kind) else {
        return;
    };
    if (record.damage as u16) < bears as u16 {
        return;
    }
    let Some(before) = world.things.get(id).cloned() else {
        return;
    };
    let Some(was) = before.building else {
        return;
    };
    let Some(shape) = build::reshape(world, id) else {
        return;
    };
    // One riding on an island coming up (state 6) is not finished.
    if was.finished() && before.riding.is_none() {
        if let Some(record) = world
            .things
            .get_mut(id)
            .and_then(|thing| thing.building.as_mut())
        {
            record.under_way = true;
        }
        build::under_way_cells(world, id, shape);
    }
    if kind == BuildingKind::Prison
        && let Some(site) = world
            .things
            .get_mut(shape)
            .and_then(|shape| shape.shape.as_mut())
    {
        site.wood = 0;
    }
    if build::add_wood(world, shape, -build::A_LOG) {
        if was.progress >= 3 {
            downfall::everyone_out(world, id);
        }
        blaze::scorch(world, id);
        pieces::break_off(
            world,
            &before,
            pieces::Breaking::From(was.progress),
            pieces::How::Gently,
        );
    }
    credit_wreckers(world, id);
    let smoulders_for = world.rules.smoulders_for;
    let Some(site) = world
        .things
        .get_mut(shape)
        .and_then(|shape| shape.shape.as_mut())
    else {
        return;
    };
    site.smouldering = smoulders_for;
    let site = *site;
    if let Some(record) = world
        .things
        .get_mut(id)
        .and_then(|thing| thing.building.as_mut())
    {
        record.damage = record.damage.wrapping_sub(bears);
    }
    let stage = world
        .things
        .get(id)
        .and_then(|thing| thing.building)
        .map_or(0, |record| record.progress);
    if site.wood <= 0 {
        build::take_away(world, shape, &site);
        downfall::remove(world, id);
    }
    if stage >= 1 {
        crate::sounds::at(world, before.pos, LOSES_WOOD);
    }
}

/// The sound of a building worn down losing wood.
const LOSES_WOOD: u16 = 0x34;

/// As a building loses a log, the first of each computer player's people
/// held by a task who was wrecking it gives that task one (`0x4092a0`,
/// `0x40ba20`, `0x4f2560`): the building lately fought at (bit `0x10` of
/// `0x9c`), one under orders (state 10) to go and fight about a cell or to
/// fight the enemies about one (kind `0x13` or `0x15`; kind `0x1c` is not
/// ported), at the building's stage (3) beating at it (`0xa8` `0x17`,
/// `0x1f`, `0x25`, `0x2e` or `0x35`), and at this building (`0x89`).
fn credit_wreckers(world: &mut World, id: ThingId) {
    if !world
        .things
        .get(id)
        .and_then(|thing| thing.building)
        .is_some_and(|record| record.attacked)
    {
        return;
    }
    for tribe in Tribe::ALL.into_iter().take(world.tribes.len()) {
        let index = tribe.index();
        if world.tribes[index].player != crate::build::COMPUTER {
            continue;
        }
        let wrecker = crate::tasks::people_of(world, tribe)
            .into_iter()
            .find_map(|one| {
                let person = world.things.get(one)?.person?;
                let wrecks = person.held != 0
                    && person.state == State::UNDER_ORDERS
                    && matches!(
                        person.order(),
                        Some(Order::Attack { .. } | Order::Fight { .. })
                    )
                    && !person.order_cancelled()
                    && person.stage == crate::fights::order_stage::BUILDING
                    && matches!(person.activity, 0x17 | 0x1f | 0x25 | 0x2e | 0x35)
                    && person.work == Some(id);
                wrecks.then_some(person.held)
            });
        if let Some(held) = wrecker {
            let data = &mut world.tribes[index].computer.tasks[held as usize - 1].data;
            let count = u32::from_le_bytes([data[0], data[1], data[2], data[3]]) + 1;
            data[..4].copy_from_slice(&count.to_le_bytes());
        }
    }
}

/// Every sixteenth turn of its own a hut that can grow comes 8 nearer to
/// it for each one inside, up to 2400 (`0x36` of its row), and once there
/// with all the wood the next size takes lying at its yard, it grows.
/// Every 128th turn, three quarters of the way there and short of wood,
/// it sends one of those inside to fetch some (`0x4050c0`).
fn grow(world: &mut World, id: ThingId, kind: BuildingKind) {
    let Some(next) = kind.grows_into() else {
        return;
    };
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    let age = thing.age;
    if age % GROWS_EVERY != 0 {
        return;
    }
    let Some(record) = thing.building.as_mut() else {
        return;
    };
    let inside = record.people_inside() as i16;
    if inside == 0 {
        record.no_wood = false;
        return;
    }
    record.growth += GROWTH * inside;
    let mut grown = false;
    if record.growth >= GROWN {
        record.growth = GROWN;
        grown = wood_wanted(world, id, next) == 0;
    }
    if grown {
        build::grow_hut(world, id, next);
        return;
    }
    if age % SENDS_EVERY != 0 {
        return;
    }
    let Some(record) = world
        .things
        .get_mut(id)
        .and_then(|thing| thing.building.as_mut())
    else {
        return;
    };
    record.no_wood = false;
    if record.growth >= GROWN * 12 / 16 && wood_wanted(world, id, next) > 0 {
        send_for_wood(world, id);
    }
}

/// How much more wood a hut wants lying at its yard to grow into the
/// next size: what that takes, less what lies there (`0x40b4f0`).
fn wood_wanted(world: &World, id: ThingId, next: BuildingKind) -> i16 {
    let lying = building_yard(world, id).map_or(0, |yard| wood::lying_in(world, Quarter::of(yard)));
    (world.rules.wood_for(next) - lying).max(0)
}

/// Has the first brave inside a hut fetch wood for it to grow with, once
/// the search for wood at its yard has found some that does not lie there
/// already.
fn send_for_wood(world: &mut World, id: ThingId) {
    let Some(record) = world.things.get(id).and_then(|thing| thing.building) else {
        return;
    };
    let Some(brave) = record.inside.into_iter().flatten().find(|&person| {
        world
            .things
            .get(person)
            .is_some_and(|thing| thing.class == ThingClass::Person(PersonKind::Brave))
    }) else {
        return;
    };
    let (Some(yard), Some(asker)) = (building_yard(world, id), world.things.get(brave).cloned())
    else {
        return;
    };
    let angle = world.things.get(id).map_or(0, |thing| thing.angle);
    let mut cached = record.wood_search;
    let search = wood::search_for(world, &mut cached, Quarter::of(yard), angle, &asker);
    if let Some(record) = world
        .things
        .get_mut(id)
        .and_then(|thing| thing.building.as_mut())
    {
        record.wood_search = cached;
    }
    let Some(index) = search else {
        return;
    };
    let search = &mut world.wood.searches[index];
    if !search.elsewhere {
        set_no_wood(world, id);
        return;
    }
    search.idle = 0;
    if search.unchecked > 0 {
        return;
    }
    match wood::ask(world, index, brave, true) {
        wood::Found::Wood(found) => {
            let Some(at) = world.things.get(found).map(|wood| wood.pos) else {
                return;
            };
            send(world, brave, id, at);
        }
        wood::Found::Nothing => set_no_wood(world, id),
        _ => {}
    }
}

/// Sends a brave out of a hut for the wood near a place: it is to fetch
/// it, bring it in, and see to the hut. What it was told before is
/// taken away.
fn send(world: &mut World, brave: ThingId, hut: ThingId, at: WorldPos) {
    let Some(person) = world
        .things
        .get_mut(brave)
        .and_then(|thing| thing.person.as_mut())
    else {
        return;
    };
    person.give(Order::Fetch(at, None));
    person.queue(1, Order::Enter(hut));
    person.queue(2, Order::Build(hut));
    person.new_order = true;
}

fn set_no_wood(world: &mut World, id: ThingId) {
    if let Some(record) = world
        .things
        .get_mut(id)
        .and_then(|thing| thing.building.as_mut())
    {
        record.no_wood = true;
    }
}

/// Every fourth turn of its own, while its tribe has room for more, a hut
/// comes nearer to making a brave: 2, and 2 more for each one inside it.
/// Once it gets to the time the tribe's numbers give, it makes one, and
/// starts again from nothing (`0x404c80`). With no room it starts again.
fn sprog(world: &mut World, id: ThingId, kind: BuildingKind) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let Some(tribe) = thing.tribe else {
        return;
    };
    if thing.age % SPROGS_EVERY != 0 {
        return;
    }
    let room = census::has_room(world, tribe);
    let time = world
        .rules
        .sprog_time(kind, census::heads(world, tribe))
        .min(i16::MAX as i32) as i16;
    let Some(record) = world
        .things
        .get_mut(id)
        .and_then(|thing| thing.building.as_mut())
    else {
        return;
    };
    if !room {
        record.sprog = 0;
        return;
    }
    record.sprog += SPROG_STEP * (record.people_inside() as i16 + 1);
    if record.sprog < time {
        return;
    }
    record.sprog = 0;
    make_brave(world, id, tribe);
}

/// The sound of a hut making a brave.
const BRAVE_MADE: u16 = 0x28;

/// A hut makes a brave at its front (`0x404c80`), heard only by the
/// tribe's own player (sound `0x28`). A wild man goes for it, the one
/// counted last. A spark shows at its yard, and the brave is to
/// rest beyond the yard, where the hut looks for braves to call in.
fn make_brave(world: &mut World, id: ThingId, tribe: Tribe) {
    let Some(hut) = world.things.get(id) else {
        return;
    };
    let angle = hut.angle;
    let Some((front, yard)) = building_front_and_yard(world, id) else {
        return;
    };
    let Some(brave) = people::make(world, PersonKind::Brave, tribe, front, angle) else {
        return;
    };
    crate::sounds::to_its_player(world, front, tribe, BRAVE_MADE);
    // The wild man counted last dies for it, unless he is being won
    // over by a tribe (state 32), the level spared him, or he is past
    // saving already, as when another hut had him die this turn.
    if let Some(wild) = world.last_wild_man
        && world
            .things
            .get(wild)
            .and_then(|thing| thing.person)
            .is_some_and(|person| {
                person.state != State(32) && !person.spared && !people::past_saving(person.state)
            })
    {
        people::kill(world, wild);
    }
    effects::sparkle(world, tribe, yard);
    let beyond = beyond_the_yard(world, id, yard);
    let rest = cell_middle(rest_at(world, beyond));
    if let Some(person) = world
        .things
        .get_mut(brave)
        .and_then(|thing| thing.person.as_mut())
    {
        person.rest = rest;
        person.spot_slot = 0;
        person.spot_sharers = 0;
    }
}

/// The place beyond a hut's yard, at a quarter turn from the way it
/// faces, round which it calls its braves in.
pub(crate) fn beyond_the_yard(world: &World, id: ThingId, yard: WorldPos) -> WorldPos {
    let angle = world.things.get(id).map_or(0, |hut| hut.angle);
    let quarter = (angle + 0x200) & 0x7ff;
    yard.offset(
        (sine(quarter) * BEYOND_THE_YARD) >> 16,
        (cosine(quarter) * BEYOND_THE_YARD) >> 16,
    )
}

/// Every sixteenth turn a hut with room looks round beyond its yard for
/// a brave of its tribe with nothing to do, and calls the first it finds
/// in.
fn call_in(world: &mut World, id: ThingId, kind: BuildingKind) {
    let Some(hut) = world.things.get(id) else {
        return;
    };
    let Some(record) = hut.building else {
        return;
    };
    if record.people_inside() + record.coming.max(0) as usize >= room(kind) || record.crowded {
        return;
    }
    let tribe = hut.tribe;
    let Some(yard) = building_yard(world, id) else {
        return;
    };
    let (cx, cz) = beyond_the_yard(world, id, yard).cell();
    let called = AROUND.iter().find_map(|&(dx, dz)| {
        let (x, z) = (
            (cx as i32 + dx).rem_euclid(128) as usize,
            (cz as i32 + dz).rem_euclid(128) as usize,
        );
        world.things.in_cell(x, z).find(|&other| {
            world
                .things
                .get(other)
                .is_some_and(|thing| thing.tribe == tribe && callable(thing))
        })
    });
    if let Some(brave) = called {
        call(world, brave, id);
    }
}

/// Every sixteenth turn a computer player's guard tower with room calls
/// in the first of its tribe's people standing in its yard's cell with
/// nothing to do, but a brave (`0x4055f0`).
fn call_to_tower(world: &mut World, id: ThingId, kind: BuildingKind) {
    let Some(tower) = world.things.get(id) else {
        return;
    };
    let Some(record) = tower.building else {
        return;
    };
    if record.people_inside() + record.coming.max(0) as usize >= room(kind) || record.crowded {
        return;
    }
    let Some(tribe) = tower.tribe else {
        return;
    };
    if world.tribes[tribe.index()].player != COMPUTER {
        return;
    }
    let Some(yard) = building_yard(world, id) else {
        return;
    };
    let (cx, cz) = yard.cell();
    let called = world
        .things
        .in_cell(cx as usize, cz as usize)
        .find(|&other| {
            world.things.get(other).is_some_and(|thing| {
                thing.tribe == Some(tribe)
                    && !matches!(thing.class, ThingClass::Person(PersonKind::Brave))
                    && stands_free(thing)
            })
        });
    if let Some(person) = called {
        call(world, person, id);
    }
}

/// Whether a person may be called into a hut: a brave standing about
/// with nothing to do, and long enough.
fn callable(thing: &Thing) -> bool {
    thing.class == ThingClass::Person(PersonKind::Brave) && stands_free(thing)
}

/// Whether a person stands about with nothing to do, and long enough.
fn stands_free(thing: &Thing) -> bool {
    let (Some(person), Some(motion)) = (thing.person, thing.motion) else {
        return false;
    };
    !thing.dormant && free(person.state) && motion.speed == 0 && person.idle > IDLE_ENOUGH
}

/// Calls one into a hut or a tower.
fn call(world: &mut World, brave: ThingId, hut: ThingId) {
    tell(world, brave, Order::Enter(hut));
}

/// How often a computer player sees that its huts may grow.
const SHARES_OUT_EVERY: u64 = 64;

/// Every 64 turns a computer player sees that its huts may grow
/// (`0x4c6760`), going through its buildings, the oldest first, to the
/// first finished one with someone inside:
///
/// * A large hut: the first inside not gathered for a task (state 14)
///   goes into the first small or medium hut with room; or, if it is a
///   brave, into the first full one with no brave inside, whose last one
///   inside goes into the large hut in its place. With none, nobody is
///   moved.
/// * A small or medium hut grown as far as it may with no brave inside:
///   the last one inside goes into the first small or medium hut not yet
///   grown as far, with room.
///
/// Those sent are kept for it (bit 1 of `0x14`).
pub(crate) fn share_out(world: &mut World, tribe: Tribe) {
    if (world.tick + tribe.index() as u64 + 3) % SHARES_OUT_EVERY != 0 {
        return;
    }
    let small_or_medium =
        |kind: BuildingKind| matches!(kind, BuildingKind::SmallHut | BuildingKind::MediumHut);
    let huts: Vec<(ThingId, BuildingKind, pop_world::Building)> =
        crate::ideas::buildings_of(world, tribe)
            .into_iter()
            .filter_map(|thing| match (thing.class, thing.building) {
                (ThingClass::Building(kind), Some(record)) if !record.under_way => {
                    Some((thing.id, kind, record))
                }
                _ => None,
            })
            .collect();
    let kind_of = |world: &World, id: ThingId| match world.things.get(id).map(|thing| thing.class) {
        Some(ThingClass::Person(kind)) => Some(kind),
        _ => None,
    };
    let send = |world: &mut World, person: ThingId, hut: ThingId| {
        tell(world, person, Order::Enter(hut));
        if let Some(person) = world
            .things
            .get_mut(person)
            .and_then(|thing| thing.person.as_mut())
        {
            person.kept = true;
        }
    };
    for &(id, kind, record) in &huts {
        let inside: Vec<ThingId> = record.inside.iter().flatten().copied().collect();
        if inside.is_empty() {
            continue;
        }
        if kind == BuildingKind::LargeHut {
            let Some(mover) = inside.iter().copied().find(|&person| {
                world
                    .things
                    .get(person)
                    .and_then(|thing| thing.person)
                    .is_some_and(|person| person.state != State::TO_TASK)
            }) else {
                continue;
            };
            for &(other, other_kind, other_record) in &huts {
                if !small_or_medium(other_kind) {
                    continue;
                }
                if other_record.people_inside() < room(other_kind) {
                    send(world, mover, other);
                    return;
                }
                if kind_of(world, mover) != Some(PersonKind::Brave) {
                    continue;
                }
                let theirs: Vec<ThingId> = other_record.inside.iter().flatten().copied().collect();
                if theirs
                    .iter()
                    .any(|&them| kind_of(world, them) == Some(PersonKind::Brave))
                {
                    continue;
                }
                send(world, mover, other);
                if let Some(&last) = theirs.last() {
                    send(world, last, id);
                }
                return;
            }
            return;
        }
        if !small_or_medium(kind) || record.growth < GROWN {
            continue;
        }
        if inside
            .iter()
            .any(|&person| kind_of(world, person) == Some(PersonKind::Brave))
        {
            continue;
        }
        let Some(&last) = inside.last() else {
            continue;
        };
        let to = huts.iter().find(|&&(_, other_kind, other_record)| {
            small_or_medium(other_kind)
                && other_record.growth < GROWN
                && other_record.people_inside() < room(other_kind)
        });
        if let Some(&(to, _, _)) = to {
            send(world, last, to);
        }
        return;
    }
}

/// Tells a person to do something in place of what it was told before,
/// which it turns to when its turn comes (`0x43b180` to go into a
/// building, `0x43b2a0` to walk somewhere).
pub(crate) fn tell(world: &mut World, person: ThingId, order: Order) {
    let order = crate::dismantle::meant(world, order);
    let Some(thing) = world.things.get_mut(person) else {
        return;
    };
    groups::leave(thing, &world.rules, &mut world.random);
    if let Some(person) = thing.person.as_mut() {
        person.give(order);
        person.new_order = true;
    }
}

/// Every turn of a building, finished or not: those who came up to its
/// door are forgotten after a while (`0x403280`). With more come than it
/// holds, one is forgotten every eighth turn until none are left.
fn forget_the_coming(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    let age = thing.age;
    let Some(record) = thing.building.as_mut() else {
        return;
    };
    if record.crowded {
        if record.coming == 0 {
            record.crowded = false;
        } else if age & 7 == 0 {
            record.coming -= 1;
        }
    } else if record.coming_for > 0 {
        record.coming_for -= 1;
        if record.coming_for == 0 {
            record.coming = 0;
        }
    }
}

/// What one going into a building is at: the original's stage (`0x2d`).
mod stage {
    /// Just told.
    pub const TOLD: u8 = 0;
    /// Walking to the building's yard.
    pub const TO_YARD: u8 = 1;
    /// About to join the line at the door of a building that takes one
    /// at a time.
    pub const JOINING: u8 = 2;
    /// Waiting in that line.
    pub const IN_LINE: u8 = crate::queue::IN_LINE;
    /// Let go in from the line, and about to go to the yard.
    pub const LET_IN: u8 = 6;
    /// Going to the yard from the line.
    pub const FROM_LINE: u8 = 7;
    /// At the yard.
    pub const AT_YARD: u8 = 4;
    /// Walking straight to the door.
    pub const TO_DOOR: u8 = 5;
    /// Turned away from a building that takes one at a time, and about
    /// to go back to its yard.
    pub const TURNED_AWAY: u8 = 8;
    /// Going back to the yard, to begin again there.
    pub const BACK_TO_YARD: u8 = 9;
    /// Just taken into a trainer.
    pub const TAKEN: u8 = 12;
    /// Standing in a trainer.
    pub const IN_TRAINING: u8 = 13;
}

/// What the countdown of one going into a building is set to as it
/// begins, and again as one in the line at a door sets off for its
/// place; that one gives up its place if it has not got there when the
/// countdown runs out.
const TOLD_COUNTDOWN: i16 = 0x100;

/// One walking to a building that takes one at a time joins the line at
/// its door once it is this near where it is going, on both axes, and
/// the building is busy.
const LINE_REACH: i32 = 0x538;
/// One in the line is at its place this near it, on both axes.
const IN_PLACE: i32 = 0xc;
/// How long after one is let in from the line the next may be.
const LET_IN_EVERY: u8 = 16;

/// The buildings that take one at a time, with a line at the door for
/// the others (`0x800` at `0x48` of the row): the temple and the
/// trainers.
pub(crate) fn takes_one_at_a_time(kind: BuildingKind) -> bool {
    kind.trains().is_some()
}

/// Where one stands in the line, as it has it.
fn queue_place(world: &World, me: &Thing, id: ThingId) -> usize {
    let person = if id == me.id {
        me.person
    } else {
        world.things.get(id).and_then(|thing| thing.person)
    };
    person.map_or(0, |person| person.settling as usize)
}

/// Stops where it is (`0x4d4ee0`).
fn stop(thing: &mut Thing) {
    if let Some(motion) = thing.motion.as_mut() {
        motion.speed = 0;
    }
}

/// One turned away at the door: done with its order, but at a building
/// that takes one at a time it goes back to the yard to begin again.
fn turned_away(thing: &mut Thing, lines_up: bool) -> bool {
    if !lines_up {
        return true;
    }
    thing.person.as_mut().unwrap().stage = stage::TURNED_AWAY;
    false
}

/// A turn of waiting in the line at a building's door (stage 3).
fn wait_in_line(world: &mut World, thing: &mut Thing, building: ThingId, kind: BuildingKind) {
    let Some(record) = world
        .things
        .get(building)
        .and_then(|target| target.building)
    else {
        return;
    };
    if let Some(motion) = thing.motion.as_mut() {
        motion.turns_at_once = true;
    }
    let speed = thing.motion.map_or(0, |motion| motion.speed);
    let let_in = record.people_inside() < room(kind)
        && record.next_in == 0
        && record.line == Some(thing.id)
        && speed == 0;
    if let_in {
        thing.person.as_mut().unwrap().stage = stage::LET_IN;
        if let Some(record) = world
            .things
            .get_mut(building)
            .and_then(|target| target.building.as_mut())
        {
            record.next_in = LET_IN_EVERY;
        }
    } else {
        move_up(world, thing, building);
        let goal = thing.person.map_or(thing.pos, |person| person.goal);
        let speed = thing.motion.map_or(0, |motion| motion.speed);
        if near(goal, thing.pos, IN_PLACE) {
            if speed != 0 {
                // In its place it faces the one ahead, or the door.
                stop(thing);
                let place = queue_place(world, thing, thing.id);
                let ahead = match place {
                    0 => building_front_and_yard(world, building).map(|(front, _)| front),
                    _ => queue::spot(world, building, place - 1),
                };
                if let Some(ahead) = ahead {
                    turn_to(thing, ahead);
                    if let Some(motion) = thing.motion.as_mut() {
                        motion.aim = Aim::Facing(motion.heading);
                        motion.re_aim = true;
                    }
                }
            }
            let moving_up = thing.person.map_or(0, |person| person.moving_up);
            if thing.age & 0xf == 0 && moving_up == 0 {
                let_go_ahead(world, thing, building, kind);
            }
        } else if speed != 0 {
            let person = thing.person.as_mut().unwrap();
            person.countdown -= 1;
            if person.countdown <= 0 {
                person.stage = stage::TOLD;
            }
        } else {
            set_off(world, thing);
            thing.person.as_mut().unwrap().countdown = TOLD_COUNTDOWN;
        }
    }
    if thing
        .person
        .is_some_and(|person| person.stage != stage::IN_LINE)
    {
        queue::tidy(world, thing, building);
    }
}

/// One whose turn to move up has come goes to the place behind the one
/// ahead of it, and the one behind it is to follow in two turns.
fn move_up(world: &mut World, thing: &mut Thing, building: ThingId) {
    let Some(person) = thing.person.as_mut() else {
        return;
    };
    if person.moving_up == 0 {
        return;
    }
    person.moving_up -= 1;
    if person.moving_up > 0 {
        return;
    }
    let behind = person.behind;
    if let Some(behind) = behind.filter(|&behind| world.things.get(behind).is_some()) {
        queue::change(world, thing, behind, |person| person.moving_up = 2);
    }
    let place = queue::ahead_of(world, thing, building)
        .map_or(0, |ahead| queue_place(world, thing, ahead) + 1);
    thing.person.as_mut().unwrap().settling = place as u8;
    if let Some(spot) = queue::spot(world, building, place) {
        go_to(world, thing, spot);
    }
    set_off(world, thing);
}

/// One in the line who is already of the kind the building trains lets
/// the one behind it go ahead if that one is not: they change places in
/// the line, and each walks to the other's place.
fn let_go_ahead(world: &mut World, thing: &mut Thing, building: ThingId, kind: BuildingKind) {
    let Some(trains) = kind.trains() else {
        return;
    };
    if thing.class != ThingClass::Person(trains) {
        return;
    }
    let Some(behind) = thing.person.and_then(|person| person.behind) else {
        return;
    };
    let Some(other) = world.things.get(behind).cloned() else {
        return;
    };
    if other.class == ThingClass::Person(trains) {
        return;
    }
    let mut other = other;
    let me = thing.id;
    match queue::ahead_of(world, thing, building) {
        Some(ahead) => queue::change(world, thing, ahead, |person| person.behind = Some(behind)),
        None => {
            if let Some(record) = world
                .things
                .get_mut(building)
                .and_then(|target| target.building.as_mut())
            {
                record.line = Some(behind);
            }
        }
    }
    let after = other.person.and_then(|person| person.behind);
    thing.person.as_mut().unwrap().behind = after;
    other.person.as_mut().unwrap().behind = Some(me);
    let theirs = other.person.map_or(0, |person| person.settling as usize);
    let mine = thing.person.map_or(0, |person| person.settling as usize);
    if let Some(spot) = queue::spot(world, building, theirs) {
        go_to(world, thing, spot);
    }
    set_off(world, thing);
    if let Some(spot) = queue::spot(world, building, mine) {
        go_to(world, &mut other, spot);
    }
    set_off(world, &mut other);
    thing.person.as_mut().unwrap().moving_up = 1;
    other.person.as_mut().unwrap().moving_up = 1;
    world.things.put_back(other);
}

/// A turn of going into a building (order kind 8, `0x434610`): to its
/// yard, then straight to its door, and in. Whether it is done with the
/// order, in or not.
pub(crate) fn go_in(world: &mut World, thing: &mut Thing, building: ThingId) -> bool {
    let Some(person) = thing.person else {
        return true;
    };
    // Looking for company is only for the walk to the yard.
    if let Some(person) = thing.person.as_mut() {
        person.groups = false;
    }
    let Some(target) = world.things.get(building) else {
        return true;
    };
    let (Some(record), ThingClass::Building(kind)) = (target.building, target.class) else {
        return true;
    };
    // Only a finished building lets anyone in (bit 8 of `0x9c`, set as it
    // is finished and cleared as it leaves that state).
    if !record.finished() {
        return true;
    }
    let lines_up = takes_one_at_a_time(kind);
    let room = room(kind);
    // Some left the line: the one now where the first of them stood
    // moves up, and those walking to the yard head for the line's end.
    let mut to_the_end = false;
    if record.line_broken {
        to_the_end = true;
        if let Some(record) = world
            .things
            .get_mut(building)
            .and_then(|target| target.building.as_mut())
        {
            record.line_broken = false;
        }
        if let Some(moving) = queue::nth(world, thing, building, record.broken_at as usize) {
            queue::change(world, thing, moving, |person| person.moving_up = 2);
        }
    }
    if person.stage == stage::TOLD {
        let person = thing.person.as_mut().unwrap();
        person.work = Some(building);
        person.countdown = TOLD_COUNTDOWN;
        person.stage = stage::TO_YARD;
        if person.in_line {
            // Told again while in the line: it keeps its place.
            person.settling = 0;
            person.stage = stage::IN_LINE;
            match queue::place_of(world, thing, building) {
                Some(place) => {
                    let goal = thing.person.map_or(thing.pos, |person| person.goal);
                    let person = thing.person.as_mut().unwrap();
                    person.settling = place as u8;
                    if near(goal, thing.pos, IN_PLACE) {
                        stop(thing);
                    }
                }
                None => thing.person.as_mut().unwrap().moving_up = 1,
            }
            let place = thing.person.map_or(0, |person| person.settling as usize);
            if let Some(spot) = queue::spot(world, building, place) {
                go_to(world, thing, spot);
            }
        } else {
            if lines_up {
                to_the_end = true;
            }
            let (cx, cz) = thing.pos.cell();
            let here = world
                .land
                .built(cx as i32, cz as i32)
                .map(|built| built.building);
            let way_in = !lines_up
                || (record.line.is_none()
                    && record.people_inside() < room
                    && (record.coming as usize) < room);
            if here == Some(building) && way_in {
                // Already by it: straight on to the door.
                thing.person.as_mut().unwrap().stage = stage::AT_YARD;
            } else if let Some(yard) = building_yard(world, building) {
                go_to(world, thing, yard);
                set_off(world, thing);
            }
        }
    }
    let mut at = thing.person.map_or(stage::TOLD, |person| person.stage);
    if at == stage::TO_YARD {
        thing.person.as_mut().unwrap().groups = true;
        if to_the_end && let Some(last) = queue::last(world, thing, building) {
            let place = queue_place(world, thing, last);
            if let Some(spot) = queue::spot(world, building, place) {
                go_to(world, thing, spot);
            }
        }
        if thing.age & 1 == 1 {
            return false;
        }
        let goal = thing.person.map_or(thing.pos, |person| person.goal);
        let busy = record.line.is_some()
            || record.people_inside() >= room
            || record.coming as usize >= room;
        if lines_up && near(goal, thing.pos, LINE_REACH) && busy {
            thing.person.as_mut().unwrap().stage = stage::JOINING;
            return false;
        }
        if near(goal, thing.pos, THERE) {
            thing.person.as_mut().unwrap().stage = stage::AT_YARD;
            // What wood it carries it lays down here (`0x4d58c0`).
            wood::lay_down(world, thing);
        }
        return false;
    }
    if at == stage::JOINING {
        let person = thing.person.as_mut().unwrap();
        person.stage = stage::IN_LINE;
        person.moving_up = 0;
        person.settling = 0;
        if let Some(last) = queue::last(world, thing, building) {
            let place = queue_place(world, thing, last) + 1;
            thing.person.as_mut().unwrap().settling = place as u8;
        }
        queue::join(world, thing, building);
        let place = thing.person.map_or(0, |person| person.settling as usize);
        if let Some(spot) = queue::spot(world, building, place) {
            go_to(world, thing, spot);
        }
        set_off(world, thing);
        at = stage::IN_LINE;
    }
    if at == stage::IN_LINE {
        wait_in_line(world, thing, building, kind);
        return false;
    }
    if at == stage::LET_IN {
        thing.person.as_mut().unwrap().stage = stage::FROM_LINE;
        set_off(world, thing);
        if let Some(yard) = building_yard(world, building) {
            go_to(world, thing, yard);
        }
        at = stage::FROM_LINE;
    }
    if at == stage::TURNED_AWAY {
        if let Some(motion) = thing.motion.as_mut() {
            motion.entering = Entering::No;
        }
        thing.person.as_mut().unwrap().stage = stage::BACK_TO_YARD;
        set_off(world, thing);
        if let Some(yard) = building_yard(world, building) {
            go_to(world, thing, yard);
        }
        at = stage::BACK_TO_YARD;
    }
    if matches!(at, stage::FROM_LINE | stage::BACK_TO_YARD) {
        let goal = thing.person.map_or(thing.pos, |person| person.goal);
        if thing.age & 1 == 0 && near(goal, thing.pos, THERE) {
            if at == stage::FROM_LINE {
                thing.person.as_mut().unwrap().stage = stage::AT_YARD;
                wood::lay_down(world, thing);
            } else {
                thing.person.as_mut().unwrap().stage = stage::TOLD;
            }
        }
        return false;
    }
    // With the building full it gives up, at the yard or on the way to
    // the door; at one that takes one at a time it goes back to the yard
    // to begin again.
    let full = record.people_inside() >= room;
    if full && matches!(at, stage::AT_YARD | stage::TO_DOOR) {
        return turned_away(thing, lines_up);
    }
    // Setting off for the door goes on at once into the look at whether
    // it is there.
    if at == stage::AT_YARD {
        thing.person.as_mut().unwrap().stage = stage::TO_DOOR;
        set_off(world, thing);
        let Some((door, _)) = building_front_and_yard(world, building) else {
            return true;
        };
        turn_to(thing, door);
        if let Some(motion) = thing.motion.as_mut() {
            motion.entering = Entering::Finished;
        }
        go_straight(world, thing, door);
        let Some(record) = world
            .things
            .get_mut(building)
            .and_then(|target| target.building.as_mut())
        else {
            return true;
        };
        if record.coming as usize >= room {
            return turned_away(thing, lines_up);
        }
        if !record.crowded {
            record.coming_for = 16;
            if record.coming < 0x78 {
                record.coming += 1;
            }
            if record.coming as usize > room {
                record.crowded = true;
            }
        }
        at = stage::TO_DOOR;
    }
    match at {
        stage::TO_DOOR => {
            let goal = thing.person.map_or(thing.pos, |person| person.goal);
            if thing.age & 1 == 0 && near(goal, thing.pos, THERE) {
                // One taken into a trainer keeps its order while it is
                // trained.
                if kind.trains().is_some() {
                    train::take_in(world, thing, building);
                    thing.person.as_mut().unwrap().stage = stage::TAKEN;
                    return false;
                }
                // One that goes into a boat or balloon hut keeps its
                // order while it works there.
                if kind.makes().is_some() {
                    take_in(world, thing, building);
                    thing.person.as_mut().unwrap().stage = vehicles::stage::IN;
                    return false;
                }
                take_in(world, thing, building);
                return true;
            }
            false
        }
        vehicles::stage::IN => {
            let person = thing.person.as_mut().unwrap();
            person.moving_up = 0;
            person.anew = true;
            person.stage = vehicles::stage::AT_WORK;
            vehicles::work(world, thing, building)
        }
        vehicles::stage::AT_WORK => vehicles::work(world, thing, building),
        stage::TAKEN => {
            thing.person.as_mut().unwrap().stage = stage::IN_TRAINING;
            if let Some(motion) = thing.motion.as_mut() {
                motion.speed = 0;
            }
            false
        }
        _ => false,
    }
}

/// Where one rests that is done with its order where it stands, or has
/// none: where it stands, or by the yard of a building it stands in.
pub(crate) fn rest_after(world: &World, thing: &Thing) -> WorldPos {
    rest_at(world, thing.pos)
}

/// A place to rest at, or the yard of a building that stands there
/// (`0x4044b0`).
pub(crate) fn rest_at(world: &World, at: WorldPos) -> WorldPos {
    let (cx, cz) = at.cell();
    world
        .land
        .built(cx as i32, cz as i32)
        .and_then(|built| building_yard(world, built.building))
        .unwrap_or(at)
}

/// One inside a building that begins an order comes out of it, unless
/// the order is to go into that building, or to preach from it
/// (`0x43d510`); or it is a firewarrior in a guard tower told to fight
/// (kind 21), or to go for a thing it may shoot at from there (kind 28,
/// `0x520170`).
pub(crate) fn leave_for_order(world: &mut World, thing: &mut Thing) {
    let Some(person) = thing.person else {
        return;
    };
    if !person.inside {
        return;
    }
    let building = world
        .things
        .iter()
        .find(|other| {
            other
                .building
                .is_some_and(|record| record.inside.contains(&Some(thing.id)))
        })
        .map(|other| other.id);
    let Some(building) = building else {
        return;
    };
    let in_tower = thing.class == ThingClass::Person(PersonKind::Firewarrior)
        && crate::fights::in_a_tower(world, thing);
    let stays = match person.order() {
        Some(Order::PreachFrom(_)) => true,
        Some(Order::Enter(it)) => it == building,
        Some(Order::Fight { .. }) => in_tower,
        Some(Order::AttackThing(target)) => {
            in_tower
                && world
                    .things
                    .get(target)
                    .is_some_and(|at| crate::fights::within_shot(world, thing, at))
        }
        _ => false,
    };
    if stays {
        return;
    }
    leave(world, thing, building);
    if let Some(person) = thing.person.as_mut() {
        person.new_order = false;
    }
}

/// How long after one comes out of a building the next in the line at
/// its door may go in.
const NEXT_IN_AFTER_LEAVING: u8 = 12;

/// Everyone inside a building comes out, the first place first, as
/// `0x407490` has them one at a time.
pub(crate) fn put_everyone_out(world: &mut World, building: ThingId) {
    while let Some(person) = world
        .things
        .get(building)
        .and_then(|thing| thing.building)
        .and_then(|record| record.inside.into_iter().flatten().next())
    {
        let Some(mut thing) = world.things.get(person).cloned() else {
            return;
        };
        leave(world, &mut thing, building);
        world.things.put_back(thing);
        let still_in = world
            .things
            .get(building)
            .and_then(|thing| thing.building)
            .is_some_and(|record| record.inside.contains(&Some(person)));
        if still_in {
            return;
        }
    }
}

/// A person comes out of a building (`0x407490`): it is back on the map
/// where it stood, and is to rest beyond the building's yard, where the
/// hut calls its braves in from, facing there.
pub(crate) fn leave(world: &mut World, thing: &mut Thing, building: ThingId) {
    let Some(record) = world
        .things
        .get_mut(building)
        .and_then(|target| target.building.as_mut())
    else {
        return;
    };
    let Some(place) = record
        .inside
        .iter_mut()
        .find(|place| **place == Some(thing.id))
    else {
        return;
    };
    *place = None;
    record.lets_out = false;
    // A hut that is to grow looks for wood again.
    record.no_wood = false;
    record.next_in = NEXT_IN_AFTER_LEAVING;
    if let Some(motion) = thing.motion.as_mut() {
        motion.held = false;
    }
    // Out of a guard tower it no longer stands up on it: the step of one
    // that moves takes that away where no building keeps it, and none
    // does (`0x4e6d00`, the word at `0x5a724e` of the building's row).
    if let Some(person) = thing.person.as_mut() {
        person.inside = false;
        person.perch = 0;
        // No longer being trained (`0x4d80e0`).
        person.in_training = false;
    }
    thing.height = world.land.height_at(thing.pos);
    world.things.enter_cell(thing.id);
    // A trainer works out anew whether it is training.
    train::reckon(world, building);
    let Some(yard) = building_yard(world, building) else {
        return;
    };
    let beyond = beyond_the_yard(world, building, yard);
    if let Some(person) = thing.person.as_mut() {
        person.rest = cell_middle(beyond);
        person.spot_slot = 0;
        person.spot_sharers = 0;
        person.new_order = true;
    }
    // It faces the place itself, not the middle of its cell.
    turn_to(thing, beyond);
    smoke(world, building);
}

/// The first inside a building comes out (`0x407490` with no one named,
/// for the packet `0x2b`). (Whose the building is is not asked.)
pub(crate) fn let_out(world: &mut World, building: ThingId) {
    let first = world
        .things
        .get(building)
        .and_then(|thing| thing.building)
        .and_then(|record| record.inside.into_iter().flatten().next());
    let Some(mut thing) = first.and_then(|id| world.things.get(id)).cloned() else {
        return;
    };
    leave(world, &mut thing, building);
    world.things.put_back(thing);
}

/// A person goes into a building (`0x407150`): it takes the first free
/// place there, its orders are taken away, it stands still and is off
/// the map.
pub(crate) fn take_in(world: &mut World, thing: &mut Thing, building: ThingId) {
    let Some(record) = world
        .things
        .get_mut(building)
        .and_then(|target| target.building.as_mut())
    else {
        return;
    };
    let Some(place) = record.inside.iter_mut().find(|place| place.is_none()) else {
        return;
    };
    *place = Some(thing.id);
    groups::leave(thing, &world.rules, &mut world.random);
    if let Some(person) = thing.person.as_mut() {
        person.inside = true;
    }
    // One going into a boat or balloon hut stays on the map, to work on
    // the vehicle.
    let works_on = world.things.get(building).is_some_and(
        |target| matches!(target.class, ThingClass::Building(kind) if kind.makes().is_some()),
    );
    if works_on {
        return;
    }
    // Its orders are let go, what is queued after this one too
    // (`0x4d80e0`, `0x436ca0`): a hut or guard tower keeps nobody to
    // orders.
    crate::guard::let_go(world, thing);
    // (The one it carries out is kept until it is done, first in its
    // queue: the queue then starts again from its first place.)
    if let Some(person) = thing.person.as_mut() {
        let order = person.order();
        person.orders = [None; pop_world::person::ORDERS];
        person.orders[0] = order;
        person.at = 0;
        person.over = None;
        person.over_cancelled = false;
    }
    if let Some(motion) = thing.motion.as_mut() {
        motion.held = true;
    }
    // A shaman held in a prison stays on her cell's list (`0x4d80e0`).
    let prison = world.things.get(building).is_some_and(|target| {
        target.class == ThingClass::Building(BuildingKind::Prison)
            && thing.class == ThingClass::Person(PersonKind::Shaman)
    });
    if let Some((at, height)) = perch(world, building) {
        // One going up a guard tower stays on the map, on watch at the
        // top (`0x40a3f0`, `0x4ee580`).
        thing.pos = at;
        if let Some(person) = thing.person.as_mut() {
            person.perch = height;
        }
    } else if !prison {
        world.things.leave_cell(thing.id);
    }
    smoke(world, building);
}

/// Where one on watch in a building stands, and how high above the
/// ground, if the building is a guard tower.
fn perch(world: &World, building: ThingId) -> Option<(WorldPos, i16)> {
    let target = world.things.get(building)?;
    let ThingClass::Building(kind @ BuildingKind::GuardTower) = target.class else {
        return None;
    };
    let corner = target.building.as_ref()?.corner;
    let tribe = target.tribe?;
    world
        .shapes
        .place_on(kind, tribe.index(), target.look, corner, target.angle, 1)
}

/// How often a building looks whether its smoke is right, besides as
/// one goes in or comes out.
const SMOKES_EVERY: u8 = 32;

/// Puts up, changes or takes away the smoke of a building of the
/// player's (`0x40c4e0`): [`effect::SMOKE_FULL`] when it is full, and
/// [`effect::SMOKE`] when it has people in but room for more, at the
/// place on it its row says. The original smokes for the tribe played
/// at this computer; here that is the tribe a human plays.
pub(crate) fn smoke(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let (ThingClass::Building(kind), Some(tribe), Some(record)) =
        (thing.class, thing.tribe, thing.building)
    else {
        return;
    };
    let Some(place) = kind.chimney() else {
        return;
    };
    if world.tribes[tribe.index()].player != train::HUMAN {
        return;
    }
    let (look, angle) = (thing.look, thing.angle);
    let room = room(kind);
    let count = record.people_inside();
    let mut smoke = record.smoke;
    if let Some(shown) = smoke {
        let wrong = match world.things.get(shown).map(|shown| shown.class) {
            Some(ThingClass::Marker(7, effect::SMOKE_FULL)) => count != room,
            Some(ThingClass::Marker(7, effect::SMOKE)) => count >= room || count == 0,
            Some(_) => true,
            None => {
                smoke = None;
                false
            }
        };
        if wrong {
            world.things.remove(shown);
            smoke = None;
        }
    }
    if smoke.is_none() && count > 0 {
        let model = if count >= room {
            effect::SMOKE_FULL
        } else {
            effect::SMOKE
        };
        smoke = world
            .shapes
            .place_on(kind, tribe.index(), look, record.corner, angle, place)
            .and_then(|(at, height)| {
                let height = world.land.height_at(at) + height;
                effects::smoke(world, model, tribe, at, height)
            });
    }
    if let Some(record) = world
        .things
        .get_mut(id)
        .and_then(|thing| thing.building.as_mut())
    {
        record.smoke = smoke;
    }
}

/// How long one inside a building stands before it stands still: the
/// length of its walking animation (`0x4d3250`), six frames for a
/// follower (all walk alike, `0x5a6858`), five for a shaman; a
/// firewarrior shows each twice.
fn settling_in(class: ThingClass) -> i16 {
    let frames = match class {
        ThingClass::Person(PersonKind::Shaman) => 5,
        _ => 6,
    };
    crate::fights::shown_for(class, frames)
}

/// Going into state 21, of being inside a building. It is marked as
/// having a spot, though it stands on none. A preacher in a guard tower
/// is told at once to preach from it, at its front (`0x4deff0`, kind
/// 31), his other orders taken away, kept to it unless held for a task,
/// and goes to his default state.
pub(crate) fn begin_inside(world: &mut World, thing: &mut Thing) -> Option<State> {
    routes::give_up(&mut world.routes, thing);
    if let Some(motion) = thing.motion.as_mut() {
        motion.speed = 0;
    }
    if let Some(person) = thing.person.as_mut() {
        person.countdown = settling_in(thing.class);
        person.has_spot = true;
    }
    if thing.class != ThingClass::Person(PersonKind::Preacher) {
        return None;
    }
    let tower = in_building(world, thing).filter(|&id| {
        world
            .things
            .get(id)
            .is_some_and(|it| it.class == ThingClass::Building(BuildingKind::GuardTower))
    })?;
    let (front, _) = building_front_and_yard(world, tower)?;
    let person = thing.person.as_mut()?;
    person.give(Order::PreachFrom(front));
    person.kept = person.held == 0;
    people::settle(thing.motion.as_mut()?);
    Some(people::default_state(world, PersonKind::Preacher))
}

/// The building whose cells one inside it stands in (`0x40a3f0`).
pub(crate) fn in_building(world: &World, thing: &Thing) -> Option<ThingId> {
    let (cx, cz) = thing.pos.cell();
    world
        .land
        .built(cx as i32, cz as i32)
        .map(|built| built.building)
}

/// A turn of being inside a building: it settles, and then stays. One
/// of a computer player's counts its turns inside where it kept the half
/// cell it came from (`0x83`); after `0x400` and more (its slot's low
/// byte), the count starts over, and but for the shaman it goes out to
/// help build the first site of its tribe's with fewer than a quarter of
/// the workers it can take (`0x4d9b50`).
pub(crate) fn inside(world: &mut World, thing: &mut Thing) {
    let Some(person) = thing.person.as_mut() else {
        return;
    };
    person.countdown -= 1;
    if person.countdown <= 0 {
        person.countdown = 0;
        if let Some(motion) = thing.motion.as_mut() {
            motion.speed = 0;
        }
    }
    let Some(tribe) = thing.tribe else {
        return;
    };
    if world.tribes[tribe.index()].player != COMPUTER {
        return;
    }
    let person = thing.person.as_mut().unwrap();
    person.came_from_cell = person.came_from_cell.wrapping_add(1);
    if (person.came_from_cell as i16 as i32) < INSIDE_FOR + (thing.id.0 as i32 & 0xff) {
        return;
    }
    person.came_from_cell = 0;
    if thing.class == ThingClass::Person(PersonKind::Shaman) {
        return;
    }
    let site = world.things.turn_order().into_iter().find(|&id| {
        world.things.get(id).is_some_and(|site| {
            site.tribe == Some(tribe)
                && site
                    .shape
                    .is_some_and(|shape| shape.worker_count < shape.kind.plan().most_workers / 4)
        })
    });
    if let Some(site) = site {
        groups::leave(thing, &world.rules, &mut world.random);
        let person = thing.person.as_mut().unwrap();
        person.give(Order::Build(site));
        person.new_order = true;
    }
}

/// How long one of a computer player's people stays inside a building at
/// least before it goes out to build.
const INSIDE_FOR: i32 = 0x400;

/// Who plays a tribe: the computer.
const COMPUTER: u8 = 1;
