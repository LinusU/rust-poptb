//! What shots do in a turn.
//!
//! A shot is a thing sent through the air from one place to another. It
//! flies in a straight line at the place, many small steps a turn,
//! trailing puffs, and does what it was sent to do where it lands.

use pop_world::PersonKind;
use pop_world::computer::flags;
use pop_world::thing::{TRAIL, effect, shot};
use pop_world::{
    Brings, Drift, Effect, Flight, Shot, Thing, ThingClass, ThingId, Tribe, World, WorldPos,
};

use crate::fights::square_root;
use crate::motion::{bearing, cosine, sine};
use crate::{effects, site};

/// The steps of a turn's flight, and how far each goes.
const STEPS: usize = 20;
const STEP: i32 = 1400 / STEPS as i32;
/// Within this of where it is going, along the land both ways and in
/// height, it has landed.
const LANDED: i32 = 0x6c;

/// Sends the shot a shaman calls up a stone of her site with. Until its
/// first turn it lies where it is to land.
pub fn call(
    world: &mut World,
    tribe: Tribe,
    from: WorldPos,
    from_height: i16,
    to: WorldPos,
    brings: Brings,
) {
    let ground = world.land.height_at(to);
    let class = ThingClass::Marker(8, shot::CALL);
    let Some(thing) = world.things.make(class, Some(tribe), to) else {
        return;
    };
    thing.height = ground;
    thing.shot = Some(Shot {
        from,
        from_height,
        to,
        to_height: ground,
        flying: false,
        trail_life: 0,
        brings: Some(brings),
        target: None,
        follows: false,
        by: None,
        fierce: false,
        flight: None,
    });
}

/// How far Blast's shot goes in a turn, how many things follow it and
/// how far apart, and how high it waits before it sets off.
const BLAST_SPEED: i16 = 1000;
const BLAST_TRAILING: u8 = 4;
const BLAST_SPACING: i16 = 0x50;
const WAITING_HEIGHT: i16 = 0xa80;
/// Within this of where it is going, along x, along z and in height,
/// such a shot may arrive.
const NEAR: i32 = 0x407;

/// How long the puffs a spell's shot of model 1 trails last.
const SPELL_TRAIL_LIFE: i16 = 4;

/// Sends a spell's shot from where its caster stands (`caster`, with
/// her height) to where it is cast (`0x4c21e0`, with the shot set up by
/// `0x4bab10`): it sets off on its first turn. Until then one of model 1
/// lies where she stands, and Blast's waits high above the cell the
/// caster last cast from. Only those two are ported. The shot, if one
/// was made.
pub fn send(
    world: &mut World,
    model: u8,
    tribe: Tribe,
    caster: (WorldPos, i16),
    from_height: i16,
    to: WorldPos,
    to_height: i16,
    target: Option<ThingId>,
    follows: bool,
) -> Option<ThingId> {
    let from = caster.0;
    if model == shot::CALL {
        let thing = world
            .things
            .make(ThingClass::Marker(8, model), Some(tribe), from)?;
        thing.height = caster.1;
        thing.shot = Some(Shot {
            from,
            from_height,
            to,
            to_height,
            flying: false,
            trail_life: SPELL_TRAIL_LIFE,
            brings: None,
            target,
            follows: follows && target.is_some(),
            by: None,
            fierce: false,
            flight: None,
        });
        return Some(thing.id);
    }
    if model != shot::BLAST {
        return None;
    }
    let (x, z) = world.tribes[tribe.index()].cast_from;
    let above = WorldPos::new(((x & 0xfe) as u16 + 1) << 8, ((z & 0xfe) as u16 + 1) << 8);
    let id = world
        .things
        .make(ThingClass::Marker(8, model), Some(tribe), from)?
        .id;
    world.things.move_to(id, above);
    let thing = world.things.get_mut(id)?;
    thing.height = WAITING_HEIGHT;
    thing.shot = Some(Shot {
        from,
        from_height,
        to,
        to_height,
        flying: false,
        trail_life: 0,
        brings: None,
        target,
        follows: follows && target.is_some(),
        by: None,
        fierce: false,
        flight: Some(Flight {
            speed: BLAST_SPEED,
            arrived: false,
            trail: [None; TRAIL],
            trailing: BLAST_TRAILING,
            spacing: BLAST_SPACING,
            debris: true,
            glows: false,
            glow: None,
        }),
    });
    Some(id)
}

