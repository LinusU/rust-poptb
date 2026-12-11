//! Atlantis set (effect model 89, state 74): a level's sunken island.
//!
//! Made, the effect goes into state 74 (`0x478c00`), and on its turn
//! (`0x478c60`) it sinks the land about it: the points of the 25 by 25
//! cells about its own are lowered to the sea, and the things in those
//! cells are gone. It keeps a record of the heights, up to 254, and of
//! up to 50 of the things, to bring the island up again. The land about
//! it is then set up anew (`0x44ddf0` with 13), and the effect is gone.
//! Level 10's is so before its first turn.
//!
//! An Atlantis rise (effect model 90) brings it up again about itself
//! (`0x478ee0`): level 10 has one linked to a trigger on an islet.

use pop_world::thing::Effect;
use pop_world::{
    PersonKind, Riding, SUNKEN_SIDE, SUNKEN_THINGS, SceneryKind, Sunk, ThingClass, ThingId, Tribe,
    World, WorldPos,
};

/// The effect's model.
const ATLANTIS_SET: u8 = 89;
/// How many cells the square goes out from the effect's own each way.
const REACH: i32 = 12;
/// How far about the effect the land is set up anew.
const SET_UP: i32 = 13;

/// Sinks the island of every Atlantis set in the world.
pub fn sink_loaded(world: &mut World) {
    let sets: Vec<ThingId> = world
        .things
        .iter()
        .filter(|thing| !thing.dormant && thing.class == ThingClass::Marker(7, ATLANTIS_SET))
        .map(|thing| thing.id)
        .collect();
    for id in sets {
        sink(world, id);
    }
}

/// The types of thing the record keeps (those without flag `0x20` of
/// their row at `0x5a6831`): people, buildings, creatures, vehicles,
/// scenery and shapes.
const KEPT: [u8; 6] = [1, 2, 3, 4, 5, 9];

/// The record an Atlantis set keeps, kept without sinking the island:
/// for a world loaded to follow the original's, whose record is not read.
pub fn keep_records(world: &mut World) {
    let sets: Vec<(i32, i32)> = world
        .things
        .iter()
        .filter(|thing| !thing.dormant && thing.class == ThingClass::Marker(7, ATLANTIS_SET))
        .map(|thing| {
            let (cx, cz) = thing.pos.cell();
            (cx as i32, cz as i32)
        })
        .collect();
    for (cx, cz) in sets {
        keep_record(world, cx, cz);
    }
}

fn sink(world: &mut World, id: ThingId) {
    let Some(set) = world.things.get(id) else {
        return;
    };
    let (cx, cz) = set.pos.cell();
    let (cx, cz) = (cx as i32, cz as i32);
    keep_record(world, cx, cz);
    for z in cz - REACH..=cz + REACH {
        for x in cx - REACH..=cx + REACH {
            let (x, z) = (
                x.rem_euclid(pop_world::MAP_SIZE as i32),
                z.rem_euclid(pop_world::MAP_SIZE as i32),
            );
            world.land.write_height(x, z, 0);
            let there: Vec<ThingId> = world.things.in_cell(x as usize, z as usize).collect();
            // The set itself goes last (`0x4edcf0`).
            for thing in there.into_iter().filter(|&thing| thing != id) {
                world.things.remove(thing);
            }
        }
    }
    world.land.set_up_around(cx, cz, SET_UP);
    world.things.remove(id);
}

/// The wild men a level begins with, which caps how many may come back
/// (`0x96aa7e`), are counted once the island has sunk: those on it are
/// none of them.
fn discount_the_sunk(world: &mut World, cx: i32, cz: i32) {
    let mut sunk = 0;
    for j in 0..SUNKEN_SIDE as i32 {
        for i in 0..SUNKEN_SIDE as i32 {
            let (x, z) = wrap(cx - REACH + i, cz - REACH + j);
            sunk += world
                .things
                .in_cell(x as usize, z as usize)
                .filter_map(|id| world.things.get(id))
                .filter(|thing| thing.class == ThingClass::Person(PersonKind::Wild))
                .count() as i32;
        }
    }
    world.wild_men_at_start -= sunk;
}

