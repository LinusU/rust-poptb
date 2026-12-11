//! Stone heads (scenery model 9): how people worship one, and how one
//! sinks into the ground and is gone (state 12). See "A stone head" under
//! "Things" in `docs/original-engine.md`.

use pop_world::thing::Head;
use pop_world::trigger::{self, TO_DISCOVERY_1};
use pop_world::{Aim, PersonKind, SceneryKind, Thing, ThingClass, ThingId, World, WorldPos};

use crate::motion::bearing;
use crate::queue::moved;

/// How far a sinking head goes down a turn (`0x5a79bc` of model 9's
/// row), and how far down it goes, by its kind (`0x4a8950`).
/// The sound of one praying to a head.
const PRAYING: u16 = 0x52;

const SINKS: i16 = -3;
const DEEPEST: [i16; 3] = [-700, -600, -550];
/// How long one of kind 5 waits before it sinks.
const WAITS: i16 = 0x80;

/// A head that is to go (`0x4a6e20`) sinks instead if it is the only one
/// in its cell (state 12, from its first stage). Whether it does.
pub fn sinks(world: &mut World, id: ThingId) -> bool {
    let Some(thing) = world.things.get(id) else {
        return false;
    };
    let (cx, cz) = thing.pos.cell();
    let heads = world
        .things
        .in_cell(cx, cz)
        .filter(|&there| {
            world
                .things
                .get(there)
                .is_some_and(|thing| thing.class == ThingClass::Scenery(SceneryKind::StoneHead))
        })
        .count();
    if heads > 1 {
        return false;
    }
    let Some(head) = world.things.get_mut(id).and_then(|it| it.head.as_mut()) else {
        return false;
    };
    head.sinking = true;
    head.begun = false;
    true
}

/// A trigger used up takes the stone heads in its cell with it
/// (`0x4ef382`, `0x4fbfa0`): each not sinking goes (`0x4a6e20`), the last
/// of them sinking.
pub fn go_with_trigger(world: &mut World, at: WorldPos) {
    let cell = at.cell();
    loop {
        let Some(head) = world.things.iter().find_map(|thing| {
            (thing.class == ThingClass::Scenery(SceneryKind::StoneHead)
                && thing.pos.cell() == cell
                && !thing.head.is_some_and(|head| head.sinking))
            .then_some(thing.id)
        }) else {
            return;
        };
        if !sinks(world, head) {
            world.things.remove(head);
        }
    }
}

/// How deep a head of a kind sinks to, or rises from.
fn deepest(kind: u8) -> i16 {
    match kind {
        1 => DEEPEST[0],
        2 => DEEPEST[1],
        _ => DEEPEST[2],
    }
}

/// A standing head that has been jolted levels the ground of its cell
/// again, at the average of the corners and at least 1 (`0x4a8ed0`), and
/// has the land three cells about it set up (`0x4a8b00`).
fn level_under(world: &mut World, at: WorldPos) {
    let (x, z) = at.cell();
    let (x, z) = (x as i32, z as i32);
    let corners = [(x, z), (x + 1, z), (x, z + 1), (x + 1, z + 1)];
    let sum: i32 = corners
        .iter()
        .map(|&(x, z)| world.land.height(x, z) as i32)
        .sum();
    let level = (sum / 4).max(1) as u16;
    for (x, z) in corners {
        if world.land.height(x, z) != level {
            world.land.set_height(x, z, level);
        }
    }
    world.land.set_up_later(x, z, 3);
}

/// A head sets out sinking or rising (`0x4a8860`): one of kind 5 waits
/// 128 turns first; rising, it begins as deep as it goes.
fn set_out(head: &mut Head) {
    head.begun = true;
    head.wait = if head.kind == 5 { WAITS } else { 0 };
    (head.by, head.sunk) = if head.rising {
        (-SINKS, deepest(head.kind))
    } else {
        (SINKS, 0)
    };
}

