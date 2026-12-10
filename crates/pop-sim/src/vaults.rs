//! Vaults of knowledge (building model 18): how a shaman prays at one
//! until it opens and empties it (order kind 33), and how one emptied
//! sinks into the ground (state 5). See "A vault of knowledge" in
//! `docs/original-engine.md`.

use pop_world::thing::vault::{EMPTIED, OPEN, SHUT, TURNING};
use pop_world::trigger::SET_OFF;
use pop_world::{Aim, BuildingKind, Entering, Thing, ThingClass, ThingId, Vault, World, WorldPos};

use crate::queue::moved;

/// Near enough a place to be there, along both axes.
const THERE: i32 = 0xc;

/// Turns it takes to open, to kneel, to rise, and to close.
const OPENING: i16 = 0x28;
const KNEELING: i16 = 0x18;
const RISING: i16 = 0x18;
const CLOSING: i16 = 0x28;

/// Emptied, the turns before it shows itself emptied: from the shaman
/// who emptied it, and then before it sinks.
const SHOWS_EMPTIED: u8 = 0x28;
const STANDS_EMPTIED: u8 = 0x40;

/// How far an emptied vault goes down a turn, and how deep it goes
/// before it is gone.
const SINKS: i16 = 6;
const DEEPEST: i16 = -799;

/// How far from the vault's yard the shaman goes when she is done.
const AWAY: i32 = 0x400;

/// The stages of praying at a vault (`0x2d`).
mod stage {
    pub const BEGUN: u8 = 0;
    pub const TO_THE_YARD: u8 = 1;
    pub const PRAYING: u8 = 2;
    pub const OPENING: u8 = 3;
    pub const TO_THE_FRONT: u8 = 4;
    pub const KNEELING: u8 = 5;
    pub const RISING: u8 = 6;
    pub const BACK: u8 = 7;
    pub const CLOSING: u8 = 8;
    pub const AWAY: u8 = 9;
}

