//! What wild men do.
//!
//! Left to himself a wild man roams: he walks some way in a direction he
//! picks at random, stands a while looking about, and so on. Now and then
//! he goes to the nearest tree, or to the nearest shallows to stand in
//! the water. And every so often someone in a cell next to him catches
//! his eye and he stops to stare, another wild man staring back.
//!
//! All of it is the original's, draw for draw; see "Wild men" in
//! `docs/original-engine.md`. Not here yet: drowning, and what his
//! visit does to the tree.

use pop_world::person::{TREE_WAIT, WATER_WAIT, wait};
use pop_world::thing::scenery;
use pop_world::{PersonKind, SceneryKind, State, Thing, ThingClass, ThingId, VehicleKind, World};

use crate::people::{default_state, enter, face, go_to};
use crate::rings;

/// How many cells away he looks for a tree or for water.
const SIGHT: usize = 12;
/// He gives up on getting to a tree or to the water after this many turns.
pub(crate) const PATIENCE: i16 = 0x80;
/// How near a tree, on both axes, he has to be to be at it.
const AT_THE_TREE: i32 = 0x78;
/// How near the place in the water he was going to.
const IN_THE_WATER: i32 = 0x3a;
/// Out of 128, how often the first person he sees catches his eye.
const EYE_CATCHING: u32 = 0x18;
/// Turns until the first splash once he stands in the water.
pub(crate) const FIRST_SPLASH: u8 = 0x19;

/// The sound of a wild man roaming, and his two at a tree and in the
/// water, by a draw from the sound seed, odd or even.
const ROAMS: u16 = 0x16;
const AT_TREE: (u16, u16) = (3, 0xbe);
const IN_WATER: (u16, u16) = (4, 0xbf);

/// The stages of roaming.
mod stage {
    pub const WALKING: u8 = 0;
    pub const STANDING: u8 = 1;
    pub const SETTING_OUT: u8 = 2;
    pub const AT_SEA: u8 = 3;
}

/// How long he heads for land, at sea, before he walks again; and what
/// his waits for a tree and for water are held at meanwhile.
const HEADS_FOR_LAND: i16 = 0x40;
const WAITS_AT_SEA: u8 = 0x10;

/// What a wild man does in a turn, after the walking step. Gives the
/// state he is to go into next, if the state he is in has run its course.
pub fn turn(world: &mut World, thing: &mut Thing) -> Option<State> {
    let state = thing.person?.state;
    let home = default_state(world, PersonKind::Wild);
    match state {
        State::ROAMING => {
            // Now and then he is heard, by a draw from the sound seed
            // (`0x4d60d0`).
            if world.sound.next() & 0xff == 0 {
                crate::sounds::at(world, thing.pos, ROAMS);
            }
            roam(world, thing);
            None
        }
        State::TO_TREE => to_tree(world, thing),
        State::TO_WATER => to_water(world, thing),
        State::AT_TREE => {
            // He is heard at it, one of two sounds by a draw from the
            // sound seed (`0x4d6be0`; the original draws only while he is
            // not sounding, which the front end knows).
            let sound = if world.sound.next() & 1 != 0 {
                AT_TREE.0
            } else {
                AT_TREE.1
            };
            crate::sounds::going_on(world, thing, sound, 0);
            // With the tree gone he looks in his cell for someone
            // carrying wood, and stares at the first.
            let gone = thing
                .person?
                .target
                .and_then(|tree| world.things.get(tree))
                .is_none();
            if gone {
                if let Some(carrier) = wood_carrier(world, thing) {
                    enter(world, thing, State::STARING);
                    thing.person.as_mut()?.target = Some(carrier);
                    return None;
                }
                thing.person.as_mut()?.target = None;
            }
            let person = thing.person.as_mut()?;
            person.countdown -= 1;
            (person.countdown <= 0 || thing.motion?.jolted()).then_some(home)
        }
        State::AT_WATER => {
            let person = thing.person.as_mut()?;
            person.countdown -= 1;
            if person.countdown < 1 || thing.motion?.jolted() {
                return Some(home);
            }
            // The stage counts down to the next splash.
            person.stage = person.stage.wrapping_sub(1);
            if person.stage == 0 {
                person.stage = (world.random.next() % 12) as u8 + 8;
            }
            // He is heard in the water as at a tree (`0x4d6e40`).
            let sound = if world.sound.next() & 1 != 0 {
                IN_WATER.0
            } else {
                IN_WATER.1
            };
            crate::sounds::going_on(world, thing, sound, 0);
            None
        }
        _ => None,
    }
}

/// The first in its cell, but a wild man, with wood in its arms.
fn wood_carrier(world: &World, thing: &Thing) -> Option<ThingId> {
    let (cx, cz) = thing.pos.cell();
    world.things.in_cell(cx as usize, cz as usize).find(|&id| {
        id != thing.id
            && world.things.get(id).is_some_and(|other| {
                matches!(other.class, ThingClass::Person(kind) if kind != PersonKind::Wild)
                    && other.person.is_some_and(|person| person.wood != 0)
            })
    })
}

