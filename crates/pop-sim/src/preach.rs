//! A preacher's preaching (order kinds 17 and 32, `0x43a4d0`): he finds a spot
//! near where he was told, kneels, and preaches there, drawing the
//! enemies about him to listen.

use pop_world::{
    BuildingKind, Built, Entering, Order, PersonKind, State, Thing, ThingClass, ThingId, World,
    WorldPos,
};

use crate::motion::bearing;

/// The stages of preaching (`0x2d`).
mod stage {
    pub const BEGIN: u8 = 0;
    pub const TO_A_SPOT: u8 = 1;
    pub const KNEELING: u8 = 2;
    pub const PREACHING: u8 = 3;
    pub const AGAIN: u8 = 4;
    pub const HERE: u8 = 5;
}

/// How far about him he preaches, in cells along each axis from his own
/// (`0xa9`).
/// The sound of a preacher calling out to those listening, by his own
/// player and by the others.
const PREACHING: (u16, u16) = (0x33, 0xbd);

const REACH: u8 = 3;
/// How much further he preaches from a building.
const FROM_A_BUILDING: u8 = 2;
/// Within this of the spot he makes for (along x and z), he looks every
/// fourth turn whether it is still free; nearer than the second, he is
/// there.
const NEAR_THE_SPOT: i32 = 0x537;
const AT_THE_SPOT: i32 = 0xc;
/// How many rings about the place he was told he looks for a free spot.
const SPOT_SIGHT: usize = 0x10;
/// Turns he kneels before he preaches: the kneeling's frames, each held
/// two turns.
const KNEEL: i16 = 8;
/// Turns he preaches before he looks whether he has another order.
const PREACHES_FOR: i16 = 0x347;
/// How far into his count one told to preach where he stands goes on
/// with nobody listening.
const DONE_HERE_AFTER: i16 = 0x21;
/// Turns he turns slowly about for, when he does (`0xaa`).
const TURNING: i8 = 0x28;
/// With fewer listening than this he turns to face the first of them,
/// and does not turn about of himself.
const FEW: u32 = 5;
/// Enemies who listen to a preacher (state 23).
pub const LISTENING: State = State(23);

/// What he is shown doing (as `0x33` gives it), and in how many frames.
mod anim {
    pub const KNEELING: u16 = 160;
    pub const PREACHING: (u16, u8) = (168, 6);
    /// What he now and then does as he preaches, the one or the other.
    pub const RAISING: (u16, u8) = (176, 10);
    pub const WAVING: (u16, u8) = (184, 18);
}

fn frames(shown: u16) -> u8 {
    [anim::PREACHING, anim::RAISING, anim::WAVING]
        .iter()
        .find(|&&(it, _)| it == shown)
        .map_or(1, |&(_, frames)| frames)
}

/// How far apart two places are along x and z, as the original takes
/// them: from one coordinate to the other with no wrapping round.
fn apart(a: WorldPos, b: WorldPos) -> (i32, i32) {
    let along = |a: u16, b: u16| (a as i16 as i32 - b as i16 as i32).abs();
    (along(a.x, b.x), along(a.z, b.z))
}

/// Whether a preacher is preaching (`0x4df0e0`): under orders, with an
/// order to preach that is not cancelled.
pub(crate) fn preaching(thing: &Thing) -> bool {
    thing.person.is_some_and(|person| {
        matches!(person.state, State::UNDER_ORDERS | State(33))
            && matches!(
                person.order(),
                Some(Order::Preach(_) | Order::PreachFrom(_) | Order::PreachHere(_))
            )
            && !person.order_cancelled()
    })
}

/// Whether a preacher kneels or preaches (`0x4df140`): preaching, past
/// going to a spot, standing still.
pub(crate) fn kneels_or_preaches(thing: &Thing) -> bool {
    preaching(thing)
        && thing
            .person
            .is_some_and(|person| person.stage > stage::TO_A_SPOT)
        && thing.motion.is_some_and(|motion| motion.speed == 0)
}