/// A turn under an order to pray at a vault of knowledge (kind 33,
/// `0x43c7a0`). Whether it is done.
///
/// * It keeps the vault at `0x89`, and is done once that is gone.
/// * Going to the vault, it first goes by its route to the vault's yard
///   and is to rest there (by the yard of the building it stands in, if
///   any); the vault learns the trigger in its cell. In a vault's cell
///   already, it goes to its front if the trigger there is near enough,
///   or with none it goes back to the yard; elsewhere, with no trigger,
///   it is done. At the yard it waits there, or goes to the front if the
///   vault is open or opening.
/// * Waiting, it stops, faces the vault's front and prays, until the
///   trigger is near enough; away from the yard it goes there again.
/// * Then the vault opens: it turns to open for 40 turns, and is open.
/// * It goes straight to the front, and may step into the vault's cells;
///   there it kneels for 24 turns, and sets off the trigger in the
///   vault's cell; it rises for 24 turns.
/// * It goes straight back to the yard, keeping out of the vault's
///   cells, and there it stops and faces the front: the vault is emptied
///   and turns to close, for 40 turns.
/// * It goes straight to a place 1024 out from the yard, at a quarter
///   turn on from the way the vault faces, and is to rest there; there it
///   is done.
///
/// Each turn, before all that, a vault opening or open while the shaman
/// goes to it, waits, or leaves it turns to close, and one closing or
/// emptied while she opens it, goes to it or kneels turns to open. Done,
/// a vault with no trigger in its cell, neither coming down nor emptied
/// already, is emptied, and one not shown emptied turns to close.
///
/// (From the front to the yard the shaman is not picked, and the player
/// cannot pick her, `0x4458d0` and flags `0x80` of `0x10`, `0x10000` of
/// `0x0c`: not kept. Sounds as it opens and closes: not ported.)
pub(crate) fn pray(world: &mut World, thing: &mut Thing) -> bool {
    let Some(person) = thing.person.as_mut() else {
        return true;
    };
    if person.stage == stage::BEGUN {
        person.stage = stage::TO_THE_YARD;
        person.work = person.target;
    }
    let vault = person.work.filter(|&vault| {
        world
            .things
            .get(vault)
            .is_some_and(|it| it.building.is_some())
    });
    let Some(vault) = vault else {
        return true;
    };
    let mut done = false;
    if stage_now(thing) == stage::TO_THE_YARD {
        if entered(thing) {
            set_entered(thing, false);
            if let Some(motion) = thing.motion.as_mut() {
                motion.turns_at_once = true;
            }
            let yard = crate::build::building_yard(world, vault).unwrap_or(thing.pos);
            crate::people::go_to(world, thing, yard);
            crate::fights::walk(world, thing);
            crate::spells::rest_here(thing, by_the_yard(world, yard));
            let trigger = trigger_in_cell(world, vault);
            if trigger.is_some() {
                set(world, vault, |record| record.trigger = trigger);
            }
            let next = if in_a_vault(world, thing) {
                match trigger {
                    Some(trigger) if near_enough(world, trigger) => stage::TO_THE_FRONT,
                    Some(_) => stage::BEGUN,
                    None => stage::BACK,
                }
            } else {
                done = trigger.is_none();
                stage::BEGUN
            };
            if next != stage::BEGUN {
                to_stage(thing, next);
            }
        }
        if stage_now(thing) == stage::TO_THE_YARD && at_goal(thing) {
            let open = record(world, vault).is_some_and(|record| record.to == OPEN);
            to_stage(
                thing,
                if open {
                    stage::TO_THE_FRONT
                } else {
                    stage::PRAYING
                },
            );
        }
    }
    let now = stage_now(thing);
    if (stage::TO_THE_FRONT..=stage::CLOSING).contains(&now) {
        thing.selected = false;
    }
    let to = record(world, vault).map_or(0, |record| record.to);
    if (stage::OPENING..=stage::BACK).contains(&now) || !(1..=9).contains(&now) {
        if to == EMPTIED {
            turn(world, vault, EMPTIED, OPEN);
        }
    } else if to == OPEN {
        turn(world, vault, OPEN, EMPTIED);
    }
    if !done {
        done = step(world, thing, vault);
    }
    if !done {
        return false;
    }
    if trigger_in_cell(world, vault).is_none()
        && let Some(record) = world
            .things
            .get_mut(vault)
            .and_then(|it| it.building.as_mut())
        && record.coming_down.is_none()
        && let Some(state) = record.vault.as_mut()
        && state.emptied.is_none()
    {
        state.emptied = Some(0);
    }
    if record(world, vault).is_some_and(|record| record.model != EMPTIED) {
        turn(world, vault, OPEN, EMPTIED);
    }
    true
}

