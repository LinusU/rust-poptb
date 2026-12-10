//! Guarding (order kind 11): people told to guard a cell fight any enemy
//! about it as an order to fight would, and otherwise stand in a ring
//! round a post (type 10, model 10) in the middle of it. See "Guarding" in
//! `docs/original-engine.md`.

use pop_world::thing::unseen;
use pop_world::{
    Aim, BuildingKind, GuardPost, Order, State, Thing, ThingClass, ThingId, Tribe, World, WorldPos,
};

use crate::{fights, people};

/// How far out the ring stands at first, and as far in as it closes.
const RING: i16 = 0x260;
const CLOSED: i16 = 0x98;
/// How far a turn the ring closes in or opens out.
const RING_STEP: i16 = 0x39;
/// How far a turn the ring turns.
const TURNING: i32 = 0x2d;
/// How many turns the ring stands still, or turns, at a time.
const STEPS: i8 = 6;
/// How far out the ring stands in a quarter with a cell that cannot be
/// stood in.
const HEMMED_IN: i32 = 0xe0;
/// The most places in a ring.
const MOST_PLACES: i32 = 100;
/// How near a place counts as there, along both axes.
const THERE: i32 = 0xc;
/// How near its place a guard standing there may stray, along both axes
/// (`0x432da0` with 6 and 6).
const STRAY: i32 = 12;

/// What a guard does (`0xa9`).
pub mod doing {
    /// Fights about the cell, as an order to fight would.
    pub const FIGHTS: u8 = 0;
    /// Goes to its place in the ring.
    pub const GOES: u8 = 1;
    /// Stands in its place.
    pub const STANDS: u8 = 2;
    /// Is shown saluting.
    pub const SALUTES: u8 = 3;
}

/// The post a guard order names, if it is still there.
fn post_of(world: &World, order: Order) -> Option<ThingId> {
    let Order::Guard { post, .. } = order else {
        return None;
    };
    post.filter(|&id| {
        world
            .things
            .get(id)
            .is_some_and(|thing| thing.post.is_some())
    })
}

/// Makes a post for an order to guard (`0x5027e0`): in the middle of the
/// order's cell, the ground's height taken at the cell's corner, looking
/// 6 half cells about it, its ring at [`RING`], standing still and newly
/// begun. Everyone of the tribe that holds the order comes to know it.
fn make_post(world: &mut World, tribe: Tribe, cell: (u8, u8), at: WorldPos) -> Option<ThingId> {
    let thing = world
        .things
        .make(ThingClass::Marker(10, unseen::GUARD_POST), Some(tribe), at)?;
    let id = thing.id;
    let corner = WorldPos::new(((cell.0 & 0xfe) as u16) << 8, ((cell.1 & 0xfe) as u16) << 8);
    let middle = WorldPos::new(corner.x + 0x100, corner.z + 0x100);
    thing.post = Some(GuardPost {
        cell,
        reach: (6, 6),
        radius: RING,
        stage: 0,
        fresh: true,
        ..GuardPost::default()
    });
    thing.height = world.land.height_at(corner);
    world.things.move_to(id, middle);
    for_holders(world, tribe, cell, know(id));
    Some(id)
}

/// Begins an order to guard (in `0x432df0`): unless Armageddon is on, the
/// order looks only 6 half cells about its cell along each axis; without a
/// post it makes one; and the person sets off for the cell's corner.
pub(crate) fn begin(world: &mut World, thing: &mut Thing, order: Order) {
    let Order::Guard { cell, post, .. } = order else {
        return;
    };
    let Some(tribe) = thing.tribe else {
        return;
    };
    if world.armageddon.is_none() {
        let narrow = |held: &mut Order| {
            if let Order::Guard { reach, .. } = held {
                *reach = (6, 6);
            }
        };
        for_holders(world, tribe, cell, narrow);
        change_own(thing, cell, narrow);
    }
    if post.is_none()
        && let Some(post) = make_post(world, tribe, cell, thing.pos)
    {
        change_own(thing, cell, know(post));
    }
    // It sets off for the corner of the cell (flag `0x800` of the
    // order's kind), not yet finding its way.
    let corner = WorldPos::new(((cell.0 & 0xfe) as u16) << 8, ((cell.1 & 0xfe) as u16) << 8);
    crate::people::go_to(world, thing, corner);
}

