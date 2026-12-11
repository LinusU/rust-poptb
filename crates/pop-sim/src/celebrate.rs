//! The winning tribe's people celebrate (state 41, `0x4e0af0`): they mill
//! about, cheer, gather in rings and dance in lines behind a leader. See
//! "Celebrating" under "People" in `docs/original-engine.md`.

use pop_world::person::State;
use pop_world::{Aim, PersonKind, Thing, ThingClass, ThingId, World, WorldPos};

use crate::motion::bearing;
use crate::{routes, spells};

/// The stages of celebrating (`0x2d`).
mod stage {
    pub const BEGIN: u8 = 0;
    pub const MILL: u8 = 1;
    pub const SHOOT: u8 = 2;
    pub const RING: u8 = 3;
    pub const JOIN: u8 = 4;
    pub const LEAD: u8 = 5;
    pub const FOLLOW: u8 = 6;
    pub const ABOARD: u8 = 7;
    pub const SHAMAN: u8 = 8;
}

/// What one milling about does (`0xa8`): skips about, walks, or cheers.
mod step {
    pub const SKIP: u8 = 0;
    pub const WALK: u8 = 1;
    pub const CHEER: u8 = 2;
}

/// How much those near count for, by what they do, in choosing what to do
/// next (`0x5d4858`); within how far, squared.
const WEIGHTS: [u16; 3] = [1, 1, 4];
const NEAR: i32 = 400 * 400;
/// How many times one mills about before it chooses at random.
const CHOICES: u8 = 4;
/// How far either side of the way to where it rests one milling about
/// faces.
const SPREAD: u32 = 0x58e;
/// How far from the middle of the cell a ring stands, how near its place
/// one has to be, how many make a ring dance, and how fast it turns.
const RING_REACH: i32 = 0x80;
const RING_NEAR: i32 = 0xc;
const RING_DANCES: usize = 6;
const RING_TURNS: i32 = 0x5b;
/// The most joining a ring.
const RING_MOST: usize = 6;
/// A dance's steps (`0x5d4868`): how long each lasts, the next, whether
/// the line follows the leader, and whether the leader turns.
const DANCE: [(i8, u8, bool, bool); 4] = [
    (0xb, 1, true, true),
    (2, 2, false, false),
    (2, 3, false, false),
    (4, 0, false, false),
];
/// How far behind one in the line the next keeps, and how far either
/// side the leader turns.
const LINE_GAP: i32 = 0x60;
const LEADER_TURNS: u32 = 0x471;

/// Every other tribe beaten, the player has won (`0x418e30`): each of its
/// people but its angels, oldest first, celebrates, unless past saving.
pub fn won(world: &mut World, tribe: pop_world::Tribe) {
    if world.won {
        return;
    }
    world.won = true;
    all_celebrate(world, tribe);
}

/// Whether one whose orders have run out goes to celebrate (`0x4e32a0`),
/// in a game of one player that is over: with the player beaten, once no
/// more than one tribe is left; with the player the winner, one of the
/// player's.
pub(crate) fn joins(world: &World, tribe: Option<pop_world::Tribe>) -> bool {
    let player = pop_world::Tribe::Blue;
    if world.several_players {
        false
    } else if world.tribes[player.index()].out != 0 {
        let left = world.tribes.iter().filter(|t| t.in_play && t.out == 0);
        left.count() <= 1
    } else {
        world.won && tribe == Some(player)
    }
}

/// Each of a tribe's people but its angels, oldest first, celebrates,
/// unless past saving.
pub(crate) fn all_celebrate(world: &mut World, tribe: pop_world::Tribe) {
    let order: Vec<ThingId> = world.things.turn_order().into_iter().rev().collect();
    for id in order {
        let Some(mut thing) = world.things.get(id).cloned() else {
            continue;
        };
        let (ThingClass::Person(kind), Some(person)) = (thing.class, thing.person) else {
            continue;
        };
        if thing.tribe != Some(tribe)
            || thing.dormant
            || matches!(kind, PersonKind::AngelOfDeath | PersonKind::Wild)
            || crate::people::past_saving(person.state)
        {
            continue;
        }
        crate::people::enter(world, &mut thing, State::CELEBRATING);
        world.things.put_back(thing);
    }
}

