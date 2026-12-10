//! A computer player's last stand, which its script has it make when it
//! is nearly beaten (command `0xc1`, `0x41ca10` and `0x41cc20`).

use pop_world::{Order, PersonKind, ThingClass, ThingId, Tribe, World, WorldPos};

use crate::people;

/// The tribe it goes after: the player's (`0x89c6f0`), blue in what is
/// recorded.
const PLAYER: Tribe = Tribe::Blue;

/// Marks the tribe as making its last stand, and sends all its people
/// after the player's shaman, or with her gone to where one of the
/// player's people or buildings is, or else to the player's
/// reincarnation site. Those aboard get out, its ghosts are gone and its
/// spies take off their disguises.
pub(crate) fn make(world: &mut World, tribe: Tribe) {
    world.tribes[tribe.index()].last_stand = true;
    let order = match crate::spells::shaman(world, PLAYER) {
        Some(shaman) => Order::AttackThing(shaman),
        None => Order::Walk(rallying_point(world)),
    };
    let to = match order {
        Order::AttackThing(shaman) => world.things.get(shaman).map(|shaman| shaman.pos),
        Order::Walk(place) => Some(place),
        _ => None,
    };
    let Some(to) = to else {
        return;
    };
    let ours: Vec<ThingId> = world
        .things()
        .filter(|thing| thing.tribe == Some(tribe) && thing.person.is_some())
        .map(|thing| thing.id)
        .collect();
    for id in ours {
        let Some(mut thing) = world.things.get(id).cloned() else {
            continue;
        };
        let Some(person) = thing.person else {
            continue;
        };
        if person.ghost {
            people::remove(world, id);
            continue;
        }
        if person.life < 1 || people::past_saving(person.state) {
            continue;
        }
        people::unmask(&mut thing);
        crate::vehicles::get_out_toward(world, &mut thing, to);
        world.things.put_back(thing);
        people::swap_orders(world, id, order);
    }
}

fn rallying_point(world: &World) -> WorldPos {
    let theirs = |person: bool| {
        world
            .things()
            .find(|thing| {
                thing.tribe == Some(PLAYER)
                    && match thing.class {
                        ThingClass::Person(kind) => person && kind != PersonKind::AngelOfDeath,
                        ThingClass::Building(_) => !person,
                        _ => false,
                    }
            })
            .map(|thing| thing.pos)
    };
    theirs(true)
        .or_else(|| theirs(false))
        .unwrap_or(world.tribes[PLAYER.index()].site)
}
