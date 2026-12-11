//! Fighting hand to hand: what a fight between two comes to once they
//! close, and what others of their tribes join. See "Fighting hand to
//! hand" in `docs/original-engine.md`.

use pop_world::thing::{MELEE_PLACES, unseen};
use pop_world::{tally, 
    Melee, PersonKind, Quarter, Slope, State, Thing, ThingClass, ThingId, Tribe, World, WorldPos,
};

use crate::build::go_straight;
use crate::fights::{anim, face_now, push, stop, walk};
use crate::motion::{bearing, cosine, sine};
use crate::people::enter;
use crate::queue::moved;
use crate::routes;

/// The stages of one fighting hand to hand (`0x2d` in state 25).
mod stage {
    /// Going to its place round the middle.
    pub const TO_PLACE: u8 = 0;
    /// In its place, looking for an opening.
    pub const READY: u8 = 1;
    /// Trading blows: a swing, and a thrust, and a blow the other has no
    /// answer to.
    pub const SWING: u8 = 2;
    pub const THRUST: u8 = 3;
    pub const BLOW: u8 = 4;
    /// Struck reeling, then knocked off its feet.
    pub const REELING: u8 = 5;
    /// Struck.
    pub const STRUCK: u8 = 6;
    pub const KNOCKED: u8 = 7;
}

/// What a person is shown doing hand to hand, and how many frames each
/// has (see [`crate::fights::shown_for`]).
mod looks {
    pub use crate::fights::anim::{BLOW, STRUCK, THRUST};
    pub const THRUST_TURNS: i16 = 7;
    pub const BLOW_TURNS: i16 = 7;
    pub const STRUCK_TURNS: i16 = 7;
    /// How long the shaman's thrust and blow last.
    pub const SHAMAN_THRUST_TURNS: i16 = 4;
    pub const SHAMAN_BLOW_TURNS: i16 = 5;
    /// How long the shaman's being struck lasts.
    pub const SHAMAN_STRUCK_TURNS: i16 = 7;
    /// How long reeling lasts before it is knocked off its feet.
    pub const REELING_TURNS: i16 = 4;
}

/// How far from the middle the others stand.
const APART: i32 = 0xb4;
/// Within this of its place along x and z one is in it.
const IN_PLACE: i32 = 0xc;
/// One further than this from the middle (squared) is out of it.
const TOO_FAR: i32 = 0x40_0000;
/// One this near its place (squared) may be set upon there.
const NEAR_PLACE: i32 = 0x1_fa3f;
/// The least anyone hurts another.
const LEAST_HURT: i32 = 0x20;

/// How far apart two places are, squared, the shorter way round
/// (`0x450450`).
pub(crate) fn distance_squared(a: WorldPos, b: WorldPos) -> i32 {
    let (dx, dz) = a.delta_to(b);
    dx * dx + dz * dz
}

/// Whether one place is within [`IN_PLACE`] of another along both, as
/// the original takes it: no wrapping round.
fn in_place(at: WorldPos, place: WorldPos) -> bool {
    let along = |a: u16, b: u16| (a as i16 as i32 - b as i16 as i32).abs() < IN_PLACE;
    along(at.x, place.x) && along(at.z, place.z)
}

/// Whether a thing is a melee.
fn is_melee(world: &World, id: ThingId) -> bool {
    world
        .things
        .get(id)
        .is_some_and(|thing| thing.class == ThingClass::Marker(10, unseen::MELEE))
}

/// Two who fought come to blows hand to hand (`0x51de60`): a melee is
/// made where the one set on stands, the two its first two, and both go
/// into state 25. It is turned a way drawn.
pub(crate) fn start(world: &mut World, attacker: &mut Thing, defender: &mut Thing) {
    if defender.person.is_none_or(|person| person.fight.is_some()) {
        return;
    }
    let class = ThingClass::Marker(10, unseen::MELEE);
    let height = world.land.height_at(defender.pos);
    let Some(melee) = world.things.make(class, None, defender.pos) else {
        return;
    };
    let mut fighters = [None; MELEE_PLACES];
    fighters[0] = Some(defender.id);
    fighters[1] = Some(attacker.id);
    melee.melee = Some(Melee {
        fighters,
        count: 2,
        tribes: [defender.tribe, attacker.tribe],
        winner: None,
        middle: Some(defender.id),
        attackers: 1,
        attacked_for: 0,
        beset: false,
    });
    melee.height = height;
    let id = melee.id;
    for one in [&mut *attacker, &mut *defender] {
        enter(world, one, State::MELEE);
        if let Some(person) = one.person.as_mut() {
            person.fight = Some(id);
        }
    }
    let angle = (world.random.next() % 360) as i32;
    if let Some(melee) = world.things.get_mut(id) {
        melee.angle = angle;
    }
    make_room(world, id, true);
    // (The original also tells the player; not ported.)
}