/// Sends a fireball of Firestorm's down from one place to another, at
/// its own speed, with a glow going along with it and no debris left
/// behind; where it lands it brings what it is handed. It is Blast's
/// shot (set up at `0x4bb350`), so until its first turn it waits as
/// Blast's does.
pub fn rain(
    world: &mut World,
    tribe: Tribe,
    (from, from_height): (WorldPos, i16),
    (to, to_height): (WorldPos, i16),
    speed: i16,
    brings: Brings,
) {
    let Some(id) = send(
        world,
        shot::BLAST,
        tribe,
        (from, 0),
        0,
        to,
        to_height,
        None,
        false,
    ) else {
        return;
    };
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    let Some(shot) = thing.shot.as_mut() else {
        return;
    };
    (shot.from, shot.from_height) = (from, from_height);
    shot.brings = Some(brings);
    if let Some(flight) = shot.flight.as_mut() {
        flight.speed = speed;
        flight.debris = false;
        flight.glows = true;
    }
}

/// How far apart two places are, in height too (`0x450520`), the
/// shorter way round the map.
fn distance(a: WorldPos, a_height: i16, b: WorldPos, b_height: i16) -> u32 {
    let along = |a: u16, b: u16| {
        let apart = (b as i32 - a as i32).abs();
        if apart > 0x8000 {
            0x10000 - apart
        } else {
            apart
        }
    };
    let (dx, dz) = (along(a.x, b.x), along(a.z, b.z));
    let dh = b_height as i32 - a_height as i32;
    square_root((dx * dx + dz * dz + dh * dh) as u32)
}

/// Moves a place a distance the way a yaw and a pitch point
/// (`0x4e6ac0`): half of it counts for the height.
fn stepped(at: WorldPos, height: i16, yaw: i32, pitch: i32, distance: i32) -> (WorldPos, i16) {
    if distance == 0 {
        return (at, height);
    }
    let height = height.wrapping_add(((cosine(pitch) * (distance >> 1)) >> 16) as i16);
    let along = (sine(pitch) * distance) >> 16;
    if along == 0 {
        return (at, height);
    }
    (
        at.offset((sine(yaw) * along) >> 16, (cosine(yaw) * along) >> 16),
        height,
    )
}