/// Going into state 41 (`0x4d2740`): at stage 0, and its first turn there
/// and then.
pub(crate) fn begin(world: &mut World, thing: &mut Thing) {
    if let Some(person) = thing.person.as_mut() {
        person.stage = stage::BEGIN;
        person.entered = true;
    }
    turn(world, thing);
}

/// A turn of celebrating, by stage.
pub(crate) fn turn(world: &mut World, thing: &mut Thing) {
    let Some(person) = thing.person else {
        return;
    };
    match person.stage {
        stage::BEGIN => begin_stage(world, thing),
        stage::MILL => mill(world, thing),
        stage::RING => ring(world, thing),
        stage::JOIN => join(world, thing),
        stage::LEAD => lead(world, thing),
        stage::FOLLOW => follow(world, thing),
        stage::SHAMAN => shaman(world, thing),
        stage::SHOOT => shoot(world, thing),
        stage::ABOARD => aboard(world, thing),
        _ => {}
    }
}

fn kind(thing: &Thing) -> PersonKind {
    match thing.class {
        ThingClass::Person(kind) => kind,
        _ => PersonKind::Brave,
    }
}

/// What it is shown doing goes by the drawing alone (`0x4d4040`), but
/// for one off its feet on the ground, which is no longer shown facing
/// backwards.
fn show_footing(thing: &mut Thing) {
    if let Some(motion) = thing.motion.as_mut()
        && motion.lost_footing
        && !motion.airborne
    {
        motion.faces_backwards = false;
    }
}

fn draw(world: &mut World) -> u32 {
    world.random.next()
}

/// Draws a speed for walking.
fn set_off(world: &mut World, thing: &mut Thing) -> i32 {
    let bloodlust = thing.person.is_some_and(|person| person.bloodlust != 0);
    let speed = world
        .rules
        .roll_speed_for(kind(thing), bloodlust, &mut world.random);
    if let Some(motion) = thing.motion.as_mut() {
        motion.speed = speed;
    }
    speed
}

fn stop(thing: &mut Thing) {
    if let Some(motion) = thing.motion.as_mut() {
        motion.speed = 0;
    }
}

/// Its route given up, it turns to a way (`0x4ea460`, flags `0x1080`).
fn face(world: &mut World, thing: &mut Thing, angle: i32) {
    routes::give_up(&mut world.routes, thing);
    if let Some(motion) = thing.motion.as_mut() {
        motion.aim = Aim::Facing(angle & 0x7ff);
        motion.re_aim = true;
    }
}

/// Turns it there and then to a way.
fn turn_now(world: &mut World, thing: &mut Thing, angle: i32) {
    face(world, thing, angle);
    if let Some(motion) = thing.motion.as_mut() {
        motion.heading = angle;
        thing.angle = if motion.faces_backwards {
            (angle + 0x400) & 0x7ff
        } else {
            angle
        };
    }
}

fn towards(from: WorldPos, to: WorldPos) -> i32 {
    let (dx, dz) = from.delta_to(to);
    bearing(dx, dz) & 0x7ff
}

fn set_count(thing: &mut Thing, count: i8) {
    if let Some(person) = thing.person.as_mut() {
        person.wander = count;
        person.settling = count as u8;
    }
}

/// Counts its count down; whether it has run out.
fn count_down(thing: &mut Thing) -> bool {
    let Some(person) = thing.person.as_mut() else {
        return false;
    };
    person.wander = person.wander.wrapping_sub(1);
    person.settling = person.wander as u8;
    person.wander <= 0
}

fn to_stage(thing: &mut Thing, to: u8) {
    if let Some(person) = thing.person.as_mut() {
        person.stage = to;
        person.entered = true;
    }
}

/// Who of its tribe celebrates in the cell a place is in, but for one.
fn celebrating_in(world: &World, at: WorldPos, tribe: Option<pop_world::Tribe>) -> Vec<ThingId> {
    let (cx, cz) = at.cell();
    world
        .things
        .in_cell(cx, cz)
        .filter(|&id| {
            world.things.get(id).is_some_and(|other| {
                matches!(other.class, ThingClass::Person(_))
                    && other.tribe == tribe
                    && other.person.is_some_and(|p| p.state == State::CELEBRATING)
            })
        })
        .collect()
}

/// A person of its tribe that celebrates, this one as it is now.
fn person_of(world: &World, thing: &Thing, id: ThingId) -> Option<Thing> {
    if id == thing.id {
        return Some(thing.clone());
    }
    world.things.get(id).cloned()
}