/// Whether a guard tower's cell has room (`0x518070`). The original
/// judges this by whom its path routines last worked for, not by the
/// preacher who asks: one who goes into buildings, by whether it may
/// walk there; any other, only if it is among the cells of that very
/// tower.
fn room(world: &World, asker: &Thing, at: WorldPos, built: Built) -> bool {
    let guard_tower = world
        .things
        .get(built.building)
        .is_some_and(|building| building.class == ThingClass::Building(BuildingKind::GuardTower));
    if !guard_tower {
        return false;
    }
    let walker = world.walker.and_then(|walker| match walker == asker.id {
        true => Some(asker),
        false => world.things.get(walker),
    });
    let Some(walker) = walker else {
        return false;
    };
    let pass = crate::people::pass(world, walker);
    if pass.entering == Entering::No {
        let (cx, cz) = walker.pos.cell();
        return walker.motion.is_some_and(|motion| motion.among)
            && world.land.built(cx as i32, cz as i32) == Some(built);
    }
    let (cx, cz) = at.cell();
    !crate::fights::rough(world, cx as i32, cz as i32) && pass.lets_in(built)
}

/// Whether a preacher may preach at a place (`0x43a310`): one may stand
/// there, and no other preacher who preaches makes for the same cell
/// (looked at only if `others`). Where a building stands only one done
/// going into it may, if it is the building he is at (`0x89`) and it is
/// not under way (`0x5178d0`, `0x517f10`). A guard tower's cell may do
/// for any, if it has room (`0x518070`, [`room`]).
fn free(world: &World, thing: &Thing, at: WorldPos, others: bool) -> bool {
    let (cx, cz) = at.cell();
    match world.land.built(cx as i32, cz as i32) {
        Some(built) => {
            let in_it = thing
                .motion
                .is_some_and(|motion| motion.entering == pop_world::Entering::Finished)
                && thing
                    .person
                    .is_some_and(|person| person.work == Some(built.building))
                && world
                    .things
                    .get(built.building)
                    .and_then(|building| building.building)
                    .is_some_and(|record| !record.under_way);
            if !in_it && !room(world, thing, at, built) {
                return false;
            }
        }
        None if !crate::melee::open(world, at) => return false,
        None => {}
    }
    !others
        || !world.things.in_cell(cx, cz).any(|id| {
            world.things.get(id).is_some_and(|other| {
                other.id != thing.id
                    && other.class == ThingClass::Person(PersonKind::Preacher)
                    && preaching(other)
                    && other
                        .person
                        .is_some_and(|person| person.goal.cell() == (cx, cz))
            })
        })
}

fn to_stage(thing: &mut Thing, to: u8) {
    if let Some(person) = thing.person.as_mut() {
        person.stage = to;
        person.entered = true;
    }
}

fn face(world: &mut World, thing: &mut Thing, angle: i32) {
    crate::routes::give_up(&mut world.routes, thing);
    if let Some(motion) = thing.motion.as_mut() {
        motion.aim = pop_world::Aim::Facing(angle & 0x7ff);
        motion.re_aim = true;
    }
}

fn show(thing: &mut Thing, shown: u16, held: bool) {
    if let Some(person) = thing.person.as_mut() {
        person.anim = shown;
        person.frame = 0;
        person.frame_held = held;
    }
}

