//! A computer player's last stand, which its script has it make when it
//! is nearly beaten (command `0xc1`, `0x41ca10` and `0x41cc20`).

use pop_world::{Order, PersonKind, State, ThingClass, Tribe, World, WorldPos};

use crate::people;

/// The tribe it goes after: the player's (`0x89c6f0`), blue in what is
/// recorded.
const PLAYER: Tribe = Tribe::Blue;

/// The states in which a person is not sent, nor has the others sent
/// again for coming into them (flag `0x20` of the state's row,
/// `0x5a6f7a`).
fn left_out(state: State) -> bool {
    matches!(state.0, 2 | 3 | 20 | 23..=29 | 31 | 39 | 40 | 42)
}

/// Marks the tribe as making its last stand and sends its people. Those
/// aboard get out, its ghosts are gone and its spies take off their
/// disguises.
pub(crate) fn make(world: &mut World, tribe: Tribe) {
    world.tribes[tribe.index()].last_stand = true;
    send(world, tribe, true);
}

/// Tells a tribe in its last stand that one of its people has come into a
/// state (the end of `0x4d2740`).
pub(crate) fn changed(world: &mut World, tribe: Tribe, state: State) {
    let Some(tribe) = world.tribes.get_mut(tribe.index()) else {
        return;
    };
    if tribe.last_stand && !left_out(state) {
        tribe.stand_again = true;
    }
}

/// Sends the people of a tribe in its last stand again (`0x41cb40`): every
/// sixteenth turn if the player's shaman has come or gone since they were
/// sent, and every thirty-second if one of them has changed state.
pub fn turn(world: &mut World) {
    let turn = world.tick + 1;
    for tribe in Tribe::ALL {
        let state = &world.tribes[tribe.index()];
        if !state.last_stand || !state.in_play || state.out != 0 {
            continue;
        }
        let (again, after_shaman) = (state.stand_again, state.stand_after_shaman);
        let shaman = crate::spells::shaman(world, PLAYER).is_some();
        let mut resend = turn & 0xf == 0 && shaman != after_shaman;
        if turn & 0x1f == 0 && again {
            resend = true;
            world.tribes[tribe.index()].stand_again = false;
        }
        if resend {
            send(world, tribe, false);
        }
    }
}

/// Sends all a tribe's people after the player's shaman, or with her gone
/// to where one of the player's people or buildings is, or else to the
/// player's reincarnation site (`0x41cc20`). Each has its orders swapped
/// for that one, and turns to it when its turn comes. At first, they are
/// readied for it (`0x41ca10`).
fn send(world: &mut World, tribe: Tribe, first: bool) {
    let shaman = crate::spells::shaman(world, PLAYER);
    let order = match shaman {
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
    let ours = crate::tasks::people_of(world, tribe);
    let mut any = false;
    for id in ours {
        let Some(mut thing) = world.things.get(id).cloned() else {
            continue;
        };
        let Some(person) = thing.person else {
            continue;
        };
        if first {
            if person.ghost {
                people::remove(world, id);
                continue;
            }
            people::unmask(&mut thing);
            crate::vehicles::get_out_toward(world, &mut thing, to);
            world.things.put_back(thing);
        }
        if person.life < 1 || left_out(person.state) {
            continue;
        }
        any = true;
        people::swap_orders(world, id, order);
        // None of them stops to fight on the way.
        if let Some(person) = world.things.get_mut(id).and_then(|it| it.person.as_mut()) {
            person.heedless = true;
        }
    }
    if any {
        world.tribes[tribe.index()].stand_after_shaman = shaman.is_some();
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