/// The record of the square about a cell (`0x478c60`), by rows along z:
/// each point's height, and, while it has fewer than 50, the things in
/// each cell, the last come first. A building is where it was laid out;
/// another thing, at its cell.
fn keep_record(world: &mut World, cx: i32, cz: i32) {
    discount_the_sunk(world, cx, cz);
    let corner = corner(cx, cz);
    let mut heights = Vec::with_capacity(SUNKEN_SIDE * SUNKEN_SIDE);
    let mut things = Vec::new();
    for j in 0..SUNKEN_SIDE as i32 {
        for i in 0..SUNKEN_SIDE as i32 {
            let (x, z) = wrap(cx - REACH + i, cz - REACH + j);
            heights.push(world.land.height(x, z).min(0xfe) as u8);
            // Looked at only if it had fewer when the cell was begun.
            if things.len() >= SUNKEN_THINGS {
                continue;
            }
            for thing in world.things.in_cell(x as usize, z as usize) {
                let Some(thing) = world.things.get(thing) else {
                    continue;
                };
                let kind = thing.class.type_number();
                if !KEPT.contains(&kind) {
                    continue;
                }
                let (hx, hz) = match thing.building {
                    Some(record) if kind == 2 => (
                        (record.corner.x >> 8) as u8 & 0xfe,
                        (record.corner.z >> 8) as u8 & 0xfe,
                    ),
                    _ => ((x * 2) as u8, (z * 2) as u8),
                };
                things.push(Sunk {
                    kind,
                    model: model_of(thing.class),
                    dx: hx.wrapping_sub(corner.0),
                    dz: hz.wrapping_sub(corner.1),
                    height: thing.height.min(0xfe) as u8,
                    angle: (thing.angle as i16 / 16) as u8,
                    made: false,
                });
            }
        }
    }
    world.sunken.heights = heights;
    world.sunken.things = things;
}

/// The original's model number for a class: the first that stands for it.
fn model_of(class: ThingClass) -> u8 {
    let kind = class.type_number();
    (0..=u8::MAX)
        .find(|&model| ThingClass::from_numbers(kind, model) == Some(class))
        .unwrap_or(0)
}

/// The corner of the square about a cell, in half cells.
fn corner(cx: i32, cz: i32) -> (u8, u8) {
    (((cx - REACH) * 2) as u8, ((cz - REACH) * 2) as u8)
}

fn wrap(x: i32, z: i32) -> (i32, i32) {
    (
        x.rem_euclid(pop_world::MAP_SIZE as i32),
        z.rem_euclid(pop_world::MAP_SIZE as i32),
    )
}

/// The effect's model.
pub const ATLANTIS_RISE: u8 = 90;
/// How far below where it stood the island begins, and how much it comes
/// up a turn.
const DOWN_BY: i16 = -1100;
const UP_BY: i16 = 4;
/// What a point of the shore about the island is in the record.
const SHORE: u8 = 0xff;
/// How far about a point whose height changes the land is set up anew,
/// and about the effect as it begins and ends.
const SET_UP_POINT: i32 = 2;
const SET_UP_ALL: i32 = 14;
/// Heard as it begins, and as the land first comes out of the sea.
const RISING: u16 = 0xaf;
const RISEN: u16 = 0xb0;

/// Whether a model of scenery is made only once the island is up.
fn made_once_up(world: &World, model: u8) -> bool {
    world
        .rules
        .scenery_flags
        .get(model as usize)
        .is_some_and(|flags| flags & pop_world::thing::scenery::MADE_ONCE_UP != 0)
}

/// Set up (`0x478c30`), it waits for its first turn after the others'.
pub fn set_up(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    if thing.effect.is_none() {
        thing.effect = Some(Effect::Rising {
            stage: 0,
            offset: 0,
            turns: -1,
            heard: false,
            listed: false,
            tribe: Tribe::Blue,
        });
    }
}

