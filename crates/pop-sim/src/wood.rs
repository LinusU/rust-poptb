//! Finding wood, and taking it.
//!
//! For the yard of a building that wood is fetched to there is a search:
//! a list of the places with wood near it, the nearest first. The list
//! is put together a ring of cells at a time over a few turns, and then
//! a way is looked for to one place a turn or so, which sorts out those
//! that cannot be got to and puts the rest in the order of how far there
//! is to walk. One who fetches wood asks for the first place on the
//! list. See "Finding wood" in `docs/original-engine.md`.
//!
//! All of it is the original's, step for step: which tree a builder goes
//! to hangs on it. Not here: a tribe not seeing what is under the fog,
//! the ways that lead past enemies counting as unsafe, buildings (as
//! against the shapes of buildings being built) wanting wood, and a new
//! tree or pile being told to the searches near it.

use pop_world::wood::{MOST_PLACES, Place, SEARCHES, Search};
use pop_world::{Quarter, SceneryKind, Slope, Stump, Thing, ThingClass, ThingId, World, WorldPos};

use crate::{build, people, rings, routes};

/// The rings of cells a search goes through at each of its goes.
const RINGS: [(usize, usize); 5] = [(0, 6), (7, 10), (11, 13), (14, 15), (16, 16)];
/// A go finds no more blocks with wood than this.
const MOST_AT_A_GO: usize = 0x80;
/// A search that nobody has asked anything of for this many turns is
/// dropped.
const FORGOTTEN: i16 = 0x141;
/// A tree with less wood than a log is gone.
const A_LOG: i16 = 100;
/// How long a tree remembers those on their way to it.
const REMEMBERS: u8 = 0x40;
/// Every so many turns a tree grows.
const GROWS_EVERY: u8 = 16;
/// Turns from when a tree is cut down until a new one grows in its
/// place, the same for all six kinds. (Five eighths of it if the one who
/// cut it plays for a tribe with a human player; taken to be never.)
const REGROWS_IN: i32 = 4000;

/// What asking a search for wood can come to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Found {
    /// The search is not there.
    NoSearch,
    /// It is still going through its rings.
    NotYet,
    /// There is none to be had.
    Nothing,
    /// A tree, or a pile.
    Wood(ThingId),
}

/// Whether there is wood to be taken from a thing: a tree or a pile.
fn has_wood(thing: &Thing) -> bool {
    matches!(
        thing.class,
        ThingClass::Scenery(SceneryKind::Tree(_) | SceneryKind::WoodPile)
    )
}

/// The first thing with wood in a cell.
pub(crate) fn wood_in(world: &World, at: Quarter) -> Option<ThingId> {
    let (cx, cz) = at.cell();
    world
        .things
        .in_cell(cx as usize, cz as usize)
        .find(|&id| world.things.get(id).is_some_and(has_wood))
}

/// How far apart two cells are, as the searches reckon it: the longer
/// of the two distances along x and z, and half the shorter.
fn apart(a: Quarter, b: Quarter) -> i16 {
    let along = |a: u8, b: u8| {
        let apart = (a as i32 - b as i32).abs();
        if apart > 0x80 { 0x100 - apart } else { apart }
    };
    let (x, z) = (along(a.x, b.x), along(a.z, b.z));
    (x.max(z) + x.min(z) / 2) as i16
}

/// The four cells of a block, the nearest to a cell first.
fn cells_of(block: Quarter, from: Quarter) -> [Quarter; 4] {
    let cell = |dx: u8, dz: u8| Quarter::new(block.x.wrapping_add(dx), block.z.wrapping_add(dz));
    let mut cells = [cell(0, 0), cell(0, 2), cell(2, 2), cell(2, 0)];
    cells.sort_by_key(|&cell| apart(cell, from));
    cells
}

/// Puts a place on a search's list, behind those that are nearer. Not if
/// its block is on the list already, or all the lists are full.
fn add(world: &mut World, index: usize, place: Place) {
    let full = world.wood.places() >= MOST_PLACES;
    let search = &mut world.wood.searches[index];
    if search.places.iter().any(|known| known.block == place.block) || full {
        return;
    }
    let behind = search
        .places
        .iter()
        .rposition(|known| known.distance < place.distance)
        .map_or(0, |nearer| nearer + 1);
    search.places.insert(behind, place);
    if !place.checked {
        search.unchecked += 1;
        world.wood.unchecked += 1;
    }
}

