//! Fighting at an enemy's building: one under an order to fight that
//! chose a building goes to it and beats at it, and the building keeps
//! count of who comes for it.

use pop_world::thing::{BuildingKind, PersonKind, Thing, ThingClass, ThingId};
use pop_world::{Tribe, World};

use crate::build;
use crate::fights;
use crate::people;
use crate::queue::moved;

/// What one fighting at a building is at (`0xa8`).
pub(crate) mod step {
    /// Going about its front, to a place drawn there.
    pub const TO_SPOT: u8 = 0x17;
    /// Going to its yard.
    pub const TO_YARD: u8 = 0x1e;
    /// Going on to its front.
    pub const TO_FRONT: u8 = 0x1f;
    /// Waiting at its front for someone to come out.
    pub const AT_DOOR: u8 = 0x25;
    /// Beating at it.
    pub const BEATING: u8 = 0x2e;
    /// Going to a place about a prison (model 19).
    pub const TO_PRISON: u8 = 0x34;
    /// Beating at the prison from there.
    pub const AT_PRISON: u8 = 0x35;
}

/// How far from the middle of a prison's cell one goes to beat at it
/// (`0x5a77ee`), and how much further at a time while that is a cell a
/// building has taken.
const ABOUT_PRISON: i32 = 360;
const FURTHER: i32 = 0x20;

/// How many turns one has to get to the yard, and on to the front.
const GOING_FOR: i16 = 0x40;
/// How long one waits at the door.
const WAITS: i16 = 0x10;
/// How near its yard, more than this, one is there along both axes.
const AT_YARD: i32 = 0x38;
/// How near the place it goes to one is there along both axes.
const THERE: i32 = 0x70;
/// Further than this from the yard along either, one finds its way to
/// the front; nearer, it goes straight.
const STRAIGHT: i32 = 0x138;

/// How hard each kind of person beats at a building, by [`PersonKind`]
/// (`0x1a` of the people table's row), four times over.
const BEATS: [i16; 8] = [0, 30, 50, 30, 30, 65, 40, 127];

/// How many coming for a building of a kind it takes to beset it (`0x49`
/// of its row).
fn enough(kind: BuildingKind) -> u8 {
    match kind {
        BuildingKind::SmallHut => 4,
        BuildingKind::MediumHut => 5,
        BuildingKind::LargeHut => 6,
        BuildingKind::GuardTower => 2,
        BuildingKind::Temple
        | BuildingKind::SpyTrainer
        | BuildingKind::WarriorTrainer
        | BuildingKind::FirewarriorTrainer => 6,
        BuildingKind::BoatHut | BuildingKind::BalloonHut => 9,
        BuildingKind::VaultOfKnowledge => 0,
        BuildingKind::Prison => 0,
    }
}

/// Who has lately come for a building or a shape: how many, for how
/// long yet, and whether enough have (by fire).
struct Coming<'a> {
    attackers: &'a mut u8,
    attacked_for: &'a mut u8,
    beset: &'a mut bool,
    beset_by_fire: &'a mut bool,
}

/// Who has lately come for a building or the shape of one.
fn coming(thing: &mut Thing) -> Option<Coming<'_>> {
    if let Some(record) = thing.building.as_mut() {
        return Some(Coming {
            attackers: &mut record.attackers,
            attacked_for: &mut record.attacked_for,
            beset: &mut record.beset,
            beset_by_fire: &mut record.beset_by_fire,
        });
    }
    let site = thing.shape.as_mut()?;
    Some(Coming {
        attackers: &mut site.attackers,
        attacked_for: &mut site.attacked_for,
        beset: &mut site.beset,
        beset_by_fire: &mut site.beset_by_fire,
    })
}

/// One more is coming for a building or a shape (`0x51fe40`): one sent
/// by a firewarrior's choosing has it beset by fire at once; otherwise,
/// unless it is beset already, it counts one more, and with enough it
/// is (three for a shape).
pub(crate) fn count_coming(world: &mut World, id: ThingId, fire: bool) {
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    let enough = match thing.class {
        ThingClass::Building(kind) => enough(kind),
        _ => 3,
    };
    let Some(coming) = coming(thing) else {
        return;
    };
    if fire {
        *coming.attacked_for = 0x30;
        *coming.beset_by_fire = true;
        return;
    }
    if *coming.beset {
        return;
    }
    *coming.attackers = coming.attackers.wrapping_add(1);
    *coming.attacked_for = 0x30;
    if *coming.attackers >= enough {
        *coming.beset = true;
    }
}

