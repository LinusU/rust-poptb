//! A computer player's shaman casting spells at enemies (`0x4d0860`), on
//! every turn of the player.
//!
//! In turn, the first that casts ends it:
//!
//! 1. Blast, while the tribe has its cost and 50000 mana besides and the
//!    player's attribute `0x20` (how often) is not 0. Fighting (states 25
//!    and 29), she blasts where she stands every four times that many
//!    turns; otherwise, once struck by a shaman (flag `0x1000`, with the
//!    script's `0x2000`), she blasts the enemies about her.
//! 2. Lightning at the shaman of the tribe the script chose (`0x5ba`),
//!    with the script's flag `0x4000`, as often.
//! 3. Lightning at that tribe's guard towers that hold a firewarrior or a
//!    preacher first, with its flag `0x8000`, as often but half that
//!    later.
//! 4. Of the spells in her list (see [`pop_world::computer::SpellEntry`])
//!    each the tribe has the mana for gets how far she can cast it, and
//!    with any she looks for enemies in the square rings round her, 0x50
//!    a turn, as far as the furthest of them reaches. The first cell of a
//!    ring with an enemy in it is kept (four places, each away from the
//!    others), and a preacher heard there she blasts, or sends insects or
//!    lightning at. Every 16 turns she then casts the first spell of her
//!    list that will do at the first place kept that has enemies about it.

use pop_world::computer::{FOUND, SPELL_ENTRIES};
use pop_world::{BuildingKind, PersonKind, State, Thing, ThingClass, ThingId, Tribe, World};

use crate::spells;

/// Spells, by model.
const BLAST: u8 = 2;
const LIGHTNING: u8 = 3;
const INSECTS: u8 = 5;
const SWAMP: u8 = 11;

/// The player's attribute that says how often she blasts or strikes.
const OFTEN: usize = 0x20;

/// Mana the tribe keeps over Blast's cost for her to blast.
const KEPT_FOR_BLAST: i32 = 50_000;

/// States she blasts about herself in: fighting.
const FIGHTING: [State; 2] = [State(25), State(29)];

/// How many cells of the rings she looks at in a turn.
const LOOKS: u32 = 0x50;

/// How near, in half cells along each axis, a place is to one kept for
/// it not to be kept too.
const NEAR_KEPT: i32 = 3;

/// How many cells about a place kept the enemies are counted in.
const ABOUT_KEPT: i32 = 4;

/// How many enemies in a cell are enough to strike there.
const ENOUGH: i32 = 6;

/// Flags of the player's (`0x596`) read here.
mod flag {
    /// Its shaman was struck by a shaman (set by `0x4f1d00`, not
    /// ported).
    pub const STRUCK_BY_SHAMAN: u32 = 0x1000;
    pub use pop_world::computer::flags::{
        BY_5F as BLAST_BACK, BY_61 as AT_SHAMAN, BY_63 as AT_TOWERS,
    };
}

/// The half cell a thing stands in, x in the low byte.
pub(crate) fn half_cell(thing: &Thing) -> u16 {
    (thing.pos.z & 0xfe00) | ((thing.pos.x >> 8) & 0xfe)
}

fn cost(world: &World, spell: u8) -> i32 {
    world
        .rules
        .spells
        .get(spell as usize)
        .map_or(i32::MAX / 2, |spell| spell.cost)
}