/// How far about a melee there must be ground to stand on, in the four
/// ways square to the way it faces; and how many rings of cells about
/// it are looked through for room.
const ROOM: i32 = 0xb4;
const ROOM_RINGS: usize = 8;

/// Moves a melee off a place it has no room at (`0x519d10`), when it is
/// made and every 32 turns of its own after: to the middle of the nearest
/// cell about it that has room, the rings looked through from the way it
/// faces (rings 0 to 8, mode 2 of `0x49a2f0`). If none has, it stays.
/// (One in a building's cell is first moved to the building; not
/// ported.)
fn make_room(world: &mut World, id: ThingId, made: bool) {
    let Some(melee) = world.things.get(id) else {
        return;
    };
    let (at, angle) = (melee.pos, melee.angle);
    if (!made && melee.age & 0x1f != 0) || has_room(world, id, angle, at) {
        return;
    }
    let (cx, cz) = at.cell();
    let room = crate::rings::cells_from(angle, 0, ROOM_RINGS).find_map(|(dx, dz)| {
        let x = (cx as i32 + dx).rem_euclid(128);
        let z = (cz as i32 + dz).rem_euclid(128);
        let middle = WorldPos::new(((x * 2 + 1) << 8) as u16, ((z * 2 + 1) << 8) as u16);
        has_room(world, id, angle, middle).then_some(middle)
    });
    if let Some(room) = room {
        let height = world.land.height_at(room);
        world.things.move_to(id, room);
        if let Some(melee) = world.things.get_mut(id) {
            melee.height = height;
        }
    }
}

/// Whether a melee has room at a place (`0x51e4b0`): not in a cell a
/// building stands on or that is not land all over, nor one another
/// melee is in, and ground to stand on [`ROOM`] out in the way it faces
/// and the other three square to it. (Cells that scenery fills, flag 2
/// of a cell's, or with its flag 4, stop it too; not ported.)
fn has_room(world: &World, id: ThingId, angle: i32, at: WorldPos) -> bool {
    let (cx, cz) = at.cell();
    let (cx, cz) = (cx as i32, cz as i32);
    // Not where a building stands or scenery fills the cell (flags
    // `0x200` and 2), nor on the shore.
    if world.land.built(cx, cz).is_some() || world.filled(cx, cz) || !world.land.is_all_land(cx, cz)
    {
        return false;
    }
    let another = world
        .things
        .in_cell(cx as usize, cz as usize)
        .any(|other| other != id && is_melee(world, other));
    if another {
        return false;
    }
    (0..4).all(|quarter| {
        let way = (angle + quarter * 0x200) & 0x7ff;
        let spot = at.offset((sine(way) * ROOM) >> 16, (cosine(way) * ROOM) >> 16);
        // Each place is tried as the melee would step there (`0x5178d0`):
        // not where a building stands.
        let (sx, sz) = spot.cell();
        world.land.built(sx as i32, sz as i32).is_none() && open(world, spot)
    })
}

/// The melees, in the order they take their turns.
pub(crate) fn all(world: &World) -> Vec<ThingId> {
    world
        .things
        .turn_order()
        .into_iter()
        .rev()
        .filter(|&id| is_melee(world, id))
        .collect()
}

/// The melees take their turns, after the fights (`0x518fb0`).
pub(crate) fn turns(world: &mut World, melees: Vec<ThingId>) {
    for id in melees {
        turn(world, id);
    }
}

