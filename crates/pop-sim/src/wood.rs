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
//! against the shapes of buildings being built) wanting wood, and a tree
//! that grows again being told to the searches near it.

use pop_world::wood::{MOST_PLACES, Place, SEARCHES, Search};
use pop_world::{
    Aloft, Pass, Quarter, SceneryKind, Slope, Stump, Thing, ThingClass, ThingId, Timber, World,
    WorldPos,
};

use crate::whirlwind::Whirl;
use crate::{build, motion, people, rings, routes};

/// The rings of cells a search goes through at each of its goes.
const RINGS: [(usize, usize); 5] = [(0, 6), (7, 10), (11, 13), (14, 15), (16, 16)];
/// A go finds no more blocks with wood than this.
const MOST_AT_A_GO: usize = 0x80;
/// A search that nobody has asked anything of for this many turns is
/// dropped.
const FORGOTTEN: i16 = 0x141;
/// A tree with less wood than a log is gone.
pub(crate) const A_LOG: i16 = 100;
/// How long a tree remembers those on their way to it.
const REMEMBERS: u8 = 0x40;
/// Every so many turns a tree grows.
const GROWS_EVERY: u8 = 16;
/// Turns from when a tree is cut down until a new one grows in its
/// place, the same for all six kinds; five eighths of it when one of a
/// computer player's tribe cut it.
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