/// Has an order to guard know its post, if it knew of none.
fn know(post: ThingId) -> impl Fn(&mut Order) {
    move |held| {
        if let Order::Guard {
            post: known @ None, ..
        } = held
        {
            *known = Some(post);
        }
    }
}

/// Changes the order to guard a cell that one person holds (as it takes
/// its turn, apart from the world).
fn change_own(thing: &mut Thing, cell: (u8, u8), change: impl Fn(&mut Order)) {
    let Some(person) = thing.person.as_mut() else {
        return;
    };
    for order in person.orders.iter_mut().flatten() {
        if matches!(order, Order::Guard { cell: their_cell, .. } if *their_cell == cell) {
            change(order);
        }
    }
}

/// Changes the order to guard a cell that everyone of a tribe holds.
fn for_holders(world: &mut World, tribe: Tribe, cell: (u8, u8), change: impl Fn(&mut Order)) {
    let holders: Vec<ThingId> = world
        .things
        .iter()
        .filter(|other| other.tribe == Some(tribe) && other.person.is_some())
        .map(|other| other.id)
        .collect();
    for id in holders {
        let Some(person) = world.things.get_mut(id).and_then(|it| it.person.as_mut()) else {
            continue;
        };
        for order in person.orders.iter_mut().flatten() {
            if matches!(order, Order::Guard { cell: their_cell, .. } if *their_cell == cell) {
                change(order);
            }
        }
    }
}

/// Takes a person's turn under an order to guard (`0x519f10`). It is
/// never done with it.
pub(crate) fn order_turn(world: &mut World, thing: &mut Thing, order: Order) -> bool {
    let Order::Guard { cell, post, .. } = order else {
        return true;
    };
    let Some(person) = thing.person.as_mut() else {
        return true;
    };
    person.groups = true;
    if person.guard.doing == doing::FIGHTS {
        if person.guard.anew {
            person.guard.anew = false;
            person.stage = 0;
            person.entered = true;
        }
        if fights::order_turn(world, thing, order) {
            set_doing(thing, doing::GOES);
        }
        return false;
    }
    person.groups = false;
    let tribe = thing.tribe;
    let post = match post_of(world, order) {
        Some(id) => Some(id),
        None if post.is_none() => tribe.and_then(|tribe| make_post(world, tribe, cell, thing.pos)),
        None => None,
    };
    let Some(post) = post else {
        fights::stop(thing);
        set_doing(thing, doing::GOES);
        return false;
    };
    // Its own order knows the post too, now.
    change_own(thing, cell, know(post));
    let (post_at, seen, post_reach) = world
        .things
        .get(post)
        .and_then(|it| Some((it.pos, it.post?.seen, it.post?.reach)))
        .unwrap_or_default();
    // With an enemy about the post it goes to fight. (A firewarrior that
    // has something at `0xb2` does not; not ported.)
    let person = thing.person.unwrap();
    if seen != 0 {
        set_doing(thing, doing::FIGHTS);
        return false;
    }
    match person.guard.doing {
        doing::GOES => {
            if person.guard.anew {
                thing.person.as_mut().unwrap().guard.anew = false;
                fights::walk(world, thing);
            }
            let goal = thing.person.unwrap().goal;
            if along(goal.x, thing.pos.x) < THERE && along(goal.z, thing.pos.z) < THERE {
                set_doing(thing, doing::STANDS);
                if let Some(motion) = thing.motion.as_mut() {
                    motion.speed = 0;
                }
            }
        }
        doing::STANDS => {
            if person.guard.anew {
                thing.person.as_mut().unwrap().guard.anew = false;
                fights::stop(thing);
                let (dx, dz) = thing.pos.delta_to(post_at);
                let angle = (crate::motion::bearing(dx, dz) - 0x200) & 0x7ff;
                face(thing, angle);
            }
            // Strayed far from the post, it goes back to it by route.
            if thing.age & 0xf == 0
                && ((post_reach.0 as i32 + 2) * 0x100) < fights::distance(thing.pos, post_at) as i32
            {
                people::go_to(world, thing, post_at);
                set_doing(thing, doing::GOES);
            }
            stay(thing);
        }
        doing::SALUTES => {
            // How long the salute is shown goes by its frames, not kept
            // here: it stands again at once (not ported).
            set_doing(thing, doing::STANDS);
            stay(thing);
        }
        _ => {}
    }
    // (When its age comes round to 0 a marker of model 16 in the order's
    // cell has its count cleared, `0x43d050`; there are none here.)
    false
}

