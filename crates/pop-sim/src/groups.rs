//! People walking the same way as a group.
//!
//! Someone who has walked a while under an order looks for others of its
//! kind and tribe near it who are going the same way, and they form a
//! group: a thing nobody sees, which goes ahead in a straight line while
//! each of them keeps to a place of its own about it. Whoever gets near
//! where it is going, or is held up, drops out. One who finds nobody
//! still forms a group, alone, and that is broken up the turn after. See
//! "Walking in a group" in `docs/original-engine.md`.

use pop_world::thing::unseen;
use pop_world::{
    Aim, GROUP_SIZE, Group, PersonKind, Rules, State, Thing, ThingClass, ThingId, Things, Tribe,
    World, WorldPos,
};

use crate::motion::{bearing, cosine, sine};
use crate::rings;

/// Turns one given an order waits before it first looks for company, and
/// between one look and the next.
pub(crate) const SETTLING: u8 = 8;
const BETWEEN_LOOKS: u8 = 24;
/// It looks only when it has walked this many turns unhindered.
const WALKED_ENOUGH: u8 = 24;
/// How many rings of cells round it it looks through for company.
const COMPANY_RINGS: usize = 3;
/// How far apart two headings may be and still count as the same way:
/// for joining, and for staying in.
const SAME_WAY: i32 = 0x70;
const STILL_THE_SAME_WAY: i32 = 0x71;
/// How near on both axes a group has to be to be joined.
const GROUP_NEAR: i32 = 0x837;
/// The last place of a group is never given out.
const LAST_PLACE_GIVEN: usize = 10;
/// One whose next waypoint is nearer than this on both axes drops out.
const NEARLY_THERE: i32 = 0x238;
/// So does one further than this from its place, squared.
const LOST: i32 = 0x40_0000;
/// How near its place counts as being in it, on both axes.
const IN_PLACE: i32 = 0x48;
/// How far apart the places of a formation are, in the steps its places
/// are counted in, and what such a step is.
const SPACING: i32 = 0x12;
const STEP: i16 = 16;
/// The arrowhead: for each place how far to the side and how far ahead
/// of the group it is, in the same steps.
const ARROWHEAD: [(i32, i32); GROUP_SIZE] = [
    (0, 0),
    (-8, -8),
    (8, -8),
    (-16, -16),
    (16, -16),
    (-24, -24),
    (24, -24),
    (0, -24),
    (-8, -24),
    (8, -24),
    (-16, -24),
    (16, -24),
];
/// How long a group stays drawn up as an arrowhead.
const ARROWHEAD_TURNS: u8 = 0x40;

/// How far apart two headings are.
fn turn_between(a: i32, b: i32) -> i32 {
    let apart = (a - b).abs();
    if apart > 0x400 { 0x800 - apart } else { apart }
}

/// How far apart two numbers are along an axis, with no thought for the
/// map going round.
fn plainly_apart(a: u16, b: u16) -> i32 {
    (a as i16 as i32 - b as i16 as i32).abs()
}

/// The square of how far one place is from another.
fn apart_squared(from: WorldPos, to: WorldPos) -> i32 {
    let along = |from: u16, to: u16| {
        let apart = to as i16 as i32 - from as i16 as i32;
        if apart.abs() > 0x8000 {
            0x10000 - apart.abs()
        } else {
            apart
        }
    };
    let (dx, dz) = (along(from.x, to.x), along(from.z, to.z));
    dx.wrapping_mul(dx).wrapping_add(dz.wrapping_mul(dz))
}

/// The way from a place to another.
fn way(from: WorldPos, to: WorldPos) -> i32 {
    let (dx, dz) = from.delta_to(to);
    bearing(dx, dz)
}

/// The step a distance along a heading is, in whole units.
fn along(heading: i32, far: i32) -> (i32, i32) {
    ((sine(heading) * far) >> 16, (cosine(heading) * far) >> 16)
}

/// Where the places of a formation are for a group with a heading.
fn places(heading: i32, arrowhead: bool) -> [(i8, i8); GROUP_SIZE] {
    let mut places = [(0, 0); GROUP_SIZE];
    if arrowhead {
        let (sine, cosine) = (sine(heading), cosine(heading));
        for (place, (aside, ahead)) in places.iter_mut().zip(ARROWHEAD) {
            *place = (
                ((sine * ahead + cosine * aside) >> 16) as i8,
                ((cosine * ahead - sine * aside) >> 16) as i8,
            );
        }
        return places;
    }
    // Rows of three: one in the middle, one to its left, one to its
    // right, each row behind the one before.
    for row in 0..GROUP_SIZE / 3 {
        let (x, z) = match row as i32 * SPACING {
            0 => (0, 0),
            behind => along((heading + 0x400) & 0x7ff, behind),
        };
        let left = along((heading - 0x200) & 0x7ff, SPACING);
        let right = along((heading + 0x200) & 0x7ff, SPACING);
        places[3 * row] = (x as i8, z as i8);
        places[3 * row + 1] = ((x + left.0) as i8, (z + left.1) as i8);
        places[3 * row + 2] = ((x + right.0) as i8, (z + right.1) as i8);
    }
    places
}