/// A turn of a shot that flies at its own speed (`0x4bb440`). On its
/// first it sets off from where it was sent, with the things that follow
/// it. It goes straight at where it is going, and arrives once that is
/// nearer than a turn's flight; those following it are then gone, and so
/// is the shot on its next turn. Otherwise they follow it along its way,
/// each further behind, but none further back than where it set off, and
/// after its first turn it leaves debris behind it.
fn fly(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let (Some(mut shot), tribe) = (thing.shot, thing.tribe) else {
        return;
    };
    let Some(mut flight) = shot.flight else {
        return;
    };
    let (mut at, mut height) = (thing.pos, thing.height);
    if flight.arrived {
        world.things.remove(id);
        return;
    }
    let first = !shot.flying;
    if first {
        shot.flying = true;
        (at, height) = (shot.from, shot.from_height);
        world.things.move_to(id, at);
        flight.trailing = flight.trailing.min(TRAIL as u8);
        for index in 0..flight.trailing as usize {
            flight.trail[index] = trail(world, tribe, at, height);
        }
        if flight.glows {
            flight.glow = glow(world, tribe, at, height);
        }
    }
    let speed = flight.speed as i32;
    // Without regard for the map going round, as the original has it.
    let apart = |a: u16, b: u16| (a as i16 as i32 - b as i16 as i32).abs();
    let near = apart(shot.to.x, at.x) <= NEAR
        && apart(shot.to_height as u16, height as u16) <= NEAR
        && apart(shot.to.z, at.z) <= NEAR;
    let (mut yaw, mut pitch) = (0, 0);
    if near && (distance(at, height, shot.to, shot.to_height) as i32) < speed {
        flight.arrived = true;
        (at, height) = (shot.to, shot.to_height);
    } else {
        let (dx, dz) = at.delta_to(shot.to);
        yaw = bearing(dx, dz) & 0x7ff;
        let rise = shot.to_height as i32 - height as i32;
        pitch = bearing(dx.abs().max(dz.abs()), 2 * rise) & 0x7ff;
        (at, height) = stepped(at, height, yaw, pitch, speed);
    }
    height = height.max(world.land.height_at(at));
    world.things.move_to(id, at);
    if flight.arrived {
        // Blast's makes nothing where it lands: the spell that sent it
        // does what is done there.
        if let Some(Brings::Effect { model, handing }) = shot.brings
            && model == effect::IMPACT
        {
            effects::impact(world, tribe, shot.to, shot.to_height, handing);
        }
        // Its glow is left lying (`0x4ef180`).
        if let Some(glow) = flight.glow
            && let Some(thing) = world.things.get_mut(glow)
        {
            thing.effect = Some(Effect::Glow { life: GLOW_LIFE });
        }
        for follower in flight.trail.iter().take(flight.trailing as usize).flatten() {
            world.things.remove(*follower);
        }
    } else {
        let from_start = distance(at, height, shot.from, shot.from_height) as i32;
        let spacing = flight.spacing as i32;
        let mut behind = 0;
        // Where the last of those following it that is still there
        // belongs, moved there or not; with none, where it is.
        let mut last = (at, height);
        for (index, follower) in flight
            .trail
            .iter()
            .take(flight.trailing as usize)
            .enumerate()
        {
            let Some(follower) = follower.filter(|&id| world.things.get(id).is_some()) else {
                continue;
            };
            behind += spacing;
            let (there, there_height) =
                stepped(at, height, yaw, pitch, -((index as i32 + 1) * spacing));
            last = (there, there_height);
            if behind < from_start {
                world.things.move_to(follower, there);
                if let Some(thing) = world.things.get_mut(follower) {
                    thing.height = there_height;
                }
            }
        }
        if !first && flight.debris {
            for step in 1..=4 {
                behind += spacing * 2;
                let (there, there_height) =
                    stepped(last.0, last.1, yaw, pitch, -(spacing * step * 2));
                if behind < from_start {
                    let aside = |draw: u32| 8 - (draw & 0xf) as i32;
                    let dx = aside(world.random.next());
                    let dz = aside(world.random.next());
                    effects::left_behind(world, tribe, there.offset(dx, dz), there_height);
                }
            }
        }
        if let Some(glow) = flight.glow {
            world.things.move_to(glow, last.0);
            if let Some(thing) = world.things.get_mut(glow) {
                thing.height = last.1;
            }
        }
    }
    if let Some(thing) = world.things.get_mut(id) {
        thing.height = height;
        shot.flight = Some(flight);
        thing.shot = Some(shot);
    }
}

/// Makes one of the things that follow a flying shot (effect model 10,
/// set up at `0x50c410`) where the shot is, no lower than the ground;
/// it is there until the shot takes it away.
fn trail(world: &mut World, tribe: Option<Tribe>, at: WorldPos, height: i16) -> Option<ThingId> {
    let ground = world.land.height_at(at);
    let thing = world
        .things
        .make(ThingClass::Marker(7, effect::FOLLOWING), tribe, at)?;
    thing.height = height.max(ground);
    // A particle that never fades and is not sent anywhere.
    thing.effect = Some(Effect::Particle {
        yaw: 0,
        pitch: 0,
        speed: 0,
        life: -1,
        fading: false,
        drift: Drift {
            steady: true,
            ..Drift::default()
        },
    });
    Some(thing.id)
}

/// How long the glow that goes along with a shot lies on the ground once
/// the shot has landed.
const GLOW_LIFE: i16 = 16;

/// Makes the glow that goes along with a flying shot (effect model 79),
/// where the shot is, no lower than the ground.
fn glow(world: &mut World, tribe: Option<Tribe>, at: WorldPos, height: i16) -> Option<ThingId> {
    let ground = world.land.height_at(at);
    let thing = world
        .things
        .make(ThingClass::Marker(7, effect::GLOW), tribe, at)?;
    thing.height = height.max(ground);
    thing.effect = Some(Effect::Glow { life: 0 });
    Some(thing.id)
}

/// The firewarriors' shots there are, newest first, to move after the
/// things' turns ([`crate::guard::after_things`]).
pub fn late(world: &World) -> Vec<ThingId> {
    world
        .things
        .turn_order()
        .into_iter()
        .filter(|&id| {
            world
                .things
                .get(id)
                .is_some_and(|thing| thing.class == ThingClass::Marker(8, shot::FIRE))
        })
        .collect()
}