/// Whether a tribe has a spell to cast (`0x4c29a0`): a charge of it, or
/// the spell itself. (Only with a charge, or with bit 8 of the tribe's
/// `0x93d`, not ported, is it had for nothing; a tribe with the spell and
/// no charge must have the mana.)
pub(crate) fn has(world: &World, tribe: Tribe, spell: u8) -> Has {
    let state = &world.tribes[tribe.index()];
    if state.charges[spell as usize] & 0xf != 0 {
        Has::Charged
    } else if state.spells & 1 << spell != 0 {
        Has::ForMana
    } else {
        Has::Not
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Has {
    Not,
    ForMana,
    Charged,
}

/// Whether a place is near enough to her to cast a spell at
/// (`0x4f3040`): the square of how many cells away she can cast it, and
/// 2 more, as [`crate::to_hut::apart`] has it.
pub(crate) fn in_reach(world: &World, me: &Thing, at: u16, spell: u8) -> bool {
    let reach = spells::reach_in_cells(world, spell, me);
    crate::to_hut::apart(at, half_cell(me)) <= reach * reach + 2
}

/// How many more of the other tribes' people stand in a cell than of
/// anyone else's (`0x4f45c0`, and the same count in `0x4f4680`): one of
/// another tribe not allied with it counts for, unless it is a wild man,
/// an angel of death, listening to a preacher (state 23) or invisible;
/// any other of a tribe against. (Nor would one count with flag
/// `0x10000` of `0x0c`, nor a spy disguised as one of the tribe: not
/// ported.)
pub(crate) fn foes_in(world: &World, tribe: Tribe, cx: i32, cz: i32) -> i32 {
    world
        .things
        .in_cell(cx as u8 as usize, cz as u8 as usize)
        .filter_map(|id| world.things.get(id))
        .filter(|thing| !crate::people::looks_like(thing, tribe))
        .filter_map(|thing| match (thing.class, thing.tribe, thing.person) {
            (ThingClass::Person(kind), Some(theirs), Some(person)) => {
                let foe = !matches!(kind, PersonKind::Wild | PersonKind::AngelOfDeath)
                    && person.state != State(23)
                    && person.invisible == 0
                    && !world.allied(tribe, Some(theirs));
                Some(if foe { 1 } else { -1 })
            }
            _ => None,
        })
        .sum()
}

fn cell_of(at: u16) -> (i32, i32) {
    ((at as u8 >> 1) as i32, ((at >> 8) as u8 >> 1) as i32)
}

/// A half cell of the square rings about another (`0x49c890`).
pub(crate) fn ring(about: u16, index: u32) -> u16 {
    let (dx, dz) = crate::rings::square(index);
    let x = (about as u8).wrapping_add((dx * 2) as u8);
    let z = ((about >> 8) as u8).wrapping_add((dz * 2) as u8);
    (z as u16) << 8 | x as u16
}

/// Where to cast a spell for the enemies about a half cell (`0x4f4680`),
/// if anywhere:
///
/// * Burn, Insect plague, Invisibility, Erosion, Land bridge,
///   Earthquake, Flatten, Volcano and Shield: there.
/// * Blast and Hypnotise: of that cell and the first `0x30` of the rings
///   about it, the first with most enemies over others (by
///   [`foes_in`]), if any has more.
/// * Lightning, Whirlwind and Firestorm: there, or in the cells of the
///   first `0xe0` of the rings about it, at an enemy building that is
///   finished (its half cell), or at an enemy person in a cell with six
///   enemies over others (there, the half cell first asked); an enemy
///   of a tribe not allied with hers.
/// * Ghost army, Swamp and Angel of death: there, or in the first `0x18`
///   of the rings about it, where no building stands (cell flag
///   `0x200`).
/// * Anything else, nowhere.
pub(crate) fn place_for(world: &World, tribe: Tribe, spell: u8, at: u16) -> Option<u16> {
    let foes = |at: u16| {
        let (cx, cz) = cell_of(at);
        foes_in(world, tribe, cx, cz)
    };
    match spell {
        1 | 5 | 6 | 10 | 0xc | 0xe | 0xf | 0x10 | 0x13 => Some(at),
        2 | 7 => {
            let here = foes(at);
            let mut best = (here >= 1).then_some((at, here));
            for index in 0..0x30 {
                let cell = ring(at, index);
                let count = foes(cell);
                if count > best.map_or(0, |(_, most)| most) {
                    best = Some((cell, count));
                }
            }
            best.map(|(cell, _)| cell)
        }
        3 | 4 | 8 => {
            let strike = |cell: u16| {
                let (cx, cz) = cell_of(cell);
                world
                    .things
                    .in_cell(cx as usize, cz as usize)
                    .filter_map(|id| world.things.get(id))
                    .filter(|thing| !world.allied(tribe, thing.tribe))
                    .find_map(|thing| match thing.class {
                        ThingClass::Person(_) if foes(cell) >= ENOUGH => Some(at),
                        ThingClass::Building(_)
                            if thing.building.is_some_and(|record| record.finished()) =>
                        {
                            Some(half_cell(thing))
                        }
                        _ => None,
                    })
            };
            strike(at).or_else(|| (0..0xe0).find_map(|index| strike(ring(at, index))))
        }
        9 | 0xb | 0xd => {
            let open = |cell: u16| {
                let (cx, cz) = cell_of(cell);
                !world.land.standing(cx, cz)
            };
            if open(at) {
                Some(at)
            } else {
                (0..0x18)
                    .map(|index| ring(at, index))
                    .find(|&cell| open(cell))
            }
        }
        _ => None,
    }
}

/// Her turn at it.
pub(crate) fn turn(world: &mut World, tribe: Tribe) {
    let Some(shaman) = spells::shaman(world, tribe) else {
        forget(world, tribe);
        return;
    };
    if blast(world, tribe, shaman)
        || at_shaman(world, tribe, shaman)
        || at_towers(world, tribe, shaman)
    {
        return;
    }
    work_out_reach(world, tribe, shaman);
    let computer = &world.tribes[tribe.index()].computer;
    let furthest = computer
        .spells
        .iter()
        .map(|entry| entry.reach)
        .max()
        .unwrap_or(0) as u16;
    if furthest == 0 {
        forget(world, tribe);
        return;
    }
    look_round(world, tribe, shaman, furthest);
    let may = world
        .things
        .get(shaman)
        .is_some_and(|me| spells::may_cast(world, tribe, me));
    if may && world.tick & 0xf == 0 {
        cast_at_found(world, tribe, shaman);
    }
}

/// She forgets where she looked and what she found.
fn forget(world: &mut World, tribe: Tribe) {
    let computer = &mut world.tribes[tribe.index()].computer;
    computer.look_at = 0;
    computer.found = [0; FOUND];
}

/// Whether she may cast now, and the tribe may cast a spell more.
fn may(world: &World, tribe: Tribe, shaman: ThingId, spell: u8) -> bool {
    world
        .things
        .get(shaman)
        .is_some_and(|me| spells::may_cast(world, tribe, me))
        && spells::may_cast_more(world, tribe, spell)
}

/// Blast (step 1). Whether she cast it.
fn blast(world: &mut World, tribe: Tribe, shaman: ThingId) -> bool {
    let state = &world.tribes[tribe.index()];
    let often = state.computer.attributes[OFTEN] as u64;
    if often == 0 || cost(world, BLAST) + KEPT_FOR_BLAST >= state.mana_pool {
        return false;
    }
    let Some(me) = world.things.get(shaman) else {
        return false;
    };
    let at = half_cell(me);
    let fighting = me
        .person
        .is_some_and(|person| FIGHTING.contains(&person.state));
    if fighting {
        let due = world.tick & (often * 4 - 1) == 0;
        if spells::may_cast(world, tribe, me) && due && spells::may_cast_more(world, tribe, BLAST) {
            spells::computer_cast(world, tribe, BLAST, at);
            return true;
        }
        return false;
    }
    let wanted = flag::BLAST_BACK | flag::STRUCK_BY_SHAMAN;
    if state.computer.flags & wanted != wanted || !spells::may_cast(world, tribe, me) {
        return false;
    }
    world.tribes[tribe.index()].computer.flags &= !flag::STRUCK_BY_SHAMAN;
    let Some(to) = place_for(world, tribe, BLAST, at) else {
        return false;
    };
    let near = world
        .things
        .get(shaman)
        .is_some_and(|me| in_reach(world, me, to, BLAST));
    if near && spells::may_cast_more(world, tribe, BLAST) {
        spells::computer_cast(world, tribe, BLAST, to);
        return true;
    }
    false
}

/// Whether the tribe can pay for Lightning: a charge, or the mana.
fn lightning_paid(world: &World, tribe: Tribe) -> bool {
    has(world, tribe, LIGHTNING) == Has::Charged
        || cost(world, LIGHTNING) <= world.tribes[tribe.index()].mana_pool
}

/// The tribe the script chose to strike at (`0x5ba`).
fn chosen(world: &World, tribe: Tribe) -> Option<Tribe> {
    Tribe::from_owner(world.tribes[tribe.index()].computer.choice as i8)
}

/// Lightning at the chosen tribe's shaman (step 2). Whether she cast it.
/// (Not at one with flags 1, 2, 4, `0x2000` or `0x80000` of `0x0c`, or
/// `0x400` of `0x10`: not ported.)
fn at_shaman(world: &mut World, tribe: Tribe, shaman: ThingId) -> bool {
    let state = &world.tribes[tribe.index()];
    let often = state.computer.attributes[OFTEN] as u64;
    if state.computer.flags & flag::AT_SHAMAN == 0 || often == 0 {
        return false;
    }
    let due = (tribe.index() as u64 + world.tick) & (often * 4 - 1) == 0;
    if !may(world, tribe, shaman, LIGHTNING) || !due {
        return false;
    }
    // Not at its own shaman, nor an ally's (`0x4f6800`).
    let Some(them) = chosen(world, tribe).filter(|&them| !world.allied(tribe, Some(them))) else {
        return false;
    };
    let Some(target) = spells::shaman(world, them).and_then(|id| world.things.get(id)) else {
        return false;
    };
    if !lightning_paid(world, tribe) {
        return false;
    }
    let at = half_cell(target);
    let near = world
        .things
        .get(shaman)
        .is_some_and(|me| in_reach(world, me, at, LIGHTNING));
    if near {
        spells::computer_cast(world, tribe, LIGHTNING, at);
    }
    near
}

/// Lightning at the chosen tribe's guard towers (step 3): the first of
/// them, oldest first, finished, with someone inside, a firewarrior or a
/// preacher in its first place, and its front near enough. (The tribe
/// may be her own.) Whether she cast it.
fn at_towers(world: &mut World, tribe: Tribe, shaman: ThingId) -> bool {
    let state = &world.tribes[tribe.index()];
    let often = state.computer.attributes[OFTEN] as u64;
    if state.computer.flags & flag::AT_TOWERS == 0 || often == 0 {
        return false;
    }
    let due = (tribe.index() as u64 + often * 2 + world.tick) & (often * 4 - 1) == 0;
    if !may(world, tribe, shaman, LIGHTNING) || !due || !lightning_paid(world, tribe) {
        return false;
    }
    let Some(them) = chosen(world, tribe) else {
        return false;
    };
    let Some(me) = world.things.get(shaman) else {
        return false;
    };
    let target = crate::ideas::buildings_of(world, them)
        .into_iter()
        .filter(|thing| thing.class == ThingClass::Building(BuildingKind::GuardTower))
        .filter_map(|thing| {
            let record = thing.building?;
            let first = record.inside[0].and_then(|id| world.things.get(id))?;
            let held = record.finished()
                && record.inside.iter().any(Option::is_some)
                && matches!(
                    first.class,
                    ThingClass::Person(PersonKind::Firewarrior | PersonKind::Preacher)
                );
            let (front, _) = crate::build::building_front_and_yard(world, thing.id)?;
            held.then_some((front.z & 0xfe00) | ((front.x >> 8) & 0xfe))
        })
        .find(|&at| in_reach(world, me, at, LIGHTNING));
    if let Some(at) = target {
        spells::computer_cast(world, tribe, LIGHTNING, at);
    }
    target.is_some()
}

/// How far she can cast each spell of her list (`0x4d1450`): 0 unless
/// the tribe has mana for its cost and what the entry keeps. (The spells
/// of a task of kind `0x14` she is held to would count too: not ported.)
fn work_out_reach(world: &mut World, tribe: Tribe, shaman: ThingId) {
    let Some(me) = world.things.get(shaman) else {
        return;
    };
    let mana = world.tribes[tribe.index()].mana_pool;
    let mut reach = [0u8; SPELL_ENTRIES];
    for (index, entry) in world.tribes[tribe.index()]
        .computer
        .spells
        .iter()
        .enumerate()
    {
        if entry.spell != 0 && cost(world, entry.spell) + entry.keep <= mana {
            reach[index] = spells::reach_in_cells(world, entry.spell, me) as u8;
        }
    }
    for (entry, reach) in world.tribes[tribe.index()]
        .computer
        .spells
        .iter_mut()
        .zip(reach)
    {
        entry.reach = reach;
    }
}

/// Whether a person is an enemy she looks for: of another tribe not
/// allied with hers (`0x4f6800`), not a wild man, not invisible. (Nor a
/// spy disguised as one of hers: not ported.)
fn sought(world: &World, tribe: Tribe, thing: &Thing) -> bool {
    matches!(thing.class, ThingClass::Person(kind) if kind != PersonKind::Wild)
        && !world.allied(tribe, thing.tribe)
        && !crate::people::looks_like(thing, tribe)
        && thing.person.is_some_and(|person| person.invisible == 0)
}

/// She looks at the next [`LOOKS`] cells of the square rings round her,
/// as far as `furthest` cells (step 4).
fn look_round(world: &mut World, tribe: Tribe, shaman: ThingId, furthest: u16) {
    let Some(me) = world.things.get(shaman) else {
        return;
    };
    let about = half_cell(me);
    let computer = &mut world.tribes[tribe.index()].computer;
    computer.look_to = ((furthest + 1) * furthest * 4).wrapping_sub(1);
    if computer.look_to < computer.look_at {
        computer.look_at = 0;
    }
    for _ in 0..LOOKS {
        let computer = &mut world.tribes[tribe.index()].computer;
        let cell = ring(about, computer.look_at as u32);
        computer.look_at = computer.look_at.wrapping_add(1);
        let (cx, cz) = cell_of(cell);
        let Some(enemy) = world
            .things
            .in_cell(cx as usize, cz as usize)
            .filter_map(|id| world.things.get(id))
            .find(|thing| sought(world, tribe, thing))
            .map(|thing| (thing.id, half_cell(thing)))
        else {
            continue;
        };
        keep(world, tribe, if cell == 0 { 1 } else { cell });
        strike_preacher(world, tribe, shaman, enemy);
    }
}

/// Keeps a place she found enemies at, unless one kept is near it: then
/// every place not yet kept is it (`0x4f2fc0`).
fn keep(world: &mut World, tribe: Tribe, at: u16) {
    let near = |a: u16, b: u16| {
        let along = |a: u8, b: u8| {
            let d = (a as i32 - b as i32).abs();
            if d >= 0x81 { 0x100 - d } else { d }
        };
        along(a as u8, b as u8) <= NEAR_KEPT && along((a >> 8) as u8, (b >> 8) as u8) <= NEAR_KEPT
    };
    let found = &mut world.tribes[tribe.index()].computer.found;
    if found.iter().any(|&kept| kept != 0 && near(kept, at)) {
        return;
    }
    for kept in found.iter_mut().filter(|kept| **kept == 0) {
        *kept = at;
    }
}

/// At an enemy preacher someone listens to she casts Blast, or else
/// Insect plague, or else Lightning, the first she has, the tribe can
/// pay for and can cast more, and that reaches.
fn strike_preacher(world: &mut World, tribe: Tribe, shaman: ThingId, (enemy, at): (ThingId, u16)) {
    let heard = world.things.get(enemy).is_some_and(|thing| {
        thing.class == ThingClass::Person(PersonKind::Preacher)
            && thing.person.is_some_and(|person| person.preach.heard)
    });
    let may_cast = world
        .things
        .get(shaman)
        .is_some_and(|me| spells::may_cast(world, tribe, me));
    if !heard || !may_cast {
        return;
    }
    for spell in [BLAST, INSECTS, LIGHTNING] {
        let ready = has(world, tribe, spell) != Has::Not
            && cost(world, spell) <= world.tribes[tribe.index()].mana_pool
            && spells::may_cast_more(world, tribe, spell)
            && world
                .things
                .get(shaman)
                .is_some_and(|me| in_reach(world, me, at, spell));
        if ready {
            spells::computer_cast(world, tribe, spell, at);
            return;
        }
    }
}

/// She casts at the first place kept that has enemies about it
/// (`0x4d11b0`): the places before it and it are forgotten. Her list is
/// first narrowed to the spells for it (`0x4d1340`); then the first spell
/// in it she can cast more, that reaches, and that has a place to go
/// (Swamp only at land all over) is cast.
fn cast_at_found(world: &mut World, tribe: Tribe, shaman: ThingId) {
    for index in 0..FOUND {
        let at = world.tribes[tribe.index()].computer.found[index];
        if at == 0 {
            continue;
        }
        world.tribes[tribe.index()].computer.found[index] = 0;
        let enemies = crate::to_attack::count_about(world, tribe, at, ABOUT_KEPT);
        if enemies.power == 0 {
            continue;
        }
        narrow(world, tribe, at, &enemies);
        let spells = world.tribes[tribe.index()].computer.spells;
        for entry in spells {
            if entry.spell == 0 || entry.reach == 0 {
                continue;
            }
            let ready = spells::may_cast_more(world, tribe, entry.spell)
                && world
                    .things
                    .get(shaman)
                    .is_some_and(|me| in_reach(world, me, at, entry.spell));
            if !ready {
                continue;
            }
            let (cx, cz) = cell_of(at);
            if entry.spell == SWAMP && !world.land.is_all_land(cx, cz) {
                continue;
            }
            if let Some(to) = place_for(world, tribe, entry.spell, at) {
                spells::computer_cast(world, tribe, entry.spell, to);
                break;
            }
        }
        return;
    }
}

/// Narrows her list to the spells for a place (`0x4d1340`): on the
/// tribe's own land (`0x4f3ef0`) those for it, with as many warriors,
/// firewarriors and preachers about as they want at the least; elsewhere
/// those for other land, with as many enemies about.
fn narrow(world: &mut World, tribe: Tribe, at: u16, enemies: &crate::to_attack::Enemies) {
    let (cx, cz) = cell_of(at);
    let home = world.land.builders(cx, cz) & 1 << tribe.index() != 0;
    let (wanted, count) = if home {
        let fighters = enemies.warriors as u16 as u32
            + enemies.firewarriors as u16 as u32
            + enemies.preachers as u16 as u32;
        (1, fighters)
    } else {
        (0, enemies.all as u16 as u32)
    };
    for entry in &mut world.tribes[tribe.index()].computer.spells {
        if entry.reach != 0 && (entry.at_home != 0) != (wanted != 0) {
            entry.reach = 0;
        }
    }
    for entry in &mut world.tribes[tribe.index()].computer.spells {
        if entry.reach != 0 && count < entry.least as u32 {
            entry.reach = 0;
        }
    }
}