/// Where a place of a group is on the map.
fn spot(at: WorldPos, group: &Group, place: usize) -> WorldPos {
    let (x, z) = group.places[place];
    WorldPos::new(
        at.x.wrapping_add((x as i16 * STEP) as u16),
        at.z.wrapping_add((z as i16 * STEP) as u16),
    )
}

/// Has a person steer by a place.
fn steer(thing: &mut Thing, to: WorldPos) {
    if let Some(motion) = thing.motion.as_mut() {
        motion.aim = Aim::Point(to);
        motion.re_aim = true;
    }
}

/// Takes a person out of the walking it did in a group, if it did: it
/// draws a speed of its own again.
pub fn leave(thing: &mut Thing, rules: &Rules, random: &mut pop_world::Random) {
    let ThingClass::Person(kind) = thing.class else {
        return;
    };
    let (Some(person), Some(motion)) = (thing.person.as_mut(), thing.motion.as_mut()) else {
        return;
    };
    if person.in_group {
        person.in_group = false;
        motion.speed = rules.roll_speed_for(kind, person.bloodlust != 0, random);
    }
}

/// Lets go of one who was in a group: it goes on by its own waypoint,
/// and waits before it looks for company again.
fn dismiss(things: &mut Things, who: ThingId, rules: &Rules, random: &mut pop_world::Random) {
    let Some(thing) = things.get_mut(who) else {
        return;
    };
    if let Some(person) = thing.person.as_mut() {
        person.until_group = BETWEEN_LOOKS;
    }
    leave(thing, rules, random);
    if let Some(waypoint) = thing.motion.map(|motion| motion.waypoint) {
        steer(thing, waypoint);
    }
}

/// Gives every group its turn. In a turn this comes before any thing
/// takes its own.
pub fn turns(world: &mut World) {
    for tribe in 0..world.groups.len() {
        for id in world.groups[tribe].clone() {
            turn(world, id);
        }
    }
}

/// Puts each tribe's groups in order again, the oldest first. To be
/// called at the end of every turn.
pub fn muster(world: &mut World) {
    for tribe in Tribe::ALL {
        let mut groups: Vec<ThingId> = world
            .things
            .turn_order()
            .into_iter()
            .filter(|&id| {
                world
                    .things
                    .get(id)
                    .is_some_and(|thing| thing.group.is_some() && thing.tribe == Some(tribe))
            })
            .collect();
        groups.reverse();
        world.groups[tribe.index()] = groups;
    }
}

