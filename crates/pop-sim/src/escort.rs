//! Those who follow a tribe's shaman, looked over after the things'
//! turns (`0x4f0460`).
//!
//! The tribe counts those told to follow her (order kind `0x1e`), and
//! as well every preacher told to preach from a building (kind `0x1f`),
//! as the order is begun (`0x432df0`). Once the count has changed, the
//! tribe's people are counted anew, those following her only; finding
//! none, the shaman draws a new speed for walking. (Following her, kind
//! `0x1e`, is not ported, nor what those following her do.)

use pop_world::{PersonKind, World};

pub(crate) fn turn(world: &mut World) {
    for index in 0..world.tribes.len() {
        let state = &world.tribes[index];
        if !state.in_play || state.followers == 0 || !state.followers_changed {
            continue;
        }
        let Some(shaman) = state.shaman else {
            continue;
        };
        if world.things.get(shaman).is_none() {
            continue;
        }
        let state = &mut world.tribes[index];
        state.followers_changed = false;
        // Nobody follows her with an order of the kind (none is given
        // one in ours).
        state.followers = 0;
        let Some(thing) = world.things.get(shaman) else {
            continue;
        };
        if thing.motion.is_none_or(|motion| motion.speed == 0) {
            continue;
        }
        let bloodlust = thing.person.is_some_and(|person| person.bloodlust != 0);
        let speed = world
            .rules
            .roll_speed_for(PersonKind::Shaman, bloodlust, &mut world.random);
        if let Some(motion) = world
            .things
            .get_mut(shaman)
            .and_then(|thing| thing.motion.as_mut())
        {
            motion.speed = speed;
        }
    }
}
