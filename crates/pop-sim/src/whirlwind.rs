//! Whirlwind: a funnel of wind that goes about the land, catching up the
//! people in its way and setting them down again away from it.

use pop_world::person::State;
use pop_world::thing::effect;
use pop_world::{
    Effect, PersonKind, SceneryKind, Thing, ThingClass, ThingId, Tribe, World, WorldPos,
};

use crate::motion::{bearing, cosine, sine};
use crate::{build, people, queue, wood};

/// How many turns a whirlwind goes about before it dies down, and how
/// many it takes to die down.
const WHIRLING_TURNS: i16 = 200;
const DYING_TURNS: i16 = 0x18;
/// How many turns it keeps near where it was made.
const HOMING_TURNS: i16 = 100;
/// How far it goes in a turn.
const SPEED: i32 = 0x78;
/// How many pieces its funnel has, how far apart they are one above the
/// next, and how far below its top the funnel ends while it is dying
/// down.
const PIECES: i32 = 16;
const PIECE_RISE: i16 = 0x5a;
const DYING_DROP: i16 = 8;
/// How long what it stirs up where it has been lasts.
const GUST_LIFE: i16 = 8;
/// How long one it has caught goes round in it, and how hard it is
/// thrown out, and up.
const WHIRLED_STAGES: u8 = 0x12;
const THROW: i32 = 0xc0;
const THROW_LIFT: i32 = 0xe6;

/// How far off the one above it a piece of the funnel is along one axis:
/// a draw from the game's seed, from -20 to 19 but not evenly.
fn sway(world: &mut World) -> i32 {
    (world.random.next() & 0x27) as i32 - 0x14
}

/// Makes a whirlwind where it was cast (`0x50f270`): two draws, for how
/// soon it turns and the way it goes, and then its funnel from the top
/// down, two draws for each piece's sway off the one before.
pub(crate) fn make(world: &mut World, tribe: Tribe, at: WorldPos, height: i16, from: WorldPos) {
    let class = ThingClass::Marker(7, effect::WHIRLWIND);
    let Some(thing) = world.things.make(class, Some(tribe), at) else {
        return;
    };
    thing.height = height.max(world.land.height_at(at));
    let (id, height) = (thing.id, thing.height);
    let until_turning = (world.random.next() & 7) as i16;
    let heading = (world.random.next() & 0x7ff) as i32;
    let mut place = at;
    let mut top = height + PIECE_RISE * PIECES as i16;
    let mut funnel = None;
    let mut last: Option<ThingId> = None;
    for _ in 0..PIECES {
        let dx = sway(world);
        let dz = sway(world);
        place = place.offset(dx, dz);
        top -= PIECE_RISE;
        let class = ThingClass::Marker(7, effect::FUNNEL);
        let Some(piece) = world.things.make(class, Some(tribe), place) else {
            continue;
        };
        piece.height = top.max(world.land.height_at(place));
        piece.effect = Some(Effect::Funnel { next: None });
        let piece = piece.id;
        funnel.get_or_insert(piece);
        if let Some(Thing {
            effect: Some(Effect::Funnel { next }),
            ..
        }) = last.and_then(|last| world.things.get_mut(last))
        {
            *next = Some(piece);
        }
        last = Some(piece);
    }
    if let Some(thing) = world.things.get_mut(id) {
        thing.effect = Some(Effect::Whirlwind {
            turns: WHIRLING_TURNS,
            dying: false,
            until_turning,
            homing: HOMING_TURNS,
            heading,
            from: at,
            away_from: from,
            funnel,
        });
    }
}

/// The sounds of a whirlwind; of a person it catches up, and of the
/// player's shaman and another's; and of the leaves it tears from a
/// tree.
const WHIRLING: u16 = 0xa3;
const CAUGHT: u16 = 0xd2;
const SHAMAN_CAUGHT: (u16, u16) = (0x1a, 0x89);
const TORN_LEAVES: u16 = 0xd4;