/// Stage 0, as it begins: it lays down what wood it carries, each log
/// heard, stops, and is shown standing; then the shaman goes to stage 8,
/// one in a vehicle to stage 7, the others to stage 1.
fn begin_stage(world: &mut World, thing: &mut Thing) {
    let Some(person) = thing.person.as_mut() else {
        return;
    };
    if !person.entered {
        return;
    }
    person.entered = false;
    person.idle = 0;
    person.arena_place = 0;
    person.target = None;
    crate::wood::lay_down(world, thing);
    stop(thing);
    show_footing(thing);
    // One inside a building comes out of it.
    if thing.person.is_some_and(|person| person.inside) {
        let (cx, cz) = thing.pos.cell();
        if let Some(building) = world.land.taken_by(cx as i32, cz as i32) {
            crate::huts::leave(world, thing, building);
            // It is not left with the new order one let out has.
            if let Some(person) = thing.person.as_mut() {
                person.new_order = false;
            }
        }
    }
    let next = if kind(thing) == PersonKind::Shaman {
        stage::SHAMAN
    } else if thing.person.is_some_and(|person| person.vehicle.is_some()) {
        stage::ABOARD
    } else {
        stage::MILL
    };
    if let Some(person) = thing.person.as_mut() {
        person.activity = step::SKIP;
        person.fresh = true;
    }
    to_stage(thing, next);
}

/// Stage 7, in a vehicle (`0x4e0af0`, case 7): every fourth turn of its
/// it turns to its tribe's shaman, if there is one; once out of the
/// vehicle it mills about (stage 1), skipping. (What it is shown doing,
/// group 3 of `0x5a6d50`, is not kept, as elsewhere in celebrating.)
fn aboard(world: &mut World, thing: &mut Thing) {
    if let Some(person) = thing.person.as_mut() {
        person.entered = false;
    }
    if thing.age & 3 == 0
        && let Some(tribe) = thing.tribe
        && let Some(shaman) = spells::shaman(world, tribe).and_then(|id| world.things.get(id))
    {
        let angle = towards(thing.pos, shaman.pos);
        face(world, thing, angle);
    }
    if thing.person.is_some_and(|person| person.vehicle.is_none()) {
        if let Some(person) = thing.person.as_mut() {
            person.activity = step::SKIP;
            person.fresh = true;
        }
        to_stage(thing, stage::MILL);
    }
}

