//! Mana: what a tribe's people bring it every fourth turn, and how it is
//! shared out among the tribe's spells, each of which stores its share
//! towards its next charge. See "Mana" under "Tribes" in
//! `docs/original-engine.md`.

use pop_world::State;
use pop_world::Told;
use pop_world::rules::SPELLS;
use pop_world::rules::Spell;
use pop_world::{PersonKind, Rules, ThingClass, Tribe, TribeState, World};

/// The players a tribe can have (`0xc1f`).
const COMPUTER: u8 = 1;
const HUMAN: u8 = 2;

/// The mana is counted on the turns that are a multiple of this
/// (`0x5aa44c`, less one), as the tribes are counted at the end of the
/// turn before.
const EVERY: u64 = 4;

/// How long mana owed is spread over: a part for each of so many turns,
/// but no more than so much a turn while the debt is small, and never
/// fewer than one.
const OWED_OVER: i32 = 24;
const OWED_MOST: i32 = 1500;
const OWED_OVER_WHEN_BIG: i32 = 240;
const BIG: i32 = 241;
/// How many turns mana owed waits before it starts to come in.
const OWED_WAIT: i16 = 1000;
const OWED_WAIT_SEVERAL: i16 = 50;
/// How many turns the mana owed to the tribe at this machine is shown
/// flying to its panel (`0x482290`, step 10 of what it shows). Once it
/// is there the wait is over. (This is drawn, and goes by the frames
/// shown; the recordings show it 25 turns on.)
const OWED_SHOWN: i16 = 25;

/// As the level begins, once the tribes are counted, their people bring
/// their mana.
pub fn start(world: &mut World) {
    bring(world);
}

/// At the end of a turn, after the tribes are counted: the people bring
/// their mana if it is time, and every tribe in the game shares out what
/// it has come by (`0x41a550`), unless it is out.
pub fn end_turn(world: &mut World) {
    counted(world, world.tick + 1);
    for tribe in Tribe::ALL {
        let state = &world.tribes[tribe.index()];
        if state.in_play && state.out == 0 {
            let seen = tribe == Tribe::Blue && !world.several_players;
            take_owed(&mut world.tribes[tribe.index()], seen);
            // In the opening phase a player's spells hold what they were
            // given and take no more, so what comes by is lost.
            if world.opening.is_some() && world.tribes[tribe.index()].player != COMPUTER {
                world.tribes[tribe.index()].mana_in = 0;
            }
            if world.tribes[tribe.index()].mana_in != 0 {
                let trainers = crate::train::share_mana(world, tribe);
                let advised = advise(&mut world.tribes[tribe.index()], &world.rules, trainers);
                if advised && tribe == Tribe::Blue {
                    tell_charge_rate(world);
                }
            }
            let rules = &world.rules;
            share(&mut world.tribes[tribe.index()], rules);
        }
    }
}

/// The tribes have been counted (`0x4ecac0`) with the game's count of
/// turns at `turn`: their people bring their mana if it is time. Within
/// a turn the count is the turn's own; at its end, the next one's.
pub(crate) fn counted(world: &mut World, turn: u64) {
    // None is brought in the opening phase (`0x4ecac3`).
    if world.opening.is_none() && turn.is_multiple_of(EVERY) {
        bring(world);
    }
}

