//! Triggers (type 6, model 6, state 5): what brings the things linked to
//! them into the world once enough people of a tribe come to them. See
//! "Triggers" in `docs/original-engine.md`.

use crate::effects;
use pop_world::thing::effect;
use pop_world::trigger::{
    self, ARMED, COUNTING, PEOPLE_NEAR, PLAYER_SHAMAN, SCRIPT, SET_OFF, SHAMAN_NEAR,
    SHAMAN_NEAR_TOO, TOLD, TURNS, WAITED_LONGER,
};
use pop_world::{PersonKind, SceneryKind, State, Thing, ThingClass, ThingId, Tribe, World};

/// Turns a trigger set off by a shaman near it waits before it goes off.
const SHAMAN_WAITS: i16 = 0x33;

/// Turns two tribes near a trigger are counted as contesting it.
const CONTESTED: u8 = 8;

/// The model of a discovery (type 6).
const DISCOVERY: u8 = 2;

/// A trigger's turn (`0x4fb270`).
///
/// With its stone head to be shown anew, it is, and what it counted is
/// forgotten. Not armed, it waits to be armed again, and then its head
/// is shown so. Armed, how it is set off goes by its kind:
///
/// * 0, 3 and 5, every fourth turn: it counts each tribe's people in the
///   square of cells `rings` about its own; with a stone head, set
///   `rings` cells off its cell the way the head faces, only those
///   worshipping it, standing still. Kinds 3 and 5 count only shamans.
///   The tribe counted most is its top, tribe 0 at a tie or with none.
///   With some counted it comes nearer to going off, by `most²` over
///   (`most` less those counted, no more than `most`, and one) squared,
///   up to `needed` times `most²`, when it is set off; with none it falls
///   back by `most²`. Its head is shown counting while it counts.
/// * 1: its first count goes up a turn, and at `most` it is set off.
/// * 4: its top is the player's tribe, and every fourth turn it comes
///   nearer while the player's shaman prays at the building over it (see
///   [`watch_shaman`]).
/// * 2 (by the level's script) is not ported.
///
/// Set off, at a draw of one in `chance` (none with 0), a trigger of kind
/// 3 waits `0x33` turns. Then it goes off: each thing it is linked to is
/// copied out into the world, unless one like it is in its cell already.
/// It goes off so `times` times; between, it is not armed for `rest`
/// turns, the first time with a quarter of `more_needed` added to
/// `needed`. After the last, what it is linked to, unless another
/// trigger is linked to it too, and the trigger itself are gone.
pub fn turn(world: &mut World, id: ThingId) {
    let Some(mut record) = world.things.get(id).and_then(|thing| thing.trigger) else {
        return;
    };
    let (pos, age) = match world.things.get(id) {
        Some(thing) => (thing.pos, thing.age),
        None => return,
    };
    if record.show_head != 0 {
        show(world, &record, pos, None, false, false);
        if record.show_head >= 2 && record.flags & ARMED != 0 {
            record.show_head = 1;
            show(world, &record, pos, None, false, true);
        }
        record.flags &= !SET_OFF;
        record.show_head = 0;
        record.tally = 0;
        record.counts = [0; 4];
    }
    if record.flags & ARMED == 0 {
        if record.until_armed != 0 {
            record.until_armed -= 1;
            if record.until_armed == 0 {
                record.flags |= ARMED;
                record.show_head = 1;
                show(world, &record, pos, None, false, true);
            }
        }
        put(world, id, record);
        return;
    }
    let mut off = false;
    match record.kind {
        PEOPLE_NEAR | SHAMAN_NEAR | SHAMAN_NEAR_TOO if age & 3 == 0 => {
            off = count(world, id, &mut record);
        }
        TURNS => {
            record.counts[0] += 1;
            off = record.most <= record.counts[0];
        }
        SCRIPT => off = beaten(world, record.most),
        PLAYER_SHAMAN => {
            record.top = Some(PLAYER);
            if age & 3 == 0 {
                watch_shaman(world, &mut record, pos);
            }
        }
        _ => {}
    }
    if record.flags & SET_OFF != 0 {
        off = true;
    } else if off && record.chance != 0 {
        off = world.random.next() % record.chance as u32 == 0;
    }
    if (record.flags & SET_OFF != 0 || off) && off && record.until_off == 0 {
        record.until_off = if record.kind == SHAMAN_NEAR {
            show(world, &record, pos, None, true, false);
            SHAMAN_WAITS
        } else {
            0
        };
    }
    if record.until_off != 0 {
        record.until_off -= 1;
        off = record.until_off <= 0;
    }
    if !off {
        put(world, id, record);
        return;
    }
    go_off(world, id, &mut record);
}