/// The search for the yard in a cell, begun if there is none. `cached`
/// is the one it was last time, which saves looking. `None` if there is
/// no room for another.
pub(crate) fn search_for(
    world: &mut World,
    cached: &mut u8,
    yard: Quarter,
    angle: i32,
    asker: &Thing,
) -> Option<usize> {
    let cell = Quarter::new(yard.x & 0xfe, yard.z & 0xfe);
    let finder = &mut world.wood;
    let is_it = |search: &Search| search.used && search.cell == cell;
    let index = finder
        .searches
        .get(*cached as usize)
        .is_some_and(is_it)
        .then_some(*cached as usize)
        .or_else(|| finder.searches.iter().position(is_it))
        .or_else(|| {
            let free = finder.searches.iter().position(|search| !search.used)?;
            finder.searches[free] = Search {
                used: true,
                searching: true,
                steps: RINGS.len() as u8,
                cell,
                angle,
                ..Search::default()
            };
            finder.live += 1;
            finder.searching += 1;
            finder.pace();
            Some(free)
        })?;
    *cached = index as u8;
    let search = &mut finder.searches[index];
    search.tribe = asker.tribe;
    search.asker = Some(asker.id);
    Some(index)
}

/// One go of a search at the rings round its yard: the blocks with wood
/// in the next few rings go on its list.
fn go(world: &mut World, index: usize) {
    let search = &world.wood.searches[index];
    let (cell, angle) = (search.cell, search.angle);
    let mut found: Vec<Place> = Vec::new();
    if let Some(&(first, last)) = RINGS.get(search.step as usize) {
        for (dx, dz) in rings::cells_from(angle, first, last) {
            let at = Quarter::new(
                cell.x.wrapping_add((2 * dx) as u8),
                cell.z.wrapping_add((2 * dz) as u8),
            );
            if wood_in(world, at).is_none() {
                continue;
            }
            let block = Quarter::new(at.x & 0xfc, at.z & 0xfc);
            if found.iter().any(|place| place.block == block) {
                continue;
            }
            found.push(Place {
                block,
                distance: apart(block, cell),
                checked: false,
                unreachable: false,
            });
            if found.len() >= MOST_AT_A_GO {
                break;
            }
        }
    }
    for place in found {
        add(world, index, place);
    }
    let finder = &mut world.wood;
    let search = &mut finder.searches[index];
    search.step += 1;
    if search.step >= search.steps && search.searching {
        search.searching = false;
        finder.searching = (finder.searching - 1).max(0);
        finder.pace();
    }
}

/// Whether a person could stand in the middle of a cell. (The original
/// asks more than this of the unusual: of those that fly or sail.)
fn can_stand(world: &World, at: Quarter) -> bool {
    let middle = at.cell_middle();
    world.land.footing(Quarter::of(middle), Slope::Any) && world.land.is_ground(middle)
}

/// How far it is to walk from a search's cell to the wood of a block:
/// to the nearest of its cells that has wood, can be stood in, and has
/// a way to it. `None` if there is none.
fn way_to(world: &mut World, cell: Quarter, block: Quarter, asker: ThingId) -> Option<i16> {
    let asker = world.things.get(asker)?;
    let tribe = asker.tribe;
    // It is looked for as the one who asked would walk it.
    let pass = people::pass(world, asker);
    // (A way that leads past another tribe's people is as good as none;
    // not ported.)
    cells_of(block, cell).into_iter().find_map(|at| {
        if !can_stand(world, at) || wood_in(world, at).is_none() {
            return None;
        }
        routes::measure(world, tribe, pass, cell, at).map(|steps| steps as i16)
    })
}

