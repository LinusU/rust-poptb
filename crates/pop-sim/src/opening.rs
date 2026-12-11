//! The opening phase a game of several players may begin with.
//!
//! The shamans are taken away, and each tribe's site goes to where hers
//! stood, with its stones about it. Each spell has a few charges given
//! for the time, the ones that shape land, and no mana buys more. Then
//! the shamans appear at their sites and what the tribes held comes back.
//! See "The opening phase" in `docs/original-engine.md`.

use pop_world::{PersonKind, SITE_STONES, Tribe, World};

use crate::{effects, people, site, spells};

/// The turns that make a second, by which the phase's end is looked for
/// (`0x41c6d0`): it is over once less than one is left.
const A_SECOND: u32 = 12;
/// The spell models whose charges are changed for the phase, counting the
/// 0 that is none.
const MODELS: usize = 31;

/// Begins the phase, before the first turn (`0x41c140`).
pub fn begin(world: &mut World) {
    world.opening = Some(world.tick as u32 + world.rules.opening_turns);
    for tribe in Tribe::ALL {
        if !world.tribes[tribe.index()].in_play {
            continue;
        }
        let old = world.tribes[tribe.index()].site;
        site::mark(&mut world.land, old, None);
        let mut at = old;
        if let Some(shaman) = spells::shaman(world, tribe) {
            at = world.things.get(shaman).map_or(old, |thing| thing.pos);
            world.things.remove(shaman);
            world.tribes[tribe.index()].shaman = None;
        }
        for index in 0..SITE_STONES {
            if let Some(stone) = world.tribes[tribe.index()].stones[index].take() {
                world.things.remove(stone);
            }
        }
        let height = site::raised_lie_of_land(&world.land, at);
        let state = &mut world.tribes[tribe.index()];
        state.levelling = false;
        state.site = at;
        state.lie_of_land = height;
        let height = effects::level_height(height as i32);
        effects::start_levelling(world, tribe, at, height);
        site::mark(&mut world.land, at, Some(tribe));
        site::stand_stones(world, tribe);
        let given = world.rules.opening_charges;
        let state = &mut world.tribes[tribe.index()];
        state.kept_charges = state.charges;
        for (held, &given) in state.charges.iter_mut().zip(&given).take(MODELS).skip(1) {
            *held = *held & 0xf0 | given.min(0xf);
        }
    }
}

/// At the end of a turn, once the phase has run its time, ends it
/// (`0x41c6d0`, `0x41c520`).
pub fn turn(world: &mut World) {
    let Some(end) = world.opening else {
        return;
    };
    if end.wrapping_sub(world.tick as u32 + 1) / A_SECOND != 0 {
        return;
    }
    for tribe in Tribe::ALL {
        if !world.tribes[tribe.index()].in_play {
            continue;
        }
        if let Some(shaman) = spells::shaman(world, tribe) {
            world.things.remove(shaman);
        }
        let site = world.tribes[tribe.index()].site;
        let shaman = people::make(world, PersonKind::Shaman, tribe, site, 0);
        let state = &mut world.tribes[tribe.index()];
        state.shaman = shaman;
        state.levelling = false;
        let height = state.site_height;
        effects::start_converting(world, tribe, site, height);
        let state = &mut world.tribes[tribe.index()];
        let kept = state.kept_charges;
        state.charges[1..MODELS].copy_from_slice(&kept[1..MODELS]);
    }
    world.opening = None;
}