/// Takes a shot through one turn.
pub fn update(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    // A firewarrior's shot moves after the things' turns.
    if thing.class == ThingClass::Marker(8, shot::FIRE) {
        return;
    }
    if let Some(Effect::Lobbed { .. }) = thing.effect {
        crate::volcano::lob_turn(world, id);
        return;
    }
    let Some(mut shot) = thing.shot else {
        return;
    };
    // One that follows what it goes for goes where that is now.
    if shot.follows {
        match shot.target.and_then(|target| world.things.get(target)) {
            Some(target) => (shot.to, shot.to_height) = (target.pos, target.height),
            None => shot.target = None,
        }
        if let Some(thing) = world.things.get_mut(id) {
            thing.shot = Some(shot);
        }
    }
    if shot.flight.is_some() {
        fly(world, id);
        return;
    }
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let (tribe, mut at, mut height) = (thing.tribe, thing.pos, thing.height);
    if !shot.flying {
        shot.flying = true;
        (at, height) = (shot.from, shot.from_height);
    }
    // Without regard for the map going round, as the original has it.
    let apart = |a: u16, b: u16| (a as i16 as i32 - b as i16 as i32).abs();
    let mut landed = false;
    for _ in 0..STEPS {
        if landed {
            break;
        }
        // A puff is left a little to one side of where it is.
        let aside = |draw: u32| 8 - (draw & 0xf) as i32;
        let puff = at.offset(aside(world.random.next()), aside(world.random.next()));
        effects::puff(world, tribe, puff, height, shot.trail_life);

        let rise = shot.to_height as i32 - height as i32;
        if apart(shot.to.x, at.x) < LANDED && apart(shot.to.z, at.z) < LANDED && rise.abs() < LANDED
        {
            landed = true;
            continue;
        }
        // One step straight at where it is going. Half of the step
        // counts for the height.
        let (dx, dz) = at.delta_to(shot.to);
        let yaw = bearing(dx, dz);
        let pitch = bearing(dx.abs().max(dz.abs()), 2 * rise);
        height = height.wrapping_add(((cosine(pitch) * (STEP >> 1)) >> 16) as i16);
        let along = (sine(pitch) * STEP) >> 16;
        if along != 0 {
            at = at.offset((sine(yaw) * along) >> 16, (cosine(yaw) * along) >> 16);
        }
    }
    world.things.move_to(id, at);
    if let Some(thing) = world.things.get_mut(id) {
        thing.height = height;
        thing.shot = Some(shot);
    }
    if landed {
        land(world, tribe, shot);
        world.things.remove(id);
    }
}

/// Does what a shot was sent to do.
fn land(world: &mut World, tribe: Option<Tribe>, shot: Shot) {
    match (shot.brings, tribe) {
        (Some(Brings::Stone { index, at }), Some(tribe)) => {
            site::raise_stone(world, tribe, index as usize, at, shot.to);
        }
        _ => {}
    }
}

/// How far a firewarrior's shot goes in a turn (`0x5f`), how far to its
/// side it sets off, and how far above its head.
const FIRE_SPEED: i16 = 0x200;
const FIRE_ASIDE: i32 = 0x60;
const FIRE_ABOVE: i16 = 0x10;
/// Within this of where it is going, along x, along z and in height, a
/// firewarrior's shot may arrive.
const FIRE_NEAR: i32 = 0x407;