/// What every tribe's people bring (`0x4ecac0`, `0x41af80`), taken at
/// what it is taken at for the tribe's player.
fn bring(world: &mut World) {
    let mut brought = [0i32; 4];
    for thing in world.things() {
        let (ThingClass::Person(kind), Some(tribe)) = (thing.class, thing.tribe) else {
            continue;
        };
        // A ghost brings none: the census counts it apart (`0x4eceb7`).
        if thing.dormant || thing.person.is_some_and(|person| person.ghost) {
            continue;
        }
        // One inside a building (bit `0x80` of `0x0e`) or with something
        // to do (`0xa7`, the kind of order it is carrying out) is busy. An
        // order given and not yet begun does not count, but the one in its
        // queue it was carrying out when given one before the queue does.
        // A preacher who preaches is idle, unless someone listens
        // (`0x4df0e0`, bit `0x40` of `0x76`).
        let idle_preaching = kind == PersonKind::Preacher
            && crate::preach::preaching(thing)
            && !thing.person.is_some_and(|person| person.preach.heard);
        let busy = thing.person.is_some_and(|person| {
            let carrying = if !(person.new_order || person.unbegun) {
                person.order().is_some()
            } else {
                person.over.is_some()
                    && person.orders[person.at as usize % person.orders.len()].is_some()
            };
            // One waiting for a task carries nothing out, unless it
            // came to wait from under an order, whatever it has been
            // given while it waits.
            let waiting = person.state == State::TO_TASK && person.came_from != State::UNDER_ORDERS;
            person.inside || (carrying && !waiting && !idle_preaching)
        }) as usize;
        brought[tribe.index()] += match kind {
            PersonKind::Brave => world.rules.brave_mana[busy],
            PersonKind::Warrior
            | PersonKind::Preacher
            | PersonKind::Spy
            | PersonKind::Firewarrior => world.rules.special_mana[busy],
            PersonKind::Shaman => world.rules.shaman_mana,
            PersonKind::Wild | PersonKind::AngelOfDeath => 0,
        };
    }
    for (state, brought) in world.tribes.iter_mut().zip(brought) {
        let taken_at = world.rules.mana_taken_at[if state.player == HUMAN { 0 } else { 1 }];
        let mana = brought * taken_at / 0x100;
        state.mana_in += mana;
        state.mana_brought = mana;
        // The advisor reckons again (`0x4ed49f`).
        state.advice = 0;
    }
}

/// Whether a spell is one the tribe has, by its sort and the tribe's
/// spells.
fn has(state: &TribeState, sort: u8, model: usize) -> bool {
    sort != 0 && state.spells & 1 << model != 0
}

/// The turns a second the original's game takes (`0x89d161`), by which
/// the advisor reckons how long a spell takes to charge.
const TURNS_A_SECOND: i32 = 12;

/// The advisor's reckoning for a tribe the computer does not play
/// (`0x41a590`, with `0x41ad70`): of its spells charging and not full,
/// the dearest; its cost times how many there are, over the turns it
/// takes to charge (its seconds at [`TURNS_A_SECOND`], in the turns the
/// people take to bring mana), and what the trainers have shared. Gives
/// whether it reckoned.
fn advise(state: &mut TribeState, rules: &Rules, trainers: i32) -> bool {
    if state.player == COMPUTER {
        return false;
    }
    let spells = &rules.spells;
    let charging = (1..SPELLS).filter(|&model| {
        let spell = spells[model];
        spell.sort == 1
            && has(state, spell.sort, model)
            && ((state.charges[model] & 0xf) as u32) < spell.most as u32
            && state.not_charging & 1 << (model - 1) == 0
    });
    let (mut count, mut dearest, mut most) = (0, 0, 0);
    for model in charging {
        count += 1;
        if most < spells[model].cost {
            most = spells[model].cost;
            dearest = model;
        }
    }
    if count == 0 || dearest == 0 || spells[dearest].charging_time == 0 {
        return false;
    }
    let turns = TURNS_A_SECOND * spells[dearest].charging_time as i32 / EVERY as i32;
    state.advice = if turns != 0 {
        spells[dearest].cost * count / turns + trainers
    } else {
        0
    };
    true
}

/// The text that tells the player the charge rate of its spells is too
/// low, and to stop some charging.
pub const CHARGE_RATE_TOO_LOW: u16 = 0x25d;

/// From when, in turns, the advisor speaks up (`0x5a0`).
const ADVISED_FROM: u64 = 0x5a0;

/// The player's people bring no more than 38 256ths of what the advisor
/// reckons the spells charging want, from two minutes into the game: the
/// player is told so, once (`0x41a8a0`).
fn tell_charge_rate(world: &mut World) {
    let state = &world.tribes[Tribe::Blue.index()];
    if world.advised
        || world.tick + 1 < ADVISED_FROM
        || state.mana_brought > state.advice * 0x26 / 0x100
    {
        return;
    }
    world.advised = true;
    world.told.push(Told {
        text: CHARGE_RATE_TOO_LOW,
        lasts: 0,
        opens: true,
        sort: 1,
        goes_shut: false,
    });
}