/// A whirlwind's turn (`0x50f490`). It is heard (sound `0xa3`, while it
/// is not sounding) as long as it goes on its way, its funnel swaying
/// above it, and leaves a gust at the foot of the funnel. Going
/// about, it catches up the people in the cell under the foot of its
/// funnel; dying down, it loses the top piece of its funnel each turn. Now and then it turns: while it keeps near where it was made,
/// back towards there, give or take a little under a tenth of a turn;
/// then away from where it was cast from, give or take a little under a
/// sixth.
pub(crate) fn turn(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let Some(Effect::Whirlwind {
        mut turns,
        mut dying,
        mut until_turning,
        mut homing,
        mut heading,
        from,
        away_from,
        mut funnel,
    }) = thing.effect
    else {
        return;
    };
    let tribe = thing.tribe;
    turns -= 1;
    if homing != 0 {
        homing -= 1;
    }
    if turns != 0 || !dying {
        let heard = thing.clone();
        crate::sounds::going_on(world, &heard, WHIRLING, 0x40);
        let at = queue::moved(heard.pos, heading, SPEED);
        let height = world.land.height_at(at);
        if let Some(thing) = world.things.get_mut(id) {
            thing.pos = at;
            thing.height = height;
        }
        world.things.move_to(id, at);

        let mut place = at;
        let mut top = if dying {
            height + (turns - DYING_DROP) * PIECE_RISE
        } else {
            height + PIECE_RISE * PIECES as i16
        };
        let mut piece = funnel;
        while let Some(this) = piece {
            let dx = sway(world);
            let dz = sway(world);
            place = place.offset(dx, dz);
            top -= PIECE_RISE;
            let Some(thing) = world.things.get_mut(this) else {
                break;
            };
            thing.pos = place;
            thing.height = top;
            piece = match thing.effect {
                Some(Effect::Funnel { next }) => next,
                _ => None,
            };
            world.things.move_to(this, place);
        }
        if dying {
            if let Some(top) = funnel {
                funnel = match world.things.get(top).and_then(|thing| thing.effect) {
                    Some(Effect::Funnel { next }) => next,
                    _ => None,
                };
                world.things.remove(top);
            }
        } else {
            catch(world, id, place);
        }

        let class = ThingClass::Marker(7, effect::GUST);
        if let Some(gust) = world.things.make(class, tribe, place) {
            gust.height = world.land.height_at(place);
            gust.effect = Some(Effect::Passing { life: GUST_LIFE });
        }

        until_turning -= 1;
        if until_turning <= 0 {
            let (way, spread) = if homing != 0 {
                until_turning = (world.random.next() & 7) as i16;
                let (dx, dz) = at.delta_to(from);
                (bearing(dx, dz), 0x1c7)
            } else {
                until_turning = (world.random.next() & 0x1f) as i16;
                let (dx, dz) = away_from.delta_to(at);
                (bearing(dx, dz), 0x355)
            };
            let off = (world.random.next() % spread) as i32 - (spread / 2) as i32;
            heading = ((way & 0x7ff) + off) & 0x7ff;
        }
    }
    if turns == 0 {
        if dying {
            world.things.remove(id);
            return;
        }
        turns = DYING_TURNS;
        dying = true;
    }
    if let Some(thing) = world.things.get_mut(id) {
        thing.effect = Some(Effect::Whirlwind {
            turns,
            dying,
            until_turning,
            homing,
            heading,
            from,
            away_from,
            funnel,
        });
    }
}