/// A turn of a group.
fn turn(world: &mut World, id: ThingId) {
    let World {
        things,
        rules,
        random,
        ..
    } = world;
    let Some(thing) = things.get(id) else {
        return;
    };
    let Some(mut group) = thing.group else {
        return;
    };
    let mut at = thing.pos;
    let were = group.count();

    // Whoever is no longer walking with it is let go.
    let mut hindered = false;
    for place in 0..GROUP_SIZE {
        let Some(member) = group.members[place] else {
            continue;
        };
        let keeps = things.get(member).is_some_and(|thing| {
            let (Some(person), Some(motion)) = (thing.person, thing.motion) else {
                return false;
            };
            if !person.in_group {
                return false;
            }
            if motion.going_round || motion.lost_footing {
                hindered = true;
                return false;
            }
            let to = motion.waypoint;
            (plainly_apart(to.x, thing.pos.x) >= NEARLY_THERE
                || plainly_apart(to.z, thing.pos.z) >= NEARLY_THERE)
                && turn_between(way(thing.pos, to), group.heading) <= STILL_THE_SAME_WAY
                && apart_squared(thing.pos, spot(at, &group, place)) <= LOST
        });
        if !keeps {
            dismiss(things, member, rules, random);
            group.members[place] = None;
        }
    }
    // One alone is no group.
    if group.count() < 2 {
        for member in group.members.into_iter().flatten() {
            dismiss(things, member, rules, random);
        }
        things.remove(id);
        return;
    }

    // Now and then it draws up as an arrowhead for a while, though not
    // while any of them is held up.
    if hindered && group.until_reshaping <= 0x27 {
        group.until_reshaping = 0x28;
    }
    if group.arrowhead_turns != 0 {
        group.arrowhead_turns -= 1;
        if group.arrowhead_turns == 0 {
            group.arrowhead = false;
            group.until_reshaping = (random.next() & 7) as i16 + 0x18;
            group.places = places(group.heading, false);
        }
    }
    if group.until_reshaping != 0 {
        group.until_reshaping -= 1;
        if group.until_reshaping == 0 && random.next() & 7 == 2 {
            group.arrowhead = true;
            group.arrowhead_turns = ARROWHEAD_TURNS;
            group.places = places(group.heading, true);
        }
    }

    // Those behind a place left empty move up, and each is sent to the
    // place it then has.
    if group.count() < were {
        let close_up = |members: &mut [Option<ThingId>; GROUP_SIZE], column: usize| {
            for row in 0..GROUP_SIZE / 3 {
                if members[column + 3 * row].is_none()
                    && let Some(behind) =
                        (row + 1..GROUP_SIZE / 3).find(|&row| members[column + 3 * row].is_some())
                {
                    members[column + 3 * row] = members[column + 3 * behind].take();
                }
            }
        };
        for column in 0..3 {
            close_up(&mut group.members, column);
        }
        if group.members[0].is_none()
            && let Some(column) = (1..3).find(|&column| group.members[column].is_some())
        {
            group.members[0] = group.members[column].take();
            close_up(&mut group.members, column);
        }
        for (place, member) in group.members.into_iter().enumerate() {
            if let Some(thing) = member.and_then(|member| things.get_mut(member)) {
                steer(thing, spot(at, &group, place));
            }
        }
    }

    // It goes on only while the one who leads is where the group is.
    let leader = group.members[0].and_then(|leader| things.get(leader));
    let moving = leader.is_some_and(|leader| {
        plainly_apart(at.x, leader.pos.x) < IN_PLACE && plainly_apart(at.z, leader.pos.z) < IN_PLACE
    });
    for (place, member) in group.members.into_iter().enumerate() {
        let to = spot(at, &group, place);
        let Some(thing) = member.and_then(|member| things.get_mut(member)) else {
            continue;
        };
        let (ThingClass::Person(kind), Some(motion)) = (thing.class, thing.motion.as_mut()) else {
            continue;
        };
        // Out of its place, it hurries; in it, it keeps the group's pace
        // or waits for the leader.
        let pace = rules.pace[kind as usize];
        motion.speed = if plainly_apart(to.x, thing.pos.x) >= IN_PLACE
            || plainly_apart(to.z, thing.pos.z) >= IN_PLACE
        {
            pace + pace / 2
        } else if moving {
            group.speed
        } else {
            0
        };
    }
    if moving {
        let pace = group.members[0]
            .and_then(|leader| things.get(leader))
            .and_then(|leader| leader.motion)
            .map_or(0, |motion| motion.speed);
        let (x, z) = along(group.heading, pace as i16 as i32);
        at = WorldPos::new(at.x.wrapping_add(x as u16), at.z.wrapping_add(z as u16));
        for (place, member) in group.members.into_iter().enumerate() {
            if let Some(thing) = member.and_then(|member| things.get_mut(member)) {
                steer(thing, spot(at, &group, place));
            }
        }
    }
    if let Some(thing) = things.get_mut(id) {
        thing.pos = at;
        thing.group = Some(group);
    }
}

/// The thing as it is now: the one being taken through its turn, which
/// the table has an older copy of, or one from the table.
fn look<'a>(things: &'a Things, me: &'a Thing, id: ThingId) -> Option<&'a Thing> {
    if id == me.id {
        Some(me)
    } else {
        things.get(id)
    }
}

/// Puts someone in a group, in the first place free. It then turns at
/// once to wherever it is sent.
fn enlist(things: &mut Things, me: &mut Thing, group: ThingId, who: ThingId) {
    let Some(band) = things.get_mut(group).and_then(|thing| thing.group.as_mut()) else {
        return;
    };
    let Some(place) = band.free_place().filter(|&place| place <= LAST_PLACE_GIVEN) else {
        return;
    };
    band.members[place] = Some(who);
    let pace = band.speed / 2;
    let Some(thing) = (if who == me.id {
        Some(me)
    } else {
        things.get_mut(who)
    }) else {
        return;
    };
    if let (Some(person), Some(motion)) = (thing.person.as_mut(), thing.motion.as_mut()) {
        person.in_group = true;
        motion.turns_at_once = true;
        motion.speed = pace;
    }
}