/// Shares out the mana a tribe has come by (`0x41a590`): first what it is
/// owed, a part a turn, then all of it among its spells that charge and
/// are not full, alike, each buying charges as it has enough. A spell that
/// fills up gives back what it has left, and that is shared again. What
/// cannot be shared out alike is lost. Mana taken away is taken from the
/// spells that have some, alike. A computer player's tribe keeps all its
/// mana together instead.
fn share(state: &mut TribeState, rules: &Rules) {
    let spells = &rules.spells;
    if state.mana_in == 0 {
        return;
    }
    if state.player == COMPUTER {
        state.mana_pool = (state.mana_pool + state.mana_in).clamp(0, rules.most_mana);
        state.mana_in = 0;
        return;
    }
    share_among_spells(state, spells);
}

/// What a tribe is owed comes in, a part a turn, once it has waited;
/// the tribe at this machine waits only until it has seen the mana come.
fn take_owed(state: &mut TribeState, at_this_machine: bool) {
    if state.owed_wait != 0 {
        state.owed_wait -= 1;
        if at_this_machine && OWED_WAIT - state.owed_wait > OWED_SHOWN {
            state.owed_wait = 0;
        }
    } else if state.mana_owed != 0 {
        let owed = state.mana_owed;
        if state.owed_a_turn == 0 {
            state.owed_a_turn = if owed / OWED_MOST >= OWED_OVER {
                OWED_MOST as i16
            } else {
                ((owed / OWED_OVER) as i16).max(1)
            };
            if owed / OWED_MOST >= BIG {
                state.owed_a_turn = (owed / OWED_OVER_WHEN_BIG) as i16;
            }
        }
        let part = (state.owed_a_turn as i32).min(owed);
        state.mana_in += part;
        state.mana_owed = owed - part;
        if state.mana_owed == 0 {
            state.owed_a_turn = 0;
        }
    }
}

/// Mana come in goes to the spells.
fn share_among_spells(state: &mut TribeState, spells: &[Spell; SPELLS]) {
    // (A tribe the computer does not play is told how its spells are
    // coming on: not ported.)
    let charges = |state: &TribeState, model: usize| (state.charges[model] & 0xf) as u32;
    let charging = |state: &TribeState, model: usize| state.not_charging & 1 << (model - 1) == 0;
    if state.mana_in >= 1 {
        loop {
            let mut again = false;
            let wanting = (1..SPELLS)
                .filter(|&model| {
                    let spell = spells[model];
                    spell.sort == 1
                        && has(state, spell.sort, model)
                        && charges(state, model) < spell.most as u32
                        && charging(state, model)
                })
                .count() as i32;
            if wanting == 0 {
                state.mana_in = 0;
            } else if wanting < state.mana_in {
                let part = state.mana_in / wanting;
                for (model, spell) in spells.iter().enumerate().skip(1) {
                    if spell.sort != 1 || !has(state, spell.sort, model) || !charging(state, model)
                    {
                        continue;
                    }
                    let most = spell.most as u32;
                    if charges(state, model) < most {
                        state.spell_mana[model] += part;
                        state.mana_in -= part;
                    }
                    let mut bought = false;
                    while charges(state, model) < most && state.spell_mana[model] >= spell.cost {
                        let more = (charges(state, model) + 1).min(0xf) as u8;
                        state.charges[model] = state.charges[model] & 0xf0 | more;
                        bought = true;
                        state.spell_mana[model] -= spell.cost;
                    }
                    if bought && charges(state, model) >= most {
                        again = true;
                        state.mana_in += state.spell_mana[model];
                        state.spell_mana[model] = 0;
                    }
                }
            }
            if !again {
                break;
            }
        }
    } else {
        state.mana_in = -state.mana_in;
        loop {
            let mut again = false;
            let having = (1..SPELLS)
                .filter(|&model| {
                    has(state, spells[model].sort, model) && state.spell_mana[model] >= 1
                })
                .collect::<Vec<_>>();
            if having.is_empty() {
                state.mana_in = 0;
            } else if (having.len() as i32) < state.mana_in {
                let part = state.mana_in / having.len() as i32;
                for model in having {
                    state.spell_mana[model] -= part;
                    state.mana_in -= part;
                    if state.spell_mana[model] <= -1 {
                        again = true;
                        state.mana_in -= state.spell_mana[model];
                        state.spell_mana[model] = 0;
                    }
                }
            }
            if !again {
                break;
            }
        }
    }
    state.mana = (1..SPELLS)
        .filter(|&model| has(state, spells[model].sort, model))
        .map(|model| state.spell_mana[model])
        .sum();
    state.mana_in = 0;
}