/// A stone head copied out by a trigger once the game is under way rises
/// out of the ground (state 11, `0x4a5ef0`), and takes its first turn of
/// that at once.
pub fn rise(world: &mut World, id: ThingId) {
    let Some(head) = world
        .things
        .get_mut(id)
        .and_then(|thing| thing.head.as_mut())
        .filter(|head| !head.sinking)
    else {
        return;
    };
    head.rising = true;
    head.begun = false;
    sink_turn(world, id);
}

/// A turn of a sinking head, or of one rising out of the ground
/// (`0x4a8950`). On the first it sets out: one of kind 5 waits 128 turns
/// first. Sinking, it goes down 3 a turn, kept that far below the ground
/// under it, until it is as deep as its kind goes (700 for kind 1, 600
/// for 2, else 550), and it is gone (`0x4a6e20`), leaving its cell free to
/// walk through. Rising, it begins that deep and comes up 3 a turn, until
/// it stands on the ground (state 10).
///
/// Every 32nd turn of its own it is heard (sound `0x9f`, as a vault
/// moving). (It then also shakes the buildings about it, `0x4a9030`: not
/// ported.)
pub fn sink_turn(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    let Some(mut head) = thing.head else {
        return;
    };
    // Standing, the places about it are tried from the first again once
    // nobody has come for 16 turns.
    if !head.sinking && !head.rising {
        if head.spot_kept != 0 {
            head.spot_kept -= 1;
            if head.spot_kept == 0 {
                head.next_spot = 0;
            }
        }
        let jolted = std::mem::take(&mut head.jolted);
        thing.head = Some(head);
        if jolted {
            let at = thing.pos;
            level_under(world, at);
            let ground = world.land.height_at(at);
            if let Some(thing) = world.things.get_mut(id) {
                thing.height = ground;
            }
        }
        return;
    }
    let deepest = deepest(head.kind);
    if !head.begun {
        set_out(&mut head);
        thing.height = world.land.height_at(thing.pos) + head.sunk;
    }
    if head.wait != 0 {
        head.wait -= 1;
        thing.head = Some(head);
        return;
    }
    head.sunk += head.by;
    thing.head = Some(head);
    if thing.age & 0x1f == 0 {
        let pos = thing.pos;
        crate::sounds::at(world, pos, crate::vaults::MOVING);
    }
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    let at = thing.pos;
    if head.rising && head.sunk >= 0 {
        head.sunk = 0;
        head.rising = false;
        head.begun = false;
        head.by = 0;
        thing.head = Some(head);
    } else if head.sinking && head.sunk <= deepest {
        world.things.remove(id);
        let (cx, cz) = at.cell();
        // Another head or a portal in the cell keeps it shut.
        let shut = world.things.in_cell(cx, cz).any(|other| {
            world.things.get(other).is_some_and(|thing| {
                matches!(
                    thing.class,
                    ThingClass::Scenery(SceneryKind::StoneHead | SceneryKind::Portal)
                )
            })
        });
        world.land.set_blocked(cx as i32, cz as i32, shut);
        return;
    }
    let height = world.land.height_at(at) + head.sunk;
    if let Some(thing) = world.things.get_mut(id) {
        thing.height = height;
    }
}

/// The places about a stone head where its worshippers kneel, nearest
/// first: rows of them on arcs ever further before it, as for a head
/// facing angle 0 from the middle of its cell (`0x974048`, worked out as
/// the game starts).
const SPOTS: [(i16, i16); 50] = [
    (0, -448),
    (189, -407),
    (-190, -407),
    (0, -704),
    (152, -688),
    (-153, -688),
    (297, -639),
    (-298, -639),
    (0, -960),
    (137, -951),
    (-138, -951),
    (273, -921),
    (-274, -921),
    (402, -872),
    (-403, -872),
    (0, -1216),
    (130, -1209),
    (-131, -1209),
    (259, -1189),
    (-260, -1189),
    (384, -1154),
    (-385, -1154),
    (506, -1106),
    (-507, -1106),
    (0, -1472),
    (126, -1467),
    (-127, -1467),
    (251, -1451),
    (-252, -1451),
    (375, -1424),
    (-376, -1424),
    (495, -1386),
    (-496, -1386),
    (612, -1339),
    (-613, -1339),
    (0, -1728),
    (121, -1724),
    (-122, -1724),
    (243, -1711),
    (-244, -1711),
    (363, -1690),
    (-364, -1690),
    (481, -1660),
    (-482, -1660),
    (597, -1622),
    (-598, -1622),
    (709, -1576),
    (-710, -1576),
    (0, -1984),
    (121, -1981),
];