/// Whether a building or a shape is beset, for one choosing what to go
/// for.
pub(crate) fn beset(thing: &Thing, fire: bool) -> bool {
    let (beset, by_fire) = match (thing.building, thing.shape) {
        (Some(record), _) => (record.beset, record.beset_by_fire),
        (_, Some(site)) => (site.beset, site.beset_by_fire),
        _ => return false,
    };
    if fire { by_fire } else { beset }
}

/// A building or a shape forgets, little by little, those who came for
/// it (`0x51fed0`), every turn of its own.
pub(crate) fn forget(thing: &mut Thing) {
    let age = thing.age;
    let Some(coming) = coming(thing) else {
        return;
    };
    if !*coming.beset {
        return;
    }
    if age & 1 == 0 {
        if *coming.attackers != 0 {
            *coming.attackers -= 1;
        } else {
            *coming.beset = false;
            *coming.beset_by_fire = false;
        }
    }
    if *coming.attacked_for != 0 {
        *coming.attacked_for -= 1;
        if *coming.attacked_for == 0 {
            *coming.attackers = 0;
            *coming.beset = false;
            *coming.beset_by_fire = false;
        }
    }
}

/// Every fourth turn of a building that has been fought at
/// (`0x408ed0`), it looks over its cells for an enemy standing there,
/// and with none it is no longer fought at. (A sound is played now and
/// then; not ported.)
pub(crate) fn look_over(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    if thing.age & 3 != 0 || !thing.building.is_some_and(|record| record.attacked) {
        return;
    }
    let ThingClass::Building(kind) = thing.class else {
        return;
    };
    // The original takes the building's model for a person's here.
    let as_kind = match kind.number() {
        4 => PersonKind::Preacher,
        6 => PersonKind::Firewarrior,
        8 => PersonKind::AngelOfDeath,
        _ => PersonKind::Brave,
    };
    let Some(tribe) = thing.tribe else {
        return;
    };
    let enemy = build::building_cells(world, id)
        .into_iter()
        .any(|(cx, cz)| {
            world
                .things
                .in_cell(cx as usize, cz as usize)
                .filter_map(|other| world.things.get(other))
                .any(|other| {
                    other.person.is_some_and(|person| person.fight.is_none())
                        && fights::is_enemy(world, as_kind, tribe, other)
                })
        });
    if !enemy
        && let Some(record) = world
            .things
            .get_mut(id)
            .and_then(|thing| thing.building.as_mut())
    {
        record.attacked = false;
    }
}

/// How it goes with one fighting at a building.
pub(crate) enum Siege {
    Going,
    GiveUp,
    /// One let out of the building to fight, to be set on.
    SetOn(ThingId),
}

