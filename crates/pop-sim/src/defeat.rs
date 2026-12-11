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
/// From what turn a tribe's fall is heard, and the count that has it heard
/// (`0x41b8b0`): every 16 turns down of it, as it goes.
const FALL_HEARD_FROM: u64 = 0x20;
const FALL_HEARD_FOR: u8 = 0x14;
/// The sound of a tribe's fall, heard everywhere.
const FALL: u16 = 0xa2;

/// The count that has a tribe's fall heard goes down every turn (`0x41b6d0`),
/// heard at every 16th: twice, 4 and 20 turns after.
fn hear_fall(world: &mut World) {
    if world.fall_heard == 0 {
        return;
    }
    world.fall_heard -= 1;
    if world.fall_heard & 0xf == 0 {
        crate::sounds::everywhere(world, FALL);
    }
}

/// The life an angel of death of a beaten tribe is left with.
const ANGEL_LEFT: i16 = 2;

/// Every 16th turn after the 16th (`0x418e30`, before the things take
/// their turns), the player's tribe and the others are looked at, unless
/// the player is beaten already. With people left, any other tribe in
/// the level that is not out and has nobody is beaten; with none, or
/// lost by a level's script, the player is (its people losing all their
/// life).
///
/// Each beaten tribe's count of being out goes up first, unless it is
/// past `0x5f`. With every other tribe beaten, or won by a script, the
/// player has won: its
/// people celebrate (see [`celebrate::won`]), and the game is over. In a
/// game of several human players it goes otherwise: see [`several`].
pub fn check(world: &mut World) {
    hear_fall(world);
    let turn = world.tick + 1;
    if !turn.is_multiple_of(EVERY) || turn <= EVERY {
        return;
    }
    for state in &mut world.tribes {
        if state.out != 0 && state.in_play && state.out <= OUT_MOST {
            state.out += OUT_MORE;
        }
    }
    if world.several_players {
        // Nobody has anybody in the opening phase, and none is beaten for
        // it (`0x4ec794`).
        if world.opening.is_some() {
            return;
        }
        several(world);
        return;
    }
    let player = Tribe::Blue;
    if world.tribes[player.index()].out != 0 {
        return;
    }
    let lost = world.tribes[player.index()].told_lost;
    if census::everyone(world, player) == 0 || lost {
        // Lost by a script, its people are unshielded and their life
        // taken from them.
        if lost {
            for id in world.things.turn_order() {
                if let Some(thing) = world.things.get_mut(id)
                    && thing.tribe == Some(player)
                    && let Some(person) = thing.person.as_mut()
                {
                    person.shielded = 0;
                    person.bloodlust = 0;
                    person.life = 0;
                }
            }
        }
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
            world.tallies[player.index()][pop_world::tally::TRIBES_DESTROYED] += 1;
        } else {
            all_beaten = false;
        }
    }
    if all_beaten || world.tribes[player.index()].told_won {
        celebrate::won(world, player);
    }
}

/// In a game of several human players (`0x418e30`, bit 8 of
/// `0x89c661`), each tribe in the game not out yet that has nobody left
/// is beaten, the player's own too. Of those left, if there is
/// one, or all of them are allied with each other both ways, they have
/// won: the people of each celebrate, once (bit 1 of `0x941`).
fn several(world: &mut World) {
    let mut left = Vec::new();
    for tribe in Tribe::ALL {
        let state = &world.tribes[tribe.index()];
        if state.out != 0 || !state.in_play {
            continue;
        }
        if census::everyone(world, tribe) != 0 {
            left.push(tribe);
        } else {
            world.tribes[tribe.index()].out = 1;
            beaten(world, tribe);
        }
    }
    let allied = left.iter().all(|&tribe| {
        left.iter()
            .all(|&other| world.allied(tribe, Some(other)) && world.allied(other, Some(tribe)))
    });
    if left.is_empty() || !allied {
        return;
    }
    world.won = true;
    for tribe in left {
        if !world.tribes[tribe.index()].won {
            world.tribes[tribe.index()].won = true;
            celebrate::all_celebrate(world, tribe);
        }
    }
}

/// A tribe is beaten (`0x41b8b0`): its stones sink and the cells about
/// its site are nobody's (unless it is forsaken, see
/// [`pop_world::TribeState::forsaken`]). Then, newest first, its ghosts go, its angel of
/// death is left with 2 life, the soul of its shaman goes, and its
/// buildings begin to fall: each is left a little short of the damage it
/// bears (by 16 for each of the low four bits of its slot), and is
/// damaged more every turn (see `huts::fall`).
fn beaten(world: &mut World, tribe: Tribe) {
    if world.tick + 1 > FALL_HEARD_FROM {
        world.fall_heard = FALL_HEARD_FOR;
    }
    if !world.tribes[tribe.index()].forsaken() {
        armageddon::sink(world, tribe);
        let at = world.tribes[tribe.index()].site;
        site::mark(&mut world.land, at, None);
    }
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