/// Catches up the people in the cell under the foot of a whirlwind's
/// funnel, whatever their tribe, but for the angel of death, the
/// shielded and those caught up already, each heard as it is (a shaman
/// speaks); tears at the buildings there
/// (see [`build::torn`]); and sends out a wave, as Lightning's, from
/// each vehicle there. (What it does to a swarm is not ported.)
fn catch(world: &mut World, id: ThingId, at: WorldPos) {
    let (cx, cz) = at.cell();
    let there: Vec<ThingId> = world.things.in_cell(cx, cz).collect();
    let tribe = world.things.get(id).and_then(|whirlwind| whirlwind.tribe);
    for other in there {
        let Some(mut thing) = world.things.get(other).cloned() else {
            continue;
        };
        match thing.class {
            ThingClass::Building(_) => {
                build::torn(world, other, tribe, id);
                continue;
            }
            ThingClass::Scenery(SceneryKind::Tree(_)) => {
                tear_at(world, &thing, id);
                continue;
            }
            ThingClass::Scenery(SceneryKind::Plant(_)) => {
                world.things.remove(other);
                continue;
            }
            ThingClass::Vehicle(_) => {
                crate::effects::wave(world, tribe, thing.pos, false, false);
                continue;
            }
            ThingClass::Scenery(SceneryKind::WoodPile) => {
                let caught = thing.timber.and_then(|timber| timber.aloft.whirled_by);
                if caught.is_none_or(|caught| world.things.get(caught).is_none())
                    && let Some(timber) = world
                        .things
                        .get_mut(other)
                        .and_then(|pile| pile.timber.as_mut())
                {
                    timber.aloft.whirled_by = Some(id);
                    timber.aloft.airborne = true;
                }
                continue;
            }
            _ => {}
        }
        let ThingClass::Person(kind) = thing.class else {
            continue;
        };
        if kind == PersonKind::AngelOfDeath
            || thing
                .person
                .is_none_or(|person| person.shielded != 0 || person.state == State::WHIRLED)
        {
            continue;
        }
        people::enter(world, &mut thing, State::WHIRLED);
        match (kind, thing.tribe) {
            (PersonKind::Shaman, Some(tribe)) => {
                crate::sounds::voice(world, thing.pos, tribe, SHAMAN_CAUGHT);
            }
            _ => crate::sounds::at(world, thing.pos, CAUGHT),
        }
        if let Some(person) = thing.person.as_mut() {
            person.work = Some(id);
        }
        world.things.put_back(thing);
    }
}

/// A whirlwind tears at a tree in its way, at a draw from the game's
/// seed of one in two: with a log of wood or more left, leaves come off
/// it, heard as they do, caught up in the whirlwind, and it loses a log.
fn tear_at(world: &mut World, tree: &Thing, whirlwind: ThingId) {
    if world.random.next() & 7 > 3 {
        return;
    }
    if tree.timber.is_some_and(|timber| timber.wood >= wood::A_LOG)
        && let Some(leaves) = crate::effects::make(
            &mut world.things,
            &world.land,
            effect::LEAVES,
            None,
            tree.pos,
            0,
        )
    {
        leaves.effect = Some(Effect::Leaves {
            whirled_by: Some(whirlwind),
            stage: 0,
            velocity: [0; 3],
            thrown: false,
        });
        let at = leaves.pos;
        crate::sounds::at(world, at, TORN_LEAVES);
    }
    wood::change(world, tree.id, -wood::A_LOG);
}

/// A turn of leaves torn from a tree (`0x513930`): they go round in the
/// whirlwind until they are thrown out of it, and then fly (`0x4e6d00`,
/// by row 10 of the table of movement), gone where they come down.
pub(crate) fn leaves_turn(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let Some(Effect::Leaves {
        mut whirled_by,
        mut stage,
        mut velocity,
        mut thrown,
    }) = thing.effect
    else {
        return;
    };
    let (mut at, mut height, mut angle) = (thing.pos, thing.height, thing.angle);
    let mut flies = true;
    if let Some(whirlwind) = whirled_by {
        match whirl(world, whirlwind, &mut stage, at, height) {
            Whirl::Round(place, lift) => {
                (at, height) = (place, lift);
                flies = false;
            }
            Whirl::Past => {}
            Whirl::Thrown(throw) => {
                whirled_by = None;
                thrown = true;
                velocity = throw;
            }
        }
    }
    if flies
        && !fly(
            world,
            &mut at,
            &mut height,
            &mut angle,
            &mut velocity,
            thrown,
        )
    {
        crate::effects::landing_dust(world, None, at, height);
        world.things.remove(id);
        return;
    }
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    thing.height = height;
    thing.angle = angle;
    thing.effect = Some(Effect::Leaves {
        whirled_by,
        stage,
        velocity,
        thrown,
    });
    world.things.move_to(id, at);
}