/// A firewarrior shoots at a place, or at a thing (`0x51fbf0`, by way of
/// a hidden spy being seen again, `0x4da170`, which a firewarrior never
/// is): two shots (model 6, set up at `0x4bbcf0`), from a quarter turn
/// to either side of the way it heads, `0x60` out, as high as the ground
/// there or the firewarrior (aboard a vehicle, its seat), whichever is
/// higher, and its head and `0x10` above that.
/// Each faces the way it heads. At a thing, each goes for it
/// ([`target_place`]); the second hits it as it arrives. The
/// firewarrior then waits [`Rules::fire_rate`] turns before it shoots
/// again, a quarter of that in a bloodlust (`0x5aa5b4`). The second shot
/// is given back.
///
/// Each is heard as it is made (sound `0xa1`). (The light and sound of
/// the second, and the wait in a guard tower, `0x5aa474`, are not
/// ported.)
///
/// One shooting from a vehicle has it bob ([`crate::drive`]).
///
/// [`Rules::fire_rate`]: pop_world::Rules::fire_rate
pub(crate) fn fire(
    world: &mut World,
    shooter: &mut Thing,
    to: WorldPos,
    to_height: i16,
    target: Option<ThingId>,
) -> Option<ThingId> {
    let (to, to_height) = target
        .and_then(|target| target_place(world, target))
        .unwrap_or((to, to_height));
    let mut second = None;
    let heading = shooter.motion.map(|motion| motion.heading)?;
    let perch = shooter.person.map_or(0, |person| person.perch);
    for hand in 0..2 {
        let way = if hand == 0 {
            heading - 0x200
        } else {
            heading + 0x200
        };
        let from = crate::angel::along(shooter.pos, way & 0x7ff, FIRE_ASIDE);
        let height = shooter
            .height
            .max(world.land.height_at(from))
            .wrapping_add(perch)
            .wrapping_add(FIRE_ABOVE);
        let Some(thing) = world.things.make(
            ThingClass::Marker(8, shot::FIRE),
            shooter.tribe,
            shooter.pos,
        ) else {
            continue;
        };
        thing.angle = heading & 0x7ff;
        thing.height = height;
        thing.shot = Some(Shot {
            from,
            from_height: height,
            to,
            to_height,
            flying: true,
            trail_life: 0,
            brings: None,
            target,
            follows: hand == 1 && target.is_some(),
            by: Some(shooter.id),
            fierce: shooter.person.is_some_and(|person| person.bloodlust != 0),
            flight: Some(Flight {
                speed: FIRE_SPEED,
                arrived: false,
                trail: [None; TRAIL],
                trailing: 0,
                spacing: 0,
                debris: false,
                glows: false,
                glow: None,
            }),
        });
        let id = thing.id;
        world.things.move_to(id, from);
        crate::sounds::at(world, from, SHOT_SOUND);
        second = Some(id);
        let mut wait = if crate::fights::in_a_tower(world, shooter) {
            world.rules.fire_rate_tower
        } else {
            world.rules.fire_rate
        };
        if let Some(person) = shooter.person.as_mut() {
            if person.bloodlust != 0 {
                wait >>= BLOODLUST_FIRE;
            }
            person.reload = wait;
        }
    }
    // Shot from a vehicle, the vehicle bobs.
    if second.is_some()
        && let Some(record) = shooter
            .person
            .and_then(|person| person.vehicle)
            .and_then(|vehicle| world.things.get_mut(vehicle))
            .and_then(|vehicle| vehicle.vehicle.as_mut())
    {
        record.bob = 1;
    }
    second
}