/// The stages after the first. Whether it is done.
fn step(world: &mut World, thing: &mut Thing, vault: ThingId) -> bool {
    match stage_now(thing) {
        stage::PRAYING..=stage::KNEELING => {
            let trigger = record(world, vault)
                .and_then(|record| record.trigger)
                .filter(|&trigger| world.things.get(trigger).is_some());
            let Some(trigger) = trigger else {
                return true;
            };
            match stage_now(thing) {
                stage::PRAYING => {
                    if entered(thing) {
                        set_entered(thing, false);
                        if let Some(motion) = thing.motion.as_mut() {
                            motion.speed = 0;
                        }
                        face_front(world, thing, vault);
                    }
                    if let (ThingClass::Person(kind), Some(person)) =
                        (thing.class, thing.person.as_mut())
                    {
                        person.anim = crate::heads::praying(kind).0;
                    }
                    if !at_goal(thing) {
                        to_stage(thing, stage::TO_THE_YARD);
                    } else if near_enough(world, trigger) {
                        to_stage(thing, stage::OPENING);
                    }
                }
                stage::OPENING => {
                    if entered(thing) {
                        set_entered(thing, false);
                        set_countdown(thing, OPENING);
                        heard(world, vault);
                        turn(world, vault, SHUT, OPEN);
                    }
                    if counted_down(thing) {
                        to_stage(thing, stage::TO_THE_FRONT);
                        set(world, vault, |record| record.model = OPEN);
                    }
                }
                stage::TO_THE_FRONT => {
                    if entered(thing) {
                        set_entered(thing, false);
                        let front = crate::build::building_front_and_yard(world, vault)
                            .map_or(thing.pos, |(front, _)| front);
                        if let Some(motion) = thing.motion.as_mut() {
                            motion.entering = Entering::Finished;
                        }
                        crate::build::go_straight(world, thing, front);
                        crate::fights::walk(world, thing);
                    }
                    if at_goal(thing) {
                        to_stage(thing, stage::KNEELING);
                    }
                }
                _ => {
                    if entered(thing) {
                        set_entered(thing, false);
                        set_countdown(thing, KNEELING);
                    }
                    if counted_down(thing) {
                        set_off(world, vault);
                        to_stage(thing, stage::RISING);
                    }
                }
            }
        }
        stage::RISING => {
            if entered(thing) {
                set_entered(thing, false);
                set_countdown(thing, RISING);
            }
            if counted_down(thing) {
                to_stage(thing, stage::BACK);
            }
        }
        stage::BACK => {
            if entered(thing) {
                set_entered(thing, false);
                let yard = crate::build::building_yard(world, vault).unwrap_or(thing.pos);
                if let Some(motion) = thing.motion.as_mut() {
                    motion.entering = Entering::No;
                }
                crate::build::go_straight(world, thing, yard);
                crate::fights::walk(world, thing);
            }
            if at_goal(thing) {
                to_stage(thing, stage::CLOSING);
            }
        }
        stage::CLOSING => {
            if entered(thing) {
                set_entered(thing, false);
                crate::fights::stop(thing);
                face_front(world, thing, vault);
                set_countdown(thing, CLOSING);
                heard(world, vault);
                turn(world, vault, OPEN, EMPTIED);
                set(world, vault, |record| record.emptied = Some(SHOWS_EMPTIED));
            }
            if counted_down(thing) {
                to_stage(thing, stage::AWAY);
            }
        }
        stage::AWAY => {
            if entered(thing) {
                set_entered(thing, false);
                crate::fights::walk(world, thing);
                let yard = crate::build::building_yard(world, vault).unwrap_or(thing.pos);
                let angle = world.things.get(vault).map_or(0, |it| it.angle);
                let away = moved(yard, (angle + 0x400) & 0x7ff, AWAY);
                crate::spells::rest_here(thing, by_the_yard(world, away));
                crate::build::go_straight(world, thing, away);
            }
            return at_goal(thing);
        }
        _ => {}
    }
    false
}

/// A turn of an emptied vault (state 5, `0x407060`). Until it shows
/// itself emptied it counts down, and then shows so; it stands so 64
/// turns, and then it sinks, 6 a turn, until it is 800 below the sea,
/// and is gone as a building pulled down is.
///
/// It is heard sinking every 32nd turn of its own (sound `0x9f`). (As
/// it begins to, `0x40baf0` and `0x89ce61`: not ported.)
pub(crate) fn emptied_turn(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    let Some(record) = thing
        .building
        .as_mut()
        .and_then(|record| record.vault.as_mut())
    else {
        return;
    };
    let left = record.emptied.unwrap_or(0);
    if record.model != EMPTIED {
        let left = left.wrapping_sub(1);
        record.emptied = Some(left);
        if (left as i8) < 1 {
            record.emptied = Some(STANDS_EMPTIED);
            record.model = EMPTIED;
        }
        return;
    }
    if left != 0 {
        let left = left - 1;
        record.emptied = Some(left);
        if left == 0 {
            record.sinking = true;
        }
        return;
    }
    let (pos, heard) = (thing.pos, thing.age & 0x1f == 0);
    thing.height -= SINKS;
    let deep = thing.height < DEEPEST;
    if heard {
        crate::sounds::at(world, pos, MOVING);
    }
    if !deep {
        return;
    }
    crate::downfall::remove(world, id);
}

/// The sound of a vault moving: opening, closing, or sinking.
pub(crate) const MOVING: u16 = 0x9f;

/// A vault is heard as it opens and as it closes (`0x43c7a0`).
fn heard(world: &mut World, vault: ThingId) {
    if let Some(at) = world.things.get(vault).map(|it| it.pos) {
        crate::sounds::at(world, at, MOVING);
    }
}

/// What a vault keeps besides, if it is one.
fn record(world: &World, vault: ThingId) -> Option<Vault> {
    world.things.get(vault)?.building?.vault
}

fn set(world: &mut World, vault: ThingId, change: impl FnOnce(&mut Vault)) {
    if let Some(record) = world
        .things
        .get_mut(vault)
        .and_then(|it| it.building.as_mut())
        .and_then(|record| record.vault.as_mut())
    {
        change(record);
    }
}