/// Moves leaves thrown out of a whirlwind through the air. Thrown, they
/// first move by their velocity, kept to what a thrown thing may go at,
/// are pulled down, and are backed out of any building they have come
/// into (`0x4e9be0`). Then, still above the ground, they are pulled
/// down again and slowed by 2, move, turning, and are backed out of any
/// building again, turning back; and are kept up out of the ground. Says
/// whether they are still in the air: come down, they are gone.
fn fly(
    world: &World,
    at: &mut WorldPos,
    height: &mut i16,
    angle: &mut i32,
    velocity: &mut [i32; 3],
    thrown: bool,
) -> bool {
    let land = &world.land;
    let mut up = *height as i32;
    if thrown {
        *velocity = kept_to(*velocity);
        *at = at.offset(velocity[0], velocity[2]);
        up += velocity[1];
        velocity[1] -= LEAVES_PULL_DOWN;
        crate::motion::back_out_of(land, at, velocity, false);
    }
    *height = up as i16;
    if up <= land.height_at(*at) as i32 {
        return false;
    }
    velocity[1] -= LEAVES_PULL_DOWN;
    velocity[0] = crate::motion::slowed(velocity[0], LEAVES_DRAG);
    velocity[2] = crate::motion::slowed(velocity[2], LEAVES_DRAG);
    *velocity = kept_to(*velocity);
    *at = at.offset(velocity[0], velocity[2]);
    up += velocity[1];
    *angle = (*angle + LEAVES_SPIN) & 0x7ff;
    crate::motion::back_out_of(land, at, velocity, true);
    *height = up.max(land.height_at(*at) as i32) as i16;
    true
}

/// Keeps the velocity of leaves to what they may go at.
fn kept_to(velocity: [i32; 3]) -> [i32; 3] {
    [
        velocity[0].clamp(-LEAVES_LONGEST_STEP, LEAVES_LONGEST_STEP),
        velocity[1].clamp(-LEAVES_FASTEST_FALL, LEAVES_FASTEST_FALL),
        velocity[2].clamp(-LEAVES_LONGEST_STEP, LEAVES_LONGEST_STEP),
    ]
}

/// How far leaves go in a turn, and how fast they fall, thrown or not
/// (row 10 of the table of movement at `0x5a7b90`); how hard they are
/// pulled down, and what a step loses in the air; and how far they turn
/// in a turn in the air.
const LEAVES_LONGEST_STEP: i32 = 192;
const LEAVES_FASTEST_FALL: i32 = 512;
const LEAVES_PULL_DOWN: i32 = 32;
const LEAVES_DRAG: i32 = 2;
const LEAVES_SPIN: i32 = 0x93;

/// What becomes of something caught up in a whirlwind in a turn.
pub(crate) enum Whirl {
    /// It goes round in it, to here, held there.
    Round(WorldPos, i16),
    /// It has gone round in it as far as it goes, and is not held.
    Past,
    /// It is thrown out of it, at this velocity.
    Thrown([i32; 3]),
}

