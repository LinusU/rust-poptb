//! A task of kind `0xe` (`0x4c9580`): a computer player's shaman casts a
//! spell at one of the level's markers. It is made by a script (command
//! `0x24`, `0x4f6a10`) with the spell, the marker and a number not read.
//!
//! While the tribe has neither a charge of the spell nor the mana for it
//! the task is done. Otherwise, if the shaman can cast it at the marker
//! from where she stands, she does so there and then. If not, she is
//! held to the task, gathered, and sent to the marker; once she may cast
//! and it is in reach, she casts it and is sent back to the middle of the
//! tribe's land.

use pop_world::{Order, Tribe, World, WorldPos};

use crate::shaman_spells::{self, Has};
use crate::{huts, people, spells, tasks};

/// The kind of task.
pub(crate) const KIND: u8 = 0xe;

mod stage {
    pub const BEGIN: u16 = 0;
    pub const GATHERING: u16 = 2;
    pub const GATHERED: u16 = 3;
    pub const WAITING: u16 = 4;
    pub const SENDING: u16 = 5;
    pub const SENT: u16 = 6;
    pub const DONE: u16 = 7;
}

/// Bit 2 of a task's flags: it is to be given up.
const GIVEN_UP: u32 = 2;

/// How long the player waits once it has its shaman.
const AFTER_GATHERING: u8 = 20;

/// A script asks for the shaman to cast a spell at a marker
/// (`0x4f6a10`): if the tribe has a charge of it or the mana for it, and
/// no such task already, one is made in the first free slot.
pub(crate) fn ask(world: &mut World, tribe: Tribe, spell: i32, marker: i32, unread: i32) {
    let Ok(spell) = u8::try_from(spell) else {
        return;
    };
    if world.rules.spells.get(spell as usize).is_none() || !affordable(world, tribe, spell) {
        return;
    }
    let computer = &mut world.tribes[tribe.index()].computer;
    if computer
        .tasks
        .iter()
        .any(|task| task.in_use() && task.kind == KIND)
    {
        return;
    }
    let Some(slot) = computer.tasks.iter().position(|task| !task.in_use()) else {
        return;
    };
    tasks::begin(
        &mut computer.tasks[slot],
        KIND,
        [spell as u32, marker as u32, unread as u32],
        stage::BEGIN,
    );
}

/// Whether the tribe has a charge of a spell, or the mana it costs.
pub(crate) fn affordable(world: &World, tribe: Tribe, spell: u8) -> bool {
    shaman_spells::has(world, tribe, spell) == Has::Charged
        || world.tribes[tribe.index()].mana_pool >= world.rules.spells[spell as usize].cost
}

/// The corner of a half cell's cell, as an order to walk there has it.
fn corner(at: u16) -> WorldPos {
    WorldPos::new((at & 0xfe) << 8, (at >> 8 & 0xfe) << 8)
}

/// Holds the shaman to the task, or lets her go with 0 (`0x4f2440`).
fn hold(world: &mut World, shaman: pop_world::ThingId, held: u8) {
    if let Some(person) = world
        .things
        .get_mut(shaman)
        .and_then(|thing| thing.person.as_mut())
    {
        person.held = held;
    }
}

/// A step of the task.
pub(crate) fn step(world: &mut World, tribe: Tribe, index: usize) {
    let task = world.tribes[tribe.index()].computer.tasks[index];
    let shaman = spells::shaman(world, tribe);
    let Some(shaman) = shaman.filter(|_| task.flags & GIVEN_UP == 0) else {
        tasks::end(&mut world.tribes[tribe.index()].computer.tasks[index]);
        return;
    };
    let spell = task.made_with[0] as u8;
    let at = tasks::marker(world, task.made_with[1] as i16);
    if world.rules.spells.get(spell as usize).is_none() || !affordable(world, tribe, spell) {
        world.tribes[tribe.index()].computer.tasks[index].stage = stage::DONE;
    }
    let stage = world.tribes[tribe.index()].computer.tasks[index].stage;
    let set = |world: &mut World, stage: u16| {
        world.tribes[tribe.index()].computer.tasks[index].stage = stage;
    };
    match stage {
        stage::BEGIN => {
            let Some(me) = world.things.get(shaman) else {
                return;
            };
            if shaman_spells::in_reach(world, me, at, spell)
                && spells::may_cast_more(world, tribe, spell)
            {
                spells::computer_cast(world, tribe, spell, at);
                set(world, stage::DONE);
            } else if me.person.is_some_and(|person| person.held == 0) {
                hold(world, shaman, index as u8 + 1);
                set(world, stage::GATHERING);
            } else {
                set(world, stage::DONE);
            }
        }
        stage::GATHERING => {
            if tasks::gather(&mut world.tribes[tribe.index()].computer, index) {
                set(world, stage::GATHERED);
            }
        }
        stage::GATHERED => {
            if let Some(mut thing) = world.things.get(shaman).cloned() {
                // (Not one with bit `0x10` of `0x0e`: not ported.)
                people::enter(world, &mut thing, pop_world::State::TO_TASK);
                world.things.put_back(thing);
            }
            set(world, stage::WAITING);
            world.tribes[tribe.index()].computer.gathered_wait = AFTER_GATHERING;
        }
        stage::WAITING => set(world, stage::SENDING),
        stage::SENDING => {
            tasks::send(world, tribe, &[Order::Walk(tasks::place(at))], None);
            tasks::done_gathering(&mut world.tribes[tribe.index()].computer, index);
            tasks::let_go(world, tribe, None);
            set(world, stage::SENT);
        }
        stage::SENT => sent(world, tribe, index, shaman, spell, at),
        stage::DONE => {
            tasks::let_go_task(world, tribe, index);
            tasks::end(&mut world.tribes[tribe.index()].computer.tasks[index]);
            hold(world, shaman, 0);
        }
        _ => {}
    }
}

/// Sent to the marker: once she may cast, she is sent on to it if she
/// stands about with nothing to do short of it, or else casts if it is
/// in reach, and is sent back to the middle of the tribe's land and let
/// go.
fn sent(
    world: &mut World,
    tribe: Tribe,
    index: usize,
    shaman: pop_world::ThingId,
    spell: u8,
    at: u16,
) {
    let Some(me) = world.things.get(shaman) else {
        return;
    };
    if !spells::may_cast(world, tribe, me) {
        return;
    }
    let idle = me.person.is_some_and(|person| huts::free(person.state));
    if idle && (shaman_spells::half_cell(me) ^ at) & 0xfefe != 0 {
        huts::tell(world, shaman, Order::Walk(corner(at)));
        return;
    }
    if !(shaman_spells::in_reach(world, me, at, spell)
        && spells::may_cast_more(world, tribe, spell))
    {
        return;
    }
    spells::computer_cast(world, tribe, spell, at);
    let middle = crate::to_build::middle(&world.tribes[tribe.index()].computer);
    huts::tell(world, shaman, Order::Walk(corner(middle)));
    hold(world, shaman, 0);
    world.tribes[tribe.index()].computer.tasks[index].stage = stage::DONE;
}