/// The tribe whose shaman a trigger of kind 4 watches: the player's
/// (`0x89c6f0`), blue in what is recorded.
const PLAYER: Tribe = Tribe::Blue;

/// A trigger of kind 4 comes a turn nearer to going off while the
/// player's shaman prays at the building it is under, and falls back a
/// turn while she does not, up to `needed` and down to 0. It is never
/// set off of itself: she sets it off.
fn watch_shaman(world: &mut World, record: &mut trigger::Trigger, pos: pop_world::WorldPos) {
    let praying = crate::spells::shaman(world, PLAYER)
        .and_then(|shaman| world.things.get(shaman))
        .filter(|shaman| {
            shaman.person.is_some_and(|person| {
                person.state == State::UNDER_ORDERS
                    && matches!(person.order(), Some(pop_world::Order::Pray(_)))
            })
        })
        .cloned();
    let mut there = false;
    if let Some(shaman) = praying {
        let (cx, cz) = pos.cell();
        let building = record
            .head
            .filter(|&head| world.things.get(head).is_some())
            .or_else(|| {
                let built = world.land.built(cx as i32, cz as i32)?.building;
                world.things.get(built).is_some().then_some(built)
            });
        if let Some(building) = building {
            record.head = Some(building);
            let (sx, sz) = shaman.pos.cell();
            let inside = world
                .land
                .built(sx as i32, sz as i32)
                .and_then(|built| world.things.get(built.building))
                .is_some_and(|it| {
                    it.class == ThingClass::Building(pop_world::BuildingKind::VaultOfKnowledge)
                });
            there = inside
                || crate::build::building_yard(world, building)
                    .is_some_and(|yard| yard.cell() == (sx, sz));
        }
    }
    let at = PLAYER.index();
    record.counts[at] = there as i16;
    if there {
        if record.tally < record.needed {
            record.tally += 1;
        }
    } else if record.tally != 0 {
        record.tally -= 1;
    }
}

/// Puts a trigger's record back.
fn put(world: &mut World, id: ThingId, record: trigger::Trigger) {
    if let Some(thing) = world.things.get_mut(id) {
        thing.trigger = Some(record);
    }
}