/// Who is still in a melee (`0x519a70`), in their places' order: those
/// whose fight it is, in a state that keeps to it, with life left. The
/// rest lose their places. Those gone too far from it are let go too.
/// Whether two tribes are still in it; if not, the one left is the
/// winner.
fn still_in(world: &mut World, id: ThingId, melee: &mut Melee) -> (bool, Vec<Option<ThingId>>) {
    let mut fighters = Vec::new();
    for place in 0..MELEE_PLACES {
        let Some(one) = melee.fighters[place] else {
            continue;
        };
        let stays = world
            .things
            .get(one)
            .and_then(|thing| thing.person)
            .is_some_and(|person| {
                person.fight == Some(id) && person.state.keeps_work() && person.life > 0
            });
        if stays {
            fighters.push(Some(one));
            continue;
        }
        if let Some(person) = world
            .things
            .get_mut(one)
            .and_then(|thing| thing.person.as_mut())
        {
            person.fight = None;
        }
        melee.fighters[place] = None;
        // One fewer is coming for it, and it is beset no longer.
        melee.attackers = melee.attackers.saturating_sub(1);
        melee.beset = false;
    }
    melee.count = fighters.len() as u8;
    let tribe_of = |world: &World, one: Option<ThingId>| {
        one.and_then(|one| world.things.get(one))
            .and_then(|thing| thing.tribe)
    };
    if melee.count < 2 {
        melee.winner = fighters.first().and_then(|&one| tribe_of(world, one));
        return (false, fighters);
    }
    let middle = world
        .things
        .get(id)
        .map_or(WorldPos::new(0, 0), |thing| thing.pos);
    let mut all_stay = true;
    for (at, slot) in fighters.iter_mut().enumerate() {
        let Some(one) = *slot else {
            continue;
        };
        let pos = world.things.get(one).map_or(middle, |thing| thing.pos);
        if distance_squared(pos, middle) > TOO_FAR {
            all_stay = false;
            if let Some(person) = world
                .things
                .get_mut(one)
                .and_then(|thing| thing.person.as_mut())
            {
                person.fight = None;
            }
            // The original clears the place of the same number as it has
            // in the list of those still in, which need not be its own.
            melee.fighters[at] = None;
            melee.count -= 1;
            *slot = None;
        }
    }
    if melee.count < 2 {
        let first = fighters.iter().flatten().next().copied();
        melee.winner = tribe_of(world, first);
        return (false, fighters);
    }
    melee.tribes = [None, None];
    for &one in fighters.iter().flatten() {
        let tribe = tribe_of(world, Some(one));
        match melee.tribes[0] {
            None => melee.tribes[0] = tribe,
            Some(first) if Some(first) != tribe => melee.tribes[1] = tribe,
            _ => {}
        }
    }
    match melee.tribes {
        [Some(_), Some(_)] => {
            if !all_stay {
                fighters.retain(Option::is_some);
            }
            (true, fighters)
        }
        [first, second] => {
            melee.winner = first.or(second);
            (false, fighters)
        }
    }
}

/// Which of those in a melee the others stand round (`0x5199f0`): with
/// three or more, the last of the first tribe's, or of the other's if
/// the first has two or more. Gives where in the list it is, and who
/// stands in the place of that number.
fn middle_of(
    world: &World,
    melee: &Melee,
    fighters: &[Option<ThingId>],
) -> (usize, Option<ThingId>) {
    let mut at = 0;
    if melee.count >= 3 {
        let mut last = [0usize; 4];
        let mut counts = [0u8; 4];
        for (place, &one) in fighters.iter().enumerate().take(melee.count as usize) {
            if let Some(tribe) = one
                .and_then(|one| world.things.get(one))
                .and_then(|thing| thing.tribe)
            {
                counts[tribe.index()] += 1;
                last[tribe.index()] = place;
            }
        }
        let mut tribe = melee.tribes[0];
        if tribe.is_some_and(|tribe| counts[tribe.index()] >= 2) {
            tribe = melee.tribes[1];
        }
        at = tribe.map_or(0, |tribe| last[tribe.index()]);
    }
    (at, melee.fighters[at])
}

/// The place of the one at a place in the list of those in a melee
/// (`0x51e3d0`): the first in the middle, the others round it at
/// [`APART`], spread by how many there are. With five or six all stand
/// in the middle.
fn place_of(melee: &Thing, count: u8, at: usize) -> WorldPos {
    let way = match (count, at) {
        (2, 1) | (3, 1) | (4, 1) => 0,
        (3, 2) => 0x200,
        (4, 2) => 0x2aa,
        (4, 3) => 0x555,
        _ => return melee.pos,
    };
    moved(melee.pos, (melee.angle + way) & 0xffff, APART)
}