/// How long a head keeps the place the next worshipper tries.
const SPOT_KEPT: u8 = 0x10;

/// Near enough the place before a head to stop going there, near enough
/// the place it kneels at to look whether someone kneels there already,
/// and near enough to kneel.
const BEFORE_THE_HEAD: i32 = 0x637;
const NEAR_THE_SPOT: i32 = 0x438;
const AT_THE_SPOT: i32 = 0xc;

/// What one worshipping is shown doing as it prays (`0x5a6d86` by its
/// kind, through `0x5a6858`), and how many frames that takes.
pub(crate) fn praying(kind: PersonKind) -> (u16, u8) {
    match kind {
        PersonKind::Shaman => (744, 1),
        _ => (0x40, 6),
    }
}

/// The stages of worshipping (`0x2d`).
mod stage {
    pub const TO_THE_HEAD: u8 = 0;
    pub const TO_A_SPOT: u8 = 1;
    pub const PRAYING: u8 = 2;
    pub const RESTING: u8 = 3;
}

/// How far apart two places are along x and z, as the original takes
/// them: from one coordinate to the other with no wrapping round.
fn apart(a: WorldPos, b: WorldPos) -> (i32, i32) {
    let along = |a: u16, b: u16| (a as i16 as i32 - b as i16 as i32).abs();
    (along(a.x, b.x), along(a.z, b.z))
}

/// The place before a stone head, a cell out from the middle of its
/// cell the way it faces (`0x4a8e70`).
pub(crate) fn before(head: &Thing) -> WorldPos {
    let middle = WorldPos::new((head.pos.x & 0xfe00) + 0x100, (head.pos.z & 0xfe00) + 0x100);
    moved(middle, (((head.angle >> 9) + 2) & 3) << 9, 0x200)
}

/// Whether another person stands still just at a place.
fn kneeling_at(world: &World, me: ThingId, at: WorldPos) -> bool {
    let (cx, cz) = at.cell();
    world.things.in_cell(cx, cz).any(|there| {
        there != me
            && world.things.get(there).is_some_and(|other| {
                matches!(other.class, ThingClass::Person(_))
                    && other.motion.is_some_and(|motion| motion.speed == 0)
                    && other.pos == at
            })
    })
}

/// A place about a head for one come to worship it (`0x43c340`), if it
/// can get to the place before the head: going through the head's places
/// from the one it keeps for the next to come, the first that nobody
/// kneels at that it can get to, and failing that the first it can get
/// to. Each try leaves a route made. The place, which of them it is, and
/// whether it was the first look that found it.
fn spot(world: &mut World, thing: &mut Thing, head: &Thing) -> Option<(WorldPos, u8, bool)> {
    let from = thing.pos;
    if !crate::routes::try_way_from(world, thing, from, before(head)) {
        return None;
    }
    let middle = WorldPos::new((head.pos.x & 0xfe00) + 0x100, (head.pos.z & 0xfe00) + 0x100);
    let first = head.head.map_or(0, |record| record.next_spot);
    for look in 0..2 {
        for index in first..SPOTS.len() as u8 {
            let (x, z) = SPOTS[index as usize];
            let (x, z) = (x as i32, z as i32);
            let (dx, dz) = match head.angle >> 9 {
                0 => (x, z),
                1 => (z, -x),
                2 => (-x, -z),
                _ => (-z, x),
            };
            let at = middle.offset(dx, dz);
            if look == 0 && kneeling_at(world, thing.id, at) {
                continue;
            }
            let from = thing.pos;
            if crate::routes::try_way_from(world, thing, from, at) {
                return Some((at, index, look == 0));
            }
        }
    }
    None
}

