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
            begun: false,
            until_turning,
            heading,
            home: at,
            insects: None,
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

/// A swarm's turn (`0x510120`). On its first it makes its insects. Then,
/// gone too far from where it was made, it turns back that way, give or
/// take a little; else now and then it turns any way. Every eighth turn
/// it stings the people about it. It goes on its way, and its insects
/// keep with it. Each turn the insects whose number ends in the turns it
/// has left go, and at the end it is gone with the rest.
///
/// (Every 64th turn it looks for a building of another tribe within six
/// cells, to fly about and spoil; that, and what Whirlwind does to it,
/// are not ported.)
pub(crate) fn turn(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let Some(Effect::Swarm {
        turns,
        begun,
        mut until_turning,
        mut heading,
        home,
        mut insects,
    }) = thing.effect
    else {
        return;
    };
    let (at, tribe) = (thing.pos, thing.tribe);
    if !begun {
        insects = make_insects(world, id);
    } else if melee::distance_squared(home, at) > LEASH {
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

    if turns & 7 == 0 {
        sting(world, at, tribe);
    }

    let to = queue::moved(at, heading, SPEED);
    let height = world.land.height_at(to) + LIFT;
    if let Some(thing) = world.things.get_mut(id) {
        thing.pos = to;
        thing.height = height;
    }
    world.things.move_to(id, to);

    // Its insects keep with it, and some go.
    let mut before: Option<ThingId> = None;
    let mut insect = insects;
    while let Some(this) = insect {
        let Some(mut thing) = world.things.get(this).cloned() else {
            break;
        };
        let Some(Effect::Insect { stage, next, .. }) = thing.effect else {
            break;
        };
        if stage == 0 {
            keep_with(world, &mut thing, to);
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
            begun: true,
            until_turning,
            heading,
            home,
            insects,
        });
    }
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

/// A turn of one stung (state 26): it runs on until its time is up,
/// and then is back in its kind's default state, meaning to rest in the
/// middle of the cell it is in.
pub(crate) fn stung(world: &World, thing: &mut Thing) -> Option<State> {
    let ThingClass::Person(kind) = thing.class else {
        return None;
    };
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