/// A turn under an order to preach. Whether it is done.
///
/// * Beginning, he means to preach about him as far as [`REACH`], and
///   turns at once.
/// * Told to preach where he stands (`here`, kind 32), he first looks
///   whether he may preach just there, not minding other preachers: if
///   so he stops and kneels, else he goes to a spot as for the other.
/// * Going to a spot, every other turn: every fourth, within
///   [`NEAR_THE_SPOT`] of it, he looks whether it is still free; at it,
///   free, he kneels. Not free, he looks for the first free cell in rings
///   about the place he was told, and makes for its middle; with none he
///   means the place itself, but does not set off.
/// * Kneeling, he stops, and after [`KNEEL`] turns preaches.
/// * Preaching, he counts the turns up to [`PREACHES_FOR`]. Every
///   sixteenth turn, unless already shown doing so, he may be shown
///   waving or raising his arms (a draw from the sound seed, `& 3`: 0 the
///   one, 1 the other, else neither), until its frames are done. With
///   enough listening he turns about of himself: every sixteenth turn a
///   draw may set him turning slowly, a little every eighth turn for
///   [`TURNING`] turns, or turning at once to a drawn bearing. Moved, he
///   does neither, and means to turn slowly next.
/// * Having preached long enough, with an order later in his queue he
///   is done, and lets those listening go; else he kneels again.
///
/// Every other turn while he kneels or preaches the enemies about him
/// are drawn to listen.
pub(crate) fn preach(world: &mut World, thing: &mut Thing, at: WorldPos, here: bool) -> bool {
    let Some(person) = thing.person else {
        return true;
    };
    if person.stage == stage::BEGIN {
        if let Some(person) = thing.person.as_mut() {
            person.stage = if here { stage::HERE } else { stage::TO_A_SPOT };
            person.preach.few = false;
            person.moving_up = REACH;
        }
        if let Some(motion) = thing.motion.as_mut() {
            motion.turns_at_once = true;
        }
        // One in a building preaches from it, further, and is done
        // going in.
        let building = person
            .inside
            .then(|| crate::huts::in_building(world, thing))
            .flatten();
        if let Some(building) = building {
            if let Some(motion) = thing.motion.as_mut() {
                motion.entering = pop_world::Entering::Finished;
            }
            if let Some(person) = thing.person.as_mut() {
                person.moving_up += FROM_A_BUILDING;
                person.work = Some(building);
            }
        }
    }
    let Some(person) = thing.person else {
        return true;
    };
    let entered = person.entered;
    let mut done = false;
    let mut listens = false;
    match person.stage {
        stage::TO_A_SPOT if thing.age & 1 == 0 => {
            let (dx, dz) = apart(person.goal, thing.pos);
            let mut anew = thing.age & 3 == 0
                && dx <= NEAR_THE_SPOT
                && dz <= NEAR_THE_SPOT
                && !free(world, thing, person.goal, true);
            if !anew && dx < AT_THE_SPOT && dz < AT_THE_SPOT {
                if free(world, thing, person.goal, true) {
                    to_stage(thing, stage::KNEELING);
                } else {
                    anew = true;
                }
            }
            if anew {
                let (cx, cz) = at.cell();
                let spot = crate::rings::cells(0, SPOT_SIGHT)
                    .map(|(dx, dz)| {
                        WorldPos::cell_center(
                            (cx as i32 + dx).rem_euclid(128) as usize,
                            (cz as i32 + dz).rem_euclid(128) as usize,
                        )
                    })
                    .find(|&spot| free(world, thing, spot, true));
                match spot {
                    Some(spot) => crate::people::go_to(world, thing, spot),
                    None => {
                        if let Some(person) = thing.person.as_mut() {
                            person.goal = at;
                        }
                    }
                }
            }
        }
        stage::HERE => {
            let spot = thing.pos;
            let may = free(world, thing, spot, false);
            if may {
                listens = true;
                crate::fights::stop(thing);
            }
            if let Some(person) = thing.person.as_mut() {
                person.stage = if may {
                    stage::KNEELING
                } else {
                    stage::TO_A_SPOT
                };
            }
        }
        stage::KNEELING => {
            listens = true;
            if entered {
                crate::fights::stop(thing);
                show(thing, anim::KNEELING, true);
            }
            if let Some(person) = thing.person.as_mut() {
                if entered {
                    person.entered = false;
                    person.countdown = KNEEL;
                }
                person.countdown -= 1;
                if person.countdown <= 0 {
                    to_stage(thing, stage::PREACHING);
                }
            }
        }
        stage::PREACHING => {
            listens = true;
            let moved = thing
                .motion
                .is_some_and(|motion| motion.thrown || motion.shaken || motion.speed != 0);
            if moved {
                if let Some(person) = thing.person.as_mut() {
                    person.activity = 1;
                    person.fresh = true;
                }
            } else {
                preaching_turn(world, thing, entered);
            }
        }
        stage::AGAIN => {
            let later = (person.at as usize + 1..pop_world::person::ORDERS)
                .any(|at| person.orders[at].is_some() && person.cancelled & 1 << at == 0);
            if later {
                done = true;
                if let Some(person) = thing.person.as_mut() {
                    person.preach.heard = false;
                }
                let reach = person.moving_up;
                let_go(world, thing, reach);
            } else {
                to_stage(thing, stage::KNEELING);
                crate::fights::stop(thing);
            }
        }
        _ => {}
    }
    if listens && thing.age & 1 == 0 {
        let (count, towards) = listen(world, thing);
        if let Some(person) = thing.person.as_mut() {
            person.preach.heard = count > 0;
        }
        if count > 0 {
            // One heard is seen, if he was not, and is heard as he comes
            // into sight (`0x4da170`).
            if let Some(person) = thing.person.as_mut()
                && std::mem::take(&mut person.invisible) != 0
            {
                crate::sounds::at(world, thing.pos, crate::charms::SEEN_AGAIN);
            }
            if thing.person.is_some_and(|person| person.preach.few) {
                face(world, thing, towards);
            }
        }
        // Told to preach where he stands, he is done once nobody listens
        // to him past the first `0x21` turns of his count (`0x43a4d0`).
        if let Some(person) = thing.person
            && here
            && person.countdown >= DONE_HERE_AFTER
            && !person.preach.heard
        {
            done = true;
            let_go(world, thing, person.moving_up);
        }
    }
    // As he is drawn, what he is shown doing moves on a frame a turn,
    // but for the turn it begins.
    if let Some(person) = thing.person.as_mut()
        && person.stage == stage::PREACHING
    {
        if person.frame_held {
            person.frame_held = false;
        } else {
            person.frame = (person.frame + 1) % frames(person.anim);
        }
    }
    done
}

