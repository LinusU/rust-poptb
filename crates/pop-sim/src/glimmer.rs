//! An unseen glimmer (type 10, model 16; set up in state 15 at
//! `0x500c59`, its turn at `0x502eb0`). Nothing in the original makes
//! one: no call of the maker of things asks for it and no level holds it.

use pop_world::{Effect, ThingId, World};

/// How it is heard while it stands, unless it is sounding already.
const HEARD: u16 = 0xc0;
/// The turns it stands at most.
const LASTS: i16 = 3000;

/// A turn: it stands on the ground, draws where its sparkles go from the
/// sound seed (within `0x20` of it on each axis, `0x6e` up), is heard, counts
/// a turn, and is gone after [`LASTS`] or once it stands at sea. (Its
/// sparkles, type 7 model 3, made every so many turns by a setting of
/// the game's at `0x89ce61`, are not followed.)
pub fn turn(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let pos = thing.pos;
    let ground = world.land.height_at(pos);
    let _across = world.sound.next() & 0x3f;
    let _along = world.sound.next() & 0x3f;
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    thing.height = ground;
    let turns = match thing.effect {
        Some(Effect::Glimmering { turns }) => turns,
        _ => 0,
    };
    thing.effect = Some(Effect::Glimmering { turns: turns + 1 });
    let thing = thing.clone();
    crate::sounds::going_on(world, &thing, HEARD, 0x40);
    let (cx, cz) = pos.cell();
    if turns > LASTS || world.land.is_sea(cx as i32, cz as i32) {
        world.things.remove(id);
    }
}

/// A patrol there (case `0x16` of `0x432590`): the first glimmer in the
/// cell counts its turns afresh.
pub(crate) fn patrolled(world: &mut World, at: pop_world::WorldPos) {
    let (cx, cz) = at.cell();
    let first = world.things.in_cell(cx, cz).find(|&id| {
        world.things.get(id).is_some_and(|thing| {
            thing.class == pop_world::ThingClass::Marker(10, pop_world::thing::unseen::GLIMMER)
        })
    });
    if let Some(glimmer) = first.and_then(|id| world.things.get_mut(id)) {
        glimmer.effect = Some(Effect::Glimmering { turns: 0 });
    }
}
