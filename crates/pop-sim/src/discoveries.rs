//! Discoveries (type 6, model 2): a spell, a building or mana that a
//! tribe finds, hanging over a stone head or in a vault of knowledge. See
//! "Discoveries" in `docs/original-engine.md`.

use pop_world::thing::{ANGEL_FIGURE, discovery};
use pop_world::{Figure, ThingClass, ThingId, Tribe, World, WorldPos};

/// How far above the ground a discovery hangs, and its glow a little
/// below it.
const HANGS: i16 = 800;
const GLOW_BELOW: i16 = 0x50;
/// What its glow shows (`0x589`).
const GLOW: i16 = 0x589;

/// Turns from being found to being given, and those of them its glow
/// lasts.
pub const UNTIL_GIVEN: i16 = 0x52;
pub const GLOW_LASTS: u8 = 6;

/// A turn of a discovery (state 4, `0x4facf0`).
///
/// On its first it is set up: it hangs 800 above the ground, over the
/// yard of a building in its cell if there is one (in a vault of
/// knowledge, `0x404540`, not ported), and a glow (type 6,
/// model 8) is made just below it, or kept if it has one. Then, once
/// found, the glow goes when its turns are up, and when the discovery's
/// are, it is given to the tribe that found it and is gone. A spell
/// given so is the tribe's, with a charge more, or for how 3, a charge
/// more and one more use of it once. (Buildings, `0x408e30` and
/// `0x408e90`, and mana, `0x41a500`, are not ported; nor is how it is
/// found when not straight away, by one under an order of kind 29 in its
/// cell, looked for every fourth turn.)
pub fn turn(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let Some(mut record) = thing.discovery else {
        return;
    };
    if !record.begun {
        record.begun = true;
        let (cx, cz) = thing.pos.cell();
        let at = world
            .land
            .built(cx as i32, cz as i32)
            .and_then(|built| crate::build::building_yard(world, built.building))
            .unwrap_or(thing.pos);
        let height = world.land.height_at(at) + HANGS;
        world.things.move_to(id, at);
        if let Some(thing) = world.things.get_mut(id) {
            thing.height = height;
        }
        let glow = record
            .glow
            .filter(|&glow| world.things.get(glow).is_some())
            .or_else(|| make_glow(world, at));
        record.glow = glow;
        if let Some(glow) = glow.and_then(|glow| world.things.get_mut(glow)) {
            glow.height = height - GLOW_BELOW;
        }
    }
    if record.until_given == 0 {
        put(world, id, record);
        return;
    }
    if record.glow_left != 0 {
        record.glow_left -= 1;
        if record.glow_left == 0 {
            // (Its finder, if the player, is told, `0x481550`; see
            // `reveal`.)
            if let Some(glow) = record.glow.take() {
                world.things.remove(glow);
            }
        }
    }
    record.until_given -= 1;
    if record.until_given > 0 {
        put(world, id, record);
        return;
    }
    if let Some(tribe) = Tribe::ALL.get(record.finder as usize).copied() {
        give(world, tribe, &record);
    }
    world.things.remove(id);
}

fn put(world: &mut World, id: ThingId, record: pop_world::Discovery) {
    if let Some(thing) = world.things.get_mut(id) {
        thing.discovery = Some(record);
    }
}

/// The glow of a discovery (`0x4ed8a0` with type 6, model 8).
fn make_glow(world: &mut World, at: WorldPos) -> Option<ThingId> {
    let glow = world
        .things
        .make(ThingClass::Marker(6, ANGEL_FIGURE), None, at)?;
    glow.figure = Some(Figure {
        model: GLOW,
        ..Figure::default()
    });
    Some(glow.id)
}

/// Gives a discovery to a tribe (`0x4c2c40`, `0x4c2cd0`, `0x4c2aa0`).
fn give(world: &mut World, tribe: Tribe, record: &pop_world::Discovery) {
    if record.what != discovery::SPELL {
        return;
    }
    let spell = record.which as usize;
    let most = world.rules.spells.get(spell).map_or(0, |spell| spell.most);
    let state = &mut world.tribes[tribe.index()];
    if spell >= state.charges.len() {
        return;
    }
    if record.how != 3 {
        state.spells |= 1 << (spell & 0x1f);
    }
    let charges = &mut state.charges[spell];
    // A charge more, up to the most it holds.
    let held = *charges & 0xf;
    if most > held {
        *charges = *charges & 0xf0 | (held + 1).min(0xf);
    }
    // One more use once.
    if record.how == 3 {
        let once = (*charges >> 4) + 1;
        *charges = once.min(0xf) << 4 | *charges & 0xf;
    }
}

/// The player's discovery of a spell is shown as its icon flying to the
/// panel, and once there (`0x484320`, as the game draws) it is given the
/// next turn. Where the icon flies is the screen's, not the game's, so
/// what tells when is the caller's.
pub fn reveal(world: &mut World, id: ThingId) {
    let Some(record) = world
        .things
        .get_mut(id)
        .and_then(|thing| thing.discovery.as_mut())
    else {
        return;
    };
    if record.until_given >= 2 {
        record.until_given = 1;
    }
}