/// Whether one is within [`STRAY`] of its goal; if not, it goes back to
/// its place.
fn stay(thing: &mut Thing) {
    let Some(person) = thing.person else {
        return;
    };
    let goal = person.goal;
    if !(along(goal.x, thing.pos.x) < STRAY && along(goal.z, thing.pos.z) < STRAY) {
        set_doing(thing, doing::GOES);
    }
}

fn along(a: u16, b: u16) -> i32 {
    (a as i16 as i32 - b as i16 as i32).abs()
}

fn set_doing(thing: &mut Thing, what: u8) {
    if let Some(person) = thing.person.as_mut() {
        person.guard.doing = what;
        person.guard.anew = true;
    }
}

/// Faces a way at once: its heading, and its aim if that is a way.
fn face(thing: &mut Thing, angle: i32) {
    let Some(motion) = thing.motion.as_mut() else {
        return;
    };
    if let Aim::Facing(_) = motion.aim {
        motion.aim = Aim::Facing(angle);
    }
    motion.heading = angle;
    thing.angle = if motion.faces_backwards {
        (angle + 0x400) & 0x7ff
    } else {
        angle
    };
}

/// After the things' turns the guard posts look about them and the vaults
/// of knowledge take their turns (the list at `0x890360`: in the things'
/// own pass a vault's turn, `0x403280`, ends at once while bit `0x40` of
/// `0x89c669` is set), and the rings of the guards are laid out (step 3 of
/// a turn).
///
/// A firewarrior's shot is on that list too, and moves there
/// ([`crate::shots::fire_turn`]): the list is made anew as everything is
/// counted at the end of a turn (`0x4ecac0`, model 6 of type 8 at
/// `0x4ed1e5`), so a shot moves first in the turn after the one it was
/// made in. `late` are the shots there were before the things' turns,
/// newest first. (Where they come among the posts and vaults is not
/// known.)
///
/// A post goes once nobody holds the order it is the post of any more
/// (the order's record let go by its last holder, `0x4364d0`, takes the
/// thing at its `0x04` with it, `0x4ef180`).
pub fn after_things(world: &mut World, late: &[ThingId]) {
    for id in world.things.turn_order() {
        if world
            .things
            .get(id)
            .is_some_and(|thing| thing.post.is_some())
        {
            if held(world, id) {
                look_out(world, id);
            } else {
                world.things.remove(id);
            }
        } else if world.things.get(id).is_some_and(|thing| {
            thing.class == ThingClass::Building(BuildingKind::VaultOfKnowledge) && !thing.dormant
        }) {
            crate::huts::turn(world, id);
        } else if world.things.get(id).is_some_and(|thing| {
            thing.class == ThingClass::Marker(7, crate::atlantis::ATLANTIS_RISE) && !thing.dormant
        }) {
            crate::atlantis::rise(world, id);
        }
    }
    // The list is made going through the things newest first, each put
    // at its head: so the oldest shot moves first.
    for &id in late.iter().rev() {
        crate::shots::fire_turn(world, id);
    }
    turns(world);
    crate::escort::turn(world);
}

/// One who goes lets go of its orders (`0x436ca0`, from `0x4d4b50`): a
/// post whose order nobody else holds goes with it, before it does.
pub fn let_go(world: &mut World, leaving: &Thing) {
    let Some(person) = leaving.person else {
        return;
    };
    for order in person.orders.iter().flatten() {
        let Order::Guard { cell, .. } = *order else {
            continue;
        };
        let post = world.things.turn_order().into_iter().find(|&id| {
            world.things.get(id).is_some_and(|thing| {
                thing.tribe == leaving.tribe && thing.post.is_some_and(|post| post.cell == cell)
            })
        });
        if let Some(post) = post
            && !held_but_by(world, post, Some(leaving.id))
        {
            world.things.remove(post);
        }
    }
}