/// Takes a turn of one under an order to fight that goes for a building
/// (stage 3 of `0x51a2a0`). It gives up when the building is gone or its
/// own tribe's.
pub(crate) fn turn(world: &mut World, thing: &mut Thing) -> Siege {
    let Some(person) = thing.person else {
        return Siege::GiveUp;
    };
    let Some(building) = person
        .work
        .and_then(|id| world.things.get(id))
        .filter(|building| building.building.is_some() && building.tribe != thing.tribe)
        .cloned()
    else {
        return Siege::GiveUp;
    };
    let ThingClass::Building(kind) = building.class else {
        return Siege::GiveUp;
    };
    if person.entered {
        let person = thing.person.as_mut().unwrap();
        person.entered = false;
        person.fresh = true;
        person.activity = if kind == BuildingKind::Prison {
            step::TO_PRISON
        } else {
            step::TO_YARD
        };
    }
    let fresh = thing.person.unwrap().fresh;
    match thing.person.unwrap().activity {
        step::TO_YARD => {
            if fresh {
                thing.person.as_mut().unwrap().countdown = GOING_FOR;
            }
            if !counted_down(thing) {
                return Siege::GiveUp;
            }
            if to_yard(world, thing, &building) {
                set(thing, step::TO_FRONT);
            }
        }
        step::TO_FRONT => {
            if fresh {
                thing.person.as_mut().unwrap().countdown = GOING_FOR;
            }
            // It finds no way round things on the way to the front.
            thing.motion.as_mut().unwrap().finds_way = false;
            mark(world, building.id);
            if !counted_down(thing) {
                return Siege::GiveUp;
            }
            if to_front(world, thing, &building) {
                if !someone_there(&building) {
                    set(thing, step::TO_SPOT);
                } else if building.building.unwrap().under_way {
                    return Siege::GiveUp;
                } else {
                    set(thing, step::AT_DOOR);
                }
            }
        }
        step::AT_DOOR => {
            if fresh {
                let person = thing.person.as_mut().unwrap();
                person.countdown = WAITS;
                person.fresh = false;
                stand(thing);
            }
            mark(world, building.id);
            let person = thing.person.as_mut().unwrap();
            if person.countdown >= 1 {
                person.countdown -= 1;
            } else if !someone_there(&building) {
                set(thing, step::TO_SPOT);
            } else if building.building.is_some_and(|record| record.lets_out) {
                // The building, when it may, lets the first inside out
                // to fight (`0x407490`), and it is set on as it comes
                // out, no longer with a new order.
                let first = building
                    .building
                    .and_then(|record| record.inside.into_iter().flatten().next());
                let Some(mut out) = first.and_then(|id| world.things.get(id)).cloned() else {
                    return Siege::GiveUp;
                };
                crate::huts::leave(world, &mut out, building.id);
                if let Some(person) = out.person.as_mut() {
                    person.new_order = false;
                }
                let id = out.id;
                world.things.put_back(out);
                return Siege::SetOn(id);
            }
        }
        step::TO_SPOT => {
            if fresh {
                to_spot(world, thing, &building, kind);
            }
            mark(world, building.id);
            if arrived(world, thing) {
                set(thing, step::BEATING);
            }
        }
        step::BEATING => {
            if fresh {
                thing.person.as_mut().unwrap().fresh = false;
                stand(thing);
                crate::sounds::with_flags(
                    world,
                    thing.pos,
                    crate::sounds::CHOPPING,
                    crate::sounds::CHOPPING_FLAGS,
                );
                let turns = (world.random.next() & 0xf) as i16 + 8;
                thing.person.as_mut().unwrap().countdown = turns;
            }
            mark(world, building.id);
            if !thing.person.unwrap().ghost {
                beat(world, building.id, thing);
            }
            // A spy beating at a building shows what it is.
            crate::people::unmask(thing);
            let person = thing.person.as_mut().unwrap();
            person.countdown -= 1;
            if person.countdown <= 0 {
                set(thing, step::TO_SPOT);
            }
        }
        step::TO_PRISON => {
            if fresh {
                to_prison(world, thing, &building);
            }
            if arrived(world, thing) {
                set(thing, step::AT_PRISON);
            }
        }
        step::AT_PRISON => {
            if fresh {
                thing.person.as_mut().unwrap().fresh = false;
                stand(thing);
                let (dx, dz) = thing.pos.delta_to(building.pos);
                let angle = crate::motion::bearing(dx, dz) & 0x7ff;
                crate::routes::give_up(&mut world.routes, thing);
                if let Some(motion) = thing.motion.as_mut() {
                    motion.aim = pop_world::Aim::Facing(angle);
                    motion.re_aim = true;
                }
            }
            mark(world, building.id);
            if !thing.person.unwrap().ghost {
                beat(world, building.id, thing);
            }
            // A spy beating at a prison shows what it is.
            crate::people::unmask(thing);
        }
        _ => {}
    }
    Siege::Going
}

/// Sets off for a place about a prison (step `0x34` of `0x51a2a0`): from
/// the middle of its cell, [`ABOUT_PRISON`] a way drawn, and on by
/// [`FURTHER`] while that is a cell a building has taken. It rests at
/// the middle of the prison's cell and has no spot.
fn to_prison(world: &mut World, thing: &mut Thing, building: &Thing) {
    let middle = |at: u16| (at & 0xfe00) + 0x100;
    let centre = pop_world::WorldPos::new(middle(building.pos.x), middle(building.pos.z));
    let angle = (world.random.next() & 0x7ff) as i32;
    let mut to = moved(centre, angle, ABOUT_PRISON);
    while {
        let (cx, cz) = to.cell();
        world.land.built(cx as i32, cz as i32).is_some()
    } {
        to = moved(to, angle, FURTHER);
    }
    people::go_to(world, thing, to);
    if let Some(person) = thing.person.as_mut() {
        person.rest = centre;
        person.spot_slot = 0;
        person.spot_sharers = 0;
    }
}

