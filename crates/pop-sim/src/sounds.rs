//! The sounds the game plays as things happen (`0x48a050`, 211 calls),
//! kept on the world for the front end to play. They change nothing of
//! the game: which of a sound's samples is heard is the front end's to
//! choose, as the original draws for it from numbers the game does not
//! keep (`0x89bc72`).

use pop_world::{HEARD_KEPT, Heard, Thing, Tribe, World, WorldPos};

/// Plays a sound at a thing, here where it is: heard by how near it is
/// to where the player looks.
pub(crate) fn at(world: &mut World, pos: WorldPos, sound: u16) {
    with_flags(world, pos, sound, 0);
}

/// Plays a sound heard everywhere alike (with no thing, `0x48a050`).
pub(crate) fn everywhere(world: &mut World, sound: u16) {
    keep(
        world,
        Heard {
            sound,
            at: None,
            flags: 0,
            thing: None,
            unless_sounding: false,
            stops: false,
            voice: None,
        },
    );
}

/// Plays a sound at a thing with flags of the original's, which it
/// keeps with the sound for the mixer (with bit `0x10` the thing's
/// `0x33` too): what they do is not followed.
pub(crate) fn with_flags(world: &mut World, pos: WorldPos, sound: u16, flags: u16) {
    keep(
        world,
        Heard {
            sound,
            at: Some(pos),
            flags,
            thing: None,
            unless_sounding: false,
            stops: false,
            voice: None,
        },
    );
}

/// Plays a sound that goes on, at a thing, unless the thing is sounding
/// already (flag `0x10` of `0x10`).
pub(crate) fn going_on(world: &mut World, thing: &Thing, sound: u16, flags: u16) {
    keep(
        world,
        Heard {
            sound,
            at: Some(thing.pos),
            flags,
            thing: Some(thing.id),
            unless_sounding: true,
            stops: false,
            voice: None,
        },
    );
}

/// Has a thing's sound go quiet, if it is that one (`0x48a770`).
pub(crate) fn stop(world: &mut World, thing: &Thing, sound: u16) {
    keep(
        world,
        Heard {
            sound,
            at: Some(thing.pos),
            flags: 0,
            thing: Some(thing.id),
            unless_sounding: false,
            stops: true,
            voice: None,
        },
    );
}

/// Chopping (or taking from a pile of wood), as one sets about it; the
/// flags have the sound go with the chopping.
pub(crate) const CHOPPING: u16 = 1;
pub(crate) const CHOPPING_FLAGS: u16 = 0x10;

/// Speaks for a tribe at a thing, here where it is: one sound for the
/// player's own tribe, another for the others (see [`Heard::voice`]).
pub(crate) fn voice(world: &mut World, pos: WorldPos, tribe: Tribe, (own, others): (u16, u16)) {
    spoken(world, pos, tribe, own, Some(others));
}

/// Plays a sound at a thing, here where it is, only if it is of the
/// player's own tribe.
pub(crate) fn to_its_player(world: &mut World, pos: WorldPos, tribe: Tribe, sound: u16) {
    spoken(world, pos, tribe, sound, None);
}

/// Plays a sound for a tribe's own player alone, heard everywhere alike.
pub(crate) fn to_its_player_everywhere(world: &mut World, tribe: Tribe, sound: u16) {
    keep(
        world,
        Heard {
            sound,
            at: None,
            flags: 1,
            thing: None,
            unless_sounding: false,
            stops: false,
            voice: Some((tribe, None)),
        },
    );
}

fn spoken(world: &mut World, pos: WorldPos, tribe: Tribe, own: u16, others: Option<u16>) {
    keep(
        world,
        Heard {
            sound: own,
            at: Some(pos),
            flags: 0,
            thing: None,
            unless_sounding: false,
            stops: false,
            voice: Some((tribe, others)),
        },
    );
}

/// The effects made this turn that are heard as they are set up
/// (`0x509c10`): the ghost army (`0xa8`), a land bridge (`0xab` and
/// `0x29`), Lightning's strike (`0xa2`), the flash, the blood, the
/// scorch and the blaze of a blow (`0xb2`); a splash, and a gust on the
/// sea (`0x2c`, `0x5136d0` and `0x513830`); and where a fireball comes
/// down (`0x511800`): on the sea, the gust it stirs up (`0x55`), else the
/// fire it starts (`0xb6`).
pub(crate) fn effects_set_up(world: &mut World) {
    use pop_world::thing::effect;
    for (model, pos) in std::mem::take(&mut world.things.effects_made) {
        let (cx, cz) = pos.cell();
        let sea = world.land.is_sea(cx as i32, cz as i32);
        let sounds: &[u16] = match model {
            effect::SPLASH => &[0x2c],
            effect::GUST if sea => &[0x2c],
            effect::IMPACT if sea => &[0x55],
            effect::IMPACT => &[0xb6],
            effect::GHOST_ARMY => &[0xa8],
            effect::BRIDGE => &[0xab, 0x29],
            effect::STRIKE => &[0xa2],
            effect::FLASH | effect::BLOOD | effect::SCORCH | effect::BLAZE => &[0xb2],
            _ => &[],
        };
        for &sound in sounds {
            at(world, pos, sound);
        }
    }
}

fn keep(world: &mut World, heard: Heard) {
    if world.heard.len() >= HEARD_KEPT {
        world.heard.remove(0);
    }
    world.heard.push(heard);
}