/// What a firewarrior's shot does as it gets to the thing it went for
/// (`0x514410`), in the shot's cell:
///
/// * Each enemy person there loses [`SHOT_HURT`] life (`0x4da080`),
///   twice as much from one in a bloodlust (`0x5aa5ac`), as the
///   shooter's tribe's doing; a computer player notices it
///   ([`noticed`]), and the shooter's task gets credit for one killed
///   (`0x4f3190`). Its own and allied people are passed over.
/// * A vehicle of another tribe's loses as much (`0x466f00`).
/// * The person it went for, if it is there and an enemy, loses besides
///   [`Rules::fire_damage`] by its kind ([`shot_hurts`]).
/// * The building it went for, if it stands in the cell, takes
///   [`Rules::fire_damage`] (`0x409200`), and is marked as the shooter's
///   tribe's doing.
///
/// Then each person hurt is thrown off its feet, pushed `0x40` the way
/// from the shooter to it and `0x6e` faster up, unless it is a warrior
/// or a shaman still alive, who only goes `0x24` up; and is posed.
///
/// Each tree there, and the building it went for, is shaken from the
/// shot's cell ([`Thing::shake`]).
///
/// (Trees set alight; more damage from a guard tower,
/// `0x5aa478`; a shaman in a
/// vehicle hurt by her life; one killed in a vehicle getting out,
/// `0x466c80`; a firewarrior or spy turning on the shooter, `0x520610`
/// and `0x4de570`; and what the shooter's tribe learns, `0x431ea0`, are
/// not ported.)
///
/// [`Rules::fire_damage`]: pop_world::Rules::fire_damage
fn hit(world: &mut World, id: ThingId, tribe: Option<Tribe>, target: ThingId) {
    let Some((at, shot)) = world
        .things
        .get(id)
        .and_then(|thing| Some((thing.pos, thing.shot?)))
    else {
        return;
    };
    let (cx, cz) = at.cell();
    let times = if shot.fierce {
        world.rules.bloodlust_damage
    } else {
        1
    };
    let shooter = shot.by.filter(|&by| world.things.get(by).is_some());
    let mut marked = Vec::new();
    let mut target_here = false;
    let here: Vec<ThingId> = world.things.in_cell(cx as usize, cz as usize).collect();
    for other_id in here {
        let Some(mut other) = world.things.get(other_id).cloned() else {
            continue;
        };
        match other.class {
            ThingClass::Person(_) => {
                if other.tribe.is_none()
                    || tribe.is_none()
                    || world.allied(tribe.unwrap(), other.tribe)
                {
                    continue;
                }
                crate::melee::hurt(&world.rules, &mut other, tribe, SHOT_HURT * times, false);
                // Marked with the bit that also says it has a new order.
                if let Some(person) = other.person.as_mut()
                    && !person.new_order
                {
                    person.new_order = true;
                    marked.push(other_id);
                }
                let (owner, dead) = (
                    other.tribe,
                    other.person.is_some_and(|person| person.life <= 0),
                );
                world.things.put_back(other);
                if let Some(owner) = owner {
                    noticed(world, owner, other_id, at);
                }
                if dead {
                    killed_by(world, shooter, other_id);
                }
            }
            ThingClass::Vehicle(_) => {
                if other.tribe != tribe
                    && let Some(vehicle) = world
                        .things
                        .get_mut(other_id)
                        .and_then(|thing| thing.vehicle.as_mut())
                {
                    vehicle.life -= SHOT_HURT as i16;
                }
            }
            // A tree is shaken.
            ThingClass::Scenery(_) => {
                if let Some(thing) = world.things.get_mut(other_id)
                    && thing.shakes(&world.rules)
                {
                    thing.shake((cx as i32, cz as i32));
                }
            }
            _ => {}
        }
        if other_id == target {
            target_here = true;
        }
    }
    let from_tower = shooter
        .and_then(|by| world.things.get(by))
        .is_some_and(|thing| crate::fights::in_a_tower(world, thing));
    let damage = if from_tower {
        world.rules.fire_damage_tower
    } else {
        world.rules.fire_damage
    };
    match world.things.get(target).map(|thing| thing.class) {
        Some(ThingClass::Person(kind)) if target_here => {
            let Some(mut them) = world.things.get(target).cloned() else {
                return;
            };
            let hurts = (damage * shot_hurts(kind)) >> 8;
            crate::melee::hurt(&world.rules, &mut them, tribe, hurts * times, false);
            // It turns on the shooter, as a firewarrior or the angel of
            // death does.
            match (kind, shooter) {
                (PersonKind::Firewarrior, Some(by)) => turn_on(&mut them, by),
                (PersonKind::AngelOfDeath, Some(by)) => crate::angel::shot_by(world, &mut them, by),
                _ => {}
            }
            let (owner, dead) = (
                them.tribe,
                them.person.is_some_and(|person| person.life <= 0),
            );
            world.things.put_back(them);
            if let Some(owner) = owner {
                noticed(world, owner, target, at);
            }
            if dead {
                killed_by(world, shooter, target);
            }
        }
        Some(ThingClass::Building(_))
            if world
                .land
                .built(cx as i32, cz as i32)
                .is_some_and(|built| built.building == target) =>
        {
            // Shot from a guard tower, its player does not notice.
            if !from_tower
                && let Some(owner) = world.things.get(target).and_then(|thing| thing.tribe)
            {
                noticed(world, owner, target, at);
            }
            if let Some(thing) = world.things.get_mut(target) {
                thing.shake((cx as i32, cz as i32));
                if let Some(building) = thing.building.as_mut() {
                    building.damage = building.damage.wrapping_add((damage * times) as i16);
                    if tribe.is_some() {
                        building.burned_by = tribe;
                    }
                }
            }
        }
        _ => {}
    }
    let from = shooter
        .and_then(|by| world.things.get(by))
        .map_or(at, |thing| thing.pos);
    let here: Vec<ThingId> = world.things.in_cell(cx as usize, cz as usize).collect();
    for other_id in here {
        let Some(mut other) = world.things.get(other_id).cloned() else {
            continue;
        };
        // Everyone in the cell so marked, struck or with a new order, has
        // the mark taken off; and one that may be pushed is thrown.
        let Some(person) = other.person.as_mut().filter(|person| person.new_order) else {
            continue;
        };
        person.new_order = false;
        // One given an order not yet begun no longer knows it is new.
        if !marked.contains(&other_id) && person.over.is_some() {
            person.unbegun = true;
        }
        let (alive, aboard, inside) = (person.life >= 1, person.vehicle.is_some(), person.inside);
        // (Only one inside a building may not be pushed, bit `0x100` of
        // `0x10` clear.)
        if inside || other.motion.is_none() {
            world.things.put_back(other);
            continue;
        }
        // (A vehicle one is aboard is marked as shaken, `0xa0`: not
        // ported.)
        let stands = alive
            && (aboard
                || matches!(
                    other.class,
                    ThingClass::Person(PersonKind::Warrior | PersonKind::Shaman)
                ));
        if stands {
            if let Some(motion) = other.motion.as_mut() {
                motion.velocity[1] = SHOT_LIFT_STANDING;
            }
        } else {
            if let Some(motion) = other.motion.as_mut() {
                motion.thrown = true;
                motion.lost_footing = true;
            }
            let (dx, dz) = from.delta_to(other.pos);
            crate::fights::push(world, &mut other, SHOT_PUSH, bearing(dx, dz) & 0x7ff);
            if let Some(motion) = other.motion.as_mut() {
                motion.velocity[1] += SHOT_LIFT;
            }
        }
        crate::fights::pose(&mut other);
        world.things.put_back(other);
    }
}