/// A turn of roaming.
fn roam(world: &mut World, thing: &mut Thing) -> Option<()> {
    let age = thing.age;
    let person = thing.person.as_mut()?;
    if age & 3 == 0 {
        person.until_tree = person.until_tree.saturating_sub(1);
        person.until_water = person.until_water.saturating_sub(1);
    }
    let (tree_due, water_due) = (person.until_tree == 0, person.until_water == 0);
    if age & 0xf == 0 {
        if tree_due && let Some(tree) = nearest_tree(world, thing) {
            enter(world, thing, State::TO_TREE);
            thing.person.as_mut()?.target = Some(tree);
            return Some(());
        }
        if water_due && let Some(spot) = nearest_water(world, thing) {
            enter(world, thing, State::TO_WATER);
            go_to(world, thing, spot);
            return Some(());
        }
    }
    match thing.person?.stage {
        stage::WALKING => {
            if catches_eye(world, thing) {
                return Some(());
            }
            let (person, motion) = (thing.person.as_mut()?, thing.motion.as_mut()?);
            if person.entered {
                person.entered = false;
                person.countdown = (world.random.next() & 0x1f) as i16 + 0x20;
                motion.speed = world.rules.roll_speed(PersonKind::Wild, &mut world.random);
                face(motion, (world.random.next() & 0x7ff) as i32);
            }
            person.countdown -= 1;
            if person.countdown < 0 {
                person.stage = stage::STANDING;
                person.entered = true;
            }
        }
        stage::STANDING => {
            if catches_eye(world, thing) {
                return Some(());
            }
            let (person, motion) = (thing.person.as_mut()?, thing.motion.as_mut()?);
            if person.entered {
                person.entered = false;
                motion.speed = 0;
                person.countdown = (world.random.next() & 0x3f) as i16 + 0x40;
            }
            // Turns to look another way now and then.
            if age & 0x1f == 0 {
                face(motion, (world.random.next() & 0x7ff) as i32);
            }
            person.countdown -= 1;
            if person.countdown < 0 {
                person.stage = stage::WALKING;
                person.entered = true;
            }
        }
        // Nothing has been seen to put a wild man in this stage.
        stage::SETTING_OUT => {
            let (person, motion) = (thing.person.as_mut()?, thing.motion.as_mut()?);
            if person.entered {
                person.entered = false;
                person.countdown = 0x20;
                motion.speed = world.rules.roll_speed(PersonKind::Wild, &mut world.random);
                person.until_tree = wait(&mut world.random, TREE_WAIT);
                person.until_water = wait(&mut world.random, WATER_WAIT);
            }
            person.countdown -= 1;
            if person.countdown < 0 {
                person.stage = stage::STANDING;
                person.entered = true;
            }
        }
        // In a cell that is not land all over (as Convert puts him), every
        // fourth turn and as he begins, he heads for land: the way to it
        // from the water of the cell, or way 0 where there is no shore.
        // On land he stands. (What he is shown doing is not kept.)
        stage::AT_SEA => {
            let person = thing.person.as_mut()?;
            let mut look = person.entered || age & 3 == 0;
            if person.entered {
                person.entered = false;
                person.countdown = HEADS_FOR_LAND;
                look = true;
            }
            person.until_tree = WAITS_AT_SEA;
            person.until_water = WAITS_AT_SEA;
            if look {
                let (cx, cz) = thing.pos.cell();
                let at_sea = world.land.built(cx as i32, cz as i32).is_none()
                    && !world.land.is_all_land(cx as i32, cz as i32);
                if at_sea {
                    thing.person.as_mut()?.countdown = HEADS_FOR_LAND;
                    let shore = crate::vehicles::world_shore(&world.land, thing.pos);
                    let way = crate::vehicles::shore_way(shore, 0);
                    crate::routes::give_up(&mut world.routes, thing);
                    let motion = thing.motion.as_mut()?;
                    face(motion, way);
                    motion.heading = way;
                    thing.angle = if motion.faces_backwards {
                        (way + 0x400) & 0x7ff
                    } else {
                        way
                    };
                    motion.speed = world.rules.roll_speed(PersonKind::Wild, &mut world.random);
                } else {
                    thing.motion.as_mut()?.speed = 0;
                }
            }
            let person = thing.person.as_mut()?;
            person.countdown -= 1;
            if person.countdown < 0 {
                person.stage = stage::WALKING;
                person.entered = true;
            }
        }
        _ => {}
    }
    Some(())
}