/// Its turn, after the others' (`0x478ee0`), by stage:
///
/// 0. It is heard, the shore about the island in the record is marked
///    (the points about a point of it that have none), and it goes 1100
///    down: the square is at the sea. The buildings there would come
///    down (state 3: not ported); the shapes and the scenery go.
/// 1. The buildings and the scenery of the record are made again, of its
///    own tribe (that of the one who set off the trigger), the scenery
///    of nobody's, where they stood in the square about it, riding on it.
/// 2. The island comes up 4 a turn, and what rides on it with it, until
///    it is where it was. Other scenery in the square goes.
/// 3. What rides on it is let go, and the rest of the record is made:
///    the people too.
/// 4. It is gone, and the land about it set up anew.
///
/// The player's view shakes the while (`0x89ce82`, see [`shaking`]).
pub fn rise(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let Some(Effect::Rising {
        mut stage,
        mut offset,
        mut turns,
        mut heard,
        listed,
        mut tribe,
    }) = thing.effect
    else {
        return;
    };
    let me = thing.clone();
    if !listed {
        put(world, id, stage, offset, turns, heard, true, tribe);
        return;
    }
    let (cx, cz) = me.pos.cell();
    let (cx, cz) = (cx as i32, cz as i32);
    let corner = corner(cx, cz);
    // What the pass over the square does.
    let (mut heights, mut each_point, mut first, mut riding, mut set_up) =
        (false, false, false, false, false);
    match stage {
        0 => {
            heights = true;
            first = true;
            set_up = true;
            crate::sounds::going_on(world, &me, RISING, 2);
            tribe = me.tribe.unwrap_or(Tribe::Blue);
            turns = 0;
            offset = DOWN_BY;
            mark_shore(world);
            stage = 1;
        }
        1 => {
            heights = true;
            each_point = true;
            riding = true;
            make_riding(world, id, corner, tribe, offset);
            stage = 3;
        }
        3 => {
            heights = true;
            each_point = true;
            riding = true;
            offset += UP_BY;
            if offset >= 0 {
                offset = 0;
                stage = 4;
            }
        }
        4 => {
            let_go(world, id);
            make_rest(world, corner, tribe);
            stage = 5;
        }
        5 => {
            world.things.remove(id);
            world.land.set_up_later(cx, cz, SET_UP_ALL);
            return;
        }
        _ => {}
    }
    for j in 0..SUNKEN_SIDE as i32 {
        for i in 0..SUNKEN_SIDE as i32 {
            let (x, z) = wrap(cx - REACH + i, cz - REACH + j);
            let kept = world
                .sunken
                .heights
                .get(j as usize * SUNKEN_SIDE + i as usize)
                .copied()
                .unwrap_or(0);
            if heights && kept != 0 {
                let kept = if kept == SHORE { 0 } else { kept as i16 };
                let height = (offset + kept).max(0) as u16;
                // The land about it is to be set up as the turn ends.
                if each_point && world.land.height(x, z) != height {
                    world.land.set_up_later(x, z, SET_UP_POINT);
                }
                world.land.write_height(x, z, height);
                if height >= 1 && !heard {
                    heard = true;
                    crate::sounds::at(world, me.pos, RISEN);
                }
            }
            if first || riding {
                clear_cell(world, id, x, z, first);
            }
        }
    }
    if set_up {
        world.land.set_up_later(cx, cz, SET_UP_ALL);
    }
    turns = turns.wrapping_add(1);
    put(world, id, stage, offset, turns, heard, true, tribe);
    crate::effects::shake_view(world, shaking(turns));
}

