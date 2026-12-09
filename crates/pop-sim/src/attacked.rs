//! A computer player answering an attack on its land (the end of
//! `0x4615f0`): once something of its was hit there
//! ([`flags::ATTACKED`], which a firewarrior's shot sets), it sends four
//! firewarriors to a free cell about the place, the one nearest the
//! shot's, unless it already has them there or is sending people
//! somewhere.

use pop_world::computer::{TO_MARKERS, flags};
use pop_world::{PersonKind, ThingClass, Tribe, World};

use crate::rings;
use crate::to_hut::apart;

/// How many firewarriors it sends.
const SENT: u8 = 4;

/// With this many firewarriors of its about the place it sends none.
const ENOUGH: usize = 5;

/// How far about the place it counts them, in cells each way.
const ABOUT: u8 = 4;

/// How many cells about the place it looks at for one to send them to:
/// the square rings out to 4 cells (`0x4f1bb0` with 5).
const LOOKED_AT: u32 = 4 * 5 * 4;

/// A task of kind 8 (after an enemy found on the land) as near as this
/// to the place, by [`apart`], keeps the player from answering yet
/// (`0x4f3fa0`).
const NEAR: i32 = 0x19;

/// Kind 8's half cell, in its record.
const FOUND_AT: usize = 0x10;

/// Answers an attack on the player's land, if it was attacked.
pub(crate) fn turn(world: &mut World, tribe: Tribe) {
    let computer = &world.tribes[tribe.index()].computer;
    if computer.flags & flags::ATTACKED == 0 {
        return;
    }
    let (hit, shot) = computer.attacked;
    // Not while it is after an enemy found near there.
    let after = computer.tasks.iter().any(|task| {
        task.in_use() && task.kind == 8 && apart(hit, task.i16_at(FOUND_AT) as u16) <= NEAR
    });
    if after {
        return;
    }
    let sending = computer
        .tasks
        .iter()
        .any(|task| task.in_use() && task.kind == TO_MARKERS);
    if sending || firewarriors_about(world, tribe, hit) >= ENOUGH {
        world.tribes[tribe.index()].computer.flags &= !flags::ATTACKED;
        return;
    }
    let to = free_cell_about(world, hit, shot).unwrap_or(hit);
    let computer = &mut world.tribes[tribe.index()].computer;
    // With no task free it tries again next turn.
    let Some(task) = computer.tasks.iter_mut().find(|task| !task.in_use()) else {
        return;
    };
    computer.flags &= !flags::ATTACKED;
    crate::tasks::firewarriors_to(task, to, SENT);
}

/// How many firewarriors of the tribe stand in the cells about a half
/// cell, [`ABOUT`] each way (`0x4f5400`).
fn firewarriors_about(world: &World, tribe: Tribe, at: u16) -> usize {
    let side = ABOUT * 2 + 1;
    let x0 = (at as u8).wrapping_sub(ABOUT * 2);
    let z0 = ((at >> 8) as u8).wrapping_sub(ABOUT * 2);
    let mut count = 0;
    for row in 0..side {
        let z = z0.wrapping_add(row * 2);
        for column in 0..side {
            let x = x0.wrapping_add(column * 2);
            count += world
                .things
                .in_cell((x >> 1) as usize, (z >> 1) as usize)
                .filter_map(|id| world.things.get(id))
                .filter(|thing| {
                    thing.class == ThingClass::Person(PersonKind::Firewarrior)
                        && thing.tribe == Some(tribe)
                })
                .count();
        }
    }
    count
}

/// Of the cells in the square rings about a half cell, the one free to
/// rest in nearest another (`0x4f1bb0`), the first of those as near.
fn free_cell_about(world: &World, at: u16, near: u16) -> Option<u16> {
    let mut best: Option<(i32, u16)> = None;
    for index in 0..LOOKED_AT {
        let (dx, dz) = rings::square(index);
        let x = (at as u8).wrapping_add((dx * 2) as u8);
        let z = ((at >> 8) as u8).wrapping_add((dz * 2) as u8);
        let cell = (z as u16) << 8 | x as u16;
        if !crate::followers::free_to_rest(world, crate::tasks::middle_of(cell)) {
            continue;
        }
        let far = apart(cell & 0xfefe, near);
        if best.is_none_or(|(least, _)| far < least) {
            best = Some((far, cell));
        }
    }
    best.map(|(_, cell)| cell)
}