/// Stage 1, milling about: it skips about, walks or cheers, facing about
/// where it rests, and among enough of the same, gathers in a ring.
fn mill(world: &mut World, thing: &mut Thing) {
    let Some(person) = thing.person.as_mut() else {
        return;
    };
    if person.entered {
        person.entered = false;
        person.fresh = true;
        person.countdown = 0;
        person.activity = step::SKIP;
        person.moving_up = 0;
    }
    let (mut moving, mut set_out, mut done) = (false, false, false);
    match person.activity {
        step::SKIP => {
            if std::mem::take(&mut person.fresh) {
                let count = (draw(world) & 7) as i8 + 8;
                set_count(thing, count);
                if let Some(person) = thing.person.as_mut() {
                    person.countdown = count as i16;
                }
                set_off(world, thing);
                set_out = true;
            }
            moving = true;
            done = count_down(thing);
        }
        step::WALK => {
            if std::mem::take(&mut person.fresh) {
                let count = (draw(world) & 0xf) as i8 + 0x10;
                set_count(thing, count);
                let speed = set_off(world, thing);
                if let Some(motion) = thing.motion.as_mut() {
                    motion.speed = speed / 3;
                }
            }
            moving = true;
            done = count_down(thing);
        }
        step::CHEER => {
            if std::mem::take(&mut person.fresh) {
                stop(thing);
                let count = (draw(world) & 0xf) as i8 + 0x10;
                set_count(thing, count);
            }
            if thing.age & 3 == 0
                && let Some(tribe) = thing.tribe
                && let Some(shaman) = spells::shaman(world, tribe)
                && let Some(at) = world.things.get(shaman).map(|it| it.pos)
            {
                let angle = towards(thing.pos, at);
                face(world, thing, angle);
            }
            done = count_down(thing);
        }
        _ => {}
    }
    if moving || set_out {
        let due = thing.person.as_mut().is_some_and(|person| {
            person.countdown -= 1;
            person.countdown <= 0
        });
        if due || set_out {
            let countdown = (draw(world) & 0xf) as i16 + 6;
            let rest = thing.person.map_or(thing.pos, |person| person.rest);
            let angle = towards(thing.pos, rest);
            let off = (draw(world) % SPREAD) as i32 - (SPREAD / 2) as i32;
            if let Some(person) = thing.person.as_mut() {
                person.countdown = countdown;
            }
            face(world, thing, angle + off);
        }
    }
    let now = thing.person.map_or(0, |person| person.activity);
    if !done && now == step::WALK {
        let (mut idle, mut ring, mut joining) = (0, false, 0);
        for id in celebrating_in(world, thing.pos, thing.tribe) {
            if id == thing.id {
                continue;
            }
            let Some(other) = world.things.get(id).and_then(|it| it.person) else {
                continue;
            };
            match other.stage {
                stage::MILL if other.activity <= step::WALK => idle += 1,
                stage::RING => ring = true,
                stage::JOIN => joining += 1,
                _ => {}
            }
        }
        if joining <= RING_MOST && (ring || idle >= 3) {
            stop(thing);
            to_stage(thing, if ring { stage::JOIN } else { stage::RING });
        }
    }
    if !done {
        return;
    }
    let tried = thing.person.map_or(0, |person| person.moving_up);
    if let Some(person) = thing.person.as_mut() {
        person.moving_up = tried + 1;
    }
    let next = if tried >= CHOICES {
        None
    } else {
        weigh(world, thing)
    };
    let next = match next {
        Some(next) => next,
        None => {
            if let Some(person) = thing.person.as_mut() {
                person.moving_up = 0;
            }
            if now == step::SKIP {
                if draw(world) & 7 <= 3 {
                    step::WALK
                } else {
                    step::CHEER
                }
            } else {
                step::SKIP
            }
        }
    };
    if let Some(person) = thing.person.as_mut() {
        person.fresh = true;
        person.activity = next;
    }
    if kind(thing) == PersonKind::Firewarrior && draw(world) & 3 == 0 {
        to_stage(thing, stage::SHOOT);
    }
}

/// What those milling about within 400 of it in the nine cells round its
/// own do, each counted by its weight: it does what is done least (the
/// first of equals in skipping, walking, cheering); none if nobody is
/// near.
fn weigh(world: &World, thing: &Thing) -> Option<u8> {
    let (cx, cz) = thing.pos.cell();
    let mut counts = [(0u16, step::SKIP), (0u16, step::WALK), (0u16, step::CHEER)];
    let mut near = 0;
    for dz in -1i32..=1 {
        for dx in -1i32..=1 {
            let (x, z) = (
                (cx as i32 + dx).rem_euclid(128) as usize,
                (cz as i32 + dz).rem_euclid(128) as usize,
            );
            for id in world.things.in_cell(x, z) {
                let Some(other) = world.things.get(id) else {
                    continue;
                };
                let Some(person) = other.person else {
                    continue;
                };
                if id == thing.id
                    || other.tribe != thing.tribe
                    || person.state != State::CELEBRATING
                    || person.stage != stage::MILL
                {
                    continue;
                }
                let (ddx, ddz) = thing.pos.delta_to(other.pos);
                if ddx * ddx + ddz * ddz > NEAR {
                    continue;
                }
                near += 1;
                if let Some(count) = counts.get_mut(person.activity as usize) {
                    count.0 += WEIGHTS[person.activity as usize];
                }
            }
        }
    }
    if near == 0 {
        return None;
    }
    loop {
        let mut sorted = true;
        for i in 0..2 {
            if counts[i + 1].0 < counts[i].0 {
                counts.swap(i, i + 1);
                sorted = false;
            }
        }
        if sorted {
            break;
        }
    }
    Some(counts[0].1)
}