/// Turns it there and then to face a way, its route given up (`0x4ea460`,
/// flags `0x1080`).
fn face(world: &mut World, thing: &mut Thing, angle: i32) {
    crate::routes::give_up(&mut world.routes, thing);
    if let Some(motion) = thing.motion.as_mut() {
        motion.aim = Aim::Facing(angle & 0x7ff);
        motion.re_aim = true;
    }
}

/// A turn under an order to worship a stone head (kind 27, `0x43bcc0`).
/// Whether it is done.
///
/// * Going to the head, it first sets off for the place before it, and
///   once within `0x637` of where it goes (looked at every fourth turn)
///   it looks for a place of its own about the head.
/// * Found, it goes there, and the head keeps the place after it for the
///   next to come; found nowhere, it is done. With no way there it goes
///   to the place before the head instead. Near its place (every other
///   turn), if it took its place on the first look and someone kneels
///   there now, it looks again. At its place, with a trigger in the
///   head's cell that leads to a discovery of the first kind or comes to
///   a shaman, it is done unless it is a shaman, and rests there.
///   Otherwise it kneels: it is put just there, stops, faces the head,
///   and is to rest before the head.
/// * Kneeling, it prays as long as that is shown (6 frames, a shaman's
///   1), then rests from praying 8 to 23 turns, drawn from the sounds'
///   numbers, and prays again. Thrown, shaken or moving, it looks for a
///   place again.
pub(crate) fn worship(world: &mut World, thing: &mut Thing, head: ThingId) -> bool {
    let Some(head) = world.things.get(head).cloned() else {
        return true;
    };
    let ThingClass::Person(kind) = thing.class else {
        return true;
    };
    let (Some(person), Some(motion)) = (thing.person, thing.motion.as_mut()) else {
        return true;
    };
    motion.turns_at_once = false;
    let entered = person.entered;
    let mut done = false;
    match person.stage {
        stage::TO_THE_HEAD => {
            let mut looks = thing.age & 3 == 0;
            if entered {
                set_entered(thing, false);
                looks = true;
                crate::people::go_to(world, thing, before(&head));
                crate::fights::walk(world, thing);
            }
            let goal = thing.person.map_or(thing.pos, |person| person.goal);
            let (dx, dz) = apart(goal, thing.pos);
            if looks && dx <= BEFORE_THE_HEAD && dz <= BEFORE_THE_HEAD {
                to_stage(thing, stage::TO_A_SPOT);
            }
        }
        stage::TO_A_SPOT => {
            if entered {
                set_activity(thing, 0);
                set_entered(thing, false);
                let found = spot(world, thing, &head);
                set_activity(
                    thing,
                    found.map_or(0, |(_, _, first)| if first { 1 } else { 2 }),
                );
                if thing.motion.is_some_and(|motion| motion.no_way) {
                    crate::people::go_to(world, thing, before(&head));
                } else if let Some((at, index, first)) = found {
                    if first
                        && let Some(record) = world
                            .things
                            .get_mut(head.id)
                            .and_then(|it| it.head.as_mut())
                    {
                        record.spot_kept = SPOT_KEPT;
                        record.next_spot = if index + 1 >= SPOTS.len() as u8 {
                            0
                        } else {
                            index + 1
                        };
                    }
                    crate::fights::walk(world, thing);
                    crate::people::go_to(world, thing, at);
                } else {
                    done = true;
                }
            }
            // (One in a vehicle near where it goes gets out of it there,
            // `0x466c80`: not ported.)
            if let Some(motion) = thing.motion.as_mut() {
                motion.turns_at_once = true;
            }
            if thing.motion.is_some_and(|motion| motion.no_way) || thing.age & 1 != 0 {
                return done;
            }
            let Some(Aim::Point(at)) = thing.motion.map(|motion| motion.aim) else {
                return done;
            };
            let (dx, dz) = apart(at, thing.pos);
            if dx >= NEAR_THE_SPOT || dz >= NEAR_THE_SPOT {
                return done;
            }
            let taken = thing.person.is_some_and(|person| person.activity == 1)
                && kneeling_at(world, thing.id, at);
            if taken {
                to_stage(thing, stage::TO_A_SPOT);
                return done;
            }
            let goal = thing.person.map_or(thing.pos, |person| person.goal);
            let (dx, dz) = apart(goal, thing.pos);
            if dx >= AT_THE_SPOT || dz >= AT_THE_SPOT {
                return done;
            }
            if kind != PersonKind::Shaman && leads_on(world, &head) {
                let here = thing.pos;
                crate::spells::rest_here(thing, rest_by(world, here));
                return true;
            }
            to_stage(thing, stage::PRAYING);
            let height = world.land.height_at(at);
            thing.pos = at;
            thing.height = height;
            if let Some(motion) = thing.motion.as_mut() {
                motion.turns_at_once = false;
                motion.speed = 0;
            }
            let (dx, dz) = thing.pos.delta_to(head.pos);
            face(world, thing, bearing(dx, dz));
            let before = before(&head);
            crate::spells::rest_here(thing, rest_by(world, before));
        }
        stage::PRAYING | stage::RESTING => {
            if person.stage == stage::PRAYING {
                // But for the shaman it is heard praying (sound `0x52`,
                // while it is not sounding).
                if kind != PersonKind::Shaman {
                    crate::sounds::going_on(world, thing, PRAYING, 0);
                }
                if entered {
                    set_entered(thing, false);
                    if let Some(person) = thing.person.as_mut() {
                        person.anim = praying(kind).0;
                        person.frame_held = false;
                        person.frame = 0;
                    }
                } else if !person.frame_held && person.frame + 1 >= praying(kind).1 {
                    to_stage(thing, stage::RESTING);
                }
            } else {
                if entered {
                    let wait = (world.sound.next() & 0xf) as i16 + 8;
                    if let Some(person) = thing.person.as_mut() {
                        person.frame_held = true;
                        person.frame = 0;
                        person.entered = false;
                        person.countdown = wait;
                    }
                }
                if let Some(person) = thing.person.as_mut() {
                    person.countdown -= 1;
                    if person.countdown == 0 {
                        to_stage(thing, stage::PRAYING);
                    }
                }
            }
            let stirred = thing
                .motion
                .is_some_and(|motion| motion.thrown || motion.shaken || motion.speed != 0);
            if stirred {
                to_stage(thing, stage::TO_A_SPOT);
            }
            // As it is drawn, the frame moves on a turn, but while held.
            if let Some(person) = thing.person.as_mut()
                && !person.frame_held
            {
                person.frame = (person.frame + 1) % praying(kind).1;
            }
        }
        _ => {}
    }
    done
}