/// A melee's turn (`0x518fb0`): those in it go to their places round
/// the middle, and from there trade blows with someone of the other
/// tribe. When one tribe is left, or nobody, it is over.
fn turn(world: &mut World, id: ThingId) {
    let Some(mut melee) = world.things.get(id).and_then(|thing| thing.melee) else {
        return;
    };
    let (goes_on, mut fighters) = still_in(world, id, &mut melee);
    if !goes_on {
        for one in melee.fighters.iter().take(melee.count as usize).flatten() {
            if let Some(person) = world
                .things
                .get_mut(*one)
                .and_then(|thing| thing.person.as_mut())
            {
                person.fight = None;
            }
        }
        if let Some(winner) = melee.winner {
            world.tallies[winner.index()][tally::FIGHTS_WON] += 1;
        }
        world.things.remove(id);
        return;
    }
    let (at, middle) = middle_of(world, &melee, &fighters);
    if melee.middle != middle {
        melee.middle = middle;
        let to = fighters[at]
            .and_then(|one| world.things.get(one))
            .map(|thing| (thing.pos, thing.height));
        if let Some((to, height)) = to {
            world.things.move_to(id, to);
            if let Some(thing) = world.things.get_mut(id) {
                thing.angle = (thing.angle + 0x400) & 0x7ff;
                thing.height = height;
            }
        }
    }
    fighters.swap(0, at);
    let Some(mut thing) = world.things.get(id).cloned() else {
        return;
    };
    if thing.age & 0x1f == 0 && world.random.next() & 1 == 0 {
        let mut by = (world.random.next() % 0x155 + 0x71) as i32;
        if by & 1 != 0 {
            by = -by;
        }
        thing.angle = (thing.angle + by) & 0x7ff;
    }
    thing.melee = Some(melee);
    world.things.put_back(thing.clone());
    make_room(world, id, false);

    let mut recentre = false;
    for at in 0..melee.count as usize {
        let Some(one) = fighters.get(at).copied().flatten() else {
            continue;
        };
        let Some(mut me) = world.things.get(one).cloned() else {
            continue;
        };
        if me.person.is_none_or(|person| person.state != State::MELEE) {
            continue;
        }
        let melee_thing = world
            .things
            .get(id)
            .cloned()
            .unwrap_or_else(|| thing.clone());
        take_turn(world, &melee_thing, &fighters, at, &mut me, &mut recentre);
        world.things.put_back(me);
    }
    if recentre && let Some(pos) = world.things.get(id).map(|thing| thing.pos) {
        let middle = WorldPos::new((pos.x & 0xfe00) + 0x100, (pos.z & 0xfe00) + 0x100);
        world.things.move_to(id, middle);
    }
}