/// Moves on to a step, newly begun.
fn set(thing: &mut Thing, to: u8) {
    let person = thing.person.as_mut().unwrap();
    person.activity = to;
    person.fresh = true;
}

/// Counts a turn off the time it has. Whether time is left.
fn counted_down(thing: &mut Thing) -> bool {
    let person = thing.person.as_mut().unwrap();
    person.countdown -= 1;
    person.countdown >= 0
}

/// Whether anyone is in a building, for one come to its front
/// (`0x51e300`). (Of one still being built, the original looks for an
/// enemy among its cells instead; not ported, and taken for none.)
fn someone_there(building: &Thing) -> bool {
    building
        .building
        .is_some_and(|record| !record.under_way && record.inside.iter().any(Option::is_some))
}

/// Marks a building as fought at (`0x40bae0`). (It shakes too, as it is
/// drawn, `0x407810`; not ported.)
fn mark(world: &mut World, id: ThingId) {
    if let Some(record) = world
        .things
        .get_mut(id)
        .and_then(|thing| thing.building.as_mut())
    {
        record.attacked = true;
    }
}

/// How one is shown standing still to fight (row 6 of `0x5a6d50`): the
/// same for every kind but the shaman.
const STANDS_STILL: u16 = 0x58;
const SHAMAN_STANDS_STILL: u16 = 0x1a8;

/// Stands still where it is, shown standing to fight (`0x4d50d0`). (Off
/// its feet it is shown otherwise; not ported.)
pub(crate) fn stand(thing: &mut Thing) {
    if let Some(motion) = thing.motion.as_mut() {
        motion.speed = 0;
    }
    let shaman = thing.class == ThingClass::Person(PersonKind::Shaman);
    if let Some(person) = thing.person.as_mut() {
        person.anim = if shaman {
            SHAMAN_STANDS_STILL
        } else {
            STANDS_STILL
        };
    }
}

/// Turns one there and then to face a place.
fn face(thing: &mut Thing, to: pop_world::WorldPos) {
    let (dx, dz) = thing.pos.delta_to(to);
    build::turn_at_once(thing, crate::motion::bearing(dx, dz) & 0x7ff);
}

/// Goes to a building's yard (`0x438f20` with `0x38`): newly begun it is
/// sent there, finding its way, facing it, and walks. Whether it is
/// there.
pub(crate) fn to_yard(world: &mut World, thing: &mut Thing, building: &Thing) -> bool {
    if thing.person.unwrap().fresh {
        thing.person.as_mut().unwrap().fresh = false;
        let yard = build::building_yard(world, building.id).unwrap_or(building.pos);
        people::go_to(world, thing, yard);
        face(thing, yard);
        fights::walk(world, thing);
    }
    near_goal(thing, AT_YARD + 0x38)
}

/// Goes on to a building's front (`0x439030`): newly begun it may walk
/// into the building's cells, and is sent there (by its way when far
/// from the yard, though it finds none, else straight); facing it, it
/// walks. Whether it is there.
pub(crate) fn to_front(world: &mut World, thing: &mut Thing, building: &Thing) -> bool {
    if thing.person.unwrap().fresh {
        thing.person.as_mut().unwrap().fresh = false;
        let Some((front, yard)) = build::building_front_and_yard(world, building.id) else {
            return false;
        };
        if let Some(motion) = thing.motion.as_mut() {
            motion.entering = pop_world::land::Entering::Its;
        }
        let (dx, dz) = (
            (yard.x as i16 as i32 - thing.pos.x as i16 as i32).abs(),
            (yard.z as i16 as i32 - thing.pos.z as i16 as i32).abs(),
        );
        if dx >= STRAIGHT || dz >= STRAIGHT {
            people::go_to(world, thing, front);
        } else {
            build::go_straight(world, thing, front);
        }
        face(thing, front);
        fights::walk(world, thing);
    }
    near_goal(thing, THERE)
}

