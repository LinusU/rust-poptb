//! Stone heads (scenery model 9): so far only how one sinks into the
//! ground and is gone (state 12). See "A stone head" under "Things" in
//! `docs/original-engine.md`.

use pop_world::{SceneryKind, ThingClass, ThingId, World};

/// How far a sinking head goes down a turn (`0x5a79bc` of model 9's
/// row), and how far down it goes, by its kind (`0x4a8950`).
const SINKS: i16 = -3;
const DEEPEST: [i16; 3] = [-700, -600, -550];
/// How long one of kind 5 waits before it sinks.
const WAITS: i16 = 0x80;

/// A head that is to go (`0x4a6e20`) sinks instead if it is the only one
/// in its cell (state 12, from its first stage). Whether it does.
pub fn sinks(world: &mut World, id: ThingId) -> bool {
    let Some(thing) = world.things.get(id) else {
        return false;
    };
    let (cx, cz) = thing.pos.cell();
    let heads = world
        .things
        .in_cell(cx, cz)
        .filter(|&there| {
            world
                .things
                .get(there)
                .is_some_and(|thing| thing.class == ThingClass::Scenery(SceneryKind::StoneHead))
        })
        .count();
    if heads > 1 {
        return false;
    }
    let Some(head) = world.things.get_mut(id).and_then(|it| it.head.as_mut()) else {
        return false;
    };
    head.sinking = true;
    head.begun = false;
    true
}

/// A turn of a sinking head (`0x4a8950`). On the first it sets out: one
/// of kind 5 waits 128 turns first. Then it goes down 3 a turn, kept that
/// far below the ground under it, until it is as deep as its kind goes
/// (700 for kind 1, 600 for 2, else 550), and it is gone (`0x4a6e20`),
/// leaving its cell free to walk through.
///
/// (Every 32nd turn of its own it also plays a sound and shakes the
/// buildings about it, `0x4a9030`: not ported.)
pub fn sink_turn(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    let Some(mut head) = thing.head.filter(|head| head.sinking) else {
        return;
    };
    if !head.begun {
        head.begun = true;
        head.wait = if head.kind == 5 { WAITS } else { 0 };
        head.by = SINKS;
        head.sunk = 0;
    }
    if head.wait != 0 {
        head.wait -= 1;
        thing.head = Some(head);
        return;
    }
    head.sunk += head.by;
    thing.head = Some(head);
    let deepest = match head.kind {
        1 => DEEPEST[0],
        2 => DEEPEST[1],
        _ => DEEPEST[2],
    };
    let at = thing.pos;
    if head.sunk <= deepest {
        world.things.remove(id);
        let (cx, cz) = at.cell();
        world.land.set_blocked(cx as i32, cz as i32, false);
        return;
    }
    let height = world.land.height_at(at) + head.sunk;
    if let Some(thing) = world.things.get_mut(id) {
        thing.height = height;
    }
}
