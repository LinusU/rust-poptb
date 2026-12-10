//! Swarm: a cloud of insects that goes about the land near where it was
//! cast, stinging the people of other tribes, who run about until it
//! wears off.

use pop_world::person::State;
use pop_world::thing::effect;
use pop_world::{Effect, PersonKind, Thing, ThingClass, ThingId, Tribe, World, WorldPos};

use crate::motion::bearing;
use crate::{melee, people, queue, rings};

/// How many turns a swarm lasts, and how many insects it has.
const SWARM_TURNS: i16 = 200;
const INSECTS: u8 = 60;
/// How far it goes in a turn, and how high above the ground it is.
const SPEED: i32 = 0x50;
const LIFT: i16 = 200;
/// How far from where it was made it goes before it turns back, squared.
const LEASH: i32 = 0x90_0000;
/// How far the insects keep from the swarm as they are made, along each
/// axis, and from the height it keeps them at.
const SPREAD: u32 = 0x1ff;
const LIFT_SPREAD: u32 = 0x7f;
/// How high above the ground an insect is made.
const INSECT_LIFT: i16 = 0x32;
/// How fast an insect may go along either axis with the swarm, how fast
/// it comes down to the height it keeps, and how far above the ground it
/// keeps at least.
const INSECT_SPEED: i16 = 0x80;
const SINKING: i16 = 0x23;
const ABOVE_GROUND: i16 = 2;
/// How long one stung runs about, and how fast.
const STUNG_TURNS: i16 = 0x40;
const STUNG_SPEED: i32 = 0x6e;

/// Makes a swarm where it was cast (`0x510020`), above the ground, with
/// two draws: the way it goes, and how soon it turns. The spell then puts
/// where it was aimed over the way it goes (`0x57`), so that it sets off
/// the way the aim's x reads as an angle.
pub(crate) fn make(world: &mut World, tribe: Tribe, at: WorldPos, aim: WorldPos) {
    let class = ThingClass::Marker(7, effect::SWARM);
    let height = world.land.height_at(at) + LIFT;
    let Some(thing) = world.things.make(class, Some(tribe), at) else {
        return;
    };
    thing.height = height;
    let id = thing.id;
    world.random.next();
    let heading = aim.x as i32;
    let until_turning = (world.random.next() & 0x1f) as i16;
    if let Some(thing) = world.things.get_mut(id) {
        thing.effect = Some(Effect::Swarm {
            turns: SWARM_TURNS,
            stage: 0,
            until_turning,
            heading,
            home: at,
            insects: None,
            goes_its_way: true,
            aim: WorldPos::default(),
            held: false,
            after: None,
            step: 0,
            went_after: [None; 10],
        });
    }
}

/// A draw from the game's seed, spread about 0.
fn spread(world: &mut World, mask: u32) -> i16 {
    (world.random.next() & mask) as i16 - (mask as i16 + 1) / 2
}

/// The swarm makes its insects (`0x510d40`), each about it by two draws
/// and its height to keep by a third; each that is made then draws how it
/// sets off, and ten more for where it would fly about a building. (It
/// also draws what it looks like from a seed of its own, which nothing
/// else uses.)
fn make_insects(world: &mut World, id: ThingId) -> Option<ThingId> {
    let swarm = world.things.get(id)?;
    let (at, tribe) = (swarm.pos, swarm.tribe);
    let mut first = None;
    let mut last: Option<ThingId> = None;
    for _ in 0..INSECTS {
        let dx = spread(world, SPREAD);
        let dz = spread(world, SPREAD);
        let lift = spread(world, LIFT_SPREAD);
        let place = at.offset(dx as i32, dz as i32);
        let class = ThingClass::Marker(7, effect::INSECT);
        let Some(insect) = world.things.make(class, tribe, place) else {
            continue;
        };
        insect.height = world.land.height_at(place) + INSECT_LIFT;
        let insect = insect.id;
        let velocity = std::array::from_fn(|_| (world.random.next() & 0x7f) as i16);
        let about = std::array::from_fn(|_| spread(world, SPREAD));
        if let Some(thing) = world.things.get_mut(insect) {
            thing.effect = Some(Effect::Insect {
                velocity,
                lift,
                stage: 0,
                about,
                front: WorldPos::default(),
                yard: WorldPos::default(),
                there: false,
                next: None,
            });
        }
        match last.and_then(|last| world.things.get_mut(last)) {
            Some(Thing {
                effect: Some(Effect::Insect { next, .. }),
                ..
            }) => *next = Some(insect),
            _ => first = Some(insect),
        }
        last = Some(insect);
    }
    first
}