/// Looks for the way to up to `count` places that none has been looked
/// for to yet, a place for each search in turn, beginning with search
/// `from`. A place with no way to it is marked, and one that is further
/// to walk to than it looked moves back on its list. Gives the search to
/// begin with next time.
fn check(world: &mut World, from: i32, mut count: i32) -> i32 {
    let mut at = 0;
    loop {
        if count == 0 || world.wood.unchecked <= 0 {
            return at;
        }
        let mut seen = 0;
        let before = count;
        at = from;
        loop {
            if world.wood.unchecked <= 0 || world.wood.live <= seen {
                // (Never in the original, whose counts are right; this
                // only keeps a wrong count from going round for ever.)
                if count == before {
                    return at;
                }
                break;
            }
            if at as usize >= SEARCHES {
                at = 0;
            }
            let index = at as usize;
            let search = &world.wood.searches[index];
            if search.used {
                seen += 1;
                let asker = search
                    .asker
                    .filter(|&asker| world.things.get(asker).is_some());
                if let Some(asker) = asker {
                    let next = (search.unchecked > 0)
                        .then(|| search.places.iter().position(|place| !place.checked))
                        .flatten();
                    if let Some(which) = next {
                        let (cell, place) = (search.cell, search.places[which]);
                        let way = way_to(world, cell, place.block, asker);
                        let finder = &mut world.wood;
                        let search = &mut finder.searches[index];
                        let moved = way.is_some_and(|steps| steps != place.distance);
                        search.places[which] = Place {
                            distance: way.unwrap_or(place.distance),
                            checked: true,
                            unreachable: way.is_none(),
                            ..place
                        };
                        search.unchecked -= 1;
                        finder.unchecked -= 1;
                        judge(world, index);
                        count -= 1;
                        if moved {
                            let search = &mut world.wood.searches[index];
                            let place = search.places.remove(which);
                            add(world, index, place);
                        }
                    }
                } else {
                    count -= 1;
                    if count == 0 {
                        at += 1;
                    }
                }
            }
            if count == 0 {
                return at;
            }
            at += 1;
        }
    }
}

/// Works out what a search knows of its places as a whole: whether any
/// can be got to, and whether there is wood anywhere but in the yard's
/// own cell.
fn judge(world: &mut World, index: usize) {
    let search = &world.wood.searches[index];
    let cell = search.cell;
    let own = Quarter::new(cell.x & 0xfc, cell.z & 0xfc);
    let mut reachable = false;
    let mut elsewhere = false;
    for place in search.places.iter().filter(|place| !place.unreachable) {
        reachable = true;
        if place.block != own
            || cells_of(own, cell)
                .into_iter()
                .any(|at| at != cell && wood_in(world, at).is_some())
        {
            elsewhere = true;
            break;
        }
    }
    let search = &mut world.wood.searches[index];
    search.reachable = reachable;
    search.elsewhere = elsewhere;
}

/// Whether the wood in a cell is all wanted where it lies: the cell is
/// the yard of a building being built next to it, and that still wants
/// as much as there is.
fn wanted_there(world: &World, at: Quarter) -> bool {
    let (cx, cz) = at.cell();
    let mut any = false;
    let mut wanted = 0;
    for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
        let Some(site) = world
            .land
            .taken_by(cx + dx, cz + dz)
            .and_then(|by| world.things.get(by))
        else {
            continue;
        };
        any = true;
        // (A building that wants wood counts the same; not ported.)
        let Some(shape) = site.shape.as_ref() else {
            continue;
        };
        let yard = build::yard(world, shape).map(Quarter::of);
        if yard.is_some_and(|yard| yard.shares_cell(at)) {
            wanted += world.rules.wood_for(shape.kind) as i32 - shape.wood as i32;
        }
    }
    if !any {
        return false;
    }
    let lying: i32 = world
        .things
        .in_cell(cx as usize, cz as usize)
        .filter_map(|id| world.things.get(id))
        .filter(|thing| has_wood(thing))
        .filter_map(|thing| thing.timber)
        .filter(|timber| !timber.spoken_for)
        .map(|timber| timber.wood as i32)
        .sum();
    lying <= wanted
}

/// Something to take wood from in a block: in the nearest of its cells
/// that has some not spoken for. The first time round, wood that is
/// wanted where it lies is left there.
fn pick(world: &World, cell: Quarter, block: Quarter, leave_wanted: bool) -> Option<ThingId> {
    cells_of(block, cell).into_iter().find_map(|at| {
        if leave_wanted && wanted_there(world, at) {
            return None;
        }
        let (cx, cz) = at.cell();
        world.things.in_cell(cx as usize, cz as usize).find(|&id| {
            world.things.get(id).is_some_and(|thing| {
                has_wood(thing) && !thing.timber.is_some_and(|timber| timber.spoken_for)
            })
        })
    })
}