/// Whether anyone of a post's tribe holds an order to guard its cell.
fn held(world: &World, id: ThingId) -> bool {
    held_but_by(world, id, None)
}

/// The same, leaving one out.
fn held_but_by(world: &World, id: ThingId, but: Option<ThingId>) -> bool {
    let Some((tribe, cell)) = world
        .things
        .get(id)
        .and_then(|thing| Some((thing.tribe, thing.post?.cell)))
    else {
        return false;
    };
    world.things.iter().any(|other| {
        Some(other.id) != but
            && other.tribe == tribe
            && other.person.is_some_and(|person| {
                person.orders.iter().flatten().any(
                    |order| matches!(order, Order::Guard { cell: theirs, .. } if *theirs == cell),
                )
            })
    })
}

/// A post looks about it for enemies on every other turn of its own
/// (`0x5028b0`, with `0x51eab0`): melees count whoever is in them.
fn look_out(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let (Some(post), Some(tribe)) = (thing.post, thing.tribe) else {
        return;
    };
    if thing.age & 1 != 0 {
        return;
    }
    let seen = fights::search_for_post(world, tribe, post.cell, post.reach);
    if let Some(post) = world.things.get_mut(id).and_then(|it| it.post.as_mut()) {
        post.seen = seen;
    }
}

/// The posts' rings, after the things' turns (`0x4ef7f0`), going through
/// the orders to guard by their slots (here: the posts by their tribe's
/// order).
fn turns(world: &mut World) {
    let mut posts: Vec<(usize, ThingId)> = world
        .things
        .iter()
        .filter(|thing| thing.post.is_some())
        .filter_map(|thing| Some((thing.tribe?.index(), thing.id)))
        .collect();
    posts.sort();
    for (_, id) in posts {
        ring(world, id);
    }
}

/// One post's ring (the body of `0x4ef7f0`).
fn ring(world: &mut World, id: ThingId) {
    let turn = world.tick as u32 + 1;
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let (Some(post), Some(tribe)) = (thing.post, thing.tribe) else {
        return;
    };
    if post.counted == turn {
        return;
    }
    let (cx, cz) = thing.pos.cell();
    let here: Vec<ThingId> = world
        .things
        .in_cell(cx, cz)
        .filter(|&other| {
            world
                .things
                .get(other)
                .is_some_and(|other| other.post.is_some() && other.tribe == Some(tribe))
        })
        .collect();
    // Each post in the cell counts the guards of its own about it, and
    // they are strung together (through `0x74`), the last found first.
    let mut guards: Vec<ThingId> = Vec::new();
    let mut all = 0;
    for &other in &here {
        let Some(other_post) = world.things.get(other).and_then(|it| it.post) else {
            continue;
        };
        let mut count = other_post.count;
        let had = other_post.count;
        if other_post.seen == 0 {
            count = 0;
            let (x, z) = other_post.cell;
            let (rx, rz) = other_post.reach;
            let mut hz = z.wrapping_sub(rz.wrapping_add(2));
            for _ in 0..rz as u32 + 3 {
                let mut hx = x.wrapping_sub(rx.wrapping_add(2));
                for _ in 0..rx as u32 + 3 {
                    let there: Vec<ThingId> = world
                        .things
                        .in_cell((hx >> 1) as usize, (hz >> 1) as usize)
                        .collect();
                    for guard in there {
                        let Some(person_thing) = world.things.get(guard) else {
                            continue;
                        };
                        let Some(person) = person_thing.person else {
                            continue;
                        };
                        if !matches!(person_thing.class, ThingClass::Person(_))
                            || person_thing.tribe != Some(tribe)
                            || person.state != State::UNDER_ORDERS
                            || person.order_cancelled()
                            || person.guard.doing == doing::FIGHTS
                        {
                            continue;
                        }
                        if !matches!(person.order(), Some(Order::Guard { post: Some(p), .. }) if p == other)
                        {
                            continue;
                        }
                        count += 1;
                        all += 1;
                        guards.push(guard);
                    }
                    hx = hx.wrapping_add(2);
                }
                hz = hz.wrapping_add(2);
            }
        }
        if let Some(other_post) = world.things.get_mut(other).and_then(|it| it.post.as_mut()) {
            other_post.had = had;
            other_post.count = count;
            other_post.counted = turn;
        }
    }
    let before = post.all;
    for &other in &here {
        if let Some(other_post) = world.things.get_mut(other).and_then(|it| it.post.as_mut()) {
            other_post.all = all as i16;
        }
    }
    if all == 0 {
        return;
    }
    let (changed_stage, saluting) = dance(world, id, all);
    let changed = before as i32 != all;
    if !changed && !changed_stage {
        return;
    }
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let Some(post) = thing.post else {
        return;
    };
    let all = all.min(MOST_PLACES);
    let places = places(world, thing, post, all);
    let mut free: Vec<bool> = vec![true; places.len()];
    for &id in guards.iter().rev() {
        let Some(mut thing) = world.things.get(id).cloned() else {
            break;
        };
        if changed {
            let nearest = places
                .iter()
                .enumerate()
                .filter(|(at, _)| free[*at])
                .min_by_key(|&(_, &place)| crate::melee::distance_squared(thing.pos, place))
                .map(|(at, _)| at);
            let at = match nearest {
                Some(at) => at,
                None => (world.random.next() % all as u32) as usize,
            };
            if let Some(slot) = free.get_mut(at) {
                *slot = false;
            }
            if let Some(person) = thing.person.as_mut() {
                person.guard.place = at as u8;
            }
        }
        if let Some(motion) = thing.motion.as_mut() {
            motion.slows_to_stop = true;
        }
        let place = thing
            .person
            .and_then(|person| places.get(person.guard.place as usize).copied())
            .unwrap_or(thing.pos);
        if !(along(place.x, thing.pos.x) < THERE && along(place.z, thing.pos.z) < THERE) {
            crate::build::go_straight(world, &mut thing, place);
        }
        let person = thing.person.unwrap();
        let goal = person.goal;
        if along(goal.x, thing.pos.x) < THERE && along(goal.z, thing.pos.z) < THERE {
            if saluting == Some(person.guard.place) && !person.guard.saluted {
                set_doing(&mut thing, doing::SALUTES);
            }
        } else {
            set_doing(&mut thing, doing::GOES);
        }
        world.things.put_back(thing);
    }
}