/// A turn of looking for company, for someone walking under an order
/// that is walked in groups.
pub(crate) fn seek(world: &mut World, me: &mut Thing) {
    let (ThingClass::Person(kind), Some(tribe)) = (me.class, me.tribe) else {
        return;
    };
    let (Some(person), Some(motion)) = (me.person.as_mut(), me.motion) else {
        return;
    };
    if person.in_group {
        return;
    }
    if person.until_group != 0 {
        person.until_group -= 1;
        return;
    }
    if motion.speed == 0 || motion.going_round || motion.walked < WALKED_ENOUGH {
        return;
    }
    person.until_group = BETWEEN_LOOKS;

    // A group of its kind near by, going its way, with a place free that
    // is no further from where the group is going than it is itself from
    // its own waypoint.
    let to_go = apart_squared(motion.waypoint, me.pos);
    let joins = world.groups[tribe.index()].iter().copied().find(|&id| {
        let Some(thing) = world.things.get(id) else {
            return false;
        };
        let Some(group) = thing.group else {
            return false;
        };
        group.of == kind
            && plainly_apart(thing.pos.x, me.pos.x) <= GROUP_NEAR
            && plainly_apart(thing.pos.z, me.pos.z) <= GROUP_NEAR
            && turn_between(motion.heading, group.heading) <= SAME_WAY
            && group
                .free_place()
                .filter(|&place| place <= LAST_PLACE_GIVEN)
                .is_some_and(|place| {
                    apart_squared(group.aim, spot(thing.pos, &group, place)).wrapping_sub(to_go)
                        <= 0x40
                })
    });
    if let Some(group) = joins {
        enlist(&mut world.things, me, group, me.id);
        return;
    }

    // Or those near it who are going its way, itself among them. The one
    // with the least way to go leads. (A cell that is looked into twice
    // has those in it counted twice, which is how one alone makes a
    // group.)
    let my_way = way(me.pos, motion.waypoint);
    let (cx, cz) = me.pos.cell();
    let mut company: Vec<ThingId> = Vec::new();
    let mut counted = 0;
    let mut leader: Option<(u32, ThingId)> = None;
    for (dx, dz) in rings::cells(0, COMPANY_RINGS) {
        let cell = (
            (cx as i32 + dx).rem_euclid(128) as usize,
            (cz as i32 + dz).rem_euclid(128) as usize,
        );
        for id in world.things.in_cell(cell.0, cell.1) {
            let Some(thing) = look(&world.things, me, id) else {
                continue;
            };
            let (Some(person), Some(motion)) = (thing.person, thing.motion) else {
                continue;
            };
            if thing.class != me.class
                || thing.tribe != me.tribe
                || person.state != State::UNDER_ORDERS
                || person.order().is_none()
                || person.in_group
                || !person.groups
                || turn_between(way(thing.pos, motion.waypoint), my_way) > SAME_WAY
            {
                continue;
            }
            counted += 1;
            if !company.contains(&id) {
                company.push(id);
            }
            let to_go = (apart_squared(thing.pos, motion.waypoint) as u32).isqrt();
            if leader.is_none_or(|(least, _)| to_go < least) {
                leader = Some((to_go, id));
            }
        }
    }
    let Some((_, leader)) = leader.filter(|_| counted >= 2) else {
        return;
    };
    let Some(group) = found(world, me, kind, tribe, leader) else {
        return;
    };
    enlist(&mut world.things, me, group, leader);
    for who in company {
        if who != leader {
            enlist(&mut world.things, me, group, who);
        }
    }
}

/// Makes a group where one who is to lead it is, going where that one
/// goes.
fn found(
    world: &mut World,
    me: &Thing,
    kind: PersonKind,
    tribe: Tribe,
    leader: ThingId,
) -> Option<ThingId> {
    let leader = look(&world.things, me, leader)?;
    let (at, height, aim) = (leader.pos, leader.height, leader.motion?.waypoint);
    let class = ThingClass::Marker(10, unseen::GROUP);
    let thing = world.things.make(class, Some(tribe), at)?;
    thing.height = height;
    let heading = way(at, aim);
    let pace = world.rules.pace[kind as usize];
    thing.group = Some(Group {
        of: kind,
        aim,
        heading,
        speed: pace + pace / 16,
        members: [None; GROUP_SIZE],
        places: places(heading, false),
        arrowhead: false,
        arrowhead_turns: 0,
        until_reshaping: (world.random.next() & 0x1f) as i16 + 0x20,
    });
    let id = thing.id;
    world.groups[tribe.index()].insert(0, id);
    Some(id)
}