/// A firewarrior shot at turns on its shooter (`0x520610`): alive, in a
/// state it may (under an order that lets it), and not waiting to shoot
/// again, it keeps the shooter as its target.
fn turn_on(them: &mut Thing, by: ThingId) {
    let Some(person) = them.person.as_mut() else {
        return;
    };
    let may = person.state.turns_on_shooter()
        && (person.state != pop_world::State::UNDER_ORDERS
            || person.order().is_some_and(|order| order.turns_on_shooter()));
    if person.life >= 1 && may && person.reload == 0 {
        person.turned_on = true;
        person.target = Some(by);
    }
}

/// How much life a firewarrior's shot takes from each enemy in its cell
/// (`0x514410`), and how hard it throws them along the ground and up:
/// `0x24` up for one it does not throw.
const SHOT_HURT: i32 = 100;
const SHOT_PUSH: i32 = 0x40;
const SHOT_LIFT: i32 = 0x6e;
const SHOT_LIFT_STANDING: i32 = 0x24;

/// How hard a shot at a person of a kind hurts, in 256ths of
/// [`Rules::fire_damage`] (`0x1c` of the people table's row): the angel
/// of death a tenth, the rest fully.
///
/// [`Rules::fire_damage`]: pop_world::Rules::fire_damage
fn shot_hurts(kind: PersonKind) -> i32 {
    match kind {
        PersonKind::Wild => 0,
        PersonKind::AngelOfDeath => 25,
        _ => 256,
    }
}

/// The shooter's task gets credit for one its shot killed (`0x4f3190`).
fn killed_by(world: &mut World, shooter: Option<ThingId>, victim: ThingId) {
    let (Some(killer), Some(victim)) = (
        shooter.and_then(|by| world.things.get(by)).cloned(),
        world.things.get(victim).cloned(),
    ) else {
        return;
    };
    crate::to_war::killed(world, &killer, &victim);
}

/// A computer player's tribe has something of its hit (`0x4f1d00`): its
/// shaman, and it knows; or anything on its land, when it knows of
/// nothing else hit, and it keeps where it stood and where what hit it
/// was.
fn noticed(world: &mut World, tribe: Tribe, hit: ThingId, by: WorldPos) {
    if world.tribes[tribe.index()].player != crate::build::COMPUTER {
        return;
    }
    let Some(thing) = world.things.get(hit) else {
        return;
    };
    let at = thing.pos;
    let shaman = thing.class == ThingClass::Person(pop_world::PersonKind::Shaman);
    let (cx, cz) = at.cell();
    let on_its_land = world.land.builders(cx as i32, cz as i32) & (1 << tribe.index()) != 0;
    let computer = &mut world.tribes[tribe.index()].computer;
    if shaman {
        computer.flags |= flags::SHAMAN_HIT;
    }
    if computer.flags & flags::ATTACKED == 0 && on_its_land {
        computer.flags |= flags::ATTACKED;
        computer.attacked = (crate::to_war::half_cell(at), crate::to_war::half_cell(by));
    }
}