/// Counts the people about a trigger of kind 0, 3 or 5, and comes nearer
/// to going off or falls back. Whether it is set off.
fn count(world: &mut World, id: ThingId, record: &mut trigger::Trigger) -> bool {
    let Some(pos) = world.things.get(id).map(|thing| thing.pos) else {
        return false;
    };
    record.top = None;
    record.counts = [0; 4];
    let rings = record.rings as i32;
    let side = rings * 2 + 1;
    let (cx, cz) = pos.cell();
    let (mut x0, mut z0) = (cx as i32 - rings, cz as i32 - rings);
    let shamans_only = matches!(record.kind, SHAMAN_NEAR | SHAMAN_NEAR_TOO);
    let mut last = None;
    let head = if record.needed != 0 {
        let head = record
            .head
            .filter(|&head| world.things.get(head).is_some())
            .or_else(|| head_in_cell(world, pos));
        if head.is_some() {
            record.head = head;
        }
        head
    } else {
        None
    };
    if let Some(angle) = head
        .and_then(|head| world.things.get(head))
        .map(|head| head.angle)
    {
        match ((angle + 0x400) & 0x600) >> 9 {
            0 => z0 += rings,
            1 => x0 += rings,
            2 => z0 -= rings,
            _ => x0 -= rings,
        }
    }
    for dz in 0..side {
        for dx in 0..side {
            let (x, z) = ((x0 + dx).rem_euclid(128), (z0 + dz).rem_euclid(128));
            let there: Vec<ThingId> = world.things.in_cell(x as usize, z as usize).collect();
            for other in there {
                let Some(thing) = world.things.get(other) else {
                    continue;
                };
                let ThingClass::Person(kind) = thing.class else {
                    continue;
                };
                let Some(tribe) = thing.tribe else {
                    continue;
                };
                if shamans_only && kind != PersonKind::Shaman {
                    continue;
                }
                let counts = if record.needed != 0 {
                    worships(thing)
                        && (head.is_none() || thing.motion.is_none_or(|motion| motion.speed == 0))
                        && thing.person.is_some_and(|person| person.stage != 0)
                } else {
                    true
                };
                if counts {
                    record.counts[tribe.index()] += 1;
                    last = Some(tribe);
                }
            }
        }
    }
    let mut most_counted = 0;
    let mut top = 0;
    for (tribe, &counted) in record.counts.iter().enumerate() {
        if most_counted < counted {
            top = tribe;
            most_counted = counted;
        }
    }
    record.top = Tribe::ALL.get(top).copied();
    if head.is_some() && record.needed != 0 {
        // The player (blue in the recordings) is told of it when another
        // tribe was counted last (a message, not ported).
        if most_counted != 0 && last != Some(Tribe::Blue) {
            record.flags |= TOLD;
        } else {
            record.flags &= !TOLD;
        }
    }
    if record.contested != 0 {
        record.contested -= 1;
    } else if record
        .counts
        .iter()
        .filter(|&&counted| counted != 0)
        .count()
        >= 2
    {
        record.contested = CONTESTED;
    }
    let most = record.most as i32;
    let square = most * most;
    let mut off = false;
    if most_counted != 0 {
        let counted = (most_counted as i32).min(most);
        let short = most - counted + 1;
        record.tally += square / (short * short);
        let needed = record.needed * square;
        if record.tally >= needed {
            off = true;
            record.tally = needed;
        }
        if record.flags & COUNTING == 0 {
            record.flags |= COUNTING;
            let pos = world.things.get(id).map_or(pos, |thing| thing.pos);
            show(world, record, pos, None, false, false);
        }
    } else {
        if record.tally != 0 {
            record.tally = (record.tally - square).max(0);
        }
        if record.flags & COUNTING != 0 {
            record.flags &= !COUNTING;
            show(world, record, pos, None, false, false);
        }
    }
    off
}

/// Whether a person is worshipping a stone head: going about it under an
/// order of kind 27 not let go (`0x4f62c0`).
fn worships(thing: &Thing) -> bool {
    thing.person.is_some_and(|person| {
        matches!(person.state, State::UNDER_ORDERS | State(33))
            && matches!(person.order(), Some(pop_world::Order::Worship(_)))
            && !person.order_cancelled()
    })
}

/// The stone head in a trigger's cell that is not sinking, if any.
fn head_in_cell(world: &World, pos: pop_world::WorldPos) -> Option<ThingId> {
    let (cx, cz) = pos.cell();
    world.things.in_cell(cx, cz).find(|&there| {
        world.things.get(there).is_some_and(|thing| {
            thing.class == ThingClass::Scenery(SceneryKind::StoneHead)
                && thing.head.is_some_and(|head| !head.sinking)
        })
    })
}