/// A turn of preaching, standing still.
fn preaching_turn(world: &mut World, thing: &mut Thing, entered: bool) {
    if entered {
        show(thing, anim::PREACHING.0, true);
        if let Some(person) = thing.person.as_mut() {
            person.entered = false;
            person.countdown = 0;
            person.preach.showing = false;
            person.activity = 0;
            person.fresh = true;
        }
    }
    let Some(person) = thing.person.as_mut() else {
        return;
    };
    person.countdown += 1;
    if person.countdown > PREACHES_FOR {
        to_stage(thing, stage::AGAIN);
        return;
    }
    if person.preach.showing {
        if !person.frame_held && person.frame + 1 >= frames(person.anim) {
            person.preach.showing = false;
            show(thing, anim::PREACHING.0, false);
        }
    } else if thing.age & 0xf == 0 {
        let draw = world.sound.next();
        if draw & 3 <= 1 {
            person.preach.showing = true;
            let shown = if draw & 1 == 0 {
                anim::WAVING
            } else {
                anim::RAISING
            };
            show(thing, shown.0, true);
            // With someone listening he is heard (`0x33` by his own
            // player, `0xbd` by the others).
            if thing.person.is_some_and(|person| person.preach.heard)
                && let Some(tribe) = thing.tribe
            {
                crate::sounds::voice(world, thing.pos, tribe, PREACHING);
            }
        }
    }
    let Some(person) = thing.person else {
        return;
    };
    if person.preach.few {
        return;
    }
    match person.activity {
        0 => {
            if thing.age & 0xf == 0 {
                let mode = world.random.next() & 3;
                if let (1 | 2, Some(person)) = (mode, thing.person.as_mut()) {
                    person.activity = mode as u8;
                    person.fresh = true;
                }
            }
        }
        1 => {
            let Some(person) = thing.person.as_mut() else {
                return;
            };
            if person.fresh {
                person.settling = TURNING as u8;
                person.fresh = false;
            }
            person.settling = (person.settling as i8 - 1) as u8;
            if person.settling as i8 >= 1 {
                if thing.age & 7 == 0 {
                    let heading = thing.motion.map_or(0, |motion| motion.heading);
                    face(world, thing, heading + 0x18);
                }
            } else {
                person.activity = 0;
                person.fresh = true;
            }
        }
        2 => {
            let angle = world.random.next() as i32;
            face(world, thing, angle);
            if let Some(person) = thing.person.as_mut() {
                person.activity = 0;
                person.fresh = true;
            }
        }
        _ => {}
    }
}

/// The cells about a preacher's, as far as his reach, row by row.
fn about(thing: &Thing, reach: u8) -> impl Iterator<Item = (usize, usize)> {
    let (cx, cz) = thing.pos.cell();
    let (first_x, first_z) = (
        cx as i32 - (reach / 2) as i32,
        cz as i32 - (reach / 2) as i32,
    );
    (0..reach as i32).flat_map(move |j| {
        (0..reach as i32).map(move |i| {
            (
                (first_x + i).rem_euclid(128) as usize,
                (first_z + j).rem_euclid(128) as usize,
            )
        })
    })
}