/// The turn of one in a melee, at a place in the list of those in it.
fn take_turn(
    world: &mut World,
    melee: &Thing,
    fighters: &[Option<ThingId>],
    at: usize,
    me: &mut Thing,
    recentre: &mut bool,
) {
    let count = melee.melee.map_or(0, |melee| melee.count);
    let ThingClass::Person(kind) = me.class else {
        return;
    };
    let person = me.person.unwrap();
    if person.stage == stage::TO_PLACE {
        walk(world, me);
        let place = place_of(melee, count, at);
        if in_place(me.pos, place) {
            world.things.move_to(me.id, place);
            me.pos = place;
            me.height = world.land.height_at(place);
            set_stage(me, stage::READY);
        } else {
            go_straight(world, me, place);
        }
    }
    if me.person.unwrap().stage == stage::READY {
        ready(world, melee, fighters, at, me, kind, count);
    }
    let person = me.person.unwrap();
    match person.stage {
        stage::SWING | stage::THRUST | stage::BLOW => {
            if person.entered {
                let shaman = kind == PersonKind::Shaman;
                let (look, turns) = match person.stage {
                    stage::SWING => (anim::SWING, anim::swing_turns(kind)),
                    stage::THRUST if shaman => (looks::THRUST, looks::SHAMAN_THRUST_TURNS),
                    stage::THRUST => (looks::THRUST, looks::THRUST_TURNS),
                    _ if shaman => (looks::BLOW, looks::SHAMAN_BLOW_TURNS),
                    _ => (looks::BLOW, looks::BLOW_TURNS),
                };
                let person = me.person.as_mut().unwrap();
                person.entered = false;
                person.countdown = crate::fights::shown_for(me.class, turns);
                if let Some(motion) = me.motion.as_mut() {
                    motion.speed = 0;
                }
                show(me, look);
                strike(world, me);
            }
            let person = me.person.as_mut().unwrap();
            person.countdown -= 1;
            if person.countdown <= 0 {
                set_stage(me, stage::TO_PLACE);
            }
        }
        stage::REELING => {
            if person.entered {
                let person = me.person.as_mut().unwrap();
                person.entered = false;
                person.countdown = looks::REELING_TURNS;
                if let Some(motion) = me.motion.as_mut() {
                    motion.speed = 0;
                }
                me.person.as_mut().unwrap().anim = anim::of(kind, looks::STRUCK);
            }
            let person = me.person.as_mut().unwrap();
            person.countdown -= 1;
            if person.countdown <= 0 {
                set_stage(me, stage::KNOCKED);
            }
        }
        stage::STRUCK => {
            if person.entered {
                let person = me.person.as_mut().unwrap();
                person.entered = false;
                person.anim = anim::of(kind, looks::STRUCK);
                person.countdown = crate::fights::shown_for(
                    me.class,
                    if kind == PersonKind::Shaman {
                        looks::SHAMAN_STRUCK_TURNS
                    } else {
                        looks::STRUCK_TURNS
                    },
                );
                if let Some(motion) = me.motion.as_mut() {
                    motion.speed = 0;
                }
            }
            let person = me.person.as_mut().unwrap();
            person.countdown -= 1;
            if person.countdown <= 0 {
                set_stage(me, stage::TO_PLACE);
            }
        }
        stage::KNOCKED => {
            if person.entered {
                let person = me.person.as_mut().unwrap();
                person.entered = false;
                person.countdown = 2;
                let motion = me.motion.as_mut().unwrap();
                motion.thrown = true;
                motion.lost_footing = true;
                motion.knocked = true;
                motion.fight_knock = true;
                let force = (world.random.next() % 0x46 + 0x23) as i32;
                let angle = (motion.heading + 0x400) & 0x7ff;
                push(world, me, force, angle);
            }
            let person = me.person.as_mut().unwrap();
            if person.countdown >= 1 {
                person.countdown -= 1;
                if person.countdown == 0 {
                    if let Some(motion) = me.motion.as_mut() {
                        motion.speed = 0;
                    }
                    show(me, anim::WALK);
                }
            } else if !me.motion.unwrap().lost_footing {
                *recentre = true;
                set_stage(me, stage::TO_PLACE);
            }
        }
        _ => {}
    }
}

/// Goes on to a stage, which has yet to set itself up.
fn set_stage(thing: &mut Thing, stage: u8) {
    if let Some(person) = thing.person.as_mut() {
        person.stage = stage;
        person.entered = true;
    }
}

/// Shows a person doing something (`0x4d3ff0`), or off its feet so
/// ([`crate::fights::off_its_feet`]).
pub(crate) fn show(thing: &mut Thing, look: u16) {
    let ThingClass::Person(kind) = thing.class else {
        return;
    };
    let off = crate::fights::off_its_feet(thing, kind);
    if let Some(person) = thing.person.as_mut() {
        person.anim = off.unwrap_or(crate::fights::anim::of(kind, look));
    }
}