/// Shows a trigger's stone head as the trigger stands (`0x4fbd20`): of
/// kind 1 for a trigger of kind 3, 5 for one of kind 5, else 2 linked to
/// a discovery with 3 at `0x80`, 3 to one with 1 there, and 4; its look
/// is set and held by [`pop_world::Head::show`], to move on once as a
/// shaman near sets the trigger off (`0x4fba79`), its look set anew as
/// the trigger is armed (`0x4fb2d8`, `0x4fbce5`).
fn show(
    world: &mut World,
    record: &trigger::Trigger,
    pos: pop_world::WorldPos,
    head: Option<ThingId>,
    once: bool,
    set_look: bool,
) {
    let Some(head) = head.or_else(|| head_in_cell(world, pos)) else {
        return;
    };
    let kind = match record.kind {
        SHAMAN_NEAR => 1,
        SHAMAN_NEAR_TOO => 5,
        _ if record.flags & trigger::TO_DISCOVERY_3 != 0 => 2,
        _ if record.flags & trigger::TO_DISCOVERY_1 != 0 => 3,
        _ => 4,
    };
    let flags = record.flags;
    if let Some(head) = world
        .things
        .get_mut(head)
        .and_then(|thing| thing.head.as_mut())
    {
        head.show(kind, flags, once, set_look);
    }
}

/// The sound of a discovery a trigger gives a tribe there and then.
const FOUND_AT_ONCE: u16 = 0x70;

/// A trigger goes off: copies out what it is linked to, and waits to be
/// armed again, or is gone with it.
fn go_off(world: &mut World, id: ThingId, record: &mut trigger::Trigger) {
    let pos = world
        .things
        .get(id)
        .map_or_else(Default::default, |thing| thing.pos);
    for link in record.links.into_iter().flatten() {
        let Some(template) = world.things.get(link).cloned() else {
            continue;
        };
        // One like a discovery or a trigger is not copied while another
        // like it is in its cell; a trigger there is armed instead
        // (and this one copied all the same).
        if let ThingClass::Marker(6, model @ (DISCOVERY | 6)) = template.class
            && let Some(other) = like_in_cell(world, &template)
        {
            if model != 6 {
                continue;
            }
            if let Some(other) = world
                .things
                .get_mut(other)
                .and_then(|thing| thing.trigger.as_mut())
            {
                other.flags |= ARMED;
                other.show_head = 1;
            }
        }
        let tribe = match record.top {
            Some(top) if record.for_setter => Some(top),
            _ => template.tribe,
        };
        let Some(copy) = world.things.make(template.class, tribe, template.pos) else {
            continue;
        };
        let (new, age) = (copy.id, copy.age);
        // It is set up as any thing of its sort before the template is
        // written over it, and setting an earthquake up draws which way
        // it splits the land.
        if template.class == ThingClass::Marker(7, effect::QUAKE) {
            world.random.next();
        }
        // It keeps the age it was made with.
        *copy = Thing {
            id: new,
            tribe,
            age,
            dormant: false,
            ..template
        };
        if template.class == ThingClass::Marker(7, effect::BOLT) {
            effects::arm_bolt(world, new);
        }
        // Nobody walks through the cell of a head or a portal that is out.
        if let ThingClass::Scenery(SceneryKind::StoneHead | SceneryKind::Portal) = template.class {
            let (cx, cz) = template.pos.cell();
            world.land.set_blocked(cx as i32, cz as i32, true);
        }
        // An erosion the level placed has its turns to run only once it
        // is out.
        if template.class == ThingClass::Marker(7, effect::EROSION) {
            effects::start_erosion(world, new);
        }
        crate::update(world, new);
        // A stone head copied out once the game is under way rises out of
        // the ground (state 11, `0x4a5ef0`).
        if world.tick + 1 > 2 {
            crate::heads::rise(world, new);
        }
        // A discovery is found there and then by the tribe that set the
        // trigger off, if it is to be.
        if let Some(found) = world
            .things
            .get_mut(new)
            .and_then(|it| it.discovery.as_mut())
            && found.at_once
        {
            found.until_given = crate::discoveries::UNTIL_GIVEN;
            found.finder = record.top.map_or(0, Tribe::index) as u8;
            found.glow_left = crate::discoveries::GLOW_LASTS;
            // Given to a tribe, it is heard everywhere (`0x4fbbb9`).
            if record.top.is_some() {
                crate::sounds::everywhere(world, FOUND_AT_ONCE);
            }
        }
    }
    record.tally = 0;
    let mut gone = false;
    let mut wait = None;
    if record.times != 0 {
        if (record.times as i8) <= 0 {
            wait = Some(1);
        } else {
            record.times -= 1;
            if record.times == 0 {
                gone = true;
            } else {
                wait = Some(record.rest + 1);
            }
        }
    } else {
        wait = Some(record.rest + 1);
    }
    if let Some(wait) = wait {
        if record.flags & WAITED_LONGER == 0 {
            record.flags |= WAITED_LONGER;
            record.needed += (record.more_needed / 4) as i32;
        }
        record.flags &= !ARMED;
        show(world, record, pos, None, false, false);
        record.until_armed = wait - 1;
    }
    put(world, id, *record);
    if !gone {
        return;
    }
    for link in record.links.into_iter().flatten() {
        // A glow is not taken away but made to fade, which one held by
        // a trigger never gets a turn to do (`0x4ef180`).
        let glow = world
            .things
            .get(link)
            .is_some_and(|thing| thing.class == ThingClass::Marker(7, effect::GLOW));
        if glow || linked_elsewhere(world, id, link) {
            continue;
        }
        // A stone head sinks away instead (`0x4a6e20`), and is put away
        // no longer.
        let head = world
            .things
            .get(link)
            .is_some_and(|thing| thing.class == ThingClass::Scenery(SceneryKind::StoneHead));
        if head && crate::heads::sinks(world, link) {
            world.things.set_dormant(link, false);
            if let Some(thing) = world.things.get(link) {
                let (cx, cz) = thing.pos.cell();
                world.land.set_blocked(cx as i32, cz as i32, true);
            }
        } else {
            crate::discoveries::remove(world, link);
        }
    }
    world.things.remove(id);
    crate::heads::go_with_trigger(world, pos);
}