/// The sound of a swarm.
const SWARM_SOUND: u16 = 0xa4;

/// A swarm's turn (`0x510120`). It is heard (sound `0xa4`, while it is
/// not sounding). On its first it makes its insects. Going
/// about, gone too far from where it was made it turns back that way,
/// give or take a little; else now and then it turns any way; and every
/// 64th turn it looks for a building of another tribe round where it was
/// made, to go after. Every eighth turn it stings the people about it.
/// Unless held, it goes on its way, or to where it is aimed. Its insects
/// keep with it, or go about the building. Each turn the insects whose
/// number ends in the turns it has left go, and at the end it is gone
/// with the rest.
///
/// (What Whirlwind does to it is not ported.)
pub(crate) fn turn(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let Some(Effect::Swarm {
        turns,
        mut stage,
        mut until_turning,
        mut heading,
        home,
        mut insects,
        mut goes_its_way,
        mut aim,
        mut held,
        mut after,
        mut step,
        mut went_after,
    }) = thing.effect
    else {
        return;
    };
    let (at, tribe) = (thing.pos, thing.tribe);
    let heard = thing.clone();
    crate::sounds::going_on(world, &heard, SWARM_SOUND, 0x40);
    match stage {
        0 => {
            insects = make_insects(world, id);
            stage = 1;
        }
        1 => {
            goes_its_way = true;
            if melee::distance_squared(home, at) > LEASH {
                until_turning = (world.random.next() & 0x1f) as i16;
                let (dx, dz) = at.delta_to(home);
                let off = (world.random.next() & 0x7f) as i32 - 0x40;
                heading = (bearing(dx, dz) + off) & 0x7ff;
            } else {
                until_turning -= 1;
                if until_turning < 0 {
                    until_turning = (world.random.next() & 0x1f) as i16;
                    heading = (world.random.next() & 0x7ff) as i32;
                }
            }
            if turns & 0x3f == 0
                && let Some(building) = look_for_building(world, home, tribe, &went_after)
            {
                after = Some(building);
                let slot = match went_after.iter().position(Option::is_none) {
                    Some(slot) => slot,
                    None => (world.random.next() % 10) as usize,
                };
                went_after[slot] = Some(building);
                stage = 2;
                step = 0;
            }
        }
        2 => match after.filter(|&building| world.things.get(building).is_some()) {
            Some(building) => {
                let mut raid = Raid {
                    step,
                    aim,
                    goes_its_way,
                    held,
                    until_turning,
                };
                if go_after(world, building, (at, tribe), insects, &mut raid) {
                    stage = 1;
                }
                Raid {
                    step,
                    aim,
                    goes_its_way,
                    held,
                    until_turning,
                } = raid;
            }
            None => stage = 1,
        },
        _ => {}
    }

    if turns & 7 == 0 {
        sting(world, at, tribe);
    }

    let mut to = at;
    if !held {
        let way = if goes_its_way {
            heading
        } else {
            let (dx, dz) = at.delta_to(aim);
            bearing(dx, dz) & 0x7ff
        };
        to = queue::moved(at, way, SPEED);
        let height = world.land.height_at(to) + LIFT;
        if let Some(thing) = world.things.get_mut(id) {
            thing.pos = to;
            thing.height = height;
        }
        world.things.move_to(id, to);
    }

    // Its insects keep with it, or go about the building, and some go.
    let mut before: Option<ThingId> = None;
    let mut insect = insects;
    while let Some(this) = insect {
        let Some(mut thing) = world.things.get(this).cloned() else {
            break;
        };
        let Some(Effect::Insect { stage, next, .. }) = thing.effect else {
            break;
        };
        match stage {
            0 => keep_with(world, &mut thing, to),
            _ => go_about(world, &mut thing),
        }
        world.things.put_back(thing);
        if (this.0 & 0xf) as i16 == turns {
            match before.and_then(|before| world.things.get_mut(before)) {
                Some(Thing {
                    effect: Some(Effect::Insect { next: after, .. }),
                    ..
                }) => *after = next,
                _ => insects = next,
            }
            world.things.remove(this);
        } else {
            before = Some(this);
        }
        insect = next;
    }

    let ended = turns >= 0 && turns - 1 <= 0;
    let turns = if turns >= 0 { turns - 1 } else { turns };
    if ended {
        let mut insect = insects;
        while let Some(this) = insect {
            insect = match world.things.get(this).and_then(|thing| thing.effect) {
                Some(Effect::Insect { next, .. }) => next,
                _ => None,
            };
            world.things.remove(this);
        }
        world.things.remove(id);
        return;
    }
    if let Some(thing) = world.things.get_mut(id) {
        thing.effect = Some(Effect::Swarm {
            turns,
            stage,
            until_turning,
            heading,
            home,
            insects,
            goes_its_way,
            aim,
            held,
            after,
            step,
            went_after,
        });
    }
}