/// Whether a trigger in a head's cell leads to a discovery of the first
/// kind, or comes to a shaman: then those who come to the head do not
/// stay to kneel.
fn leads_on(world: &World, head: &Thing) -> bool {
    let (cx, cz) = head.pos.cell();
    world.things.in_cell(cx, cz).any(|there| {
        world.things.get(there).is_some_and(|thing| {
            thing.class == ThingClass::Marker(6, 6)
                && thing.trigger.is_some_and(|record| {
                    record.flags & TO_DISCOVERY_1 != 0 || record.kind == trigger::SHAMAN_NEAR
                })
        })
    })
}

/// Where one rests that is to rest by a place: the yard of the building
/// there, if any.
fn rest_by(world: &World, at: WorldPos) -> WorldPos {
    let (cx, cz) = at.cell();
    world
        .land
        .built(cx as i32, cz as i32)
        .and_then(|built| crate::build::building_yard(world, built.building))
        .unwrap_or(at)
}

fn set_entered(thing: &mut Thing, entered: bool) {
    if let Some(person) = thing.person.as_mut() {
        person.entered = entered;
    }
}

fn set_activity(thing: &mut Thing, activity: u8) {
    if let Some(person) = thing.person.as_mut() {
        person.activity = activity;
    }
}

fn to_stage(thing: &mut Thing, to: u8) {
    if let Some(person) = thing.person.as_mut() {
        person.stage = to;
        person.entered = true;
    }
}