/// Stage 3, a ring: those of the cell in stages 3 and 4 stand evenly
/// round its middle, `0x80` out, from a way drawn that turns by `0x5b`
/// every eighth turn, facing in; six or more, and it leads a dance. For
/// 40 to 71 turns, or until nobody is there, then stage 1.
fn ring(world: &mut World, thing: &mut Thing) {
    if thing.person.is_some_and(|person| person.entered) {
        let count = (draw(world) & 0x1f) as i8 + 0x28;
        let way = (draw(world) & 0x7ff) as i16;
        if let Some(person) = thing.person.as_mut() {
            person.entered = false;
            person.countdown = way;
        }
        set_count(thing, count);
        set_off(world, thing);
    }
    let ringed: Vec<ThingId> = celebrating_in(world, thing.pos, thing.tribe)
        .into_iter()
        .filter(|&id| {
            person_of(world, thing, id)
                .and_then(|it| it.person)
                .is_some_and(|p| matches!(p.stage, stage::RING | stage::JOIN))
        })
        .collect();
    if ringed.is_empty() {
        set_count(thing, 0);
    } else {
        let apart = 0x800 / ringed.len() as i32;
        let mut way = thing.person.map_or(0, |person| person.countdown as i32);
        let middle = WorldPos::new(
            (thing.pos.x & !0x1ff) + 0x100,
            (thing.pos.z & !0x1ff) + 0x100,
        );
        for &id in &ringed {
            let Some(mut other) = person_of(world, thing, id) else {
                continue;
            };
            if let Some(motion) = other.motion.as_mut() {
                motion.slows_to_stop = true;
                motion.turns_at_once = true;
            }
            let place = crate::angel::along(middle, way & 0x7ff, RING_REACH);
            let (dx, dz) = other.pos.delta_to(place);
            if dx.abs() >= RING_NEAR || dz.abs() >= RING_NEAR {
                crate::build::go_straight(world, &mut other, place);
                if other.motion.is_some_and(|motion| motion.speed == 0) {
                    set_off(world, &mut other);
                }
            } else {
                stop(&mut other);
                let angle = towards(other.pos, middle);
                turn_now(world, &mut other, angle);
            }
            way = (way + apart) & 0x7ff;
            if id == thing.id {
                *thing = other;
            } else {
                world.things.put_back(other);
            }
        }
        if ringed.len() >= RING_DANCES {
            to_stage(thing, stage::LEAD);
        }
    }
    if thing.age & 7 == 0
        && let Some(person) = thing.person.as_mut()
    {
        person.countdown = (person.countdown + RING_TURNS as i16) & 0x7ff;
    }
    if count_down(thing) {
        to_stage(thing, stage::MILL);
    }
}

/// Stage 4, joining a ring in its cell: with no ring there, or seven or
/// more joining it, stage 1.
fn join(world: &mut World, thing: &mut Thing) {
    let (mut ring, mut joining) = (false, 0);
    for id in celebrating_in(world, thing.pos, thing.tribe) {
        match person_of(world, thing, id)
            .and_then(|it| it.person)
            .map(|p| p.stage)
        {
            Some(stage::RING) => ring = true,
            Some(stage::JOIN) => joining += 1,
            _ => {}
        }
    }
    if !ring || joining > RING_MOST {
        to_stage(thing, stage::MILL);
        return;
    }
    if thing.person.is_some_and(|person| person.entered) {
        if let Some(person) = thing.person.as_mut() {
            person.entered = false;
        }
        set_off(world, thing);
    }
}