/// Asks a search where a person is to go for wood. The places that have
/// no wood any more are struck off its list first.
pub(crate) fn ask(world: &mut World, index: usize, asker: ThingId) -> Found {
    let Some(search) = world
        .wood
        .searches
        .get_mut(index)
        .filter(|search| search.used)
    else {
        return Found::NoSearch;
    };
    search.idle = 0;
    search.asker = Some(asker);
    if search.searching {
        return Found::NotYet;
    }
    let cell = search.cell;
    let places = std::mem::take(&mut search.places);
    let mut kept = Vec::with_capacity(places.len());
    let mut struck = 0;
    for place in places {
        let wood = cells_of(place.block, cell)
            .into_iter()
            .any(|at| wood_in(world, at).is_some());
        if wood {
            kept.push(place);
        } else if !place.checked {
            struck += 1;
        }
    }
    let finder = &mut world.wood;
    finder.unchecked -= struck;
    finder.searches[index].unchecked -= struck as i16;
    finder.searches[index].places = kept;
    judge(world, index);
    world.wood.searches[index].age = 0;
    let places = world.wood.searches[index].places.clone();
    for leave_wanted in [true, false] {
        for place in places.iter().filter(|place| !place.unreachable) {
            if let Some(wood) = pick(world, cell, place.block, leave_wanted) {
                return Found::Wood(wood);
            }
        }
    }
    Found::Nothing
}

/// The searches' turn, which comes before the things take theirs: the
/// searches that are still going through their rings get their goes,
/// a few places are checked, and a search nobody asks anything of any
/// more is dropped.
pub fn turn(world: &mut World) {
    if world.wood.live <= 0 {
        return;
    }
    world.wood.until_search -= 1;
    if world.wood.until_search <= 0 {
        let mut at = 0;
        let mut goes = world.wood.goes;
        while goes != 0 && world.wood.searching > 0 {
            let mut seen = 0;
            let before = goes;
            at = world.wood.next_search;
            while goes != 0 && world.wood.searching > 0 && world.wood.live > seen {
                if at as usize >= SEARCHES {
                    at = 0;
                }
                let search = &world.wood.searches[at as usize];
                if search.used {
                    seen += 1;
                    if search.searching {
                        goes -= 1;
                        go(world, at as usize);
                    }
                }
                at += 1;
            }
            if goes == before {
                break;
            }
        }
        world.wood.next_search = at;
        world.wood.until_search = world.wood.search_every;
    }
    world.wood.until_check -= 1;
    if world.wood.until_check <= 0 {
        world.wood.next_check = check(world, world.wood.next_check, world.wood.checks);
        world.wood.until_check = world.wood.check_every;
    }
    let mut seen = 0;
    let mut forgotten = false;
    for index in 0..SEARCHES {
        if seen >= world.wood.live {
            break;
        }
        if !world.wood.searches[index].used {
            continue;
        }
        seen += 1;
        let gone = world.wood.searches[index]
            .asker
            .is_some_and(|asker| world.things.get(asker).is_none_or(|asker| asker.dormant));
        let search = &mut world.wood.searches[index];
        search.age += 1;
        if gone {
            search.asker = None;
        }
        search.idle += 1;
        forgotten |= search.idle >= FORGOTTEN;
    }
    if forgotten {
        for index in 0..SEARCHES {
            let search = &world.wood.searches[index];
            if search.used && search.idle >= FORGOTTEN {
                end(&mut world.wood, index);
            }
        }
    }
}

/// Ends a search, and what it found is forgotten.
fn end(finder: &mut pop_world::WoodFinder, index: usize) {
    let search = &mut finder.searches[index];
    let was_searching = search.searching;
    finder.unchecked -= search.unchecked as i32;
    *search = Search::default();
    if was_searching {
        finder.searching = (finder.searching - 1).max(0);
        finder.pace();
    }
    finder.live -= 1;
}

/// Ends the search for the yard in a cell, if there is one
/// (`0x493770`).
pub(crate) fn end_search_for(world: &mut World, yard: Quarter) {
    let cell = Quarter::new(yard.x & 0xfe, yard.z & 0xfe);
    if let Some(index) = world
        .wood
        .searches
        .iter()
        .position(|search| search.used && search.cell == cell)
    {
        end(&mut world.wood, index);
    }
}

/// Tells a tree that one more is on its way to take a log of it.
pub(crate) fn speak_for(world: &mut World, wood: ThingId) {
    let Some(timber) = world
        .things
        .get_mut(wood)
        .and_then(|thing| thing.timber.as_mut())
    else {
        return;
    };
    if timber.spoken_for {
        return;
    }
    timber.cooling = REMEMBERS;
    timber.takers = timber.takers.wrapping_add(1);
    timber.spoken_for = timber.takers as i16 >= (timber.wood / A_LOG).max(1);
}