/// How one is shown trampling a shape (`0x4d4040` with rows 4 and 7 of
/// `0x5a6d50`, then `0x5a6858`): carrying wood, or not. The shaman
/// tramples alike either way.
const TRAMPLES_CARRYING: u16 = 80;
const TRAMPLES: u16 = 96;
const SHAMAN_TRAMPLES: u16 = 424;

/// How long one tramples a shape before it is gone.
const TRAMPLING: i16 = 0x12;

/// How long one has to get to a shape.
const TO_SHAPE: i16 = 0x40;

/// What one going to trample a shape is at (`0xa8`).
const GOING_TO_SHAPE: u8 = 3;

/// A turn of one under an order to fight that chose the shape of an
/// enemy's building (stages 4 and 5 of `0x51a2a0`). Whether it keeps at
/// it; not when the shape is gone, begun or no longer an enemy's.
///
/// * Going to it (stage 4): newly begun it has [`TO_SHAPE`] turns, and
///   on the first it may walk into the shape's cells and is sent to its
///   front, by its way when far from its yard, else straight; facing it,
///   it walks (`0x438db0`). Every other turn, there, it goes on.
/// * Trampling it (stage 5): newly begun it stands still and is shown
///   trampling, for [`TRAMPLING`] turns, as long as it stands on one of
///   the shape's cells; then, unless it is a ghost, the shape is taken
///   away (`0x4b9190`, way 3), and it chooses anew.
pub(crate) fn at_shape(world: &mut World, thing: &mut Thing, stage: u8) -> bool {
    let Some(shape) = thing
        .person
        .and_then(|person| person.work)
        .and_then(|id| world.things.get(id))
        .filter(|shape| shape.tribe != thing.tribe)
        .cloned()
    else {
        return false;
    };
    let Some(site) = shape.shape.filter(|site| site.building.is_none()) else {
        return false;
    };
    let person = thing.person.unwrap();
    if stage == fights::order_stage::SHAPE {
        if person.entered {
            let person = thing.person.as_mut().unwrap();
            person.fresh = true;
            person.countdown = TO_SHAPE;
            person.activity = GOING_TO_SHAPE;
            person.entered = false;
        }
        let person = thing.person.as_mut().unwrap();
        person.countdown -= 1;
        if person.countdown < 0 {
            return false;
        }
        if to_shape(world, thing, &site) {
            let person = thing.person.as_mut().unwrap();
            person.stage = fights::order_stage::TRAMPLE;
            person.entered = true;
        }
        return true;
    }
    if person.entered {
        let shaman = thing.class == ThingClass::Person(PersonKind::Shaman);
        let person = thing.person.as_mut().unwrap();
        person.entered = false;
        if person.wood != 0 {
            person.anim = if shaman {
                SHAMAN_TRAMPLES
            } else {
                TRAMPLES_CARRYING
            };
        } else {
            person.anim = if shaman { SHAMAN_TRAMPLES } else { TRAMPLES };
            person.frame = 0;
            person.frame_held = false;
        }
        person.guard.saluted = true;
        person.countdown = TRAMPLING;
        if let Some(motion) = thing.motion.as_mut() {
            motion.speed = 0;
        }
    }
    let (cx, cz) = thing.pos.cell();
    if world.land.taken_by(cx as i32, cz as i32) != Some(shape.id) {
        return false;
    }
    let person = thing.person.as_mut().unwrap();
    person.countdown -= 1;
    if person.countdown <= 0 {
        if !person.ghost {
            let half = ((thing.pos.x >> 8) as u8, (thing.pos.z >> 8) as u8);
            build::take_away_at(world, half);
        }
        return false;
    }
    true
}

/// Goes to a shape's front (`0x438db0`), as [`to_front`] does to a
/// building's. Whether it is there.
fn to_shape(world: &mut World, thing: &mut Thing, site: &pop_world::thing::Shape) -> bool {
    if thing.person.unwrap().fresh {
        thing.person.as_mut().unwrap().fresh = false;
        let (Some(front), Some(yard)) = (build::front(world, site), build::yard(world, site))
        else {
            return false;
        };
        if let Some(motion) = thing.motion.as_mut() {
            motion.entering = pop_world::land::Entering::Building;
        }
        let (dx, dz) = (
            (yard.x as i16 as i32 - thing.pos.x as i16 as i32).abs(),
            (yard.z as i16 as i32 - thing.pos.z as i16 as i32).abs(),
        );
        if dx >= STRAIGHT || dz >= STRAIGHT {
            people::go_to(world, thing, front);
        } else {
            build::go_straight(world, thing, front);
        }
        face(thing, front);
        fights::walk(world, thing);
    }
    near_goal(thing, THERE)
}