/// Stage 5, leading a dance for 256 to 511 turns: it goes through the
/// dance's steps, and those behind it in line (`0x74`, each naming the
/// next) follow, or face the one ahead; every eighth turn those milling
/// about or in rings in the cells of the line join it.
fn lead(world: &mut World, thing: &mut Thing) {
    let mut begun = false;
    if thing.person.is_some_and(|person| person.entered) {
        begun = true;
        let countdown = (draw(world) & 0xff) as i16 + 0x100;
        if let Some(person) = thing.person.as_mut() {
            person.entered = false;
            person.activity = 0;
            person.fresh = true;
            person.countdown = countdown;
            person.arena_place = 0;
        }
    }
    let Some(person) = thing.person else {
        return;
    };
    let was = person.activity;
    let (_, _, follows, _) = DANCE[was as usize % DANCE.len()];
    let mut moved = false;
    let mut turns = false;
    if person.fresh {
        moved = true;
        let (count, _, _, leader_turns) = DANCE[was as usize % DANCE.len()];
        turns = leader_turns;
        set_count(thing, count);
        if let Some(person) = thing.person.as_mut() {
            person.fresh = false;
        }
    }
    if count_down(thing) {
        let (_, next, _, _) = DANCE[was as usize % DANCE.len()];
        if let Some(person) = thing.person.as_mut() {
            person.activity = next;
            person.fresh = true;
        }
    }
    let now = thing.person.map_or(0, |person| person.activity);
    if moved {
        dance_step(thing, now);
    }
    if turns {
        let off = (draw(world) % LEADER_TURNS) as i32 - (LEADER_TURNS / 2) as i32;
        let heading = thing.motion.map_or(0, |motion| motion.heading);
        face(world, thing, heading + off);
    }
    // Those behind it in line.
    let mut whole = true;
    let mut ahead = thing.pos;
    let mut next = thing.person.map_or(0, |person| person.arena_place);
    let mut line = vec![thing.id];
    while next != 0 {
        let id = ThingId(next as u16 as u32);
        let Some(mut other) = world.things.get(id).cloned() else {
            break;
        };
        if other
            .person
            .is_none_or(|p| p.state != State::CELEBRATING || p.stage != stage::FOLLOW)
        {
            whole = false;
            break;
        }
        if moved {
            dance_step(&mut other, was);
        }
        if follows {
            if let Some(motion) = other.motion.as_mut() {
                motion.slows_to_stop = true;
                motion.turns_at_once = true;
            }
            let way = towards(ahead, other.pos);
            let place = crate::angel::along(ahead, way, LINE_GAP);
            crate::build::go_straight(world, &mut other, place);
        } else {
            let angle = towards(other.pos, ahead);
            turn_now(world, &mut other, angle);
        }
        ahead = other.pos;
        next = other.person.map_or(0, |person| person.arena_place);
        line.push(id);
        world.things.put_back(other);
    }
    if whole {
        if thing.age & 7 == 0 {
            begun = true;
        }
        if begun {
            let mut last = None;
            for &id in &line {
                let Some(at) = person_of(world, thing, id).map(|it| it.pos) else {
                    continue;
                };
                let cell = at.cell();
                if last == Some(cell) {
                    continue;
                }
                last = Some(cell);
                for other in celebrating_in(world, at, thing.tribe) {
                    let Some(mut it) = person_of(world, thing, other) else {
                        continue;
                    };
                    let Some(p) = it.person.as_mut() else {
                        continue;
                    };
                    if !matches!(
                        p.stage,
                        stage::MILL | stage::SHOOT | stage::RING | stage::JOIN
                    ) {
                        continue;
                    }
                    p.stage = stage::FOLLOW;
                    p.entered = true;
                    p.target = Some(thing.id);
                    p.arena_place = 0;
                    if other == thing.id {
                        *thing = it;
                    } else {
                        world.things.put_back(it);
                    }
                }
            }
        }
    } else if let Some(person) = thing.person.as_mut() {
        person.countdown = 0;
    }
    let Some(person) = thing.person.as_mut() else {
        return;
    };
    person.countdown -= 1;
    if person.countdown <= 0 {
        person.entered = true;
        person.arena_place = 0;
        person.stage = stage::MILL;
    }
}

/// A step of the dance (`0x4e2610`): 0 walks on, slowly for the leader;
/// 1 stands; 2 and 3 clap.
fn dance_step(thing: &mut Thing, step: u8) {
    let leads = thing
        .person
        .is_some_and(|person| person.stage == stage::LEAD);
    match step {
        0 => {
            if let Some(motion) = thing.motion.as_mut() {
                motion.speed = if leads { 0x28 } else { 0x50 };
            }
            show_footing(thing);
        }
        1 => {
            stop(thing);
            show_footing(thing);
        }
        2 | 3 => {
            stop(thing);
        }
        _ => {}
    }
}

/// Stage 6, in a dance's line: as it begins it goes to the end of its
/// leader's line; once the leader no longer leads, stage 1.
fn follow(world: &mut World, thing: &mut Thing) {
    let leader = thing
        .person
        .and_then(|person| person.target)
        .filter(|&leader| {
            world
                .things
                .get(leader)
                .is_some_and(|it| it.person.is_some_and(|p| p.stage == stage::LEAD))
        });
    if thing.person.is_some_and(|person| person.entered) {
        if let Some(person) = thing.person.as_mut() {
            person.arena_place = 0;
            person.entered = false;
        }
        if let Some(leader) = leader {
            let me = thing.id.0 as i16;
            let mut at = leader;
            loop {
                let Some(it) = world.things.get(at) else {
                    break;
                };
                let next = it.person.map_or(0, |person| person.arena_place);
                if next == 0 {
                    if let Some(person) = world.things.get_mut(at).and_then(|it| it.person.as_mut())
                    {
                        person.arena_place = me;
                    }
                    break;
                }
                let next = ThingId(next as u16 as u32);
                if next == thing.id || world.things.get(next).is_none() {
                    break;
                }
                at = next;
            }
        }
    }
    if leader.is_some() {
        return;
    }
    if let Some(person) = thing.person.as_mut() {
        person.arena_place = 0;
        person.target = None;
    }
    to_stage(thing, stage::MILL);
}