/// Draws the enemies about a preacher to listen to him (`0x43abf0`), and
/// counts those who listen to him there; with the bearing to the first.
/// Those drawn are braves, warriors, spies and firewarriors of an enemy
/// tribe, not in a state that keeps them (flag `0x20` of the state's row
/// at `0x5a6f79`), in no bloodlust, in no vehicle, and not past saving.
/// (A spy disguised as one of the preacher's tribe is not drawn, the
/// player is told when one of his is, and how many are drawn is counted
/// for the tribes: not ported.) Notes whether fewer than [`FEW`] listen.
/// A ghost draws nobody.
fn listen(world: &mut World, thing: &mut Thing) -> (u32, i32) {
    let Some(person) = thing.person else {
        return (0, 0);
    };
    if person.ghost {
        return (0, 0);
    }
    let reach = person.moving_up;
    let mut count = 0;
    let mut towards = 0;
    for (cx, cz) in about(thing, reach).collect::<Vec<_>>() {
        for id in world.things.in_cell(cx, cz).collect::<Vec<_>>() {
            let Some(other) = world.things.get(id) else {
                continue;
            };
            let ThingClass::Person(kind) = other.class else {
                continue;
            };
            let Some(theirs) = other.person else {
                continue;
            };
            let drawn = matches!(
                kind,
                PersonKind::Brave | PersonKind::Warrior | PersonKind::Spy | PersonKind::Firewarrior
            ) && other.tribe != thing.tribe
                && other.tribe.is_some()
                && thing.tribe.is_some()
                && !keeps(theirs.state)
                && theirs.bloodlust == 0
                && theirs.vehicle.is_none()
                && !crate::people::past_saving(theirs.state);
            if drawn {
                draw_in(world, id, thing.id);
            }
            let listens = world
                .things
                .get(id)
                .and_then(|other| other.person)
                .is_some_and(|theirs| theirs.state == LISTENING && theirs.work == Some(thing.id));
            if listens {
                if count == 0
                    && let Some(other) = world.things.get(id)
                {
                    let (dx, dz) = thing.pos.delta_to(other.pos);
                    towards = bearing(dx, dz) & 0x7ff;
                }
                count += 1;
            }
        }
    }
    if let Some(person) = thing.person.as_mut() {
        person.preach.few = count < FEW;
    }
    (count, towards)
}

/// The states that keep one from being drawn to listen (flag `0x20` of
/// the state's row).
fn keeps(state: State) -> bool {
    matches!(
        state.0,
        2 | 3 | 14 | 20 | 23 | 24 | 25 | 26 | 28 | 29 | 31 | 37 | 39 | 40 | 41 | 42 | 44
    )
}

fn draw_in(world: &mut World, id: ThingId, preacher: ThingId) {
    let Some(mut other) = world.things.get(id).cloned() else {
        return;
    };
    crate::people::enter(world, &mut other, LISTENING);
    if let Some(person) = other.person.as_mut() {
        person.work = Some(preacher);
    }
    world.things.put_back(other);
}

/// Lets those listening go (`0x43aec0`), to their default state. The
/// original looks for them in one cell only, the first of those about
/// the preacher, and there lets go all enemies listening, to him or to
/// another.
fn let_go(world: &mut World, thing: &Thing, reach: u8) {
    let Some((cx, cz)) = about(thing, reach).next() else {
        return;
    };
    for id in world.things.in_cell(cx, cz).collect::<Vec<_>>() {
        let Some(mut other) = world.things.get(id).cloned() else {
            continue;
        };
        let ThingClass::Person(kind) = other.class else {
            continue;
        };
        let listening = other.tribe != thing.tribe
            && !matches!(kind, PersonKind::Shaman | PersonKind::Preacher)
            && other.person.is_some_and(|person| person.state == LISTENING);
        if !listening {
            continue;
        }
        if let Some(motion) = other.motion.as_mut() {
            crate::people::settle(motion);
        }
        let state = other.person.map_or(State::NONE, |person| person.state);
        if !crate::people::past_saving(state) {
            let home = crate::people::default_state(world, kind);
            crate::people::enter(world, &mut other, home);
        }
        world.things.put_back(other);
    }
}