/// How far round where it was made a swarm looks for a building to go
/// after: the first so many cells of the square rings round its cell.
const LOOKS_ROUND: u32 = 167;

/// The first building of another tribe a swarm finds round where it was
/// made, but for the last ten it went after: in the cells of the square
/// rings round that cell, not the cell itself.
fn look_for_building(
    world: &World,
    home: WorldPos,
    tribe: Option<Tribe>,
    went_after: &[Option<ThingId>; 10],
) -> Option<ThingId> {
    let (cx, cz) = home.cell();
    (0..LOOKS_ROUND).find_map(|index| {
        let (dx, dz) = rings::square(index);
        let cell = (
            (cx as i32 + dx).rem_euclid(128) as usize,
            (cz as i32 + dz).rem_euclid(128) as usize,
        );
        world.things.in_cell(cell.0, cell.1).find(|&other| {
            world.things.get(other).is_some_and(|thing| {
                matches!(thing.class, ThingClass::Building(_)) && thing.tribe != tribe
            }) && !went_after.contains(&Some(other))
        })
    })
}

/// How far a swarm going after a building has got with it.
struct Raid {
    step: u8,
    aim: WorldPos,
    goes_its_way: bool,
    held: bool,
    until_turning: i16,
}

/// How near a swarm comes to a building's yard, along each axis, before
/// it sends its insects about the building; and how many turns it waits
/// after they have stung those inside.
const NEAR_YARD: i32 = 0x6f;
const WAITS: i16 = 4;

