//! Discoveries (type 6, model 2): a spell, a building or mana that a
//! tribe finds, hanging over a stone head or in a vault of knowledge. See
//! "Discoveries" in `docs/original-engine.md`.

use pop_world::thing::{ANGEL_FIGURE, discovery};
use pop_world::{tally, BuildingKind, Figure, ThingClass, ThingId, Tribe, World, WorldPos};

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
/// On its first it is set up: it hangs as [`hang`] says, and a glow
/// (type 6, model 8) is made just below it, or kept if it has one. Then, once
/// found, the glow goes when its turns are up, and when the discovery's
/// are, it is given to the tribe that found it and is gone. A spell
/// given so is the tribe's, with a charge more, or for how 3, a charge
/// more and one more use of it once; a building the tribe may build, or
/// for how 3 build once. (Mana, `0x41a500`, is not ported.) One not found
/// straight away is found, on every fourth turn, by [`finder`].
pub fn turn(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let Some(mut record) = thing.discovery else {
        return;
    };
    if !record.begun {
        record.begun = true;
        record.glow = hang(world, id, record.glow);
    }
    if record.until_given == 0 {
        if thing_age(world, id) & 3 == 0
            && let Some(tribe) = finder(world, id)
        {
            record.finder = tribe.index() as u8;
            record.until_given = UNTIL_GIVEN;
            record.glow_left = GLOW_LASTS;
            crate::sounds::everywhere(world, FOUND_BY_ONE_SENT);
        }
        put(world, id, record);
        return;
    }
    if record.glow_left != 0 {
        record.glow_left -= 1;
        if record.glow_left == 0 {
            // Its finder, if the player, is told (`0x481550`; see
            // `reveal`), and hears it: a building's two sounds
            // (`0x4819c0`), anything else's one (`0x4815a0`, and
            // `0x4841b0` for a spell). (The boxes are not built.)
            if record.finder as usize == PLAYER.index() {
                if record.what == discovery::BUILDING {
                    crate::sounds::everywhere(world, BUILDING_FOUND);
                    crate::sounds::everywhere(world, BUILDING_FOUND_TOO);
                } else {
                    crate::sounds::everywhere(world, FOUND);
                }
            }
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
        tally_vault(world, tribe, &record);
    }
    put(world, id, record);
    remove(world, id);
}

/// The player, the tribe at this machine.
const PLAYER: Tribe = Tribe::Blue;
/// The sounds of the player told of a discovery: a building's two, and
/// anything else's.
const BUILDING_FOUND: u16 = 0xcc;
const BUILDING_FOUND_TOO: u16 = 0xcb;
const FOUND: u16 = 0x71;

/// A discovery is gone (`0x4ef180`): first the mark that shows where it
/// waits, the first in the things' order that shows one like it (the
/// same what and which), and that mark's glow; then its own glow, and it.
pub fn remove(world: &mut World, id: ThingId) {
    let Some(record) = world.things.get(id).and_then(|thing| thing.discovery) else {
        world.things.remove(id);
        return;
    };
    let mark = world.things.turn_order().into_iter().find(|&there| {
        world.things.get(there).is_some_and(|thing| {
            thing
                .mark
                .is_some_and(|mark| mark.what == record.what && mark.which == record.which)
        })
    });
    if let Some(mark) = mark {
        if let Some(glow) = world.things.get(mark).and_then(|it| it.mark?.glow) {
            world.things.remove(glow);
        }
        world.things.remove(mark);
    }
    if let Some(glow) = record.glow {
        world.things.remove(glow);
    }
    world.things.remove(id);
}

/// Puts a discovery or its mark where it hangs, with its glow below it,
/// made unless it has one; its glow. Over a vault of knowledge in its cell
/// it hangs at the vault's second place (`0x404540`) and as high above the
/// ground as that is, over another building at its yard, and otherwise
/// where it is, 800 above the ground.
fn hang(world: &mut World, id: ThingId, glow: Option<ThingId>) -> Option<ThingId> {
    let thing = world.things.get(id)?;
    let (cx, cz) = thing.pos.cell();
    let built = world
        .land
        .built(cx as i32, cz as i32)
        .and_then(|built| world.things.get(built.building));
    let (at, above) = match built {
        Some(building) => match (building.class, building.building.as_ref()) {
            (ThingClass::Building(kind @ BuildingKind::VaultOfKnowledge), Some(record)) => world
                .shapes
                .place_on(
                    kind,
                    building.tribe.map_or(0, Tribe::index),
                    building.look,
                    record.corner,
                    building.angle,
                    1,
                )
                .unwrap_or((thing.pos, HANGS)),
            _ => (
                crate::build::building_yard(world, building.id).unwrap_or(thing.pos),
                HANGS,
            ),
        },
        None => (thing.pos, HANGS),
    };
    let height = world.land.height_at(at) + above;
    world.things.move_to(id, at);
    if let Some(thing) = world.things.get_mut(id) {
        thing.height = height;
    }
    let glow = glow
        .filter(|&glow| world.things.get(glow).is_some())
        .or_else(|| make_glow(world, at));
    if let Some(glow) = glow.and_then(|glow| world.things.get_mut(glow)) {
        glow.height = height - GLOW_BELOW;
    }
    glow
}

/// A turn of the mark that shows a discovery (general model 10, state 8,
/// `0x4fc570`): on its first it hangs as a discovery does, with a glow of
/// its own.
pub fn mark_turn(world: &mut World, id: ThingId) {
    let Some(mut record) = world.things.get(id).and_then(|thing| thing.mark) else {
        return;
    };
    if record.begun {
        return;
    }
    record.begun = true;
    record.glow = hang(world, id, record.glow);
    if let Some(thing) = world.things.get_mut(id) {
        thing.mark = Some(record);
    }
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

/// Counts a vault raided (`0x41b580`): each spell or building one gives
/// is counted the first time only.
fn tally_vault(world: &mut World, tribe: Tribe, record: &pop_world::Discovery) {
    if record.how != 1 {
        return;
    }
    let row = match record.what {
        discovery::SPELL => tally::VAULT_SPELLS,
        discovery::BUILDING => tally::VAULT_BUILDINGS,
        _ => return,
    };
    let bit = 1 << (record.which & 0x1f);
    let tallies = &mut world.tallies[tribe.index()];
    if tallies[row] & bit == 0 {
        tallies[row] |= bit;
        tallies[tally::VAULTS_RAIDED] += 1;
    }
}

/// Gives a discovery to a tribe: a building it may build, or for how 3
/// build once (`0x408e30`, `0x408e90`); a spell (`0x4c2c40`, `0x4c2cd0`,
/// `0x4c2aa0`); mana, owed to it (`0x41a500`) and coming in from the next
/// turn on, with no wait (`0x4fb0e6`).
fn give(world: &mut World, tribe: Tribe, record: &pop_world::Discovery) {
    if record.what == discovery::MANA {
        let several = world.several_players;
        let state = &mut world.tribes[tribe.index()];
        crate::mana::owe(state, record.mana as i32, several);
        state.owed_wait = 0;
        return;
    }
    if record.what == discovery::BUILDING {
        let state = &mut world.tribes[tribe.index()];
        let bit = 1 << (record.which & 0x1f);
        if record.how == 3 {
            state.buildings_once |= bit;
        } else {
            state.buildings |= bit;
        }
        return;
    }
    if record.what != discovery::SPELL {
        return;
    }
    let spell = record.which as usize;
    let state = &mut world.tribes[tribe.index()];
    if spell >= state.charges.len() {
        return;
    }
    if record.how != 3 {
        state.spells |= 1 << (spell & 0x1f);
    }
    crate::mana::one_charge(world, tribe, spell);
    // One more use once.
    let charges = &mut world.tribes[tribe.index()].charges[spell];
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

/// The sound of a discovery found by one sent to it (`0x4fafb4`).
const FOUND_BY_ONE_SENT: u16 = 0x70;

fn thing_age(world: &World, id: ThingId) -> u8 {
    world.things.get(id).map_or(1, |thing| thing.age)
}

/// The tribe of the first in a discovery's cell (`0x4faf18`) of a tribe,
/// under orders or stuck (state 10 or 33) and carrying out an order of
/// kind 29 not cancelled. (The original also passes over one with flag
/// `0x800` of `0x10`: not followed.)
fn finder(world: &World, id: ThingId) -> Option<Tribe> {
    let (cx, cz) = world.things.get(id)?.pos.cell();
    world.things.in_cell(cx, cz).find_map(|other| {
        let other = world.things.get(other)?;
        let person = other.person?;
        let finding = matches!(
            person.state,
            pop_world::State::UNDER_ORDERS | pop_world::State(33)
        ) && matches!(person.order(), Some(pop_world::Order::Find(_)))
            && !person.order_cancelled();
        other.tribe.filter(|_| finding)
    })
}