/// The ring's stages (the switch of `0x4ef7f0`). Whether the ring is to be
/// laid out afresh, and which place salutes now in stage 4.
fn dance(world: &mut World, id: ThingId, guards: i32) -> (bool, Option<u8>) {
    let Some(thing) = world.things.get_mut(id) else {
        return (false, None);
    };
    let Some(mut post) = thing.post else {
        return (false, None);
    };
    let mut changed = true;
    let mut saluting = None;
    match post.stage {
        0 => {
            changed = false;
            if post.fresh {
                post.fresh = false;
                post.step = STEPS;
            }
            post.step -= 1;
            if post.step == 0 {
                let draw = world.random.next() & 0x1f;
                post.stage = if draw > 3 {
                    1
                } else if draw < 2 && guards > 5 {
                    4
                } else if guards >= 4 {
                    2
                } else {
                    1
                };
                post.fresh = true;
            }
        }
        1 => {
            if post.fresh {
                post.fresh = false;
                post.step = STEPS;
            }
            thing.angle = (thing.angle + TURNING) & 0x7ff;
            post.step -= 1;
            if post.step == 0 {
                post.stage = 0;
                post.fresh = true;
            }
        }
        2 | 3 => {
            post.fresh = false;
            if post.stage == 2 {
                post.radius -= RING_STEP;
                if post.radius <= CLOSED {
                    post.radius = CLOSED;
                    post.stage = 3;
                    post.fresh = true;
                }
            } else {
                post.radius += RING_STEP;
                if post.radius >= RING {
                    post.radius = RING;
                    post.stage = 1;
                    post.fresh = true;
                }
            }
            thing.angle = (thing.angle + TURNING) & 0x7ff;
        }
        4 => {
            if post.fresh {
                post.fresh = false;
                post.step = -1;
                post.wait = 1;
            }
            post.wait -= 1;
            if post.wait == 0 {
                post.wait = 2;
                post.step += 1;
                if guards < post.step as i32 || post.step >= 101 {
                    post.stage = 1;
                    post.fresh = true;
                }
            }
            saluting = Some(post.step as u8);
        }
        _ => {}
    }
    thing.post = Some(post);
    (changed, saluting)
}