/// One in its place looks for an opening: on its first turn there it
/// stands and, unless it is the middle, faces it. Then each turn it
/// draws: the middle picks one of the others, the others the middle,
/// and if that one is ready too it sets on it. If not, now and then it
/// sets on it anyway as it comes. Out of its place it goes back.
fn ready(
    world: &mut World,
    melee: &Thing,
    fighters: &[Option<ThingId>],
    at: usize,
    me: &mut Thing,
    kind: PersonKind,
    count: u8,
) {
    if me.person.unwrap().entered {
        me.person.as_mut().unwrap().entered = false;
        stop(me);
        if at != 0 {
            let (dx, dz) = me.pos.delta_to(melee.pos);
            let angle = bearing(dx, dz) & 0x7ff;
            routes::give_up(&mut world.routes, me);
            face_now(me, angle);
        }
    }
    if !in_place(me.pos, place_of(melee, count, at)) {
        set_stage(me, stage::TO_PLACE);
        return;
    }
    let draw = world.random.next();
    let chance = draw & 0xf;
    let mut them = 0;
    if at == 0 {
        them = (world.random.next() % (count as u32 - 1) + 1) as usize;
    }
    let Some(other) = fighters
        .get(them)
        .copied()
        .flatten()
        .and_then(|id| world.things.get(id))
    else {
        return;
    };
    let (other_id, other_state, other_stage, other_pos) = {
        let person = other.person.unwrap_or_default();
        (other.id, person.state, person.stage, other.pos)
    };
    let set_on = |me: &mut Thing, stage: u8| {
        if let Some(person) = me.person.as_mut() {
            person.target = Some(other_id);
        }
        set_stage(me, stage);
    };
    if other_state == State::MELEE && other_stage == stage::READY {
        let stage = if kind == PersonKind::Shaman {
            if chance >= 7 {
                stage::BLOW
            } else {
                stage::SWING
            }
        } else if chance < 5 {
            stage::SWING
        } else if chance <= 13 {
            stage::BLOW
        } else {
            stage::THRUST
        };
        set_on(me, stage);
    } else if chance <= 3 && distance_squared(other_pos, place_of(melee, count, them)) <= NEAR_PLACE
    {
        if other_state != State::MELEE {
            set_on(me, stage::BLOW);
        } else if count > 2 {
            set_on(
                me,
                if draw & 1 == 0 {
                    stage::BLOW
                } else {
                    stage::THRUST
                },
            );
        }
    }
}

/// One in a melee strikes the one it set on, as it begins to (`0x4a39c0`
/// and on): the other is hurt, and unless it is a blow, so is the one
/// striking. One that was ready is struck, reeling from a swing, and
/// turns to face the one striking, which faces it.
fn strike(world: &mut World, me: &mut Thing) {
    let Some(target) = me.person.and_then(|person| person.target) else {
        return;
    };
    let Some(mut other) = world
        .things
        .get(target)
        .cloned()
        .filter(|thing| thing.person.is_some())
    else {
        return;
    };
    let (dx, dz) = other.pos.delta_to(me.pos);
    let angle = bearing(dx, dz) & 0x7ff;
    let my_stage = me.person.unwrap().stage;
    hurt_each_other(world, &mut other, me, my_stage == stage::BLOW);
    let theirs = other.person.unwrap();
    if theirs.state == State::MELEE && theirs.stage == stage::READY {
        let reels = other.class != ThingClass::Person(PersonKind::Shaman)
            && !world.quick_fights
            && my_stage == stage::SWING;
        set_stage(
            &mut other,
            if reels { stage::REELING } else { stage::STRUCK },
        );
        routes::give_up(&mut world.routes, &mut other);
        face_now(&mut other, angle);
    }
    routes::give_up(&mut world.routes, me);
    face_now(me, (angle + 0x400) & 0x7ff);
    world.things.put_back(other);
}

/// How hard one hits, by its kind and how much of its life it has left.
fn damage(world: &World, thing: &Thing) -> i32 {
    let (ThingClass::Person(kind), Some(person)) = (thing.class, thing.person) else {
        return LEAST_HURT;
    };
    let most = (person.most_life as i32).max(1);
    let damage =
        (world.rules.fight_damage[kind as usize] * person.life as i32 / most).max(LEAST_HURT);
    // One in a bloodlust strikes harder (`0x5aa5ac`).
    if person.bloodlust != 0 {
        damage * world.rules.bloodlust_damage
    } else {
        damage
    }
}

/// One strikes another, which is hurt, and unless `clean` strikes back
/// (`0x4a39c0`); one killing the other gives its task credit for it
/// (`0x4f3190`). Each killed so is a fight its tribe lost.
fn hurt_each_other(world: &mut World, struck: &mut Thing, striker: &mut Thing, clean: bool) {
    let to_struck = damage(world, striker);
    let to_striker = damage(world, struck);
    hurt(&world.rules, struck, striker.tribe, to_struck, false);
    if !clean {
        hurt(&world.rules, striker, struck.tribe, to_striker, false);
        if striker.person.is_some_and(|person| person.life <= 0) {
            crate::to_war::killed(world, struck, striker);
        }
    }
    if struck.person.is_some_and(|person| person.life < 1) {
        crate::to_war::killed(world, striker, struck);
    }
    for one in [struck, striker] {
        if let Some(tribe) = one.tribe
            && one.person.is_some_and(|person| person.life <= 0)
        {
            world.tallies[tribe.index()][tally::FIGHTS_LOST] += 1;
        }
    }
}

