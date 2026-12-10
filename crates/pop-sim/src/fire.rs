//! Fire: scenery set alight, and the fire it makes.
//!
//! A builder clearing the ground pulls up a plant, which sets it alight
//! (scenery state 5). The plant makes a fire where it stands, a thing of
//! its own (scenery model 10, state 3), and burns away. The fire sends
//! up smoke every turn until it goes out, and leaves a mark on the
//! ground. `docs/original-engine.md` has the details under "Fire".

use pop_world::thing::effect;
use pop_world::{
    Burning, Drift, Effect, Flame, SceneryKind, State, Thing, ThingClass, ThingId, Tribe, World,
    WorldPos,
};

use crate::build;
use crate::motion::bearing;
use crate::wood;

/// Turns a thing set alight burns for, and a fire burns.
const BURNS_FOR: i16 = 0x4c;
/// What a burning thing loses of its wood every turn, as long as it has
/// at least so much.
const BURNS_AWAY: i16 = 4;
const LEAST_TO_BURN: i16 = 8;
/// From this many turns before it goes out a fire dies down, and with so
/// many left it leaves its mark.
const DYING_DOWN: i16 = 0x1c;
const MARKS_AT: i16 = 4;
/// A fire turns to the player on every so many turns.
const TURNS_EVERY: u8 = 8;
/// How far from a fire, either way along x and z, its smoke may rise,
/// and how far above it.
const SMOKE_SPREAD: u32 = 0x3f;
const SMOKE_HEIGHT: i16 = 0x6e;
/// How long a puff of smoke rises for before it fades.
const SMOKE_LIFE: i16 = 4;
/// How many turns a fire has left once the land under it is gone.
const OUT_AT_SEA: i16 = 10;
/// How long the mark is there, at the least and less one more than
/// what may be added by a draw.
const MARK_LIFE: i16 = 0x60;
const MARK_LIFE_SPREAD: u32 = 0x3f;

/// Sets a thing alight (`0x4a7b60`, scenery state 5 on `0x4a6210`): only
/// one that has wood, is not a fire and is not burning already. It is put
/// on the ground.
pub(crate) fn set_alight(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    let Some(timber) = thing.timber.as_mut() else {
        return;
    };
    if timber.burning.is_some() {
        return;
    }
    timber.burning = Some(Burning {
        left: BURNS_FOR,
        lit: false,
    });
    thing.height = world.land.height_at(thing.pos);
}

/// A turn of a thing that burns (`0x4a7bd0`): on its first it makes its
/// fire, and after that it loses some of its wood every turn until it
/// is gone. One with too little wood to lose burns until its time is up.
///
/// (Ground that changes under it puts it back on the ground; the
/// original then has one no longer on land sink, scenery state 2, which
/// is not ported. Nor is a thing that is kept once it has burnt, bit 2
/// of `0x90`, which nothing ported sets.)
pub(crate) fn burn(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let at = thing.pos;
    let Some(timber) = thing.timber else {
        return;
    };
    let Some(mut burning) = timber.burning else {
        return;
    };
    if !burning.lit {
        burning.lit = true;
        set(world, id, burning);
        light(world, at);
        return;
    }
    burning.left -= 1;
    set(world, id, burning);
    if burning.left < 0 {
        world.things.remove(id);
        return;
    }
    // (The original asks the flags of the model whether it has wood,
    // bits 1 and 4; all that burns here has.)
    if timber.wood >= LEAST_TO_BURN {
        wood::change(world, id, -BURNS_AWAY);
    }
    if let Some(thing) = world.things.get_mut(id)
        && let Some(timber) = thing.timber.as_mut()
        && timber.shaken
    {
        timber.shaken = false;
        thing.height = world.land.height_at(thing.pos);
    }
}

fn set(world: &mut World, id: ThingId, burning: Burning) {
    if let Some(timber) = world
        .things
        .get_mut(id)
        .and_then(|thing| thing.timber.as_mut())
    {
        timber.burning = Some(burning);
    }
}