/// Goes about a building's front, to a place drawn its spread from it
/// (the shaman to the front itself), straight there and facing the way
/// drawn.
fn to_spot(world: &mut World, thing: &mut Thing, building: &Thing, kind: BuildingKind) {
    let Some((front, _)) = build::building_front_and_yard(world, building.id) else {
        return;
    };
    let angle = (world.random.next() & 0x7ff) as i32;
    let spot = if thing.class == ThingClass::Person(PersonKind::Shaman) {
        front
    } else {
        moved(front, angle, kind.plan().spread)
    };
    build::go_straight(world, thing, spot);
    build::turn_at_once(thing, angle);
}

/// Walks on towards where it is going (`0x439480`): newly begun it sets
/// off. Whether it is there.
fn arrived(world: &mut World, thing: &mut Thing) -> bool {
    if thing.person.unwrap().fresh {
        thing.person.as_mut().unwrap().fresh = false;
        fights::walk(world, thing);
    }
    near_goal(thing, THERE)
}

/// Whether one is within a reach of where it is going, along both axes:
/// looked at only on its even turns.
fn near_goal(thing: &Thing, reach: i32) -> bool {
    if thing.age & 1 != 0 {
        return false;
    }
    let goal = thing.person.unwrap().goal;
    let apart = |a: u16, b: u16| (a as i16 as i32 - b as i16 as i32).abs();
    apart(goal.x, thing.pos.x) < reach && apart(goal.z, thing.pos.z) < reach
}

/// One beats at a building (`0x409140`): it is damaged by a quarter of
/// how hard the one beating it does, and the one beating it is of the
/// tribe that last struck it. (While the world's flag 4 at `0x895da7`
/// is set, or the building's bit `0x80` at `0x14`, nothing; and when it
/// is the player's own, the player is told; not ported.)
fn beat(world: &mut World, id: ThingId, by: &Thing) {
    let ThingClass::Person(kind) = by.class else {
        return;
    };
    let Some(record) = world
        .things
        .get_mut(id)
        .and_then(|thing| thing.building.as_mut())
    else {
        return;
    };
    record.damage = record.damage.wrapping_add(BEATS[kind as usize] >> 2);
    if let Some(tribe) = by.tribe {
        record.burned_by = Some(tribe);
    }
}

/// Whether a building of a tribe's stands in a cell for one of another
/// tribe to fight at (`0x51eab0`): an enemy's always, its own while it is
/// fought at; or the shape of an enemy's building (see [`shape_seen`]).
pub(crate) fn seen(world: &World, tribe: Tribe, cx: i32, cz: i32, inside: bool) -> bool {
    let Some(built) = world.land.built(cx, cz) else {
        return shape_seen(world, tribe, cx, cz, inside).is_some();
    };
    match built.tribe {
        Some(owner) if owner != tribe => true,
        _ => world
            .things
            .get(built.building)
            .and_then(|thing| thing.building)
            .is_some_and(|record| record.attacked),
    }
}

/// The shape of an enemy's building laid out on a cell where none
/// stands (flag `0x400` of the cell), if one of a tribe's would go for
/// it (`0x4baab0`): a computer's people unless it is to be a guard
/// tower, anyone else's unless the one looking is `inside`.
pub(crate) fn shape_seen(
    world: &World,
    tribe: Tribe,
    cx: i32,
    cz: i32,
    inside: bool,
) -> Option<ThingId> {
    if world.land.built(cx, cz).is_some() {
        return None;
    }
    let id = world.land.taken_by(cx, cz)?;
    let thing = world.things.get(id)?;
    let site = thing.shape?;
    if thing.tribe.is_none_or(|owner| owner == tribe) {
        return None;
    }
    let goes = if world.tribes[tribe.index()].player == build::COMPUTER {
        site.kind != BuildingKind::GuardTower
    } else {
        !inside
    };
    goes.then_some(id)
}