/// How much the view shakes on a turn of the rise: rising over its first
/// `0x22` turns to `0x20`, which it holds to turn `0xce`, then falling
/// over `0x45`.
fn shaking(turns: i16) -> i32 {
    let turns = turns as i32;
    if turns < 0x23 {
        (turns << 5) / 0x22
    } else if turns <= 0xce {
        0x20
    } else {
        ((0x113 - turns) << 5) / 0x45
    }
}

#[allow(clippy::too_many_arguments)]
fn put(
    world: &mut World,
    id: ThingId,
    stage: u8,
    offset: i16,
    turns: i16,
    heard: bool,
    listed: bool,
    tribe: Tribe,
) {
    if let Some(thing) = world.things.get_mut(id) {
        thing.effect = Some(Effect::Rising {
            stage,
            offset,
            turns,
            heard,
            listed,
            tribe,
        });
    }
}

/// The points next to a point of the island that have none are its shore
/// (but about the points at the square's edge).
fn mark_shore(world: &mut World) {
    let heights = &mut world.sunken.heights;
    if heights.len() < SUNKEN_SIDE * SUNKEN_SIDE {
        return;
    }
    for row in 1..SUNKEN_SIDE - 1 {
        for col in 1..SUNKEN_SIDE - 1 {
            let at = row * SUNKEN_SIDE + col;
            if heights[at] == 0 || heights[at] == SHORE {
                continue;
            }
            for (dr, dc) in [
                (-1, -1),
                (-1, 0),
                (-1, 1),
                (0, -1),
                (0, 1),
                (1, -1),
                (1, 0),
                (1, 1),
            ] {
                let next = (row as i32 + dr) as usize * SUNKEN_SIDE + (col as i32 + dc) as usize;
                if heights[next] == 0 {
                    heights[next] = SHORE;
                }
            }
        }
    }
}

/// The things in a cell of the square as it goes: scenery not riding on
/// it goes, and the first time shapes too.
fn clear_cell(world: &mut World, id: ThingId, x: i32, z: i32, first: bool) {
    let there: Vec<ThingId> = world.things.in_cell(x as usize, z as usize).collect();
    for thing in there {
        if thing == id {
            continue;
        }
        let Some(it) = world.things.get(thing) else {
            continue;
        };
        let goes = match it.class {
            ThingClass::Scenery(_) => it.riding.is_none(),
            ThingClass::Shape => first,
            _ => false,
        };
        if goes {
            world.things.remove(thing);
        }
    }
}

/// Where a thing of the record is made: the corner of its cell, on the
/// ground.
fn place(corner: (u8, u8), sunk: &Sunk) -> WorldPos {
    let x = corner.0.wrapping_add(sunk.dx) & 0xfe;
    let z = corner.1.wrapping_add(sunk.dz) & 0xfe;
    WorldPos::new((x as u16) << 8, (z as u16) << 8)
}

/// The buildings and the scenery of the record are made again, riding
/// on the effect: a building of its tribe, facing as it did, standing as
/// high as the ground of its cell was; scenery of nobody's, as it was.
fn make_riding(world: &mut World, id: ThingId, corner: (u8, u8), tribe: Tribe, offset: i16) {
    for at in 0..world.sunken.things.len().min(SUNKEN_THINGS) {
        let sunk = world.sunken.things[at];
        let pos = place(corner, &sunk);
        let made = match ThingClass::from_numbers(sunk.kind, sunk.model) {
            Some(ThingClass::Building(kind)) => {
                let facing = ((sunk.angle as i32 * 16) >> 9) as u8;
                crate::build::raised(world, tribe, kind, pos, facing).map(|made| {
                    // Its add-on rides on it too, as high as the ground of
                    // its cell was.
                    let add_on = world
                        .things
                        .get(made)
                        .and_then(|thing| thing.building)
                        .and_then(|record| record.add_on);
                    if let Some(add_on) = add_on.and_then(|add_on| world.things.get_mut(add_on)) {
                        let cell = |d: u8| (d >> 1) as usize;
                        let lift = world
                            .sunken
                            .heights
                            .get(cell(sunk.dz) * SUNKEN_SIDE + cell(sunk.dx))
                            .map_or(0, |&kept| if kept == SHORE { 0 } else { kept as i16 });
                        add_on.riding = Some(Riding { on: id, lift });
                        add_on.height = offset + lift;
                    }
                    (made, sunk.height as i16)
                })
            }
            Some(class @ ThingClass::Scenery(_)) if !made_once_up(world, sunk.model) => {
                let timber = world.rules.timber(class);
                // Scenery stands in the middle of its cell.
                let pos = WorldPos::new(pos.x + 0x100, pos.z + 0x100);
                world.things.make(class, None, pos).map(|thing| {
                    thing.angle = sunk.angle as i32 * 16;
                    thing.timber = timber;
                    (thing.id, sunk.height as i16)
                })
            }
            _ => None,
        };
        let Some((made, lift)) = made else {
            continue;
        };
        world.sunken.things[at].made = true;
        if let Some(thing) = world.things.get_mut(made) {
            thing.riding = Some(Riding { on: id, lift });
            thing.height = offset + lift;
        }
    }
}

