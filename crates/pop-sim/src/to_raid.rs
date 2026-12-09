//! A computer player's task of kind `0xd` (`0x4c9340`), made by its raid
//! idea (`0x4e5c40`) with an enemy's building: one of its spies goes in
//! disguise to sabotage the building, and comes back to the middle of
//! the land.

use pop_world::{Order, PersonKind, ThingId, Tribe, World};

use crate::{build, tasks, to_war};

/// The kind of task.
pub(crate) const KIND: u8 = 0xd;

mod stage {
    pub const BEGIN: u16 = 0;
    pub const PICKING: u16 = 2;
    pub const PLANNING: u16 = 3;
    pub const PICKED: u16 = 4;
    pub const SENDING: u16 = 5;
    pub const DONE: u16 = 6;
}

mod field {
    /// The building to sabotage.
    pub const TARGET: usize = 0x00;
}

/// How the spy is picked (`0x4f7dc0`): see [`tasks::pick_one`].
const PICKED_AS: u32 = 7;

/// A step of the task. Past its first, it is over once the building is
/// gone, the task is given up, or the building has become the tribe's
/// own. By the stage:
///
/// * 0: the building it was made with is kept, and 3.
/// * 3: once it has the flag to gather with, 2.
/// * 2: the first of its spies that may be sent waits for it (state
///   14), the player waits 20, and 4; with none it is over.
/// * 4: on to 5.
/// * 5: those waiting disguise themselves as the building's tribe, go
///   to where one rests by it, sabotage it from its front and walk back
///   to the middle of the land, one order after another; the flag is
///   given up, they are let go, and it is over.
/// * 6: those it still has waiting are let go, and it ends.
pub(crate) fn step(world: &mut World, tribe: Tribe, index: usize) {
    let task = world.tribes[tribe.index()].computer.tasks[index];
    let target = ThingId(task.i32_at(field::TARGET) as u32);
    if task.stage != stage::BEGIN {
        let there = target.0 != 0 && world.things.get(target).is_some();
        let theirs = world.things.get(target).and_then(|it| it.tribe);
        if !there || task.flags & 2 != 0 || theirs == Some(tribe) {
            end(world, tribe, index);
            return;
        }
    }
    match task.stage {
        stage::BEGIN => {
            let task = &mut world.tribes[tribe.index()].computer.tasks[index];
            task.set_i32(field::TARGET, task.made_with[0] as i32);
            task.stage = stage::PLANNING;
            to_war::gather_then(world, tribe, index, stage::PICKING);
        }
        stage::PLANNING => to_war::gather_then(world, tribe, index, stage::PICKING),
        stage::PICKING => {
            let spies = Some([PersonKind::Spy, PersonKind::Spy]);
            let Some(spy) = tasks::pick_first(world, tribe, spies, None, PICKED_AS) else {
                world.tribes[tribe.index()].computer.tasks[index].stage = stage::DONE;
                return;
            };
            let computer = &mut world.tribes[tribe.index()].computer;
            computer.tasks[index].stage = stage::PICKED;
            computer.gathered_wait = 20;
            to_war::to_wait(world, spy);
        }
        stage::PICKED => {
            world.tribes[tribe.index()].computer.tasks[index].stage = stage::SENDING;
        }
        stage::SENDING => send(world, tribe, index, target),
        stage::DONE => end(world, tribe, index),
        _ => {}
    }
}

/// Gives those waiting their orders, and lets them go.
fn send(world: &mut World, tribe: Tribe, index: usize, target: ThingId) {
    let Some(building) = world.things.get(target) else {
        return;
    };
    let theirs = building.tribe.map_or(0, Tribe::index) as u8;
    let half_cell = |at: pop_world::WorldPos| to_war::half_cell(at) & 0xfefe;
    let by = build::building_yard(world, target).map_or(building.pos, |yard| yard);
    let front =
        build::building_front_and_yard(world, target).map_or(building.pos, |(front, _)| front);
    let middle = crate::to_build::middle(&world.tribes[tribe.index()].computer);
    let orders = [
        Order::Disguise(theirs),
        Order::LayWood(tasks::place(half_cell(by))),
        Order::Sabotage(tasks::place(half_cell(front))),
        Order::Walk(tasks::place(middle)),
    ];
    tasks::send(world, tribe, &orders, None);
    tasks::done_gathering(&mut world.tribes[tribe.index()].computer, index);
    tasks::let_go(world, tribe, None);
    world.tribes[tribe.index()].computer.tasks[index].stage = stage::DONE;
}

/// Lets go of those it still has waiting, and ends.
fn end(world: &mut World, tribe: Tribe, index: usize) {
    tasks::let_go_task(world, tribe, index);
    tasks::end(&mut world.tribes[tribe.index()].computer.tasks[index]);
}