/// Takes life from a person (`0x4da080`), unless `shield_holds` and it
/// is shielded: a shield keeps off what spells do, but not blows or a
/// fall. One in a bloodlust loses less, halved as many times as the
/// rules say (`0x5aa5b0`). (The original also notes the tribe that did
/// it.)
pub(crate) fn hurt(
    rules: &pop_world::Rules,
    thing: &mut Thing,
    _by: Option<Tribe>,
    by_how_much: i32,
    shield_holds: bool,
) {
    if let Some(person) = thing.person.as_mut()
        && !(shield_holds && person.shielded != 0)
    {
        let by_how_much = if person.bloodlust != 0 {
            by_how_much >> rules.bloodlust_health
        } else {
            by_how_much
        };
        person.life = (person.life as i32 - by_how_much) as i16;
    }
}

/// How a kind ranks among its tribe's fighters (byte `0x13` of the
/// kind's row at `0x5a7064`): one may take another's place in a melee
/// who ranks above it.
fn rank(kind: PersonKind) -> u8 {
    match kind {
        PersonKind::Wild | PersonKind::AngelOfDeath => 0,
        PersonKind::Brave | PersonKind::Preacher | PersonKind::Spy => 1,
        PersonKind::Warrior | PersonKind::Shaman => 2,
        PersonKind::Firewarrior => 3,
    }
}

/// Which place in a melee one could join it at (`0x51dcc0`), counted
/// from 1, as the original has it: 0 for none. Only its own tribe's
/// fighters join one, and firewarriors, who never fight hand to hand,
/// get `0xff`, which is no place. While fewer than three of its tribe
/// are in it, it is the first empty place; else the place of one of its
/// tribe it ranks above.
pub(crate) fn slot(world: &World, melee: &Thing, me: &Thing) -> u8 {
    let (Some(fight), ThingClass::Person(kind)) = (melee.melee, me.class) else {
        return 0;
    };
    if me.tribe.is_none() || !fight.tribes.contains(&me.tribe) {
        return 0;
    }
    if kind == PersonKind::Firewarrior {
        return 0xff;
    }
    let theirs = |id: ThingId| world.things.get(id);
    let mine = fight
        .fighters
        .iter()
        .flatten()
        .filter(|&&id| theirs(id).is_some_and(|one| one.tribe == me.tribe))
        .count();
    if mine <= 2
        && let Some(place) = fight.fighters.iter().position(Option::is_none)
    {
        return place as u8 + 1;
    }
    fight
        .fighters
        .iter()
        .position(|one| {
            one.and_then(theirs).is_some_and(|one| {
                one.tribe == me.tribe
                    && matches!(one.class, ThingClass::Person(theirs) if rank(theirs) < rank(kind))
            })
        })
        .map_or(0, |place| place as u8 + 1)
}

/// Puts one out of the melee it is in (`0x4a3920`), to take new orders.
fn kick(world: &mut World, id: ThingId) {
    if let Some(person) = world
        .things
        .get_mut(id)
        .and_then(|thing| thing.person.as_mut())
    {
        person.fight = None;
        person.new_order = true;
        person.work = None;
    }
}

/// One joins a melee (`0x51ddc0`) at the place [`slot`] gives, putting
/// out whoever had it. It goes into state 25. With two or more of each
/// tribe in it, two of them split off into a melee of their own.
/// Whether it joined.
pub(crate) fn join(world: &mut World, me: &mut Thing, id: ThingId) -> bool {
    let Some(melee) = world.things.get(id) else {
        return false;
    };
    let Some(place) = slot(world, melee, me)
        .checked_sub(1)
        .filter(|&place| place < 6)
    else {
        return false;
    };
    let place = place as usize;
    let mut fight = melee.melee.unwrap();
    match fight.fighters[place] {
        Some(occupant) => kick(world, occupant),
        None => fight.count += 1,
    }
    enter(world, me, State::MELEE);
    fight.fighters[place] = Some(me.id);
    if let Some(person) = me.person.as_mut() {
        person.fight = Some(id);
    }
    if let Some(melee) = world.things.get_mut(id) {
        melee.melee = Some(fight);
    }
    split(world, id, me);
    true
}