/// A swarm goes after a building (stage 2), a step a turn as each is
/// done: it flies to the building's yard (`0x4044b0`); there it stops,
/// and its insects fly to it and on to its front (`0x404420`); once they
/// are all there, those inside come out stung; it waits; its insects fly
/// back, each drawing where it then is about the building; once they are
/// all back they draw how they set off, and it goes about again. Says
/// whether it is done.
fn go_after(
    world: &mut World,
    building: ThingId,
    (at, tribe): (WorldPos, Option<Tribe>),
    insects: Option<ThingId>,
    raid: &mut Raid,
) -> bool {
    let swarm = insect_ids(world, insects);
    let there = |world: &World, id: ThingId| {
        matches!(
            world.things.get(id).and_then(|thing| thing.effect),
            Some(Effect::Insect { there: true, .. })
        )
    };
    match raid.step {
        0 => raid.step = 1,
        1 => {
            if let Some(yard) = crate::build::building_yard(world, building) {
                raid.aim = yard;
            }
            raid.goes_its_way = false;
            raid.step = 2;
        }
        2 => {
            let apart = |to: u16, from: u16| (to as i16 as i32 - from as i16 as i32).abs();
            if apart(raid.aim.x, at.x) <= NEAR_YARD && apart(raid.aim.z, at.z) <= NEAR_YARD {
                raid.step = 3;
            }
        }
        3 => {
            let front = crate::build::building_front_and_yard(world, building)
                .map_or(WorldPos::default(), |(front, _)| front);
            for insect in &swarm {
                if let Some(Effect::Insect {
                    stage,
                    front: to,
                    yard,
                    ..
                }) = world
                    .things
                    .get_mut(*insect)
                    .and_then(|thing| thing.effect.as_mut())
                {
                    *stage = 1;
                    *yard = raid.aim;
                    *to = front;
                }
            }
            raid.held = true;
            raid.step = 4;
        }
        4 => {
            if swarm.iter().all(|&insect| there(world, insect)) {
                raid.step = 5;
            }
        }
        5 => {
            sting_inside(world, building, tribe);
            raid.step = 6;
            raid.until_turning = WAITS;
        }
        6 => {
            raid.until_turning -= 1;
            if raid.until_turning <= 0 {
                raid.step = 7;
            }
        }
        7 => {
            for insect in &swarm {
                let about: [i16; 10] = std::array::from_fn(|_| spread(world, SPREAD));
                if let Some(Effect::Insect {
                    stage, about: was, ..
                }) = world
                    .things
                    .get_mut(*insect)
                    .and_then(|thing| thing.effect.as_mut())
                {
                    *stage = 3;
                    *was = about;
                }
            }
            raid.step = 8;
        }
        8 => {
            if !swarm.iter().any(|&insect| there(world, insect)) {
                raid.step = 9;
            }
        }
        9 => {
            for insect in &swarm {
                let set_off: [i16; 3] =
                    std::array::from_fn(|_| (world.random.next() & 0x7f) as i16);
                if let Some(Effect::Insect { velocity, .. }) = world
                    .things
                    .get_mut(*insect)
                    .and_then(|thing| thing.effect.as_mut())
                {
                    *velocity = set_off;
                }
            }
            raid.held = false;
            return true;
        }
        _ => {}
    }
    false
}

/// The insects of a swarm, the first first.
fn insect_ids(world: &World, first: Option<ThingId>) -> Vec<ThingId> {
    let mut ids = Vec::new();
    let mut insect = first;
    while let Some(this) = insect {
        ids.push(this);
        insect = match world.things.get(this).and_then(|thing| thing.effect) {
            Some(Effect::Insect { next, .. }) => next,
            _ => None,
        };
    }
    ids
}

/// Those inside a building a swarm has gone after come out of it, one at
/// a time (`0x407490`), stung, and lose life as one stung outside does.
/// (One with flag `0x800` of `0x10` is removed instead, and what more is
/// done to one of model 5, `0x4de7f0`, is not ported; nobody inside has
/// been seen.)
fn sting_inside(world: &mut World, building: ThingId, tribe: Option<Tribe>) {
    let Some(record) = world.things.get(building).and_then(|thing| thing.building) else {
        return;
    };
    for person in record.inside.into_iter().flatten() {
        let Some(mut thing) = world.things.get(person).cloned() else {
            continue;
        };
        crate::huts::leave(world, &mut thing, building);
        // It comes out with no new order to see to (flag `0x10` of
        // `0x0c`, which coming out sets): it runs about stung.
        if let Some(person) = thing.person.as_mut() {
            person.new_order = false;
        }
        if thing
            .person
            .is_some_and(|person| !people::past_saving(person.state))
        {
            people::enter(world, &mut thing, State::STUNG);
        }
        people::unmask(&mut thing);
        melee::hurt(
            &world.rules,
            &mut thing,
            tribe,
            world.rules.swarm_hurt,
            true,
        );
        world.things.put_back(thing);
    }
}

