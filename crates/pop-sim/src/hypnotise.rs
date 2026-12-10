//! Hypnotise (effect model 16, state 17; set up at `0x50e9e0`, turn at
//! `0x50ea60`): it turns the people of other tribes round it to its own
//! tribe for a while, each made anew as one of its tribe's.

use pop_world::thing::effect;
use pop_world::{Effect, PersonKind, Thing, ThingClass, ThingId, Tribe, World, WorldPos};

/// The turn it works on, and the turn it goes on.
const WORKS_ON: i16 = 5;
const GOES_ON: i16 = 16;

/// Makes a Hypnotise in the middle of the cell it comes down in, on the
/// ground there, heard as it is (`0x50e9e0`, sound `0x2a`).
pub fn make(world: &mut World, tribe: Tribe, at: WorldPos) {
    let at = WorldPos::new((at.x & 0xfe00) + 0x100, (at.z & 0xfe00) + 0x100);
    let ground = world.land.height_at(at);
    let Some(thing) = world
        .things
        .make(ThingClass::Marker(7, effect::HYPNOTISE), Some(tribe), at)
    else {
        return;
    };
    thing.height = ground;
    thing.effect = Some(Effect::Hypnotise { turns: 0 });
    crate::sounds::at(world, at, CAST_SOUND);
}

/// The sound of Hypnotise as it is cast.
const CAST_SOUND: u16 = 0x2a;

/// Whom Hypnotise takes (`0x50eab0`): a person who is not the shaman,
/// the angel or a wild man, and not invisible; of another tribe, or of
/// its own but hypnotised with no time left.
fn takes(thing: &Thing, tribe: Tribe) -> bool {
    let ThingClass::Person(kind) = thing.class else {
        return false;
    };
    let Some(person) = thing.person else {
        return false;
    };
    if matches!(
        kind,
        PersonKind::Shaman | PersonKind::AngelOfDeath | PersonKind::Wild
    ) || person.invisible != 0
    {
        return false;
    }
    if thing.tribe != Some(tribe) {
        return true;
    }
    person.hypnotised_from.is_some() && person.hypnotised == 0
}

/// A turn of Hypnotise (`0x50ea60`). Its turns go up. On the fifth it
/// picks up to `HYPNO_NUM_PEOPLE` round it (see [`crate::charms::pick`])
/// and works on each, in the list's order:
///
/// * A ghost is gone at once.
/// * One of another tribe is made anew as one of its tribe's, of the same
///   kind, where it stands and facing the way it heads (the record at
///   `0x892443`, which `0x89243a` has the maker read), hypnotised (flag `0x4000` of `0x10`) for
///   `HYPNO_COUNT_X8` eighths of its turns (`0xac`), and to go back to
///   the tribe it was of (`0xad`; if it was hypnotised already, the one
///   it was of before). Its life, the most it may have, and the wood it
///   carries are those of the one it was.
/// * One of its own tribe hypnotised with no time left is made anew as
///   one of the tribe's that is not hypnotised, keeping the same.
///
/// The ones made anew are gone once all are done. On the sixteenth turn
/// it goes.
///
/// The original also notes each for the interface.
pub fn turn(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    let Some(Effect::Hypnotise { turns }) = thing.effect else {
        return;
    };
    let turns = turns + 1;
    thing.effect = Some(Effect::Hypnotise { turns });
    let (at, tribe) = (thing.pos, thing.tribe);
    if turns == WORKS_ON
        && let Some(tribe) = tribe
    {
        let most = world.rules.hypnotise_people;
        let chosen = crate::charms::pick_any(world, at, most, |other| takes(other, tribe));
        let mut gone = Vec::new();
        for other in chosen {
            if work_on(world, other, tribe) {
                gone.push(other);
            }
        }
        for other in gone {
            world.things.remove(other);
        }
    }
    if turns == GOES_ON {
        world.things.remove(id);
    }
}

/// Works on one taken (`0x50eb00`); whether it is to go once all are
/// done.
fn work_on(world: &mut World, id: ThingId, tribe: Tribe) -> bool {
    let Some(old) = world.things.get(id).cloned() else {
        return false;
    };
    let (ThingClass::Person(kind), Some(person)) = (old.class, old.person) else {
        return false;
    };
    if person.ghost {
        world.things.remove(id);
        return false;
    }
    let from = if old.tribe != Some(tribe) {
        old.tribe
    } else if person.hypnotised_from.is_some() && person.hypnotised == 0 {
        None
    } else {
        return false;
    };
    let heading = old.motion.map_or(0, |motion| motion.heading);
    let Some(new) = crate::people::make(world, kind, tribe, old.pos, heading) else {
        return false;
    };
    let hypnotised_for = world.rules.hypnotise_for;
    if let Some(made) = world.things.get_mut(new).and_then(|t| t.person.as_mut()) {
        made.life = person.life;
        made.most_life = person.most_life;
        made.wood = person.wood;
        if let Some(from) = from {
            made.hypnotised = hypnotised_for;
            made.hypnotised_from = if person.hypnotised != 0 {
                person.hypnotised_from
            } else {
                Some(from)
            };
        }
    }
    true
}

/// The end of a hypnotised person's turn (`0x4d92b0`). If the tribe it
/// was of is out of the game, it is simply no longer hypnotised. Else
/// every eighth turn of its own its time goes down, and with none left
/// it is made anew as one of that tribe's, of the same kind and where it
/// stands, with its life, the most it may have and its wood; whether it
/// is then to go. If no one could be made, it tries again on its next
/// eighth turn.
///
/// The original also sets a computer player's people about it (not
/// ported).
pub(crate) fn wear_off(world: &mut World, thing: &mut Thing) -> bool {
    let ThingClass::Person(kind) = thing.class else {
        return false;
    };
    let age = thing.age;
    let Some(person) = thing.person.as_mut() else {
        return false;
    };
    let Some(from) = person.hypnotised_from else {
        return false;
    };
    if !world.tribes[from.index()].in_play {
        person.hypnotised = 0;
        person.hypnotised_from = None;
        return false;
    }
    if age & 7 != 0 {
        return false;
    }
    person.hypnotised = person.hypnotised.wrapping_sub(1);
    if person.hypnotised != 0 {
        return false;
    }
    let (life, most_life, wood) = (person.life, person.most_life, person.wood);
    let heading = thing.motion.map_or(0, |motion| motion.heading);
    let Some(new) = crate::people::make(world, kind, from, thing.pos, heading) else {
        if let Some(person) = thing.person.as_mut() {
            person.hypnotised = 1;
        }
        return false;
    };
    if let Some(made) = world.things.get_mut(new).and_then(|t| t.person.as_mut()) {
        made.life = life;
        made.most_life = most_life;
        made.wood = wood;
    }
    true
}
