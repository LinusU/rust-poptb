//! The stones that stand round a tribe's reincarnation site. See "The
//! reincarnation site" in `docs/original-engine.md`.

use pop_world::thing::effect;
use pop_world::{SceneryKind, Stone, ThingClass, ThingId, Tribe, World, WorldPos};

use crate::{effects, motion};

/// Turns a stone takes to come out of the ground, how deep it starts and
/// how much it rises a turn.
const RISING: i16 = 16;
const STONE_DEPTH: i16 = 0x100;
const STONE_RISE: i16 = 0x10;
/// How much less of it counts as buried each turn.
const UNBURIED: i16 = 0x20;

/// Raises one of the stones of a tribe's site at a place: what the shot
/// a shaman calls it up with does where it lands.
pub fn raise_stone(world: &mut World, tribe: Tribe, index: usize, at: WorldPos, landed: WorldPos) {
    // What does it is an effect of its own. It is gone again at once, but
    // it takes a slot while it is at it.
    let class = ThingClass::Marker(7, effect::RAISING);
    let Some(raising) = world.things.make(class, Some(tribe), landed) else {
        return;
    };
    let raising = raising.id;
    // A stone already standing there goes in a burst.
    let standing = world.tribes[tribe.index()]
        .stones
        .get(index)
        .copied()
        .flatten();
    if let Some(old) = standing.and_then(|old| world.things.get(old)) {
        let (id, tribe, at, height) = (old.id, old.tribe, old.pos, old.height);
        world.tribes[tribe.map_or(0, Tribe::index)].stones[index] = None;
        effects::burst(world, tribe, at, height);
        world.things.remove(id);
    }
    // And the new one comes up in another.
    if let Some(stone) = stand_stone(world, tribe, at)
        && let Some(stone) = world.things.get(stone)
    {
        let (id, at, height) = (stone.id, stone.pos, stone.height);
        if let Some(place) = world.tribes[tribe.index()].stones.get_mut(index) {
            *place = Some(id);
        }
        effects::burst(world, Some(tribe), at, height);
    }
    world.things.remove(raising);
}

/// Makes a stone of a tribe's site in the cell of a place, still in the
/// ground, turned away from the site. It takes its first turn of rising
/// there and then.
fn stand_stone(world: &mut World, tribe: Tribe, at: WorldPos) -> Option<ThingId> {
    let (cx, cz) = at.cell();
    let at = WorldPos::cell_center(cx, cz);
    let (dx, dz) = world.tribes[tribe.index()].site.delta_to(at);
    let class = ThingClass::Scenery(SceneryKind::ReincarnationPillar);
    let stone = world.things.make(class, Some(tribe), at)?;
    stone.angle = motion::bearing(dx, dz);
    stone.stone = Some(Stone {
        rising: true,
        entered: true,
        countdown: 0,
        buried: 0,
        shaken: false,
    });
    // (The original also closes the cell to walkers here.)
    let id = stone.id;
    stone_turn(world, id);
    Some(id)
}

/// Takes a stone through one turn. Rising, it comes a bit further out of
/// the ground. Standing, it does nothing but keep to the ground when
/// that changes.
pub fn stone_turn(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let Some(mut stone) = thing.stone else {
        return;
    };
    let (at, tribe, mut height) = (thing.pos, thing.tribe, thing.height);
    let ground = world.land.height_at(at);
    if !stone.rising {
        if stone.shaken {
            height = ground;
            stone.shaken = false;
        }
    } else {
        if stone.entered {
            stone.entered = false;
            stone.countdown = RISING;
            stone.buried = STONE_DEPTH;
            height = ground - STONE_DEPTH;
            effects::dust(world, tribe, at);
        }
        if stone.buried != 0 {
            stone.buried -= UNBURIED;
        }
        height += STONE_RISE;
        stone.countdown -= 1;
        if stone.countdown == 0 {
            // Next turn it settles on the ground as it then is.
            stone.rising = false;
            stone.shaken = true;
            stone.entered = true;
        }
    }
    if let Some(thing) = world.things.get_mut(id) {
        thing.height = height;
        thing.stone = Some(stone);
    }
}