/// Makes a fire at a place (`0x4a6b20`), as what burns there asks for
/// it: one that is not moved to the middle of its cell and that leaves a
/// mark.
fn light(world: &mut World, at: pop_world::WorldPos) {
    let height = world.land.height_at(at);
    let class = ThingClass::Scenery(SceneryKind::Fire);
    if let Some(fire) = world.things.make(class, None, at) {
        fire.height = height;
        fire.flame = Some(Flame {
            left: BURNS_FOR,
            shaken: false,
            marks: true,
            smokes: true,
        });
    }
}

/// Starts a fire at a place that burns for so many turns (made as any
/// thing is, `0x4ed8a0`, and its time set by `0x4a8c60`), as Lightning,
/// Firestorm and a burning building do: one of no tribe that sends up
/// smoke if it `smokes` and leaves a mark if it `marks`. One handed
/// nothing, as Lightning's, is moved to the middle of its cell, at the
/// height of the ground where it was.
pub(crate) fn start(
    world: &mut World,
    at: pop_world::WorldPos,
    burns_for: i16,
    smokes: bool,
    to_middle: bool,
    marks: bool,
) -> Option<ThingId> {
    let height = world.land.height_at(at);
    let at = if to_middle {
        crate::people::cell_middle(at)
    } else {
        at
    };
    let class = ThingClass::Scenery(SceneryKind::Fire);
    let fire = world.things.make(class, None, at)?;
    fire.height = height;
    fire.flame = Some(Flame {
        left: burns_for,
        shaken: false,
        marks,
        smokes,
    });
    Some(fire.id)
}

/// The sound of a fire as it burns, and how it is played.
const CRACKLES: u16 = 6;
const CRACKLES_FLAGS: u16 = 0x40;

/// A fire's turn (`0x4a7170`): it turns to the player, counts down to
/// going out, sends up smoke and, near its end, leaves its mark. Three
/// draws a turn, for the smoke, and one for the mark.
///
/// Ground that changes under it puts it back on the ground first, and
/// one no longer on land then has 10 turns left. (How big it is, `0x68`,
/// grows and then shrinks, which is only seen.)
pub(crate) fn flame_turn(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    // It crackles all the while it burns (`0x4a7170`).
    let thing = thing.clone();
    crate::sounds::going_on(world, &thing, CRACKLES, CRACKLES_FLAGS);
    let (at, mut height, tribe, age) = (thing.pos, thing.height, thing.tribe, thing.age);
    let Some(mut flame) = thing.flame else {
        return;
    };
    if std::mem::take(&mut flame.shaken) {
        height = world.land.height_at(at);
        if let Some(thing) = world.things.get_mut(id) {
            thing.height = height;
        }
        if !world.land.is_ground(at) {
            flame.left = OUT_AT_SEA;
        }
    }
    if age.is_multiple_of(TURNS_EVERY) {
        let player = build::the_player(world, Tribe::Blue);
        let (dx, dz) = at.delta_to(player);
        if let Some(thing) = world.things.get_mut(id) {
            thing.angle = bearing(dx, dz) & 0x7ff;
        }
    }
    let (mut marks, mut out) = (false, false);
    if flame.left != 0 {
        flame.left -= 1;
        if flame.left <= DYING_DOWN {
            marks = flame.left == MARKS_AT;
            out = flame.left == 0;
        }
    }
    if let Some(thing) = world.things.get_mut(id) {
        thing.flame = Some(flame);
    }
    if flame.smokes {
        smoke(world, at, height);
    }
    if marks && flame.marks {
        let ground = world.land.height_at(at);
        mark(world, tribe, at, ground);
    }
    if out {
        world.things.remove(id);
    }
}

/// Leaves a mark on the ground (effect 76, set up at `0x5119d0`, its
/// turns `0x50be00`), no lower than `ground`. It is only seen, but how
/// long it is there is drawn.
pub(crate) fn mark(
    world: &mut World,
    tribe: Option<Tribe>,
    at: WorldPos,
    ground: i16,
) -> Option<ThingId> {
    let class = ThingClass::Marker(7, effect::MARK);
    let mark = world.things.make(class, tribe, at)?;
    mark.height = mark.height.max(ground);
    let id = mark.id;
    let life = (world.random.next() & MARK_LIFE_SPREAD) as i16 + MARK_LIFE;
    let mark = world.things.get_mut(id)?;
    mark.effect = Some(Effect::Mark {
        life,
        shaken: false,
    });
    Some(id)
}