/// An insect goes about a building its swarm has gone after: to the
/// building's yard, where the swarm is (stage 1, its speed first set to
/// half the way there; the places it is about the building at come in by
/// 2 each turn), on to its front, noting once it is there (stage 2), and
/// back to the yard (stage 3), where it keeps with the swarm again.
fn go_about(world: &mut World, thing: &mut Thing) {
    let Some(Effect::Insect {
        mut stage,
        mut about,
        front,
        yard,
        mut there,
        ..
    }) = thing.effect
    else {
        return;
    };
    match stage {
        1 => {
            // (`0x5112d0`.)
            for place in &mut about {
                if *place != 0 {
                    *place = (*place - 2).max(0);
                }
            }
            if fly_to(world, thing, yard, true) {
                stage = 2;
            }
        }
        2 => {
            if fly_to(world, thing, front, false) {
                there = true;
            }
        }
        3 => {
            if fly_to(world, thing, yard, false) {
                there = false;
                stage = 0;
            }
        }
        _ => {}
    }
    if let Some(Effect::Insect {
        stage: was,
        about: was_about,
        there: was_there,
        ..
    }) = thing.effect.as_mut()
    {
        *was = stage;
        *was_about = about;
        *was_there = there;
    }
}

/// How near an insect comes to where it flies about a building, along
/// both axes together; and how fast it may go there along either.
const INSECT_REACH: i32 = 200;
const ABOUT_SPEED: i16 = 0x40;

/// An insect flies towards a place (`0x511180`): unless it is near
/// enough, which it says, it speeds up towards it, the more along the
/// axis it is further off on, up to a limit, moves, and comes down
/// towards the height it keeps above the ground, but never below the
/// ground. Set `from_half`, its speed is first half the way there.
fn fly_to(world: &mut World, thing: &mut Thing, to: WorldPos, from_half: bool) -> bool {
    let Some(Effect::Insect {
        mut velocity, lift, ..
    }) = thing.effect
    else {
        return false;
    };
    let dx = to.x as i16 as i32 - thing.pos.x as i16 as i32;
    let dz = to.z as i16 as i32 - thing.pos.z as i16 as i32;
    if from_half {
        velocity[0] = (dx / 2) as i16;
        velocity[2] = (dz / 2) as i16;
    }
    let far = dx.abs() + dz.abs();
    let near = far < INSECT_REACH;
    if !near {
        let speed_up = |speed: i16, along: i32| {
            speed
                .wrapping_add(((along << 5) / far) as i16)
                .clamp(-ABOUT_SPEED, ABOUT_SPEED)
        };
        velocity[0] = speed_up(velocity[0], dx);
        velocity[2] = speed_up(velocity[2], dz);
        let to = thing.pos.offset(velocity[0] as i32, velocity[2] as i32);
        let ground = world.land.height_at(to);
        let keep = lift + ground;
        let mut height = thing.height;
        if keep < height {
            height -= SINKING;
            if height < keep {
                height = keep;
            }
        }
        if ground > height {
            height = ground + ABOVE_GROUND;
        }
        thing.pos = to;
        thing.height = height;
        world.things.move_to(thing.id, to);
    }
    if let Some(Effect::Insect { velocity: kept, .. }) = thing.effect.as_mut() {
        *kept = velocity;
    }
    near
}