/// All the wood lying in a cell (`0x4a77d0`).
pub(crate) fn lying_in(world: &World, at: Quarter) -> i16 {
    let (cx, cz) = at.cell();
    world
        .things
        .in_cell(cx as usize, cz as usize)
        .filter_map(|id| world.things.get(id))
        .filter(|thing| has_wood(thing))
        .filter_map(|thing| thing.timber)
        .map(|timber| timber.wood)
        .sum()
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

/// Whether the one who asked could stand in the middle of a cell
/// (`0x5178d0`). One among a building's cells may stand in any cell a
/// building stands on. (The original asks more than this of the
/// unusual: of those that fly or sail, or go into buildings.)
fn can_stand(world: &World, among: bool, at: Quarter) -> bool {
    let middle = at.cell_middle();
    let (cx, cz) = middle.cell();
    if among && world.land.built(cx as i32, cz as i32).is_some() {
        return true;
    }
    world.land.footing(Quarter::of(middle), Slope::Any) && world.land.is_ground(middle)
}

/// How far it is to walk from a search's cell to the wood of a block:
/// to the nearest of its cells that has wood, can be stood in, and has
/// a way to it. `None` if there is none.
fn way_to(world: &mut World, cell: Quarter, block: Quarter, asker: ThingId) -> Option<i16> {
    let id = asker;
    let asker = world.things.get(id)?;
    let tribe = asker.tribe;
    // It is looked for as the one who asked would walk it.
    let among = asker.motion.is_some_and(|motion| motion.among);
    // (The way itself is looked for into no building but those it goes
    // into.)
    let pass = people::pass(world, asker);
    // (A way that leads past another tribe's people is as good as none;
    // not ported.)
    cells_of(block, cell).into_iter().find_map(|at| {
        if !can_stand(world, among, at) || wood_in(world, at).is_none() {
            return None;
        }
        world.walker = Some(id);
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
        // A shape wants what its building takes less what it has, a
        // building still being built all it takes, and a finished hut
        // what it takes to grow (`0x40b4f0`).
        let (yard, wants) = if let Some(shape) = site.shape.as_ref() {
            (
                build::yard(world, shape),
                world.rules.wood_for(shape.kind) as i32 - shape.wood as i32,
            )
        } else if let (ThingClass::Building(kind), Some(record)) = (site.class, site.building)
            && record.under_way
        {
            (
                build::building_yard(world, site.id),
                world.rules.wood_for(kind) as i32,
            )
        } else if let (ThingClass::Building(kind), Some(record)) = (site.class, site.building)
            && !record.under_way
            && let Some(next) = kind.grows_into()
        {
            (
                build::building_yard(world, site.id),
                world.rules.wood_for(next) as i32,
            )
        } else {
            continue;
        };
        if yard
            .map(Quarter::of)
            .is_some_and(|yard| yard.shares_cell(at))
        {
            wanted += wants;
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
fn pick(
    world: &World,
    cell: Quarter,
    block: Quarter,
    leave_yard: bool,
    leave_wanted: bool,
) -> Option<ThingId> {
    cells_of(block, cell).into_iter().find_map(|at| {
        if leave_yard && at == cell {
            return None;
        }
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
/// no wood any more are struck off its list first. With `leave_yard`,
/// wood lying at the yard itself is no answer.
pub(crate) fn ask(world: &mut World, index: usize, asker: ThingId, leave_yard: bool) -> Found {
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
            if let Some(wood) = pick(world, cell, place.block, leave_yard, leave_wanted) {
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

/// When the land changes two cells or more about a point (`0x4951b0`,
/// from `0x44f2f0`), every search with its yard within its furthest ring
/// of there looks for the ways to its places again: none of them counts
/// as checked, or as found to have no way. For a change seven cells or
/// more about, it is not the point alone that is measured from but four:
/// one `reach` cells off along both axes either side of it in x, the
/// point, and one twice `reach` off in x.
pub(crate) fn look_again_near(world: &mut World, x: i32, z: i32, reach: i32) {
    if world.wood.live < 1 || reach < 2 {
        return;
    }
    let points = if reach >= 7 {
        vec![(x - reach, z + reach), (x + reach, z + reach), (x, z), (x - 2 * reach, z)]
    } else {
        vec![(x, z)]
    };
    let finder = &mut world.wood;
    for search in finder.searches.iter_mut().filter(|search| search.used) {
        let last_ring = RINGS[(search.steps as usize).clamp(1, RINGS.len()) - 1].1 as i32;
        let middle = |at: i32| (((at & 0xfe) + 1) << 8) as u16;
        let (mx, mz) = (middle(search.cell.x as i32), middle(search.cell.z as i32));
        let near = points.iter().any(|&(px, pz)| {
            let apart = |a: u16, b: i32| {
                let d = (b << 9) as u16 as i32 - a as i32;
                if d.abs() > 0x8000 { 0x10000 - d.abs() } else { d }
            };
            let (dx, dz) = (apart(mx, px), apart(mz, pz));
            (((dx * dx + dz * dz) as f64).sqrt() as i32) < last_ring * 0x200
        });
        if !near {
            continue;
        }
        for place in &mut search.places {
            if place.checked {
                place.checked = false;
                search.unchecked += 1;
                finder.unchecked += 1;
            }
            place.unreachable = false;
        }
    }
}

/// Ends the search for the yard in a cell, if there is one
/// (`0x493770`).
/// Whether there was one: the slot a thing keeps for its search is then
/// to be forgotten.
pub(crate) fn end_search_for(world: &mut World, yard: Quarter) -> bool {
    let cell = Quarter::new(yard.x & 0xfe, yard.z & 0xfe);
    let found = world
        .wood
        .searches
        .iter()
        .position(|search| search.used && search.cell == cell);
    if let Some(index) = found {
        end(&mut world.wood, index);
    }
    found.is_some()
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
        ThingClass::Scenery(SceneryKind::Plant(_)) => pop_world::rules::PLANT_WOOD,
        // (What a pile can hold has not been read.)
        _ => i16::MAX,
    }
}

/// Adds wood to a tree or a pile, or takes some from it. With less than
/// a log left it is gone, and a tree leaves a stump behind.
pub(crate) fn change(world: &mut World, wood: ThingId, by: i16) {
    change_by(world, wood, by, None);
}

/// The same, by one of a tribe (`0x4a79f0`).
fn change_by(world: &mut World, wood: ThingId, by: i16, tribe: Option<pop_world::Tribe>) {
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
            let height = world.things.get(wood).map_or(0, |thing| thing.height);
            let computer = tribe.is_some_and(|tribe| world.tribes[tribe.index()].player == 1);
            let regrows_in = if computer {
                (REGROWS_IN >> 1) + (REGROWS_IN >> 3)
            } else {
                REGROWS_IN
            };
            leave_stump(world, species, at, height, regrows_in);
        }
        world.things.remove(wood);
    }
}

/// Makes the stump of a tree that is cut down, before the tree goes,
/// where the tree is, at its height (which is the ground's unless the
/// land has moved under it).
fn leave_stump(world: &mut World, species: u8, at: WorldPos, height: i16, regrows_in: i32) {
    let Some(stump) = world
        .things
        .make(ThingClass::Scenery(SceneryKind::Stump), None, at)
    else {
        return;
    };
    stump.height = height;
    stump.stump = Some(Stump {
        tree: species + 1,
        left: regrows_in,
    });
}

/// A stump's turn (state 9, `0x4a8370`): it counts down, and at 0 a
/// tree of the model it was grows in the first cell round it where one
/// may, with a log of wood. With nowhere to grow it tries again later.
pub(crate) fn stump_turn(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    let at = thing.pos;
    let Some(stump) = thing.stump.as_mut() else {
        return;
    };
    stump.left -= 1;
    if stump.left >= 1 {
        return;
    }
    let tree = stump.tree;
    let grown = room_to_grow(world, at).and_then(|cell| {
        let class = ThingClass::Scenery(SceneryKind::Tree(tree.checked_sub(1)?));
        let middle = WorldPos::new(cell.x + 0x100, cell.z + 0x100);
        let height = world.land.height_at(middle);
        let thing = world.things.make(class, None, middle)?;
        thing.height = height;
        thing.timber = Some(Timber::new(0));
        Some(thing.id)
    });
    match grown {
        Some(tree) => {
            // Made, a tree is put on the searches near it, as a pile is
            // (`0x4a6210`, flag 4 of its model's row at `0x5a79c4`).
            if let Some(at) = world.things.get(tree).map(|thing| thing.pos) {
                tell_searches(world, at);
            }
            change(world, tree, A_LOG);
            world.things.remove(id);
        }
        None => {
            if let Some(stump) = world
                .things
                .get_mut(id)
                .and_then(|thing| thing.stump.as_mut())
            {
                stump.left = TRIES_AGAIN_IN;
            }
        }
    }
}

/// How long a stump with no room for a tree waits to try again.
const TRIES_AGAIN_IN: i32 = 0x100;

/// The first cell where a tree may grow, of rings 0 to 16 round a place
/// (`0x4a8440`): land, with no building, shape or scenery (flags `0x606`;
/// 4 and `0x10000` are not kept), no scenery standing in its list, and
/// all four quarters fit to stand on (`0x518200`). Gives its corner.
fn room_to_grow(world: &World, at: WorldPos) -> Option<WorldPos> {
    let (cx, cz) = at.cell();
    let land = &world.land;
    rings::cells_from(0, 0, 16).find_map(|(dx, dz)| {
        let size = pop_world::MAP_SIZE as i32;
        let (x, z) = (
            (cx as i32 + dx).rem_euclid(size),
            (cz as i32 + dz).rem_euclid(size),
        );
        let (qx, qz) = ((x * 2) as u8, (z * 2) as u8);
        let fits = land.is_all_land(x, z)
            && land.built(x, z).is_none()
            && land.taken_by(x, z).is_none()
            && !world
                .things
                .in_cell(x as usize, z as usize)
                .filter_map(|id| world.things.get(id))
                .any(|thing| matches!(thing.class, ThingClass::Scenery(kind) if kind != SceneryKind::Stump))
            && [(0, 0), (1, 0), (0, 1), (1, 1)].iter().all(|&(dx, dz)| {
                land.footing(
                    Quarter::new(qx.wrapping_add(dx), qz.wrapping_add(dz)),
                    Slope::Any,
                )
            });
        fits.then(|| WorldPos::new((x as u16) << 9, (z as u16) << 9))
    })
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
    let tribe = thing.tribe;
    change_by(world, from, -taken, tribe);
}

/// Has a person give the wood it carries to the building it is helping
/// to build, or to the boat or balloon hut it works in, as far as that
/// wants any more (`0x4a7860`).
pub(crate) fn give(world: &mut World, thing: &mut Thing, to: ThingId) {
    let Some(site) = world.things.get(to) else {
        return;
    };
    let to_shape = site.shape.is_some();
    let wanted = match (site.shape.as_ref(), site.building.as_ref(), site.class) {
        (Some(shape), _, _) => world.rules.wood_for(shape.kind) - shape.wood,
        (None, Some(record), ThingClass::Building(kind)) => match kind.makes() {
            Some(vehicle) => world.rules.vehicle_wood[vehicle as usize] - record.sprog,
            None => return,
        },
        _ => return,
    };
    let Some(person) = thing.person.as_mut() else {
        return;
    };
    let given = person.wood.min(wanted);
    if given <= 0 {
        return;
    }
    person.wood -= given;
    if to_shape {
        build::add_wood(world, to, given);
    } else if let Some(record) = world
        .things
        .get_mut(to)
        .and_then(|site| site.building.as_mut())
    {
        record.sprog += given;
    }
}

/// A tree or plant sinks this far a turn.
const SINKS_BY: i16 = 16;

/// How far under the ground a sinking tree, plant or pile is gone (the
/// `i16` at `0x16` of its model's row, `0x5a79be`, negated).
fn sunk(class: ThingClass) -> i32 {
    match class {
        ThingClass::Scenery(SceneryKind::Plant(_)) => 192,
        ThingClass::Scenery(SceneryKind::WoodPile) => 0,
        _ => 500,
    }
}

/// How far a sinking tree, plant or pile goes down a turn (the `i16` at
/// `0x14` of its model's row, `0x5a79bc`, negated): a pile does not, so
/// it is gone on its first turn of sinking.
fn sinks_by(class: ThingClass) -> i16 {
    match class {
        ThingClass::Scenery(SceneryKind::WoodPile) => 0,
        _ => SINKS_BY,
    }
}

/// A tree's turn, or a plant's (`0x4a6f40`): it is put back on the
/// ground if that has changed under it, and set alight if hot ground has
/// scorched it (`0x4a80b0`); it grows, and it forgets those who set out
/// for it and did not come. One at height 0 is taken to have been
/// shaken. One shaken or scorched that is then not on land (`0x44f980`,
/// by the cell as last set up) sinks (state 2).
///
/// Sinking (`0x4a6fd0`), on land it stands again; otherwise it goes 16
/// down, and is gone 500 under the ground (192 for a plant). It does
/// not grow, but forgets those who did not come. (How it leans towards
/// the land about it, `0x503e60`, is not ported.)
pub(crate) fn tree_turn(world: &mut World, id: ThingId) {
    let pile = world
        .things
        .get(id)
        .is_some_and(|thing| thing.class == ThingClass::Scenery(SceneryKind::WoodPile));
    let sinking = world
        .things
        .get(id)
        .and_then(|thing| thing.timber)
        .is_some_and(|timber| timber.sinking);
    if sinking {
        sink(world, id);
        forget(world, id);
        return;
    }
    let mut stirred = false;
    if pile {
        lie(world, id);
    } else if let Some(thing) = world.things.get_mut(id)
        && let Some(timber) = thing.timber.as_mut()
        && (timber.shaken || thing.height == 0)
    {
        timber.shaken = false;
        thing.height = world.land.height_at(thing.pos);
        stirred = true;
    }
    if !pile
        && let Some(thing) = world.things.get_mut(id)
        && let Some(timber) = thing.timber.as_mut()
        && std::mem::take(&mut timber.scorched)
    {
        stirred = true;
        crate::fire::set_alight(world, id);
        // The turn goes on to count down what is left of it (`0x7c`),
        // which is now how long it burns.
        if let Some(burning) = world
            .things
            .get_mut(id)
            .and_then(|thing| thing.timber.as_mut())
            .and_then(|timber| timber.burning.as_mut())
        {
            burning.left -= 1;
        }
    }
    if stirred
        && let Some(thing) = world.things.get(id)
        && !world.land.is_set_up_ground(thing.pos)
    {
        start_sinking(world, id);
        if let Some(timber) = world
            .things
            .get_mut(id)
            .and_then(|thing| thing.timber.as_mut())
        {
            timber.burning = None;
        }
    }
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let (class, age) = (thing.class, thing.age);
    let growth = match class {
        ThingClass::Scenery(SceneryKind::Tree(species)) => world
            .rules
            .tree_growth
            .get(species as usize)
            .copied()
            .unwrap_or(0),
        ThingClass::Scenery(SceneryKind::Plant(_)) => pop_world::rules::PLANT_GROWTH,
        _ => 0,
    };
    if growth != 0
        && age % GROWS_EVERY == 0
        && thing
            .timber
            .is_some_and(|timber| timber.wood < most(world, class))
    {
        change(world, id, growth);
    }
    forget(world, id);
    // A pile that has lain long enough rots away (`0x4a6e20`).
    if class == ThingClass::Scenery(SceneryKind::WoodPile)
        && let Some(timber) = world
            .things
            .get_mut(id)
            .and_then(|thing| thing.timber.as_mut())
    {
        timber.lain += 1;
        if timber.lain >= ROTS_AFTER {
            world.things.remove(id);
        }
    }
}

/// A tree, plant or pile sinking (state 2, `0x4a6fd0`; see
/// [`tree_turn`]). Back on land, it stands in a tree's state (1), even a
/// pile; we keep a pile lying as before, which differs only if the land
/// came back under it within a turn.
fn sink(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    if world.land.is_set_up_ground(thing.pos) {
        if let Some(timber) = thing.timber.as_mut() {
            timber.sinking = false;
        }
        return;
    }
    thing.height -= sinks_by(thing.class);
    if thing.height as i32 <= world.land.height_at(thing.pos) as i32 - sunk(thing.class) {
        world.things.remove(id);
    }
}

/// Every turn of a tree, plant or pile, those who set out for it and
/// did not come are forgotten, one a turn once it is used up.
fn forget(world: &mut World, id: ThingId) {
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

/// A pile of wood lying where it was put down (state 4, `0x4a73d0`).
/// Off the ground, it goes round in the whirlwind it is caught up in, if
/// any, and flies; once down its stage is back at 0. On the ground and
/// shaken, it comes down a little at a time to the ground, which may
/// have sunk under it. Hot ground does not set it alight. One then on
/// the ground and not on land (`0x44f980`, by the cell as last set up)
/// sinks (state 2), unless bit `0x10` of its `0x0e`, never seen set on a
/// pile.
fn lie(world: &mut World, id: ThingId) {
    lie_still(world, id);
    if let Some(thing) = world.things.get(id)
        && thing.timber.is_some_and(|timber| !timber.aloft.airborne)
        && !world.land.is_set_up_ground(thing.pos)
    {
        start_sinking(world, id);
    }
}

/// Going into state 2 (`0x4a6287`), a tree, plant or pile is put at the
/// ground's height. (How it then leans, `0x6c` and `0x6e`, is not
/// ported.)
fn start_sinking(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    thing.height = world.land.height_at(thing.pos);
    if let Some(timber) = thing.timber.as_mut() {
        timber.sinking = true;
    }
}

fn lie_still(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let Some(timber) = thing.timber else {
        return;
    };
    if timber.aloft.airborne {
        let (mut aloft, mut at, mut height, mut angle) =
            (timber.aloft, thing.pos, thing.height, thing.angle);
        if let Some(whirlwind) = aloft.whirled_by {
            match crate::whirlwind::whirl(world, whirlwind, &mut aloft.stage, at, height) {
                Whirl::Round(place, lift) => {
                    (at, height) = (place, lift);
                    aloft.held = true;
                }
                Whirl::Past => {}
                Whirl::Thrown(velocity) => {
                    aloft.whirled_by = None;
                    aloft.held = false;
                    aloft.thrown = true;
                    aloft.sliding = true;
                    aloft.velocity = velocity;
                }
            }
        }
        if !aloft.held {
            fly(world, &mut aloft, &mut at, &mut height, &mut angle);
        }
        if !aloft.airborne {
            aloft.stage = 0;
        }
        let Some(thing) = world.things.get_mut(id) else {
            return;
        };
        thing.height = height;
        thing.angle = angle;
        if let Some(timber) = thing.timber.as_mut() {
            timber.aloft = aloft;
        }
        world.things.move_to(id, at);
        return;
    }
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    let Some(timber) = thing.timber.as_mut() else {
        return;
    };
    if timber.shaken {
        let ground = world.land.height_at(thing.pos);
        thing.height -= PILE_SETTLES;
        if thing.height <= ground {
            timber.shaken = false;
            thing.height = ground;
        }
    }
}

/// Moves a pile of wood off the ground (`0x4e6d00`, by row 0 of the
/// table of movement). Thrown, it first moves by its velocity, kept to
/// what a thrown thing may go at, is pulled down, and is backed out of
/// any building it has come into (`0x4e9be0`). Sliding, then: come down
/// to the ground, it raises dust as it lands, the ground pushes it
/// downhill (`0x4ebc20`) and, where it may stand, slows it, harder on
/// the shore, and it moves, heading the way it has gone this turn; above
/// the ground it is pulled down and slowed by 2, and moves, turning.
/// Either way it is backed out of any building it has come into, turning
/// back, and stops sliding where it may stand once it slides no faster
/// than its pace and a quarter (`0x4e9160`). It is kept up out of the
/// ground.
fn fly(world: &mut World, aloft: &mut Aloft, at: &mut WorldPos, height: &mut i16, angle: &mut i32) {
    let land = &world.land;
    let from = *at;
    let mut up = *height as i32;
    let mut velocity = aloft.velocity;
    if aloft.thrown {
        velocity = kept_to(velocity, PILE_LONGEST_THROWN_STEP, PILE_FASTEST_THROWN_FALL);
        *at = at.offset(velocity[0], velocity[2]);
        up += velocity[1];
        velocity[1] -= PILE_PULL_DOWN;
        motion::back_out_of(land, at, &mut velocity, false);
    }
    let mut dust = None;
    if aloft.sliding {
        if up <= land.height_at(*at) as i32 {
            if aloft.airborne {
                dust = Some((*at, up as i16));
            }
            aloft.airborne = false;
            let (down_x, down_z) = motion::downhill(land, *at);
            velocity[0] += down_x;
            velocity[2] += down_z;
            if !land.is_too_steep(*at, Pass::NONE) {
                let (cx, cz) = at.cell();
                let (cx, cz) = (cx as i32, cz as i32);
                let friction = if land.is_all_land(cx, cz) || land.is_sea(cx, cz) {
                    PILE_FRICTION
                } else {
                    PILE_SHORE_FRICTION
                };
                velocity[0] = motion::slowed(velocity[0], friction);
                velocity[2] = motion::slowed(velocity[2], friction);
            }
            velocity = kept_to(velocity, PILE_LONGEST_STEP, PILE_FASTEST_FALL);
            *at = at.offset(velocity[0], velocity[2]);
            up += velocity[1];
            let (dx, dz) = from.delta_to(*at);
            *angle = motion::bearing(dx, dz) & 0x7ff;
        } else {
            aloft.airborne = true;
            velocity[1] -= PILE_PULL_DOWN;
            velocity[0] = motion::slowed(velocity[0], PILE_DRAG);
            velocity[2] = motion::slowed(velocity[2], PILE_DRAG);
            velocity = kept_to(velocity, PILE_LONGEST_STEP, PILE_FASTEST_FALL);
            *at = at.offset(velocity[0], velocity[2]);
            up += velocity[1];
            *angle = (*angle + PILE_SPIN) & 0x7ff;
        }
        motion::back_out_of(land, at, &mut velocity, true);
        let [along_x, _, along_z] = velocity;
        if !aloft.airborne
            && !land.is_too_steep(*at, Pass::NONE)
            && along_x * along_x + along_z * along_z <= PILE_PACE * PILE_PACE + PILE_PACE / 4
        {
            aloft.sliding = false;
        }
    }
    aloft.velocity = velocity;
    *height = up.max(land.height_at(*at) as i32) as i16;
    if let Some((at, height)) = dust {
        crate::effects::landing_dust(world, None, at, height);
    }
}

/// Keeps a velocity to so far along the land, and so fast up or down.
fn kept_to(velocity: [i32; 3], longest: i32, fastest: i32) -> [i32; 3] {
    [
        velocity[0].clamp(-longest, longest),
        velocity[1].clamp(-fastest, fastest),
        velocity[2].clamp(-longest, longest),
    ]
}

/// Row 0 of the table of movement at `0x5a7b90`, by which a pile of wood
/// flies: how slowly it slides before it finds its footing; how far it
/// goes in a turn, and how fast it falls; the same thrown; how hard it is
/// pulled down; and how much the ground slows it, where it may stand and
/// on the shore. What a step loses in the air, and how far it turns in a
/// turn there.
const PILE_PACE: i32 = 40;
const PILE_LONGEST_STEP: i32 = 192;
const PILE_FASTEST_FALL: i32 = 2048;
const PILE_LONGEST_THROWN_STEP: i32 = 192;
const PILE_FASTEST_THROWN_FALL: i32 = 512;
const PILE_PULL_DOWN: i32 = 32;
const PILE_FRICTION: i32 = 28;
const PILE_SHORE_FRICTION: i32 = 72;
const PILE_DRAG: i32 = 2;
const PILE_SPIN: i32 = 0x93;

/// How far a shaken pile of wood comes down in a turn.
const PILE_SETTLES: i16 = 0x50;

/// The sound of a log of wood laid down.
pub(crate) const LAID_DOWN: u16 = 0xb;

/// How many turns a pile of wood lies before it rots away.
const ROTS_AFTER: i32 = 0x2a30;

/// How far round where it is put down a pile of wood looks for a cell to
/// lie in, in rings.
const PILE_SIGHT: usize = 15;
/// How far from the cell next to a building's yard a pile lying there is
/// moved towards the building.
const TO_THE_YARD: i32 = 200;
/// How far from a search's yard a new pile is put on its list.
const NOTICED_WITHIN: i32 = 16 * 0x200;

/// Has a person put down the wood it carries, a pile for each log, each
/// heard (sound `0xb`; `0x4d73e0`, at ease, and `0x4d58c0`). With no room
/// for another pile the rest is still carried.
pub(crate) fn lay_down(world: &mut World, thing: &mut Thing) {
    let Some(mut wood) = thing.person.map(|person| person.wood) else {
        return;
    };
    while wood > 0 {
        if pile(world, thing.pos).is_none() {
            break;
        }
        wood -= A_LOG;
        crate::sounds::at(world, thing.pos, LAID_DOWN);
    }
    if let Some(person) = thing.person.as_mut() {
        person.wood = wood.max(0);
    }
}

/// Makes a pile of a log of wood about a place (`0x4a6cc0`). It lies in
/// the middle of the nearest cell that will take it, or, if that cell is
/// the yard of a building next to it, a way towards the building; give or
/// take a little either way (two draws).
pub(crate) fn pile(world: &mut World, at: WorldPos) -> Option<ThingId> {
    let id = world
        .things
        .make(ThingClass::Scenery(SceneryKind::WoodPile), None, at)?
        .id;
    let (cx, cz) = at.cell();
    let found = rings::cells(0, PILE_SIGHT)
        .map(|(dx, dz)| {
            (
                (cx as i32 + dx).rem_euclid(128),
                (cz as i32 + dz).rem_euclid(128),
            )
        })
        .find(|&(cx, cz)| takes_a_pile(world, cx, cz));
    let mut place = match found {
        Some((cx, cz)) => WorldPos::cell_center(cx as usize, cz as usize),
        None => WorldPos::new((at.x & 0xfe00) + 0x100, (at.z & 0xfe00) + 0x100),
    };
    place = by_the_yard(world, place);
    let dx = 0x20 - (world.random.next() & 0x3f) as i32;
    let dz = 0x20 - (world.random.next() & 0x3f) as i32;
    place = place.offset(dx, dz);
    world.things.move_to(id, place);
    let height = world.land.height_at(place);
    if let Some(pile) = world.things.get_mut(id) {
        pile.height = height;
        pile.timber = world.rules.timber(pile.class);
    }
    change(world, id, A_LOG);
    tell_searches(world, place);
    Some(id)
}

/// Whether a pile of wood may lie in a cell: the sea, or land with
/// no scenery filling it (as [`World::filled`] keeps it), no building,
/// and ground that can be walked on all over. (Cell flag 4, which keeps a pile out too,
/// has not been read; it is taken never to be set.)
fn takes_a_pile(world: &World, cx: i32, cz: i32) -> bool {
    let land = &world.land;
    if !land.is_all_land(cx, cz) {
        // Of the cells that are not land, the sea will do, the shore not.
        return land.is_sea(cx, cz);
    }
    if land.built(cx, cz).is_some() || land.taken_by(cx, cz).is_some() {
        return false;
    }
    let in_the_way = world.filled(cx, cz);
    let (qx, qz) = ((cx * 2) as u8, (cz * 2) as u8);
    !in_the_way
        && [(0, 0), (1, 0), (0, 1), (1, 1)].iter().all(|&(dx, dz)| {
            land.footing_for(
                Quarter::new(qx.wrapping_add(dx), qz.wrapping_add(dz)),
                Slope::Any,
                Pass::ANY,
            )
        })
}

/// A place in the yard of a building or shape on one of the four cells
/// next to its cell is moved a way towards that one (`0x4a8ce0`). They
/// are looked at in the order z + 1, x + 1, z - 1, x - 1.
fn by_the_yard(world: &World, place: WorldPos) -> WorldPos {
    let (cx, cz) = place.cell();
    for (dx, dz) in [(0, 1), (1, 0), (0, -1), (-1, 0)] {
        let (nx, nz) = (
            (cx as i32 + dx).rem_euclid(128),
            (cz as i32 + dz).rem_euclid(128),
        );
        if world.land.built(nx, nz).is_none() && world.land.taken_by(nx, nz).is_none() {
            continue;
        }
        let Some(yard) = world
            .land
            .taken_by(nx, nz)
            .and_then(|by| build::yard_of(world, by))
        else {
            continue;
        };
        if yard.cell() == place.cell() {
            return place.offset(dx * TO_THE_YARD, dz * TO_THE_YARD);
        }
    }
    place
}

/// Puts the block of a new pile or tree on the lists of the searches whose yard
/// is near enough (`0x494f50`). (A search of the player's own tribe in a
/// game for one leaves out a cell in the fog; there is taken to be
/// none.)
fn tell_searches(world: &mut World, at: WorldPos) {
    let q = Quarter::of(at);
    let block = Quarter::new(q.x & 0xfc, q.z & 0xfc);
    for index in 0..world.wood.searches.len() {
        let search = &world.wood.searches[index];
        if !search.used {
            continue;
        }
        let yard = WorldPos::new(
            ((search.cell.x & 0xfe) as u16 + 1) << 8,
            ((search.cell.z & 0xfe) as u16 + 1) << 8,
        );
        let (dx, dz) = yard.delta_to(at);
        if (((dx * dx + dz * dz) as u32).isqrt() as i32) < NOTICED_WITHIN {
            let distance = apart(block, search.cell);
            add(
                world,
                index,
                Place {
                    block,
                    distance,
                    checked: false,
                    unreachable: false,
                },
            );
        }
    }
}