/// A vault turns from one model to another (`0x4f14b0`, over 40 frames
/// as it is drawn).
fn turn(world: &mut World, vault: ThingId, from: u16, to: u16) {
    set(world, vault, |record| {
        record.model = TURNING;
        record.from = from;
        record.to = to;
    });
}

/// The trigger in a thing's cell, the first on its list (`0x508f70`).
pub(crate) fn trigger_in_cell(world: &World, id: ThingId) -> Option<ThingId> {
    let (cx, cz) = world.things.get(id)?.pos.cell();
    world.things.in_cell(cx, cz).find(|&there| {
        world
            .things
            .get(there)
            .is_some_and(|thing| thing.class == ThingClass::Marker(6, 6))
    })
}

/// Sets off the trigger in a vault's cell (`0x4fbf40`).
fn set_off(world: &mut World, vault: ThingId) {
    if let Some(record) = trigger_in_cell(world, vault)
        .and_then(|trigger| world.things.get_mut(trigger))
        .and_then(|it| it.trigger.as_mut())
    {
        record.flags |= SET_OFF;
    }
}

/// Whether a trigger has come as near as it needs to.
fn near_enough(world: &World, trigger: ThingId) -> bool {
    world
        .things
        .get(trigger)
        .and_then(|it| it.trigger)
        .is_some_and(|record| record.needed <= record.tally)
}

/// Whether a person stands in a vault's cells (`0x40a3f0`).
fn in_a_vault(world: &World, thing: &Thing) -> bool {
    let (cx, cz) = thing.pos.cell();
    world
        .land
        .built(cx as i32, cz as i32)
        .and_then(|built| world.things.get(built.building))
        .is_some_and(|it| it.class == ThingClass::Building(BuildingKind::VaultOfKnowledge))
}

/// Where one rests that goes to a place: by the yard of the building
/// there, if any.
fn by_the_yard(world: &World, at: WorldPos) -> WorldPos {
    let (cx, cz) = at.cell();
    world
        .land
        .built(cx as i32, cz as i32)
        .and_then(|built| crate::build::building_yard(world, built.building))
        .unwrap_or(at)
}

/// Has a person face a building's front there and then, its route given
/// up (`0x40a980`).
fn face_front(world: &mut World, thing: &mut Thing, building: ThingId) {
    let Some((front, _)) = crate::build::building_front_and_yard(world, building) else {
        return;
    };
    let (dx, dz) = thing.pos.delta_to(front);
    let angle = crate::motion::bearing(dx, dz) & 0x7ff;
    crate::routes::give_up(&mut world.routes, thing);
    if let Some(motion) = thing.motion.as_mut() {
        motion.heading = angle;
        motion.aim = Aim::Facing(angle);
        motion.re_aim = true;
        thing.angle = if motion.faces_backwards {
            (angle + 0x400) & 0x7ff
        } else {
            angle
        };
    }
}

/// Whether it is within 12 of where it goes, along both axes.
fn at_goal(thing: &Thing) -> bool {
    let Some(person) = thing.person else {
        return false;
    };
    let along = |a: u16, b: u16| (a as i16 as i32 - b as i16 as i32).abs();
    along(person.goal.x, thing.pos.x) < THERE && along(person.goal.z, thing.pos.z) < THERE
}

fn stage_now(thing: &Thing) -> u8 {
    thing.person.map_or(0, |person| person.stage)
}

fn entered(thing: &Thing) -> bool {
    thing.person.is_some_and(|person| person.entered)
}

fn set_entered(thing: &mut Thing, entered: bool) {
    if let Some(person) = thing.person.as_mut() {
        person.entered = entered;
    }
}

fn to_stage(thing: &mut Thing, to: u8) {
    if let Some(person) = thing.person.as_mut() {
        person.stage = to;
        person.entered = true;
    }
}

fn set_countdown(thing: &mut Thing, turns: i16) {
    if let Some(person) = thing.person.as_mut() {
        person.countdown = turns;
    }
}

/// Counts down a turn; whether that was the last.
fn counted_down(thing: &mut Thing) -> bool {
    thing.person.as_mut().is_some_and(|person| {
        person.countdown -= 1;
        person.countdown <= 0
    })
}