/// A puff of smoke rising from somewhere near a fire, if there is a slot
/// for it: two draws for where, and one for how fast it rises.
fn smoke(world: &mut World, at: pop_world::WorldPos, height: i16) {
    let dx = (world.random.next() & SMOKE_SPREAD) as i32 - 0x20;
    let dz = (world.random.next() & SMOKE_SPREAD) as i32 - 0x20;
    let to = at.offset(dx, dz);
    let ground = world.land.height_at(to);
    let class = ThingClass::Marker(7, effect::DEBRIS);
    let Some(puff) = world.things.make(class, None, to) else {
        return;
    };
    puff.height = (height + SMOKE_HEIGHT).max(ground);
    let id = puff.id;
    let speed = (world.random.next() & 0x1f) as i32 + 4;
    if let Some(puff) = world.things.get_mut(id) {
        puff.effect = Some(Effect::Particle {
            yaw: 0,
            pitch: 0,
            speed,
            life: SMOKE_LIFE,
            fading: false,
            drift: Drift::default(),
        });
    }
}

/// Whether a thing is on fire.
pub(crate) fn burning(thing: &Thing) -> bool {
    thing.timber.is_some_and(|timber| timber.burning.is_some())
}

/// How long one on fire runs about, how fast, and how long it is kept
/// burning (set up at `0x4d8fc0`).
const BURNING_TURNS: i16 = 0x46;
const BURNING_SPEED: i32 = 0x6e;
const KEPT_BURNING: u8 = 4;

/// Going into state 31, on fire (`0x4d8fc0`): as one stung, it runs off a
/// way drawn from the game's seed and gives up the route it was walking,
/// for 70 turns. (One with flag `0x800` at `0x10` is removed instead: not
/// understood, not ported.)
pub(crate) fn catch_fire(world: &mut World, thing: &mut Thing) {
    let angle = (world.random.next() & 0x7ff) as i32;
    crate::routes::give_up(&mut world.routes, thing);
    if let Some(person) = thing.person.as_mut() {
        person.countdown = BURNING_TURNS;
    }
    if let Some(motion) = thing.motion.as_mut() {
        motion.speed = BURNING_SPEED;
        crate::people::face(motion, angle);
    }
}

/// The sound of one on fire, or stung.
pub(crate) const ON_FIRE: u16 = 0x51;

/// A turn of one on fire (state 31, `0x4d9080`). It is heard (sound
/// `0x51`, while it is not sounding). Every eighth turn of its own it
/// runs off another way drawn from the game's seed, giving up its
/// route. It is kept burning, and loses a 32nd of the life its kind is
/// made with. When its time is up it is back in its kind's default
/// state, meaning to rest in the middle of the cell it is in. (A building
/// there, `0x4044b0`, or a shield, flag 8 of `0x16`, are not ported.)
pub(crate) fn on_fire(world: &mut World, thing: &mut Thing) -> Option<State> {
    let ThingClass::Person(kind) = thing.class else {
        return None;
    };
    crate::sounds::going_on(world, thing, ON_FIRE, 0);
    if thing.age & 7 == 0 {
        let angle = (world.random.next() & 0x7ff) as i32;
        crate::routes::give_up(&mut world.routes, thing);
        if let Some(motion) = thing.motion.as_mut() {
            crate::people::face(motion, angle);
        }
    }
    let mut loses = (world.rules.life[kind as usize] >> 5) as i16;
    let person = thing.person.as_mut()?;
    // In a bloodlust it loses less (`0x5aa5b0`).
    if person.bloodlust != 0 {
        loses >>= world.rules.bloodlust_health;
    }
    person.burning = KEPT_BURNING;
    person.life = person.life.wrapping_sub(loses);
    person.countdown -= 1;
    if person.countdown >= 0 {
        return None;
    }
    person.rest = WorldPos::new(
        (thing.pos.x & 0xfe00) + 0x100,
        (thing.pos.z & 0xfe00) + 0x100,
    );
    person.spot_slot = 0;
    person.spot_sharers = 0;
    Some(crate::people::default_state(world, kind))
}