/// Another thing of the same type and model in a thing's cell
/// (`0x4f0d50`).
fn like_in_cell(world: &World, template: &Thing) -> Option<ThingId> {
    let (cx, cz) = template.pos.cell();
    world.things.in_cell(cx, cz).find(|&there| {
        there != template.id
            && world
                .things
                .get(there)
                .is_some_and(|thing| thing.class == template.class)
    })
}

/// Whether another trigger is linked to a thing, or it is a trigger with
/// another like it in its cell (`0x4fc290`).
fn linked_elsewhere(world: &World, id: ThingId, link: ThingId) -> bool {
    let other_links = world.things.iter().any(|thing| {
        thing.id != id
            && thing
                .trigger
                .is_some_and(|record| record.links.contains(&Some(link)))
    });
    other_links
        || world.things.get(link).is_some_and(|thing| {
            thing.class == ThingClass::Marker(6, 6) && like_in_cell(world, thing).is_some()
        })
}

/// How long a tribe is out of the game before a trigger of kind 2 waiting
/// for it takes it to be beaten (`0x949`).
const OUT_LONG_ENOUGH: i32 = 0x60;

/// Whether the tribe a trigger of kind 2 waits for (`0x8e`) is beaten
/// (`0x419480`): not playing (`0xc20`), or out of the game for long
/// enough.
fn beaten(world: &World, tribe: i16) -> bool {
    let Some(state) = world.tribes.get(tribe as usize) else {
        return false;
    };
    !state.in_play || state.out > OUT_LONG_ENOUGH
}