/// Splits a melee with two or more of each tribe in it (`0x51df90`): the
/// last of each go off to fight in one of their own, made where it is
/// and turned a way drawn, and both begin again. The melee has no middle
/// until its next turn.
fn split(world: &mut World, id: ThingId, me: &mut Thing) {
    let Some(melee) = world.things.get(id) else {
        return;
    };
    let mut fight = melee.melee.unwrap();
    let pos = melee.pos;
    let tribe_of = |one: ThingId| {
        if one == me.id {
            me.tribe
        } else {
            world.things.get(one).and_then(|thing| thing.tribe)
        }
    };
    let last_of = |tribe: Option<Tribe>| {
        fight
            .fighters
            .iter()
            .enumerate()
            .filter_map(|(place, one)| one.map(|one| (place, one)))
            .filter(|&(_, one)| tribe_of(one) == tribe)
            .collect::<Vec<_>>()
    };
    let (first, second) = (last_of(fight.tribes[0]), last_of(fight.tribes[1]));
    if first.len() < 2 || second.len() < 2 {
        return;
    }
    let (a, b) = (*first.last().unwrap(), *second.last().unwrap());
    let height = world.land.height_at(pos);
    let class = ThingClass::Marker(10, unseen::MELEE);
    let made = world.things.make(class, None, pos).map(|made| {
        let mut fighters = [None; MELEE_PLACES];
        fighters[0] = Some(a.1);
        fighters[1] = Some(b.1);
        made.melee = Some(Melee {
            fighters,
            count: 2,
            tribes: fight.tribes,
            winner: None,
            middle: None,
            attackers: 1,
            attacked_for: 0,
            beset: false,
        });
        made.height = height;
        made.id
    });
    match made {
        Some(new) => {
            fight.middle = None;
            for one in [a.1, b.1] {
                let thing = if one == me.id {
                    Some(&mut *me)
                } else {
                    world.things.get_mut(one)
                };
                if let Some(person) = thing.and_then(|thing| thing.person.as_mut()) {
                    person.fight = Some(new);
                    person.stage = stage::TO_PLACE;
                    person.entered = true;
                }
            }
            let angle = (world.random.next() % 360) as i32;
            if let Some(made) = world.things.get_mut(new) {
                made.angle = angle;
            }
        }
        None => {
            kick(world, a.1);
            kick(world, b.1);
        }
    }
    fight.count = fight.count.wrapping_sub(2);
    fight.fighters[a.0] = None;
    fight.fighters[b.0] = None;
    if let Some(melee) = world.things.get_mut(id) {
        melee.melee = Some(fight);
    }
}

/// How far from a melee those waiting to join it stand.
const WAITING: i32 = 0x1c0;

/// Where one waits to join a melee (`0x51f750`): round it, on its side
/// of it, at a place it could step into, first trying the ways nearest
/// its own and then, failing all, ways from one drawn. The first time
/// round a place another stands on exactly will not do. Failing all,
/// the melee's own place.
pub(crate) fn waiting_spot(world: &mut World, melee: &Thing, me: &Thing) -> WorldPos {
    for pass in 0..2 {
        let base = if pass == 0 {
            let (dx, dz) = melee.pos.delta_to(me.pos);
            bearing(dx, dz) & 0x7ff
        } else {
            ((world.random.next() & 0x1f) << 6) as i32
        } & !0x3f;
        let mut side = -1;
        for i in 1..=32 {
            let angle = ((i / 2) * side * 0x40 + base) & 0x7ff;
            let spot = moved(melee.pos, angle, WAITING);
            if open(world, spot) {
                let (cx, cz) = ((spot.x >> 9) as usize, (spot.z >> 9) as usize);
                let taken = pass == 0
                    && world
                        .things
                        .in_cell(cx, cz)
                        .filter(|&one| one != me.id)
                        .filter_map(|one| world.things.get(one))
                        .any(|one| one.pos == spot);
                if !taken {
                    return spot;
                }
            }
            side = -side;
        }
    }
    melee.pos
}

/// Whether a person could step into a place (`0x5178d0`, as it is for
/// those on foot).
pub(crate) fn open(world: &World, at: WorldPos) -> bool {
    world.land.footing(Quarter::of(at), Slope::Any) && world.land.is_ground(at)
}