/// Gives a tribe a charge more of a spell, up to the most it holds
/// (`0x4c2cd0`).
pub(crate) fn one_charge(world: &mut World, tribe: Tribe, spell: usize) {
    let most = world.rules.spells.get(spell).map_or(0, |spell| spell.most);
    let Some(charges) = world.tribes[tribe.index()].charges.get_mut(spell) else {
        return;
    };
    let held = *charges & 0xf;
    if most > held {
        *charges = *charges & 0xf0 | (held + 1).min(0xf);
    }
}

/// Every spell a tribe has is charged full at once, as the original's
/// cheat does (`0x41aeb0`): the mana each was storing is gone, and so the
/// tribe's mana is none. A computer player's tribe has the most mana
/// there can be instead.
pub fn fill(world: &mut World, tribe: Tribe) {
    let spells = &world.rules.spells;
    let state = &mut world.tribes[tribe.index()];
    if state.player == COMPUTER {
        state.mana_pool = world.rules.most_mana;
        return;
    }
    for (model, spell) in spells.iter().enumerate().skip(1) {
        if has(state, spell.sort, model) {
            state.spell_mana[model] = 0;
            state.charges[model] = state.charges[model] & 0xf0 | spell.most.min(0xf);
        }
    }
    state.mana = (1..SPELLS)
        .filter(|&model| has(state, spells[model].sort, model))
        .map(|model| state.spell_mana[model])
        .sum();
}

/// A tribe's shaman has died (`0x4d5fe0`): it loses a part of its mana,
/// taken from its spells as mana taken away is, and her killer, if
/// another tribe, is owed its part of that. A human player's
/// mana is what its spells and its trainers hold, a computer's its pool.
/// Then, killed by another tribe, the player is told (`0x481da0`, the box
/// for it not built): sound `0xd1` when the shaman was theirs, `0xd0`
/// when they killed her.
pub fn shaman_died(world: &mut World, tribe: Tribe, killer: Option<Tribe>) {
    let rules = &world.rules;
    let state = &world.tribes[tribe.index()];
    let mana = if state.player == HUMAN {
        let held: i32 = world
            .things()
            .filter(|thing| {
                thing.tribe == Some(tribe)
                    && matches!(thing.class, ThingClass::Building(kind) if kind.trains().is_some())
            })
            .filter_map(|thing| thing.building.as_ref().map(|it| it.paid as i32))
            .sum();
        held + state.mana
    } else {
        state.mana_pool
    };
    let (lost, gained) = (
        rules.shaman_dead_lost * mana / 256,
        rules.shaman_dead_gain * mana / 256,
    );
    world.tribes[tribe.index()].mana_in -= lost;
    let gains = world.rules.shaman_dead_gain != 0;
    if gains && let Some(killer) = killer.filter(|&killer| killer != tribe) {
        if gained != 0 {
            let several = world.several_players;
            owe(&mut world.tribes[killer.index()], gained, several);
        }
        if tribe == PLAYER {
            crate::sounds::everywhere(world, OUR_SHAMAN_KILLED);
        } else if killer == PLAYER {
            crate::sounds::everywhere(world, THEIR_SHAMAN_KILLED);
        }
    }
}

/// The player, the tribe at this machine.
const PLAYER: Tribe = Tribe::Blue;
/// The sounds of the player's shaman killed, and of the player killing
/// another's.
const OUR_SHAMAN_KILLED: u16 = 0xd1;
const THEIR_SHAMAN_KILLED: u16 = 0xd0;

/// A tribe is owed mana (`0x41a500`): it starts to come in after a wait.
/// (A shorter one in a game of several players, bit 8 of `0x89c661`.)
pub(crate) fn owe(state: &mut TribeState, mana: i32, several_players: bool) {
    state.mana_owed += mana;
    state.owed_wait = if several_players {
        OWED_WAIT_SEVERAL
    } else {
        OWED_WAIT
    };
}