/// Whether something next to him catches his eye, every fourth turn. If
/// so he is staring at it now, and if it is another wild man, that one is
/// staring back.
///
/// He looks at one cell, his own or one of the eight round it. A stone
/// head or a balloon there always does it. Of people only the one that
/// came into the cell last is considered, and it does it less than one
/// time in five.
fn catches_eye(world: &mut World, thing: &mut Thing) -> bool {
    if thing.age & 3 != 0 {
        return false;
    }
    let cx = (thing.pos.x >> 9) as u32 + 127 + world.random.next() % 3;
    let cz = (thing.pos.z >> 9) as u32 + 127 + world.random.next() % 3;
    let there: Vec<ThingId> = world.things.in_cell(cx as usize, cz as usize).collect();
    let mut seen = None;
    for id in there {
        let Some(other) = world.things.get(id) else {
            continue;
        };
        match other.class {
            ThingClass::Scenery(SceneryKind::StoneHead)
            | ThingClass::Vehicle(VehicleKind::Balloon) => {
                seen = Some(id);
                break;
            }
            ThingClass::Person(_) if id != thing.id => {
                if world.random.next() & 0x7f < EYE_CATCHING {
                    seen = Some(id);
                }
                break;
            }
            _ => {}
        }
    }
    let Some(seen) = seen else {
        return false;
    };
    enter(world, thing, State::STARING);
    if let Some(person) = thing.person.as_mut() {
        person.target = Some(seen);
    }
    if let Some(mut other) = world.things.get(seen).cloned()
        && other.class == ThingClass::Person(PersonKind::Wild)
    {
        enter(world, &mut other, State::STARING);
        if let Some(person) = other.person.as_mut() {
            person.target = Some(thing.id);
        }
        world.things.put_back(other);
    }
    true
}

/// The nearest tree or bush within sight (`0x4d48e0`): the cells are
/// gone through ring by ring, each ring from the cell in front of him,
/// and the first found is it. Only cells that scenery fills are looked
/// in, so a bush is found only where a tree stands too.
fn nearest_tree(world: &World, thing: &Thing) -> Option<ThingId> {
    let (cx, cz) = thing.pos.cell();
    rings::cells_from(thing.motion?.heading, 0, SIGHT).find_map(|(dx, dz)| {
        let (x, z) = (wrapped(cx, dx), wrapped(cz, dz));
        if !world.filled(x as i32, z as i32) {
            return None;
        }
        world.things.in_cell(x, z).find(|&id| {
            world.things.get(id).is_some_and(|other| {
                matches!(other.class, ThingClass::Scenery(kind) if world.rules.scenery_flags(kind) & scenery::TREE_OR_BUSH != 0)
            })
        })
    })
}

/// A place to stand in the nearest shallows within sight, found the same
/// way. One draw to pick which of the cell's two places, if there is one.
fn nearest_water(world: &mut World, thing: &Thing) -> Option<pop_world::WorldPos> {
    let (cx, cz) = thing.pos.cell();
    let spots = rings::cells_from(thing.motion?.heading, 0, SIGHT).find_map(|(dx, dz)| {
        let (x, z) = (wrapped(cx, dx) as i32, wrapped(cz, dz) as i32);
        world
            .land
            .is_shallows(x, z)
            .then(|| world.land.shore(x, z)?.spots)
            .flatten()
    })?;
    Some(spots[(world.random.next() & 1) as usize])
}

/// A cell number a few cells along from another, round the map.
fn wrapped(cell: usize, step: i32) -> usize {
    (cell as i32 + step).rem_euclid(pop_world::MAP_SIZE as i32) as usize
}

/// A turn on the way to a tree.
fn to_tree(world: &mut World, thing: &mut Thing) -> Option<State> {
    let home = default_state(world, PersonKind::Wild);
    if catches_eye(world, thing) {
        return None;
    }
    let Some(tree) = thing.person?.target.and_then(|tree| world.things.get(tree)) else {
        return Some(home);
    };
    let tree = tree.pos;
    let person = thing.person.as_mut()?;
    person.countdown -= 1;
    if person.countdown <= 0 {
        return Some(home);
    }
    // He looks again where the tree is every eighth turn, and until the
    // first time goes on as he was going.
    if thing.age & 7 == 0 {
        go_to(world, thing, tree);
    }
    if apart(tree.x, thing.pos.x) < AT_THE_TREE && apart(tree.z, thing.pos.z) < AT_THE_TREE {
        thing.person.as_mut()?.until_tree = wait(&mut world.random, TREE_WAIT);
        return Some(State::AT_TREE);
    }
    None
}

/// A turn on the way to the water.
fn to_water(world: &mut World, thing: &mut Thing) -> Option<State> {
    let home = default_state(world, PersonKind::Wild);
    if catches_eye(world, thing) {
        return None;
    }
    let person = thing.person.as_mut()?;
    person.countdown -= 1;
    let goal = person.goal;
    // The shore may have changed under way.
    let still_shore = world
        .land
        .shore((goal.x >> 9) as i32, (goal.z >> 9) as i32)
        .is_some();
    if person.countdown < 1 || !still_shore {
        return Some(home);
    }
    if apart(goal.x, thing.pos.x) < IN_THE_WATER && apart(goal.z, thing.pos.z) < IN_THE_WATER {
        person.until_water = wait(&mut world.random, WATER_WAIT);
        return Some(State::AT_WATER);
    }
    None
}

/// How far apart two coordinates are, as the original works it out for
/// these: without regard for the map going round.
fn apart(a: u16, b: u16) -> i32 {
    (a as i16 as i32 - b as i16 as i32).abs()
}

/// A wild man being won over (state 32, `0x4d9420`): nothing in the
/// original puts him there.
pub(crate) const WON_OVER: State = State(32);