/// The sounds of a firewarrior's shot as it is made and as it arrives at
/// a thing.
const SHOT_SOUND: u16 = 0xa1;
const ARRIVING_SOUND: u16 = 0xb2;

/// A firewarrior's shot in a bloodlust waits this much less, as a shift
/// (`0x5aa5b4`).
const BLOODLUST_FIRE: u8 = 2;

/// Where a firewarrior's shot at a thing goes (`0x4bbcf0`, `0x4bbf30`):
/// to a building's front, on the ground, or to where the thing is and as
/// high; either way to its head and `0x10` above. None once the thing is
/// gone.
fn target_place(world: &World, target: ThingId) -> Option<(WorldPos, i16)> {
    let thing = world.things.get(target)?;
    let (at, height) = match thing.class {
        ThingClass::Building(_) => {
            let front = crate::build::building_front_and_yard(world, target)
                .map_or(thing.pos, |(front, _)| front);
            (front, world.land.height_at(front))
        }
        _ => (thing.pos, thing.height),
    };
    let perch = thing.person.map_or(0, |person| person.perch);
    Some((at, height.wrapping_add(perch).wrapping_add(FIRE_ABOVE)))
}

/// A turn of a firewarrior's shot at a place (state 6, `0x4bbf30`). The
/// place is raised to the ground if it lies below it. Within reach of
/// it, nearer than its speed, the shot arrives, its speed a sixteenth
/// short of how far it is. It leaves debris where it is and goes its
/// speed straight at the place, no lower than the ground. Arrived, it is
/// gone.
///
/// The second at a thing is heard as it arrives (sound `0xb2`; so is one
/// marked 2 at `0x7c`, which is not ported). (Those of its tribe it
/// passes near are marked, flag `0x400000` of `0x10`, which is not
/// ported.)
pub(crate) fn fire_turn(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let (tribe, mut at, mut height) = (thing.tribe, thing.pos, thing.height);
    let Some(mut shot) = thing.shot else {
        return;
    };
    let Some(flight) = shot.flight else {
        return;
    };
    match shot.target.map(|target| target_place(world, target)) {
        Some(Some((to, to_height))) => (shot.to, shot.to_height) = (to, to_height),
        _ => {
            shot.target = None;
            shot.to_height = shot.to_height.max(world.land.height_at(shot.to));
        }
    }
    let mut speed = flight.speed as i32;
    let apart = |a: u16, b: u16| (a as i16 as i32 - b as i16 as i32).abs();
    let mut arrived = false;
    if apart(shot.to.x, at.x) <= FIRE_NEAR
        && apart(shot.to_height as u16, height as u16) <= FIRE_NEAR
        && apart(shot.to.z, at.z) <= FIRE_NEAR
    {
        let far = distance(shot.to, shot.to_height, at, height) as i32;
        if far < speed {
            arrived = true;
            speed = far * 15 / 16;
        }
    }
    effects::landing_dust(world, tribe, at, height);
    let (dx, dz) = at.delta_to(shot.to);
    let rise = shot.to_height as i32 - height as i32;
    let yaw = bearing(dx, dz) & 0x7ff;
    let pitch = bearing(dx.abs().max(dz.abs()), 2 * rise) & 0x7ff;
    (at, height) = stepped(at, height, yaw, pitch, speed);
    height = height.max(world.land.height_at(at));
    if arrived {
        // The second at a thing is put at it, and hits it.
        if shot.follows
            && let Some(target) = shot.target
            && let Some((to, to_height)) = world
                .things
                .get(target)
                .map(|thing| (thing.pos, thing.height))
        {
            let perch = world
                .things
                .get(target)
                .and_then(|thing| thing.person)
                .map_or(0, |person| person.perch);
            world.things.move_to(id, to);
            if let Some(thing) = world.things.get_mut(id) {
                thing.height = to_height.wrapping_add(perch).wrapping_add(FIRE_ABOVE);
            }
            crate::sounds::at(world, to, ARRIVING_SOUND);
            hit(world, id, tribe, target);
        }
        world.things.remove(id);
        return;
    }
    world.things.move_to(id, at);
    if let Some(thing) = world.things.get_mut(id) {
        thing.height = height;
        thing.shot = Some(shot);
    }
}