/// What rides on it stands as high as it stood less how far down the
/// effect is (`0x4f1530`); with the effect gone, it goes too.
pub fn ride(world: &mut World, id: ThingId) {
    let Some(riding) = world.things.get(id).and_then(|thing| thing.riding) else {
        return;
    };
    let offset = match world.things.get(riding.on).and_then(|on| on.effect) {
        Some(Effect::Rising { offset, .. }) => offset,
        _ => {
            world.things.remove(id);
            return;
        }
    };
    if let Some(thing) = world.things.get_mut(id) {
        thing.height = offset + riding.lift;
    }
}

/// The buildings and scenery riding on it are let go (`0x4f1590`): a
/// building is under way again (state 1, `0x4030c0`), scenery takes its
/// own turns. An add-on is not, and goes with the effect.
fn let_go(world: &mut World, id: ThingId) {
    for thing in world.things.turn_order() {
        let Some(it) = world.things.get_mut(thing) else {
            continue;
        };
        if !it.riding.is_some_and(|riding| riding.on == id) {
            continue;
        }
        match it.class {
            ThingClass::Building(_) => {
                it.riding = None;
                crate::build::begin_again(world, thing);
            }
            ThingClass::Scenery(_) => it.riding = None,
            _ => {}
        }
    }
}

/// The rest of the record is made, of its tribe, at the corners of their
/// cells, facing their angle over 512 (as the original has it).
fn make_rest(world: &mut World, corner: (u8, u8), tribe: Tribe) {
    for at in 0..world.sunken.things.len().min(SUNKEN_THINGS) {
        let sunk = world.sunken.things[at];
        if sunk.kind == 0 || sunk.made {
            continue;
        }
        let pos = place(corner, &sunk);
        let Some(class) = ThingClass::from_numbers(sunk.kind, sunk.model) else {
            continue;
        };
        let made = match class {
            // A wild man is nobody's.
            ThingClass::Person(kind) => crate::people::make_for(
                world,
                kind,
                (kind != PersonKind::Wild).then_some(tribe),
                pos,
                0,
            ),
            ThingClass::Building(kind) => crate::build::made(world, tribe, kind, pos),
            ThingClass::Vehicle(kind) => {
                crate::vehicles::set_up(world, kind, Some(tribe), pos, false)
            }
            _ => {
                let height = world.land.height_at(pos);
                let timber = match class {
                    ThingClass::Scenery(SceneryKind::Tree(_) | SceneryKind::Plant(_)) => {
                        world.rules.timber(class)
                    }
                    _ => None,
                };
                world.things.make(class, Some(tribe), pos).map(|thing| {
                    thing.height = height;
                    thing.timber = timber;
                    thing.id
                })
            }
        };
        if let Some(thing) = made.and_then(|made| world.things.get_mut(made)) {
            thing.angle = (sunk.angle as i32 * 16) >> 9;
        }
    }
}
