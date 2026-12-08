//! A tribe left with nobody is beaten (`0x418e30`), and what becomes of
//! it then (`0x41b8b0`). See "Beaten" under "Tribes" in
//! `docs/original-engine.md`.

use pop_world::thing::unseen;
use pop_world::{PersonKind, ThingClass, ThingId, Tribe, World};

use crate::{armageddon, celebrate, census, huts, site};

/// How often it is looked at, in turns, and from when.
const EVERY: u64 = 0x10;
/// How much a beaten tribe's count of being out goes up each time, and
/// up to where.
const OUT_MORE: i32 = 0x10;
const OUT_MOST: i32 = 0x5f;
/// The life an angel of death of a beaten tribe is left with.
const ANGEL_LEFT: i16 = 2;

/// Every 16th turn after the 16th (`0x418e30`, before the things take
/// their turns), the player's tribe and the others are looked at, unless
/// the player is beaten already. With people left, any other tribe in
/// the level that is not out and has nobody is beaten; with none, the
/// player is.
///
/// Each beaten tribe's count of being out goes up first, unless it is
/// past `0x5f`. With every other tribe beaten the player has won: its
/// people celebrate (see [`celebrate::won`]), and the game is over. (The
/// game with several human players, bit 8 of `0x89c661`, is not
/// ported.)
pub fn check(world: &mut World) {
    let turn = world.tick + 1;
    if !turn.is_multiple_of(EVERY) || turn <= EVERY {
        return;
    }
    for state in &mut world.tribes {
        if state.out != 0 && state.in_play && state.out <= OUT_MOST {
            state.out += OUT_MORE;
        }
    }
    let player = Tribe::Blue;
    if world.tribes[player.index()].out != 0 {
        return;
    }
    if census::everyone(world, player) == 0 {
        world.tribes[player.index()].out += 1;
        beaten(world, player);
        return;
    }
    let tribes = world.info.num_players as usize;
    let mut all_beaten = true;
    for tribe in Tribe::ALL.into_iter().take(tribes).skip(1) {
        if world.tribes[tribe.index()].out != 0 {
            continue;
        }
        if census::everyone(world, tribe) == 0 {
            world.tribes[tribe.index()].out = 1;
            beaten(world, tribe);
        } else {
            all_beaten = false;
        }
    }
    if all_beaten {
        celebrate::won(world, player);
    }
}

/// A tribe is beaten (`0x41b8b0`): its stones sink and the cells about
/// its site are nobody's (unless it is a computer player's, bit 1 of
/// `0x93f`: not ported). Then, newest first, its ghosts go, its angel of
/// death is left with 2 life, the soul of its shaman goes, and its
/// buildings begin to fall: each is left a little short of the damage it
/// bears (by 16 for each of the low four bits of its slot), and is
/// damaged more every turn (see `huts::fall`).
fn beaten(world: &mut World, tribe: Tribe) {
    armageddon::sink(world, tribe);
    let at = world.tribes[tribe.index()].site;
    site::mark(&mut world.land, at, None);
    let ids: Vec<ThingId> = world.things.turn_order();
    for id in ids {
        let Some(thing) = world.things.get_mut(id) else {
            continue;
        };
        if thing.tribe != Some(tribe) {
            continue;
        }
        match thing.class {
            ThingClass::Person(_) if thing.person.is_some_and(|person| person.ghost) => {
                world.things.remove(id);
            }
            ThingClass::Person(PersonKind::AngelOfDeath) => {
                if let Some(person) = thing.person.as_mut() {
                    person.life = ANGEL_LEFT;
                }
            }
            ThingClass::Building(kind) => {
                let short = (id.0 & 0xf) as i16 * 0x10;
                if let Some(record) = thing.building.as_mut() {
                    record.falling = true;
                    record.damage = huts::bears(kind).unwrap_or(0).wrapping_sub(short);
                }
            }
            ThingClass::Marker(10, unseen::SOUL)
                if thing.soul.is_some_and(|soul| soul.of == PersonKind::Shaman) =>
            {
                world.things.remove(id);
            }
            _ => {}
        }
    }
}