/// An insect keeps with its swarm (`0x511020`): it speeds up towards it,
/// the more along the axis it is further off on, up to a limit, and
/// comes down towards the height it keeps above the ground, but never
/// below the ground.
fn keep_with(world: &mut World, thing: &mut Thing, swarm: WorldPos) {
    let Some(Effect::Insect {
        mut velocity, lift, ..
    }) = thing.effect
    else {
        return;
    };
    let apart = |to: u16, from: u16| {
        let apart = to as i16 as i32 - from as i16 as i32;
        if apart > 0x8000 {
            apart - 0x10000
        } else if apart < -0x8000 {
            apart + 0x10000
        } else {
            apart
        }
    };
    let (dx, dz) = (apart(swarm.x, thing.pos.x), apart(swarm.z, thing.pos.z));
    let far = (dx.abs() + dz.abs()).max(1);
    let speed_up = |speed: i16, along: i32| {
        speed
            .wrapping_add(((along << 5) / far) as i16)
            .clamp(-INSECT_SPEED, INSECT_SPEED)
    };
    velocity[0] = speed_up(velocity[0], dx);
    velocity[2] = speed_up(velocity[2], dz);
    let to = thing.pos.offset(velocity[0] as i32, velocity[2] as i32);
    let ground = world.land.height_at(to);
    let keep = lift + ground;
    let mut height = thing.height;
    if keep < height {
        height -= SINKING;
        if height < keep {
            height = keep;
        }
    }
    if ground > height {
        height = ground + ABOVE_GROUND;
    }
    thing.pos = to;
    thing.height = height;
    world.things.move_to(thing.id, to);
    if let Some(Effect::Insect { velocity: kept, .. }) = thing.effect.as_mut() {
        *kept = velocity;
    }
}

/// A swarm stings the people of other tribes in its cell and the first
/// seven cells of the square ring round it: but for shamans and the
/// angel of death, and those inside or in state 23. Each runs about
/// stung, again if it was already, and loses life.
fn sting(world: &mut World, at: WorldPos, tribe: Option<Tribe>) {
    let (cx, cz) = at.cell();
    for index in 0..8 {
        let (dx, dz) = if index == 0 {
            (0, 0)
        } else {
            rings::square(index - 1)
        };
        let cell = (
            (cx as i32 + dx).rem_euclid(128) as usize,
            (cz as i32 + dz).rem_euclid(128) as usize,
        );
        let there: Vec<ThingId> = world.things.in_cell(cell.0, cell.1).collect();
        for other in there {
            let Some(mut thing) = world.things.get(other).cloned() else {
                continue;
            };
            let ThingClass::Person(kind) = thing.class else {
                continue;
            };
            let Some(person) = thing.person else {
                continue;
            };
            if person.inside
                || person.state == State(23)
                || thing.tribe == tribe
                || matches!(kind, PersonKind::Shaman | PersonKind::AngelOfDeath)
            {
                continue;
            }
            people::enter(world, &mut thing, State::STUNG);
            people::unmask(&mut thing);
            melee::hurt(
                &world.rules,
                &mut thing,
                tribe,
                world.rules.swarm_hurt,
                true,
            );
            world.things.put_back(thing);
        }
    }
}

/// Going into state 26, stung (`0x4d2740`): it runs off a way drawn from
/// the game's seed, and gives up the route it was walking.
pub(crate) fn begin_stung(world: &mut World, thing: &mut Thing) {
    let angle = (world.random.next() & 0x7ff) as i32;
    crate::routes::give_up(&mut world.routes, thing);
    if let Some(person) = thing.person.as_mut() {
        person.countdown = STUNG_TURNS;
    }
    if let Some(motion) = thing.motion.as_mut() {
        motion.speed = STUNG_SPEED;
        people::face(motion, angle);
    }
}

/// A turn of one stung (state 26, in `0x4d32b0`): it is heard (sound
/// `0x51`, while it is not sounding), runs on until its time is up, and
/// then is back in its kind's default state, meaning to rest in the
/// middle of the cell it is in.
pub(crate) fn stung(world: &mut World, thing: &mut Thing) -> Option<State> {
    let ThingClass::Person(kind) = thing.class else {
        return None;
    };
    crate::sounds::going_on(world, thing, crate::fire::ON_FIRE, 0);
    let person = thing.person.as_mut()?;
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
    Some(people::default_state(world, kind))
}