/// The places of the ring round a post: `guards` of them evenly round
/// from its angle, at its radius; but in a quarter by a cell about it
/// that cannot be stood in, no further out than [`HEMMED_IN`] across it.
fn places(world: &World, thing: &Thing, post: GuardPost, guards: i32) -> Vec<WorldPos> {
    let (x, z) = (
        (thing.pos.x >> 8) as u8 & 0xfe,
        (thing.pos.z >> 8) as u8 & 0xfe,
    );
    // The eight cells round it, from the one before it along x and after
    // it along z, round the way the clock goes.
    let round = [
        (x.wrapping_sub(2), z.wrapping_add(2)),
        (x, z.wrapping_add(2)),
        (x.wrapping_add(2), z.wrapping_add(2)),
        (x.wrapping_add(2), z),
        (x.wrapping_add(2), z.wrapping_sub(2)),
        (x, z.wrapping_sub(2)),
        (x.wrapping_sub(2), z.wrapping_sub(2)),
        (x.wrapping_sub(2), z),
    ];
    let open: Vec<bool> = round
        .iter()
        .chain(std::iter::once(&(x, z)))
        .map(|&(hx, hz)| may_stand_in(world, hx, hz))
        .collect();
    let all_open = open.iter().all(|&open| open);
    // Each quarter goes by three of the cells round it.
    let quarters: [i32; 4] = std::array::from_fn(|quarter| {
        let [a, b, c] = [[0, 1, 2], [2, 3, 4], [6, 5, 4], [0, 7, 6]][quarter];
        if !open[a] || !open[b] || !open[c] {
            HEMMED_IN
        } else {
            post.radius as i32
        }
    });
    let mut radius = post.radius as i32;
    let mut angle = thing.angle;
    let apart = 0x800 / guards.max(1);
    let mut places = Vec::new();
    for _ in 0..guards {
        let at = angle & 0x7ff;
        let (dx, dz) = if all_open {
            (
                (crate::motion::sine(at) * radius) >> 16,
                (crate::motion::cosine(at) * radius) >> 16,
            )
        } else {
            let quarter = (at >> 9) as usize;
            radius = quarters[quarter];
            let next = quarters[(quarter + 1) & 3];
            if next == radius {
                (
                    (crate::motion::sine(at) * radius) >> 16,
                    (crate::motion::cosine(at) * radius) >> 16,
                )
            } else {
                let between = (next - radius) * (at & 0x1ff);
                let across = ((between + ((between >> 31) & 0x1ff)) >> 9) + radius;
                let mut dx = (crate::motion::sine(at) * across) >> 16;
                let mut dz = (crate::motion::cosine(at) * across) >> 16;
                let least = next.min(radius);
                // Held in on the side of the hemmed in quarter.
                if least != radius {
                    match quarter {
                        0 => dx = dx.min(least),
                        1 => dz = dz.max(-least),
                        2 => dx = dx.max(-least),
                        _ => dz = dz.min(least),
                    }
                } else {
                    match quarter {
                        0 => dz = dz.min(least),
                        1 => dx = dx.min(least),
                        2 => dz = dz.max(-least),
                        _ => dx = dx.max(-least),
                    }
                }
                radius = across;
                (dx, dz)
            }
        };
        places.push(thing.pos.offset(dx, dz));
        angle = at + apart;
    }
    places
}

/// Whether a ring may stand in a cell (`0x43d960`): nothing is built or
/// laid out there, it is land, and all four quarters of it can be stood
/// on.
fn may_stand_in(world: &World, hx: u8, hz: u8) -> bool {
    let (cx, cz) = ((hx >> 1) as i32, (hz >> 1) as i32);
    if world.land.built(cx, cz).is_some()
        || world.land.taken_by(cx, cz).is_some()
        || !world.land.is_all_land(cx, cz)
    {
        return false;
    }
    let (qx, qz) = (hx & 0xfe, hz & 0xfe);
    [(0, 0), (1, 0), (0, 1), (1, 1)].iter().all(|&(ax, az)| {
        world.land.footing(
            pop_world::Quarter {
                x: qx.wrapping_add(ax),
                z: qz.wrapping_add(az),
            },
            pop_world::Slope::Any,
        )
    })
}