/// The most wood there can be in a thing.
fn most(world: &World, class: ThingClass) -> i16 {
    match class {
        ThingClass::Scenery(SceneryKind::Tree(species)) => world
            .rules
            .tree_wood
            .get(species as usize)
            .copied()
            .unwrap_or(0),
        // (What a pile can hold has not been read.)
        _ => i16::MAX,
    }
}

/// Adds wood to a tree or a pile, or takes some from it. With less than
/// a log left it is gone, and a tree leaves a stump behind.
pub(crate) fn change(world: &mut World, wood: ThingId, by: i16) {
    let Some(thing) = world.things.get(wood) else {
        return;
    };
    let (class, at) = (thing.class, thing.pos);
    let most = most(world, class);
    let Some(timber) = world
        .things
        .get_mut(wood)
        .and_then(|thing| thing.timber.as_mut())
    else {
        return;
    };
    timber.wood = (timber.wood as i32 + by as i32).clamp(0, most as i32) as i16;
    if by < 0 {
        timber.spoken_for = false;
        timber.takers = timber.takers.saturating_sub(1);
    }
    if timber.wood < A_LOG {
        if let ThingClass::Scenery(SceneryKind::Tree(species)) = class {
            leave_stump(world, species, at);
        }
        world.things.remove(wood);
    }
}

/// Makes the stump of a tree that is cut down, before the tree goes.
fn leave_stump(world: &mut World, species: u8, at: WorldPos) {
    let height = world.land.height_at(at);
    let Some(stump) = world
        .things
        .make(ThingClass::Scenery(SceneryKind::Stump), None, at)
    else {
        return;
    };
    stump.height = height;
    stump.stump = Some(Stump {
        tree: species + 1,
        left: REGROWS_IN,
    });
}

/// A stump's turn: it counts down to when a tree grows from it. (The
/// growing is not ported.)
pub(crate) fn stump_turn(world: &mut World, id: ThingId) {
    if let Some(stump) = world
        .things
        .get_mut(id)
        .and_then(|thing| thing.stump.as_mut())
        && stump.left > 0
    {
        stump.left -= 1;
    }
}

/// Has a person take what wood it can carry from a tree or a pile.
pub(crate) fn take(world: &mut World, thing: &mut Thing, from: ThingId) {
    let ThingClass::Person(kind) = thing.class else {
        return;
    };
    let (Some(person), Some(timber)) = (
        thing.person.as_mut(),
        world.things.get(from).and_then(|from| from.timber),
    ) else {
        return;
    };
    let load = world.rules.carries[kind as usize];
    let taken = timber.wood.min(load).min(load - person.wood);
    if taken <= 0 {
        return;
    }
    person.wood += taken;
    change(world, from, -taken);
}

/// Has a person give the wood it carries to the building it is helping
/// to build, as far as that wants any more.
pub(crate) fn give(world: &mut World, thing: &mut Thing, to: ThingId) {
    let wanted = world
        .things
        .get(to)
        .and_then(|site| site.shape.as_ref())
        .map(|shape| world.rules.wood_for(shape.kind) - shape.wood);
    let (Some(person), Some(wanted)) = (thing.person.as_mut(), wanted) else {
        return;
    };
    let given = person.wood.min(wanted);
    if given <= 0 {
        return;
    }
    person.wood -= given;
    build::add_wood(world, to, given);
}

/// A tree's turn: it grows, and it forgets those who set out for it
/// and did not come.
pub(crate) fn tree_turn(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let (class, age) = (thing.class, thing.age);
    if let ThingClass::Scenery(SceneryKind::Tree(species)) = class
        && age % GROWS_EVERY == 0
        && thing
            .timber
            .is_some_and(|timber| timber.wood < most(world, class))
    {
        let growth = world
            .rules
            .tree_growth
            .get(species as usize)
            .copied()
            .unwrap_or(0);
        change(world, id, growth);
    }
    let Some(timber) = world
        .things
        .get_mut(id)
        .and_then(|thing| thing.timber.as_mut())
    else {
        return;
    };
    match timber.cooling {
        0 => {}
        1 if timber.takers != 0 => timber.takers -= 1,
        1 => timber.cooling = 0,
        _ => {
            timber.cooling -= 1;
            if timber.cooling == 1 {
                timber.spoken_for = false;
            }
        }
    }
}