/// Stage 8, the shaman: she stands, and every 32 to 63 turns turns to a
/// way drawn.
/// The steps of shooting into the air.
mod shooting {
    pub const AIM: u8 = 1;
    pub const LOWER: u8 = 2;
}

/// How long a firewarrior shooting into the air takes over the shot,
/// observed: the original works it out from the drawing (`0x5a6afb` and
/// the table at `0x59df44`).
const SHOOTING_TURNS: i16 = 5;
/// How long it then stands before it mills about again.
const SHOT_LINGERS: i16 = 0x10;
/// How far ahead of it, and how far above it, it shoots.
const SHOOTS_AHEAD: i32 = 0x500;
const SHOOTS_UP: i16 = 0xc00;

/// Stage 2, a firewarrior shooting into the air (`0x4e0af0`, case 2). It
/// begins at step 1. Step 1, fresh: it stops, and shoots (`0x51fbf0`) at
/// the place [`SHOOTS_AHEAD`] the way it heads, [`SHOOTS_UP`] above it;
/// once the shot is over, step 2, fresh: it stands [`SHOT_LINGERS`] turns,
/// and then mills about again (stage 1).
fn shoot(world: &mut World, thing: &mut Thing) {
    let Some(person) = thing.person.as_mut() else {
        return;
    };
    if std::mem::take(&mut person.entered) {
        person.activity = shooting::AIM;
        person.fresh = true;
    }
    match person.activity {
        shooting::AIM => {
            if std::mem::take(&mut person.fresh) {
                person.countdown = SHOOTING_TURNS;
                if let Some(motion) = thing.motion.as_mut() {
                    motion.speed = 0;
                }
                show_footing(thing);
                let heading = thing.motion.map_or(0, |motion| motion.heading);
                let to = crate::angel::along(thing.pos, heading, SHOOTS_AHEAD);
                let to_height = thing.height.wrapping_add(SHOOTS_UP);
                crate::shots::fire(world, thing, to, to_height, None);
            }
            let Some(person) = thing.person.as_mut() else {
                return;
            };
            person.countdown -= 1;
            if person.countdown == 0 {
                person.activity = shooting::LOWER;
                person.fresh = true;
            }
        }
        shooting::LOWER => {
            if std::mem::take(&mut person.fresh) {
                person.countdown = SHOT_LINGERS;
                show_footing(thing);
            }
            let Some(person) = thing.person.as_mut() else {
                return;
            };
            person.countdown -= 1;
            if person.countdown == 0 {
                to_stage(thing, stage::MILL);
            }
        }
        _ => {}
    }
}

fn shaman(world: &mut World, thing: &mut Thing) {
    if thing.person.is_some_and(|person| person.entered) {
        stop(thing);
        if let Some(person) = thing.person.as_mut() {
            person.entered = false;
            person.countdown = 0;
        }
        show_footing(thing);
    }
    let due = thing.person.as_mut().is_some_and(|person| {
        person.countdown -= 1;
        person.countdown <= 0
    });
    if due {
        let countdown = (draw(world) & 0x1f) as i16 + 0x20;
        if let Some(person) = thing.person.as_mut() {
            person.countdown = countdown;
        }
        let way = (draw(world) & 0x7ff) as i32;
        face(world, thing, way);
    }
}

/// The crowd's cheer, heard everywhere once the player has won.
const CHEER: u16 = 0x30;

/// Once the player has won, the crowd is heard cheering on about every
/// other turn, by a draw from the sound seed (`0x41c050`, after the
/// things' turns).
pub(crate) fn cheer(world: &mut World) {
    if world.won && world.sound.next() & 0xf >= 8 {
        crate::sounds::everywhere(world, CHEER);
    }
}