/// Something caught up in a whirlwind that is not a person (`0x4a8220`):
/// while the whirlwind is there, up to stage [`THROWN_AT`] it is put
/// round it at that stage, as a person is (`0x49bcf0`), never lower than
/// it was, held there, and its stage goes on; past it, nothing is done.
/// At that
/// stage, or once the whirlwind is gone (when it first draws a stage, `&
/// 7`), it is thrown out of it: it draws a way, `& 0x7ff`, and is pushed
/// [`THROW`] that way, from standing, rising at [`THROW_LIFT`], and its
/// stage goes on.
pub(crate) fn whirl(
    world: &mut World,
    whirlwind: ThingId,
    stage: &mut u8,
    at: WorldPos,
    height: i16,
) -> Whirl {
    let around = world
        .things
        .get(whirlwind)
        .map(|whirlwind| (whirlwind.pos, whirlwind.height));
    match around {
        Some((middle, up)) if *stage != THROWN_AT => {
            if *stage < THROWN_AT {
                let (place, lift) = round(world, *stage as i32, middle, up);
                *stage += 1;
                return Whirl::Round(place, lift.max(height));
            }
            return Whirl::Past;
        }
        Some(_) => {}
        None => *stage = (world.random.next() & 7) as u8,
    }
    let angle = (world.random.next() & 0x7ff) as i32;
    let (along_x, along_z) = crate::motion::stride(&world.land, at, THROW, angle);
    *stage = stage.wrapping_add(1);
    Whirl::Thrown([along_x, THROW_LIFT, along_z])
}

/// The stage at which something caught up in a whirlwind that is not a
/// person is thrown out of it.
const THROWN_AT: u8 = 0x13;

/// A turn of one caught up in a whirlwind (state 24, `0x4d8e40`). While
/// the whirlwind is going about, it goes round and up in it for so many
/// turns; then, or once the whirlwind is gone or dying down, it is thrown
/// out a way drawn from the game's seed, and is back in its kind's
/// default state.
pub(crate) fn whirled(world: &mut World, thing: &mut Thing) -> Option<State> {
    let ThingClass::Person(kind) = thing.class else {
        return None;
    };
    let whirlwind = thing
        .person?
        .work
        .and_then(|whirlwind| world.things.get(whirlwind))
        .map(|whirlwind| {
            let dying = matches!(
                whirlwind.effect,
                Some(Effect::Whirlwind { dying: true, .. })
            );
            (whirlwind.pos, whirlwind.height, dying)
        });
    if let Some((at, height, dying)) = whirlwind {
        let person = thing.person.as_mut()?;
        person.stage = person.stage.wrapping_add(1);
        let stage = person.stage;
        if stage <= WHIRLED_STAGES && !dying {
            if let Some(motion) = thing.motion.as_mut() {
                motion.held = true;
            }
            let (place, lift) = round(world, stage as i32, at, height);
            thing.pos = place;
            thing.height = lift.max(thing.height);
            world.things.move_to(thing.id, place);
            return None;
        }
    }
    let angle = (world.random.next() & 0x7ff) as i32;
    let motion = thing.motion.as_mut()?;
    motion.airborne = true;
    motion.thrown = true;
    motion.lost_footing = true;
    motion.held = false;
    motion.velocity[0] = 0;
    motion.velocity[2] = 0;
    crate::fights::push(world, thing, THROW, angle);
    if let Some(motion) = thing.motion.as_mut() {
        motion.velocity[1] = THROW_LIFT;
    }
    // (The original also notes the whirlwind's tribe as the one that
    // threw it, at `0xb0`.)
    Some(people::default_state(world, kind))
}

/// Where one caught up in a whirlwind is at a stage of going round in it
/// (`0x49bcf0`): further round, out and up at each, the height give or
/// take a little by a draw from the game's seed.
pub(crate) fn round(world: &mut World, stage: i32, at: WorldPos, height: i16) -> (WorldPos, i16) {
    let angle = (stage * 0x143) & 0x7ff;
    let up = ((stage * 0x4bca) as u32 >> 8) as i32;
    let lift = ((world.random.next() % 0x4bca) >> 8) as i32 + up - 0x25;
    let out = up * 0xff / 0x5a0;
    let dx = ((cosine(angle) * out) >> 16) as i16 as i32;
    let dz = ((sine(angle) * out) >> 16) as i16 as i32;
    (at.offset(dx, dz), height.wrapping_add(lift as i16))
}
