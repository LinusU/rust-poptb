//! Building: a player lays a building out, and those sent to build it
//! make it.
//!
//! What is laid out is a shape on the ground, a thing of its own. The
//! people told to build it gather there, and the shape shares the work
//! out among them. See "Building" in `docs/original-engine.md`.

use pop_world::{
    Aim, Building, BuildingKind, Built, Entering, MOST_WORKERS, Order, Pass, PersonKind, Quarter,
    SceneryKind, Shape, Slope, State, Thing, ThingClass, ThingId, Tribe, World, WorldPos,
};

use pop_world::thing::scenery;

use crate::motion::{WayOut, bearing, cosine, sine};
use crate::{census, effects, fire, groups, huts, people, rings, routes, wood};

/// A step of the places a footprint names, a cell being eight of them.
const STEP: i32 = 0x40;
/// How far before a shape, along the way it faces, its builders rest.
const BEFORE: i32 = 0x200;
/// Within this of where it was going, on both axes, a builder is there.
pub(crate) const THERE: i32 = 0x70;
/// One sent to a shape from further off than this, on either axis, walks
/// there in a group.
const A_WALK: i32 = 0x670;

/// From further from the yard than this, on either axis, a builder finds
/// its way to the front of the shape; from nearer it walks straight there.
const ROUND_THE_SHAPE: i32 = 0x138;
/// How far behind what a player looks at the player is.
const TO_THE_PLAYER: i32 = 0x4000;
/// A shape shares the work out on every so many of its turns.
const SHARING: u8 = 0x10;
/// Those standing about within this many cells of a building laid out
/// stop to look up.
const LOOKING_UP: i32 = 4;
/// A shape looks for whether it is deserted on every so many of its turns.
const LOOKING: u8 = 0x80;
/// A shape found deserted this many times is given up.
const DESERTED: u8 = 0x33;

/// A leveller is at the corner it digs within this of where it stands
/// to dig, on both axes.
const AT_CORNER: i32 = 0x20;
/// Where a leveller stands to dig is this far from the corner.
const BY_CORNER: i32 = 0x80;
/// Turns a leveller rests between corners.
const A_REST: i16 = 8;
/// Turns a leveller takes to get ready to dig.
pub(crate) const A_BREATH: i16 = 3;
/// Turns a brave takes over a dig: as long as it is shown digging.
const A_DIG: i16 = 4;
/// One who rests looks another way on every so many of its turns.
const LOOKS_ABOUT: u8 = 0x20;

/// What the cells of a footprint say.
mod cell {
    /// The building covers the cell.
    pub const COVERED: u8 = 1;
    /// The cell has to be clear of what nothing is built over.
    pub const CLEAR_OF_TREES: u8 = 4;
    /// The cell's first corner is brought level.
    pub const LEVELLED: u8 = 2;
    /// The cell is at the water's edge, for a boat hut.
    pub const SHORE: u8 = 8;
    /// The cell is under water, for a building that stands in it.
    pub const WATER: u8 = 0x80;
    /// The cell a boat hut's boats put out from.
    pub const DOCK: u8 = 0x10;
}

/// The stages of building.
mod stage {
    pub const JOINING: u8 = 0;
    pub const TO_SITE: u8 = 1;
    pub const WAITING: u8 = 2;
    pub const CLEARING: u8 = 3;
    pub const SENDING_OFF: u8 = 4;
    pub const DRIVING_OFF: u8 = 5;
    pub const SCARING_OFF: u8 = 6;
    pub const FETCHING: u8 = 7;
    pub const LEVELLING: u8 = 8;
    pub const BEGINNING: u8 = 9;
}

/// The parts of the stages, by the original's numbers.
mod activity {
    /// Waiting: on the way to the yard, the last of it.
    pub const TO_YARD: u8 = 1;
    /// Waiting: on the way from the yard to the front.
    pub const TO_FRONT: u8 = 3;
    /// Waiting: standing a while.
    pub const STANDING: u8 = 4;
    /// Beginning: out of the way, ready for the building to be put up.
    pub const READY: u8 = 6;
    /// Levelling: going to a corner. (Resting between corners is
    /// [`STANDING`].)
    pub const TO_CORNER: u8 = 7;
    /// Levelling: a jump, by one who carries wood.
    pub const JUMP: u8 = 8;
    /// Levelling: the corner moves.
    pub const DUG: u8 = 9;
    /// Levelling: getting ready to dig.
    pub const BREATH: u8 = 21;
    /// Levelling: digging.
    pub const DIGGING: u8 = 28;
    pub const COMING: u8 = 15;
    /// Waiting: going to somewhere about the front.
    pub const ABOUT: u8 = 23;
    /// Waiting: on the way to the yard from off the shape.
    pub const TO_YARD_FROM_AFAR: u8 = 54;
}

/// A place by a shape that its footprint names, in steps from the corner
/// of the footprint's first cell.
fn place(shape: &Shape, at: (u8, u8)) -> WorldPos {
    let corner = |half_cells: u8| ((half_cells & 0xfe) as u16) << 8;
    WorldPos::new(corner(shape.origin.0), corner(shape.origin.1))
        .offset(at.0 as i8 as i32 * STEP, at.1 as i8 as i32 * STEP)
}

/// Where the builders of a shape gather, before its door.
pub(crate) fn front(world: &World, shape: &Shape) -> Option<WorldPos> {
    let print = world.shapes.footprints.get(shape.footprint as usize)?;
    Some(place(shape, print.front))
}

/// Where the wood for a shape is laid down.
pub(crate) fn yard(world: &World, shape: &Shape) -> Option<WorldPos> {
    let print = world.shapes.footprints.get(shape.footprint as usize)?;
    Some(place(shape, print.yard))
}

/// Where the builders of a building gather, and where its wood is laid
/// down.
pub(crate) fn building_front_and_yard(world: &World, id: ThingId) -> Option<(WorldPos, WorldPos)> {
    let thing = world.things.get(id)?;
    let ThingClass::Building(kind) = thing.class else {
        return None;
    };
    let tribe = thing.tribe.map_or(0, Tribe::index);
    world
        .shapes
        .front_and_yard(kind, tribe, thing.look, thing.building?.corner, thing.angle)
}

/// Marks the cell of a shape's yard as one, or frees it: nobody is sent
/// to stand about there while it is (cell flag `0x4000`).
fn mark_yard(world: &mut World, site: &Shape, marked: bool) {
    if let Some(yard) = yard(world, site) {
        let (cx, cz) = yard.cell();
        world.land.mark_yard(cx as i32, cz as i32, marked);
    }
}

/// Where the wood for a building is laid down.
pub(crate) fn building_yard(world: &World, id: ThingId) -> Option<WorldPos> {
    building_front_and_yard(world, id).map(|(_, yard)| yard)
}

/// Where the wood for a building or a shape is laid down.
pub(crate) fn yard_of(world: &World, id: ThingId) -> Option<WorldPos> {
    match world.things.get(id)?.shape.as_ref() {
        Some(shape) => yard(world, shape),
        None => building_yard(world, id),
    }
}

/// The way out for someone who stands in a building's cell and may not
/// be there: the building's front and yard.
pub(crate) fn way_out(world: &World, thing: &Thing, pass: Pass) -> Option<WayOut> {
    let (cx, cz) = thing.pos.cell();
    let built = world.land.built(cx as i32, cz as i32)?;
    if pass.lets_in(built) {
        return None;
    }
    let (front, yard) = building_front_and_yard(world, built.building)?;
    Some(WayOut { front, yard })
}

/// The cells of a shape's footprint that say a thing, each with all that
/// its footprint says of it.
fn cells(world: &World, shape: &Shape, saying: u8) -> Vec<(i32, i32, u8)> {
    footprint_cells(world, shape.footprint, shape.origin, saying)
}

/// The same, for a footprint whose first cell is at `origin`.
fn footprint_cells(
    world: &World,
    footprint: u8,
    origin: (u8, u8),
    saying: u8,
) -> Vec<(i32, i32, u8)> {
    let Some(print) = world.shapes.footprints.get(footprint as usize) else {
        return Vec::new();
    };
    let mut cells = Vec::new();
    for row in 0..print.depth {
        for column in 0..print.width {
            let says = print.cells[row as usize * print.width as usize + column as usize];
            if says & saying != 0 {
                let x = origin.0.wrapping_add(2 * column) >> 1;
                let z = origin.1.wrapping_add(2 * row) >> 1;
                cells.push((x as i32, z as i32, says));
            }
        }
    }
    cells
}

/// The cells a shape covers, for showing where it is.
pub fn covered(world: &World, shape: &Shape) -> Vec<(i32, i32)> {
    cells(world, shape, cell::COVERED)
        .into_iter()
        .map(|(x, z, _)| (x, z))
        .collect()
}

/// The cells a building laid out on a cell (in half cells) would cover,
/// for showing the player where it would go.
pub fn would_cover(world: &World, kind: BuildingKind, facing: u8, at: (u8, u8)) -> Vec<(i32, i32)> {
    let model = world.shapes.models.game_model(kind.model(0, 0));
    let Some((footprint, print)) = model.and_then(|model| {
        let footprint = model.footprints[facing as usize & 3];
        Some((footprint, world.shapes.footprints.get(footprint as usize)?))
    }) else {
        return Vec::new();
    };
    let origin = (
        at.0.wrapping_sub(print.origin.0),
        at.1.wrapping_sub(print.origin.1),
    );
    footprint_cells(world, footprint, origin, cell::COVERED)
        .into_iter()
        .map(|(x, z, _)| (x, z))
        .collect()
}

/// The first cell, in half cells, a boat hut laid out on a cell would
/// put its boats out from (the first of its footprint's cells with flag
/// `0x10`, by rows, `0x4b9ef0`).
pub(crate) fn dock(
    world: &World,
    kind: BuildingKind,
    facing: u8,
    at: (u8, u8),
) -> Option<(u8, u8)> {
    let model = world.shapes.models.game_model(kind.model(0, 0))?;
    let footprint = model.footprints[facing as usize & 3];
    let print = world.shapes.footprints.get(footprint as usize)?;
    let origin = (
        at.0.wrapping_sub(print.origin.0),
        at.1.wrapping_sub(print.origin.1),
    );
    footprint_cells(world, footprint, origin, cell::DOCK)
        .first()
        .map(|&(x, z, _)| ((x * 2) as u8, (z * 2) as u8))
}

/// Has every building stand on the cells it covers (flag `0x200`), as
/// its setting up does (`0x403a00`): for the buildings a level begins
/// with.
pub fn stand_all(world: &mut World) {
    let buildings: Vec<ThingId> = world
        .things
        .iter()
        .filter(|thing| thing.building.is_some())
        .map(|thing| thing.id)
        .collect();
    for id in buildings {
        for (cx, cz) in building_cells(world, id) {
            world.land.mark_standing(cx, cz, true);
        }
    }
}

/// Gives every shape the cells it covers, and no cell to anything else:
/// for a world put together from parts, where the land does not know.
pub fn take_cells(world: &mut World) {
    world.land.free_all();
    let shapes: Vec<(ThingId, Shape)> = world
        .things
        .iter()
        .filter_map(|thing| Some((thing.id, thing.shape?)))
        .collect();
    for (id, shape) in shapes {
        // Once the building is begun, the cells are its.
        let built = shape.building.and_then(|building| {
            let building = world.things.get(building)?;
            Some(Built {
                building: building.id,
                tribe: building.tribe,
                under_way: building.building?.under_way,
            })
        });
        for (cx, cz, _) in cells(world, &shape, cell::COVERED) {
            world.land.take(cx, cz, Some(id));
            world.land.set_built(cx, cz, built);
        }
        mark_yard(world, &shape, true);
    }
    // A building has its cells by its own record. A cell two cover is the
    // newer's, which took it last.
    let buildings: Vec<(ThingId, Option<Tribe>, Building)> = world
        .things
        .turn_order()
        .into_iter()
        .rev()
        .filter_map(|id| world.things.get(id))
        .filter_map(|thing| Some((thing.id, thing.tribe, thing.building?)))
        .collect();
    for (id, tribe, building) in buildings {
        let built = Built {
            building: id,
            tribe,
            under_way: building.under_way,
        };
        for (cx, cz) in building_cells(world, id) {
            world.land.set_built(cx, cz, Some(built));
        }
    }
}

/// The cells a building covers, by its footprint from the corner of the
/// cell it was placed by.
pub(crate) fn building_cells(world: &World, id: ThingId) -> Vec<(i32, i32)> {
    let Some(thing) = world.things.get(id) else {
        return Vec::new();
    };
    let (ThingClass::Building(kind), Some(building)) = (thing.class, thing.building) else {
        return Vec::new();
    };
    let tribe = thing.tribe.map_or(0, Tribe::index);
    world
        .shapes
        .covered_cells(kind, tribe, thing.look, thing.angle, building.corner)
}

/// A place moved a way along an angle.
fn along(from: WorldPos, angle: i32, far: i32) -> WorldPos {
    from.offset((sine(angle) * far) >> 16, (cosine(angle) * far) >> 16)
}

/// Whether two places are within a reach of each other on both axes,
/// without regard for the map going round, as the original has it.
pub(crate) fn near(a: WorldPos, b: WorldPos, reach: i32) -> bool {
    let apart = |a: u16, b: u16| (a as i16 as i32 - b as i16 as i32).abs();
    apart(a.x, b.x) < reach && apart(a.z, b.z) < reach
}

/// The height the ground is to be brought to for a shape: about that of
/// the corners its footprint has levelled as they are now, in steps of
/// 64. What stands by the water is as good as at the sea's own height.
///
/// (The original has a setting, never seen set, with which it is the
/// height of the ground at the shape's yard instead.)
fn level(world: &World, site: &Shape) -> i16 {
    if matches!(site.kind.number(), 13 | 14) {
        return 1;
    }
    let corners = cells(world, site, cell::LEVELLED);
    if corners.is_empty() {
        return 0;
    }
    let sum: i32 = corners
        .iter()
        .map(|&(cx, cz, _)| world.land.height(cx, cz) as i32)
        .sum();
    let mean = sum / corners.len() as i32;
    // To the nearer step, and down when it is half way between.
    let below = mean & !0x3f;
    let above = (mean + 0x3f) & !0x3f;
    let step = if mean - below <= above - mean {
        below
    } else {
        above
    };
    step.clamp(0x40, 0x400) as i16
}

/// How many buildings and shapes of buildings a tribe may have.
const MOST_BUILDINGS: usize = 80;

/// The player of a tribe that the computer plays (`0xc1f`).
pub(crate) const COMPUTER: u8 = 1;

/// Whether a building of a kind may be laid out for a tribe, facing a way
/// on a cell given in half cells (`0x4b9a20`). The tribe may not have too
/// many already; every cell the building covers has to be fit for it
/// (see [`cell_fit`]); the cells it has to have clear of trees must have
/// nothing on them that nothing is built over; and, but for a guard
/// tower, it has to be near enough to another building of the tribe, or
/// to its reincarnation site, and its yard has to be fit to bring wood
/// to.
///
/// (The original also says why it is refused, in bits at `0x93d` of the
/// tribe's record, for the player to be told. Not ported.)
pub fn may_stand(
    world: &World,
    tribe: Tribe,
    kind: BuildingKind,
    facing: u8,
    at: (u8, u8),
) -> bool {
    if too_many_buildings(world, tribe) {
        return false;
    }
    let Some(print) = world
        .shapes
        .models
        .game_model(kind.model(0, 0))
        .and_then(|model| {
            world
                .shapes
                .footprints
                .get(model.footprints[facing as usize & 3] as usize)
        })
    else {
        return false;
    };
    let origin = (
        at.0.wrapping_sub(print.origin.0),
        at.1.wrapping_sub(print.origin.1),
    );
    let computer = world.tribes[tribe.index()].player == COMPUTER;
    let reach = world.rules.near_buildings + 1;
    let mut near = kind == BuildingKind::GuardTower;
    for row in 0..print.depth {
        for column in 0..print.width {
            let says = print.cells[row as usize * print.width as usize + column as usize];
            let x = (origin.0.wrapping_add(2 * column) >> 1) as i32;
            let z = (origin.1.wrapping_add(2 * row) >> 1) as i32;
            if says & cell::COVERED != 0 {
                if !cell_fit(world, tribe, kind, (x, z), says & !7, computer, None) {
                    return false;
                }
                if !near {
                    near = near_own(world, tribe, (x, z), reach)
                        || (kind == BuildingKind::BoatHut
                            && near_own(world, tribe, (x, z), reach + 2));
                }
            }
            if says & cell::CLEAR_OF_TREES != 0 && unbuildable_in(world, (x, z)) {
                return false;
            }
        }
    }
    if !near {
        return false;
    }
    // Its yard: the cell has to be land with no building on it, and all
    // of it fit to walk on.
    let corner = |half_cells: u8| ((half_cells & 0xfe) as u16) << 8;
    let yard = WorldPos::new(corner(origin.0), corner(origin.1)).offset(
        print.yard.0 as i8 as i32 * STEP,
        print.yard.1 as i8 as i32 * STEP,
    );
    let at = Quarter::new((yard.x >> 8) as u8 & 0xfe, (yard.z >> 8) as u8 & 0xfe);
    let (cx, cz) = at.cell();
    world.land.built(cx, cz).is_none()
        && world.land.is_all_land(cx, cz)
        && [(0, 0), (1, 0), (0, 1), (1, 1)].iter().all(|&(dx, dz)| {
            world.land.footing(
                Quarter::new(at.x.wrapping_add(dx), at.z.wrapping_add(dz)),
                Slope::Any,
            )
        })
}

/// Whether a tribe has as many buildings and shapes of buildings as it
/// may (`0x41b4c0`: its counts at `0x925` and `0x929`).
fn too_many_buildings(world: &World, tribe: Tribe) -> bool {
    world
        .things()
        .filter(|thing| {
            thing.tribe == Some(tribe)
                && matches!(thing.class, ThingClass::Building(_) | ThingClass::Shape)
        })
        .count()
        >= MOST_BUILDINGS
}

/// What laying out a building on a cell would show (`0x4b9190` as it
/// marks the cells for the one being placed): each cell it would cover
/// and whether that cell may be covered (else flag `0x100`), and the
/// cell of its footprint holding its yard (flag `0x800`). No cell may be
/// covered while the tribe has as many buildings as it may.
///
/// (The original also refuses a cell holding a thing of type 10, model
/// 16, none of which is ported.)
pub fn preview(
    world: &World,
    tribe: Tribe,
    kind: BuildingKind,
    facing: u8,
    at: (u8, u8),
) -> (Vec<((i32, i32), bool)>, Option<(i32, i32)>) {
    let Some(print) = world
        .shapes
        .models
        .game_model(kind.model(0, 0))
        .and_then(|model| {
            world
                .shapes
                .footprints
                .get(model.footprints[facing as usize & 3] as usize)
        })
    else {
        return (Vec::new(), None);
    };
    let origin = (
        at.0.wrapping_sub(print.origin.0),
        at.1.wrapping_sub(print.origin.1),
    );
    let computer = world.tribes[tribe.index()].player == COMPUTER;
    let too_many = too_many_buildings(world, tribe);
    // The yard's cell of the footprint, as the original takes it: its
    // place times 32, in cells.
    let yard = (
        (print.yard.0 as i8 as i32) << 5 >> 8,
        (print.yard.1 as i8 as i32) << 5 >> 8,
    );
    let mut cells = Vec::new();
    let mut yard_cell = None;
    for row in 0..print.depth {
        for column in 0..print.width {
            let says = print.cells[row as usize * print.width as usize + column as usize];
            let x = (origin.0.wrapping_add(2 * column) >> 1) as i32;
            let z = (origin.1.wrapping_add(2 * row) >> 1) as i32;
            if (column as i32, row as i32) == yard {
                yard_cell = Some((x, z));
            }
            if says & cell::COVERED != 0 {
                let fits =
                    !too_many && cell_fit(world, tribe, kind, (x, z), says & !7, computer, None);
                cells.push(((x, z), fits));
            }
        }
    }
    (cells, yard_cell)
}

/// Whether something stands in a cell that nothing is built over
/// (`0x44fa50`): scenery whose model says so, if the cell is filled by
/// scenery.
fn unbuildable_in(world: &World, (cx, cz): (i32, i32)) -> bool {
    world.filled(cx, cz)
        && world
            .things
            .in_cell(cx.rem_euclid(128) as usize, cz.rem_euclid(128) as usize)
            .any(|id| {
                world.things.get(id).is_some_and(|thing| {
                    matches!(thing.class, ThingClass::Scenery(kind)
                        if world.rules.scenery_flags(kind) & scenery::UNBUILDABLE != 0)
                })
            })
}

/// Whether each cell a shape covers is still fit for its building, but
/// for the shape's own having taken them.
fn still_fits(world: &World, id: ThingId, thing: &Thing, shape: &Shape) -> bool {
    let Some(tribe) = thing.tribe else {
        return true;
    };
    let computer = world.tribes[tribe.index()].player == COMPUTER;
    cells(world, shape, cell::COVERED)
        .into_iter()
        .all(|(x, z, says)| {
            cell_fit(
                world,
                tribe,
                shape.kind,
                (x, z),
                says & !7,
                computer,
                Some(id),
            )
        })
}

/// Whether a cell may be covered by a building of a kind (`0x44ee50`).
/// Nothing may stand there that nothing is built over; it may not be
/// about a reincarnation site; no building or shape may have taken it;
/// its corners may not differ in height by more than the rules allow
/// (for the computer, nor those of the cells round it); no building or
/// shape may have taken a cell next to it, but for the shape of another
/// tribe's guard tower, which has not been begun; and it and the cells
/// round it have to be land all over. `says` is what the footprint says
/// of the cell, but for its lowest three bits.
///
/// (The original also refuses cells with flag `0x4000000`, with what is
/// not known; cells a player cannot see for the fog, which is taken to
/// be off; and, for a boat hut, cells of the footprint in the water that
/// are not as it wants them, `0x44ebe0`. None of that is ported.)
fn cell_fit(
    world: &World,
    tribe: Tribe,
    kind: BuildingKind,
    (cx, cz): (i32, i32),
    says: u8,
    computer: bool,
    own: Option<ThingId>,
) -> bool {
    let land = &world.land;
    let other = |x, z| land.taken_by(x, z).filter(|&by| Some(by) != own);
    if unbuildable_in(world, (cx, cz)) || land.site(cx, cz).is_some() {
        return false;
    }
    if other(cx, cz).is_some() {
        return false;
    }
    let slope = world.rules.building_slope[(kind == BuildingKind::BoatHut) as usize];
    let round = |reach: i32| {
        (-reach..=reach).flat_map(move |dz| (-reach..=reach).map(move |dx| (cx + dx, cz + dz)))
    };
    let steep = if computer {
        round(1).any(|(x, z)| land.spread(x, z) > slope)
    } else {
        land.spread(cx, cz) > slope
    };
    if steep {
        return false;
    }
    let crowded = round(1).any(|(x, z)| {
        other(x, z).is_some_and(|by| {
            land.built(x, z).is_some()
                || !world.things.get(by).is_some_and(|by| {
                    by.tribe != Some(tribe)
                        && by
                            .shape
                            .is_some_and(|shape| shape.kind == BuildingKind::GuardTower)
                })
        })
    });
    if crowded {
        return false;
    }
    if says & 0xf8 != 0 {
        // A boat hut's cell at the water's edge (bit 8) has to be land
        // with water no more than two cells off (`0x44ebe0`); refused,
        // it says no reason.
        if kind == BuildingKind::BoatHut && says & cell::SHORE != 0 {
            let near_water = (-2..=2)
                .flat_map(|dz| (-2..=2).map(move |dx| (dx, dz)))
                .any(|(dx, dz)| !land.is_all_land(cx + dx, cz + dz));
            return land.is_all_land(cx, cz) && near_water;
        }
        return true;
    }
    round(1).all(|(x, z)| land.is_all_land(x, z))
}

/// Whether there is a building of a tribe, or the tribe's reincarnation
/// site, on the square ring of cells so many cells round a cell
/// (`0x44eca0`, `0x44edb0`). A building still being built counts only if
/// it is a medium or a large hut.
fn near_own(world: &World, tribe: Tribe, (cx, cz): (i32, i32), reach: i32) -> bool {
    let ring = (-reach..reach)
        .map(|step| (step + 1, -reach))
        .chain((-reach..reach).map(|step| (reach, step + 1)))
        .chain((-reach..reach).map(|step| (-step - 1, reach)))
        .chain((-reach..reach).map(|step| (-reach, -step - 1)));
    ring.map(|(dx, dz)| (cx + dx, cz + dz))
        .any(|(x, z)| match world.land.taken_by(x, z) {
            Some(by) => world.things.get(by).is_some_and(|by| {
                by.tribe == Some(tribe)
                    && matches!(by.class, ThingClass::Building(_))
                    && by.building.is_some_and(|building| {
                        !building.under_way
                            || matches!(
                                by.class,
                                ThingClass::Building(
                                    BuildingKind::MediumHut | BuildingKind::LargeHut
                                )
                            )
                    })
            }),
            None => world.land.site(x, z) == Some(tribe),
        })
}

/// Lays out a building for a tribe on a cell, given in half cells, and
/// tells the people its player has picked to build it, if it may stand
/// there.
///
/// (The original also sends off whoever is standing about on the spot.
/// Not ported.)
pub fn lay_out(world: &mut World, tribe: Tribe, kind: BuildingKind, facing: u8, at: (u8, u8)) {
    if !may_stand(world, tribe, kind, facing, at) {
        return;
    }
    let shapes = world.shapes.clone();
    let Some(model) = shapes.models.game_model(kind.model(0, 0)) else {
        return;
    };
    let footprint = model.footprints[facing as usize & 3];
    let Some(print) = shapes.footprints.get(footprint as usize) else {
        return;
    };
    let origin = (
        at.0.wrapping_sub(print.origin.0),
        at.1.wrapping_sub(print.origin.1),
    );
    // It stands in the middle of its footprint.
    let pos = WorldPos::new(
        (((origin.0 & 0xfe) as u16) << 8).wrapping_add((print.width as u16) << 8),
        (((origin.1 & 0xfe) as u16) << 8).wrapping_add((print.depth as u16) << 8),
    );
    let Some(thing) = world.things.make(ThingClass::Shape, Some(tribe), pos) else {
        return;
    };
    thing.shape = Some(Shape {
        kind,
        facing,
        footprint,
        origin,
        workers: [None; MOST_WORKERS],
        worker_count: 0,
        stirred: false,
        jolted: false,
        wood: 0,
        building: None,
        deserted: 0,
        wood_search: 0,
        no_wood: false,
        smouldering: 0,
        attackers: 0,
        attacked_for: 0,
        beset: false,
        beset_by_fire: false,
    });
    let shape = thing.id;
    if let Some(site) = thing.shape {
        for (cx, cz, _) in cells(world, &site, cell::COVERED) {
            world.land.take(cx, cz, Some(shape));
        }
        mark_yard(world, &site, true);
        let height = level(world, &site);
        if let Some(thing) = world.things.get_mut(shape) {
            thing.height = height;
        }
    }

    tell(world, tribe, shape);
    look_up(world, pos, LOOKING_UP);
}

/// Tells those of a tribe that its player has picked to build a shape,
/// the oldest first (`0x4ba9b0`). Up to eight buildings can be laid
/// out one after another for the same people: each goes at its place in
/// their queues of orders, the first replacing what they had.
fn tell(world: &mut World, tribe: Tribe, shape: ThingId) {
    let laid_out = world.tribes[tribe.index()].laid_out;
    if laid_out > 7 {
        return;
    }
    let mut told = world.things.turn_order();
    told.reverse();
    told.retain(|&id| {
        world.things.get(id).is_some_and(|thing| {
            thing.selected
                && thing.tribe == Some(tribe)
                && !thing.dormant
                && matches!(thing.class, ThingClass::Person(kind) if people::takes_orders(kind))
        })
    });
    if told.is_empty() {
        return;
    }
    for id in told {
        let Some(thing) = world.things.get_mut(id) else {
            continue;
        };
        if laid_out == 0 {
            // What it was told before is taken away, and it turns to
            // the new order when its turn comes.
            groups::leave(thing, &world.rules, &mut world.random);
            if let Some(person) = thing.person.as_mut() {
                person.give(Order::Build(shape));
                person.new_order = true;
            }
        } else if let Some(person) = thing.person.as_mut() {
            // Else it is told to build this one after those before.
            person.queue(laid_out as usize, Order::Build(shape));
        }
    }
    world.tribes[tribe.index()].laid_out += 1;
}

/// Has everyone standing about within a reach of cells of a place, of
/// any tribe, stop to look up (`0x4e3300`): the cells from `reach`
/// before the place's cell to `reach - 1` after it, row by row along x.
fn look_up(world: &mut World, at: WorldPos, reach: i32) {
    let (cx, cz) = ((at.x >> 9) as i32, (at.z >> 9) as i32);
    for dz in -reach..reach {
        for dx in -reach..reach {
            let cell = (
                (cx + dx).rem_euclid(128) as usize,
                (cz + dz).rem_euclid(128) as usize,
            );
            let there: Vec<ThingId> = world.things.in_cell(cell.0, cell.1).collect();
            for id in there {
                let Some(mut thing) = world.things.get(id).cloned() else {
                    continue;
                };
                let looks = matches!(thing.class, ThingClass::Person(_))
                    && thing.person.is_some_and(|person| person.state.looks_up());
                if looks {
                    people::enter(world, &mut thing, State::LOOKING_UP);
                    world.things.put_back(thing);
                }
            }
        }
    }
}

/// Puts a worker on a shape's list, if it is not there already. Whether
/// it is on it then: a shape takes only so many.
fn join(site: &mut Shape, worker: ThingId) -> bool {
    let most = (site.kind.plan().most_workers as usize).min(MOST_WORKERS);
    let places = &mut site.workers[..most];
    if places.contains(&Some(worker)) {
        return true;
    }
    let Some(free) = places.iter_mut().find(|place| place.is_none()) else {
        return false;
    };
    *free = Some(worker);
    site.worker_count += 1;
    true
}

/// Has a person rest by a place when it has nothing to do: in the
/// middle of the cell, on no spot of its own yet.
fn rest_by(thing: &mut Thing, place: WorldPos) {
    if let Some(person) = thing.person.as_mut() {
        person.rest = people::cell_middle(place);
        person.spot_slot = 0;
        person.spot_sharers = 0;
    }
}

/// Turns a person to an angle there and then.
pub(crate) fn turn_at_once(thing: &mut Thing, angle: i32) {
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

/// Turns a person to a place there and then.
pub(crate) fn turn_to(thing: &mut Thing, place: WorldPos) {
    let (dx, dz) = thing.pos.delta_to(place);
    turn_at_once(thing, bearing(dx, dz) & 0x7ff);
}

/// Sets a person walking at a newly drawn speed. One draw.
pub(crate) fn set_off(world: &mut World, thing: &mut Thing) {
    let ThingClass::Person(kind) = thing.class else {
        return;
    };
    let bloodlust = thing.person.as_ref().is_some_and(|p| p.bloodlust != 0);
    let speed = world
        .rules
        .roll_speed_for(kind, bloodlust, &mut world.random);
    if let Some(motion) = thing.motion.as_mut() {
        motion.speed = speed;
    }
}

/// Whether a builder has got to where it was going. It sets off first,
/// if its going there is new, and looks only every other turn.
fn arrived(world: &mut World, thing: &mut Thing) -> bool {
    if thing.person.is_some_and(|person| person.fresh) {
        if let Some(person) = thing.person.as_mut() {
            person.fresh = false;
        }
        set_off(world, thing);
    }
    thing.age & 1 == 0
        && thing
            .person
            .is_some_and(|person| near(person.goal, thing.pos, THERE))
}

/// A turn of one told to build a shape. Whether it is done with that.
pub(crate) fn work(world: &mut World, thing: &mut Thing, shape: ThingId) -> bool {
    let ThingClass::Person(kind) = thing.class else {
        return true;
    };
    if thing
        .person
        .is_some_and(|person| person.stage == stage::JOINING)
    {
        // Only braves build.
        if kind != PersonKind::Brave {
            return true;
        }
        // Told to build a building that is finished, it is to walk to
        // its yard instead, after this order.
        let finished = world
            .things
            .get(shape)
            .is_some_and(|site| site.building.is_some_and(|record| record.shape.is_none()));
        if finished {
            let yard = building_yard(world, shape);
            if let (Some(person), Some(yard)) = (thing.person.as_mut(), yard)
                && let Some(free) = person.free_place()
            {
                person.queue(free, Order::Walk(yard));
            }
            return true;
        }
        let joined = world.things.get_mut(shape).is_some_and(|site| {
            site.tribe == thing.tribe
                && site.shape.as_mut().is_some_and(|site| join(site, thing.id))
        });
        let rest = world
            .things
            .get(shape)
            .and_then(|site| yard(world, site.shape.as_ref()?));
        let Some(person) = thing.person.as_mut() else {
            return true;
        };
        person.settling = 0;
        person.work = None;
        if joined {
            person.work = Some(shape);
            if let Some(rest) = rest {
                let rest = crate::huts::rest_at(world, rest);
                rest_by(thing, rest);
            }
        }
        // One for whom there is no room is to walk to the shape's yard
        // instead, after this order, which is done (`0x495520`).
        if !joined {
            let yard = crate::fetch::point_of(world, shape);
            if let (Some(person), Some(yard)) = (thing.person.as_mut(), yard)
                && let Some(free) = person.free_place()
            {
                person.queue(free, Order::Walk(yard));
            }
        }
        if let Some(person) = thing.person.as_mut() {
            person.stage = stage::TO_SITE;
            person.entered = true;
        }
        if !joined {
            return true;
        }
    }
    // The shape may be gone.
    let Some((site, at, facing, tribe)) = thing
        .person
        .and_then(|person| world.things.get(person.work?))
        .and_then(|site| Some((site.shape?, site.id, site.angle, site.tribe)))
    else {
        return true;
    };
    // Beginning a stage, it may go into no building, until the stage
    // says otherwise.
    if thing.person.is_some_and(|person| person.entered)
        && let Some(motion) = thing.motion.as_mut()
    {
        motion.entering = Entering::No;
    }
    let next = match thing.person.map(|person| person.stage) {
        Some(stage::TO_SITE) => to_site(world, thing, &site, facing),
        Some(stage::WAITING) => waiting(world, thing, &site),
        Some(stage::CLEARING) => clearing(world, thing, &site),
        Some(stage::SENDING_OFF) => sending_off(world, thing, &site, tribe),
        Some(stage::FETCHING) => fetching(world, thing, &site, at, facing),
        Some(stage::LEVELLING) => levelling(world, thing, &site, at),
        Some(stage::BEGINNING) => beginning(world, thing, &site),
        // Driving off others or scaring off creatures does nothing: back
        // to waiting it is, the same turn (`0x495854`).
        Some(stage::DRIVING_OFF | stage::SCARING_OFF) => Some(stage::WAITING),
        _ => None,
    };
    if let Some(next) = next {
        if let Some(person) = thing.person.as_mut() {
            person.groups = false;
            person.stage = next;
            person.entered = true;
        }
        if let Some(site) = world
            .things
            .get_mut(at)
            .and_then(|site| site.shape.as_mut())
        {
            site.stirred = true;
        }
    }
    false
}

/// Going to the shape: to somewhere about its front, or with wood to its
/// yard. Gives the stage to go on to once there.
fn to_site(world: &mut World, thing: &mut Thing, site: &Shape, facing: i32) -> Option<u8> {
    if thing.person?.entered {
        thing.person.as_mut()?.entered = false;
        // Where it will rest when the work is done: before the shape.
        // If a building stands there, it rests at that building's yard.
        let yard = yard(world, site)?;
        let before = along(yard, (facing + BEFORE) & 0x7ff, BEFORE);
        rest_by(thing, crate::huts::rest_at(world, before));
        let to = if thing.person?.wood != 0 {
            yard
        } else if let Some(building) = site.building {
            // It may go into the building to get there. One that stands
            // on a medium or large hut (bit 1 at `0x49` of the building's
            // row) goes to the front instead, and is no longer taken to
            // be among its cells.
            let (cx, cz) = thing.pos.cell();
            let on_it = world
                .land
                .built(cx as i32, cz as i32)
                .is_some_and(|built| built.building == building);
            let by_front = matches!(site.kind, BuildingKind::MediumHut | BuildingKind::LargeHut);
            let motion = thing.motion.as_mut()?;
            motion.entering = Entering::Building;
            if by_front && on_it {
                motion.among = false;
                people::settle(motion);
                front(world, site)?
            } else {
                yard
            }
        } else {
            about(world, site)?
        };
        people::go_to(world, thing, to);
        turn_to(thing, to);
        let person = thing.person.as_mut()?;
        person.activity = activity::COMING;
        person.fresh = true;
        if !near(thing.pos, to, A_WALK) {
            person.groups = true;
        }
    }
    if thing.person?.activity == activity::COMING && arrived(world, thing) {
        // Wood it carries is laid down there (`0x4d58c0`).
        wood::lay_down(world, thing);
        return Some(stage::WAITING);
    }
    None
}

/// Somewhere about the front of a shape: any way from it, as far as
/// its builders spread out, which is half as far while there is no
/// building yet. One draw.
fn about(world: &mut World, site: &Shape) -> Option<WorldPos> {
    let front = front(world, site)?;
    let angle = (world.random.next() & 0x7ff) as i32;
    let mut spread = site.kind.plan().spread;
    if site.building.is_none() {
        spread >>= 1;
    }
    Some(along(front, angle, spread))
}

/// Sends a person straight to a place, whether or not it finds its way.
pub(crate) fn go_straight(world: &mut World, thing: &mut Thing, to: WorldPos) {
    routes::give_up(&mut world.routes, thing);
    if let (Some(person), Some(motion)) = (thing.person.as_mut(), thing.motion.as_mut()) {
        person.goal = to;
        motion.waypoint = to;
        motion.aim = Aim::Point(to);
        motion.re_aim = true;
    }
}

/// Has a person step back the way it came (`0x4393d0`), for as many
/// turns as its countdown says: on the first it sets off at a newly
/// drawn speed, drops its route and aims the other way, and all along it
/// faces backwards, so that it walks back still facing as it did. At the
/// end it stands, and turns there and then to its heading. Whether it
/// is done.
pub(crate) fn stepped_back(world: &mut World, thing: &mut Thing) -> bool {
    if thing.person.is_some_and(|person| person.fresh) {
        if let Some(person) = thing.person.as_mut() {
            person.fresh = false;
        }
        set_off(world, thing);
        routes::give_up(&mut world.routes, thing);
        if let Some(motion) = thing.motion.as_mut() {
            motion.aim = Aim::Facing((motion.heading + 0x400) & 0x7ff);
            motion.re_aim = true;
        }
    }
    let (Some(person), Some(motion)) = (thing.person.as_mut(), thing.motion.as_mut()) else {
        return false;
    };
    motion.faces_backwards = true;
    person.countdown -= 1;
    if person.countdown != 0 {
        return false;
    }
    motion.speed = 0;
    motion.faces_backwards = false;
    let heading = motion.heading;
    if let Aim::Facing(_) = motion.aim {
        motion.aim = Aim::Facing(heading);
    }
    thing.angle = heading;
    true
}

/// The sound of a builder at work on a building, and its flags (with the
/// work, as chopping's).
const AT_WORK: u16 = 0x14;
const AT_WORK_FLAGS: u16 = 0x10;

/// The sound of a leveller's dig at a corner.
const DIGS: u16 = 2;

/// Has a person stand where it is.
fn stand(thing: &mut Thing) {
    if let Some(motion) = thing.motion.as_mut() {
        motion.speed = 0;
    }
}

/// Where a tribe's player looks at the world from: a way behind what it
/// looks at.
pub(crate) fn the_player(world: &World, tribe: Tribe) -> WorldPos {
    let tribe = world.tribes[tribe.index()];
    along(
        tribe.view,
        (tribe.view_angle + 0x400) & 0x7ff,
        TO_THE_PLAYER,
    )
}

/// Turns a person, as fast as it turns, to its tribe's player: to where
/// the player looks at the world from. One of no tribe turns to the way
/// it faces.
pub(crate) fn face_the_player(world: &mut World, thing: &mut Thing) {
    let way = match thing.tribe {
        Some(tribe) => {
            let player = the_player(world, tribe);
            let (dx, dz) = thing.pos.delta_to(player);
            bearing(dx, dz) & 0x7ff
        }
        None => thing.angle,
    };
    // In a game of several players it faces that way at once, keeping
    // its route (`0x4eed81`).
    if world.several_players {
        thing.angle = way;
        return;
    }
    routes::give_up(&mut world.routes, thing);
    if let Some(motion) = thing.motion.as_mut() {
        people::face(motion, way);
    }
}

/// Whether a slot has anything in its low byte, which is all the original
/// looks at in a few places: to them the things in every 256th slot are
/// not there.
fn seen(id: Option<ThingId>) -> bool {
    id.is_some_and(|id| id.0 as u8 != 0)
}

/// Marks the part of its task a builder is at as new.
fn turn_to_part(thing: &mut Thing, part: u8) {
    if let Some(person) = thing.person.as_mut() {
        person.activity = part;
        person.fresh = true;
    }
}

/// Going to the yard of the shape, by what way there is. Whether it has
/// come within a reach of it, which it looks at only every other turn.
fn to_yard(world: &mut World, thing: &mut Thing, site: &Shape, reach: i32) -> bool {
    match yard(world, site) {
        Some(yard) => to_yard_at(world, thing, yard, reach),
        None => to_nowhere(world, thing),
    }
}

/// The same, for a yard given.
fn to_yard_at(world: &mut World, thing: &mut Thing, yard: WorldPos, reach: i32) -> bool {
    if thing.person.is_some_and(|person| person.fresh) {
        if let Some(person) = thing.person.as_mut() {
            person.fresh = false;
        }
        people::go_to(world, thing, yard);
        turn_to(thing, yard);
        set_off(world, thing);
    }
    thing.age & 1 == 0
        && thing
            .person
            .is_some_and(|person| near(person.goal, thing.pos, reach + 0x38))
}

/// Going nowhere, for a shape with no footprint: it sets off all the
/// same.
fn to_nowhere(world: &mut World, thing: &mut Thing) -> bool {
    if thing.person.is_some_and(|person| person.fresh) {
        if let Some(person) = thing.person.as_mut() {
            person.fresh = false;
        }
        set_off(world, thing);
    }
    thing.age & 1 == 0
        && thing
            .person
            .is_some_and(|person| near(person.goal, thing.pos, THERE))
}

/// Going to the front of the shape: round it from off the yard, straight
/// from the yard. Whether it has got there. On the way it may go into
/// the building.
fn to_front(world: &mut World, thing: &mut Thing, site: &Shape) -> bool {
    match (front(world, site), yard(world, site)) {
        (Some(front), Some(yard)) => to_front_at(world, thing, front, yard, Entering::Building),
        _ => {
            if thing.person.is_some_and(|person| person.fresh)
                && let Some(motion) = thing.motion.as_mut()
            {
                motion.entering = Entering::Building;
            }
            to_nowhere(world, thing)
        }
    }
}

/// The same, for a front and a yard given, and what it may go into on
/// the way.
fn to_front_at(
    world: &mut World,
    thing: &mut Thing,
    front: WorldPos,
    yard: WorldPos,
    entering: Entering,
) -> bool {
    if thing.person.is_some_and(|person| person.fresh) {
        if let Some(person) = thing.person.as_mut() {
            person.fresh = false;
        }
        if let Some(motion) = thing.motion.as_mut() {
            motion.entering = entering;
        }
        if near(yard, thing.pos, ROUND_THE_SHAPE) {
            go_straight(world, thing, front);
        } else {
            people::go_to(world, thing, front);
        }
        turn_to(thing, front);
        set_off(world, thing);
    }
    thing.age & 1 == 0
        && thing
            .person
            .is_some_and(|person| near(person.goal, thing.pos, THERE))
}

/// Waiting for the shape to give it a task: walking to somewhere about
/// the front, standing there a while, and again. Once the building has
/// been begun, one who comes from off it goes by the yard first.
fn waiting(world: &mut World, thing: &mut Thing, site: &Shape) -> Option<u8> {
    if thing.person?.entered {
        let (cx, cz) = thing.pos.cell();
        let on_it = seen(world.land.taken_by(cx as i32, cz as i32));
        if on_it {
            // It may walk out over what is taken.
            thing.motion.as_mut()?.entering = Entering::Building;
        }
        let person = thing.person.as_mut()?;
        person.entered = false;
        person.settling = 1;
        person.activity = if seen(site.building) && !on_it {
            activity::TO_YARD_FROM_AFAR
        } else {
            activity::ABOUT
        };
        person.fresh = true;
    }
    match thing.person?.activity {
        activity::TO_YARD_FROM_AFAR => {
            if to_yard(world, thing, site, 0x400) {
                turn_to_part(thing, activity::TO_YARD);
            }
        }
        activity::TO_YARD => {
            thing.person.as_mut()?.settling = 0;
            if to_yard(world, thing, site, 0x38) {
                turn_to_part(thing, activity::TO_FRONT);
            }
        }
        activity::TO_FRONT => {
            thing.person.as_mut()?.settling = 0;
            if to_front(world, thing, site) {
                turn_to_part(thing, activity::ABOUT);
            }
        }
        activity::ABOUT => {
            thing.person.as_mut()?.settling = 0;
            if thing.person?.fresh {
                let to = about(world, site)?;
                go_straight(world, thing, to);
                turn_to(thing, to);
            }
            if arrived(world, thing) {
                turn_to_part(thing, activity::STANDING);
            }
        }
        activity::STANDING => {
            if thing.person?.fresh {
                thing.person.as_mut()?.fresh = false;
                if site.building.is_some() {
                    // It looks on at the building from where it stands.
                    // (The original turns it by a bearing cut down to its
                    // low byte, and has it move as one at work.)
                    if let Some(front) = front(world, site) {
                        let (dx, dz) = thing.pos.delta_to(front);
                        turn_at_once(thing, bearing(dx, dz) & 0xff);
                    }
                    stand(thing);
                    // It is heard at work (`0x495ad1`).
                    crate::sounds::with_flags(world, thing.pos, AT_WORK, AT_WORK_FLAGS);
                    thing.person.as_mut()?.countdown = (world.random.next() & 0xf) as i16 + 0x10;
                } else {
                    stand(thing);
                    thing.person.as_mut()?.countdown = (world.random.next() & 7) as i16 + 8;
                    face_the_player(world, thing);
                }
            }
            let person = thing.person.as_mut()?;
            person.settling = person.settling.saturating_sub(1);
            person.countdown -= 1;
            if person.countdown == 0 {
                person.settling = 0;
                turn_to_part(thing, activity::ABOUT);
            }
        }
        _ => {}
    }
    None
}

/// What a shape finds wanting when it shares the work out.
#[derive(Debug, Default)]
struct Wants {
    /// More wood, before the building can be begun.
    wood: bool,
    /// The ground under it is not level.
    levelling: bool,
    /// Scenery stands where it is to stand.
    clearing: bool,
    /// Some of that scenery is trees.
    trees: bool,
    /// People of its own tribe who do not work on it stand there.
    own: bool,
    /// People of other tribes stand there.
    others: bool,
    /// Creatures stand there.
    creatures: bool,
    /// Its own workers stand there.
    workers: bool,
}

impl Wants {
    fn nothing(&self) -> bool {
        !(self.wood
            || self.levelling
            || self.clearing
            || self.own
            || self.others
            || self.creatures
            || self.workers)
    }
}

/// Looks over a shape for what is wanting.
fn wants(world: &World, thing: &Thing, site: &Shape, workers: &[ThingId]) -> Wants {
    let mut wants = Wants {
        wood: site.wood < site.kind.plan().wood_to_begin,
        ..Wants::default()
    };
    // The ground is level when every corner the footprint names is
    // within one of the height the shape was laid out at. (What stands
    // in the water has its corners out there brought down to the sea.)
    wants.levelling = cells(world, site, cell::LEVELLED)
        .into_iter()
        .any(|(cx, cz, says)| {
            let level = if site.kind == BuildingKind::BoatHut && says & cell::WATER != 0 {
                0
            } else {
                thing.height as i32
            };
            (level - world.land.height(cx, cz) as i32).abs() > 1
        });
    for (cx, cz, _) in cells(world, site, cell::COVERED) {
        for id in world.things.in_cell(cx as usize, cz as usize) {
            let Some(other) = world.things.get(id) else {
                continue;
            };
            match other.class {
                ThingClass::Scenery(kind) => {
                    wants.clearing = true;
                    wants.trees |= matches!(kind, SceneryKind::Tree(_));
                }
                ThingClass::Creature(_) => wants.creatures = true,
                ThingClass::Person(_) if other.tribe != thing.tribe => wants.others = true,
                ThingClass::Person(_) if workers.contains(&id) => wants.workers = true,
                ThingClass::Person(_) => wants.own = true,
                _ => {}
            }
        }
    }
    wants
}

/// Puts a builder to a stage of the work.
fn put_to(world: &mut World, worker: ThingId, stage: u8) {
    if let Some(person) = world
        .things
        .get_mut(worker)
        .and_then(|worker| worker.person.as_mut())
    {
        person.stage = stage;
        person.entered = true;
    }
}

/// Strikes off the shape's workers whoever has gone, or turned to
/// something else. Gives those left, how many are at each stage, and
/// the free ones: of those waiting, the ones who have only just begun to
/// are counted apart (as at stage 0), and the rest are free.
fn roll_call(
    world: &World,
    thing: &Thing,
    site: &mut Shape,
) -> (Vec<ThingId>, [usize; 10], Vec<ThingId>) {
    for place in site.workers.iter_mut() {
        let Some(worker) = *place else {
            continue;
        };
        let works = world.things.get(worker).is_some_and(|worker| {
            !worker.dormant
                && worker.tribe == thing.tribe
                && worker.person.is_some_and(|person| {
                    person.state == State::UNDER_ORDERS && person.work == Some(thing.id)
                })
        });
        if !works {
            *place = None;
            site.worker_count -= 1;
        }
    }
    let workers: Vec<ThingId> = site.workers.iter().flatten().copied().collect();
    let mut at = [0usize; 10];
    let mut free = Vec::new();
    for &worker in &workers {
        let Some(person) = world.things.get(worker).and_then(|worker| worker.person) else {
            continue;
        };
        if person.stage != stage::WAITING {
            if let Some(count) = at.get_mut(person.stage as usize) {
                *count += 1;
            }
        } else if person.settling != 0 {
            at[0] += 1;
        } else {
            at[stage::WAITING as usize] += 1;
            free.push(worker);
        }
    }
    (workers, at, free)
}

/// A turn of the shape of a building that has been begun. Every 16th
/// turn it sends free workers for the wood still wanting, up to half of
/// them fetching at once; when none is wanting, it has everyone get off
/// the building, and once all stand ready it is done with: the shape
/// goes, and the building is left to itself.
///
/// Once its building has burned, it sends nobody for wood until its
/// count at [`Shape::smouldering`] has run down: by one every turn down
/// to 1, and the last on a 16th turn with workers. While the building
/// burns, every 16th turn its workers flee: one standing on the cells
/// of a building or shape runs off as one stung, and any other goes back
/// to its kind's default state, unless past saving; it then counts as
/// having no workers.
///
/// (With the count run out, the marks on its cells soon fade,
/// `0x40afd0`: not ported. Nor is what it does with fewer workers than
/// the model's fewest, which is one for every building.)
fn building_shape_turn(world: &mut World, thing: &Thing, mut site: Shape) {
    let (mut workers, at, free) = roll_call(world, thing, &mut site);
    let wanting = world.rules.wood_for(site.kind) as i32 - site.wood as i32;
    if site.smouldering >= 2 {
        site.smouldering -= 1;
    }
    let burning = site
        .building
        .and_then(|building| world.things.get(building)?.building)
        .is_some_and(|record| record.burning.is_some());
    if !workers.is_empty() && thing.age % SHARING == 0 && burning {
        for &worker in &workers {
            flee(world, worker);
        }
        workers.clear();
    }
    let mut done = workers.is_empty();
    if !workers.is_empty() && thing.age % SHARING == 0 {
        if site.smouldering != 0 {
            site.smouldering -= 1;
        }
        if site.smouldering != 0 {
        } else if wanting >= 1 {
            let half = (workers.len() / 2).max(1) as i32;
            let sent = (half - at[stage::FETCHING as usize] as i32).min(wanting);
            for &worker in free.iter().take(sent.max(0) as usize) {
                put_to(world, worker, stage::FETCHING);
            }
        } else {
            done = true;
        }
    }
    if done && wanting <= 0 {
        let mut all_ready = true;
        for &worker in &workers {
            let Some(person) = world.things.get(worker).and_then(|worker| worker.person) else {
                continue;
            };
            if person.stage == stage::TO_SITE {
                continue;
            }
            if person.stage != stage::BEGINNING {
                put_to(world, worker, stage::BEGINNING);
                all_ready = false;
            } else if person.activity != begin::READY {
                all_ready = false;
            }
        }
        if all_ready {
            if let Some(record) = site
                .building
                .and_then(|building| world.things.get_mut(building))
                .and_then(|building| building.building.as_mut())
            {
                record.shape = None;
            }
            // A shape that goes drops the search for wood at its yard,
            // and the yard is free (`0x4ba410`).
            if let Some(yard) = yard(world, &site) {
                wood::end_search_for(world, Quarter::of(yard));
            }
            mark_yard(world, &site, false);
            world.things.remove(thing.id);
            return;
        }
    }
    if let Some(shape) = world.things.get_mut(thing.id) {
        shape.shape = Some(site);
    }
}

/// A worker flees the burning building it works on: off the cells of a
/// building or shape it runs off as one stung; elsewhere it settles and
/// goes back to its kind's default state. One past saving stays as it
/// is.
fn flee(world: &mut World, worker: ThingId) {
    let Some(mut thing) = world.things.get(worker).cloned() else {
        return;
    };
    let (ThingClass::Person(kind), Some(person)) = (thing.class, thing.person) else {
        return;
    };
    let (cx, cz) = thing.pos.cell();
    let state = if world.land.taken_by(cx as i32, cz as i32).is_some() {
        State::STUNG
    } else {
        if let Some(motion) = thing.motion.as_mut() {
            crate::people::settle(motion);
        }
        crate::people::default_state(world, kind)
    };
    if !crate::people::past_saving(person.state) {
        crate::people::enter(world, &mut thing, state);
    }
    world.things.put_back(thing);
}

/// A turn of the shape of a building that has not been begun: it sees to
/// who works on it still, and every so often shares the work out among
/// those waiting for some.
pub(crate) fn shape_turn(world: &mut World, id: ThingId) {
    // It forgets those who came for it first (`0x4b81e0`).
    if let Some(thing) = world.things.get_mut(id) {
        crate::siege::forget(thing);
    }
    let Some(thing) = world.things.get(id).cloned() else {
        return;
    };
    let Some(mut site) = thing.shape else {
        return;
    };
    // Jolted, a shape not yet begun is taken away if a cell of it is no
    // longer fit to be built over; one with a building only forgets it.
    if std::mem::take(&mut site.jolted)
        && site.building.is_none()
        && !still_fits(world, id, &thing, &site)
    {
        take_away(world, id, &site);
        return;
    }
    if site.building.is_some() {
        return building_shape_turn(world, &thing, site);
    }
    let (workers, mut at, free) = roll_call(world, &thing, &mut site);

    let beginning = at[stage::BEGINNING as usize];
    if !workers.is_empty()
        && thing.age % SHARING == 0
        && (site.stirred || !free.is_empty() || workers.len() <= beginning + free.len())
    {
        site.stirred = false;
        let wants = wants(world, &thing, &site, &workers);
        let ready = workers.iter().any(|&worker| {
            world
                .things
                .get(worker)
                .and_then(|worker| worker.person)
                .is_some_and(|person| {
                    person.stage == stage::BEGINNING && person.activity == activity::READY
                })
        });
        if wants.nothing() && ready {
            site.building = found(world, &thing, &site);
            // Everyone goes back to waiting for a task, by the yard.
            for &worker in &workers {
                if let Some(person) = world
                    .things
                    .get_mut(worker)
                    .and_then(|worker| worker.person.as_mut())
                {
                    person.stage = stage::WAITING;
                    person.entered = true;
                    person.activity = activity::BREATH;
                    person.fresh = true;
                }
            }
        } else {
            let plan = site.kind.plan();
            let levellers = plan.levellers as usize;
            // The tasks in the order they are seen to, each with how
            // many may be at it at once.
            let tasks = [
                (wants.wood, stage::FETCHING, 1),
                (wants.levelling, stage::LEVELLING, levellers),
                (
                    wants.clearing,
                    stage::CLEARING,
                    if wants.trees { levellers >> 1 } else { 1 },
                ),
                (wants.own, stage::SENDING_OFF, 1),
                (wants.others, stage::DRIVING_OFF, 1),
                (wants.creatures, stage::SCARING_OFF, 1),
            ];
            let all_beginning = beginning == workers.len() && !wants.workers;
            let mut free = free.into_iter();
            let mut left = free.len();
            for (wanted, stage, most) in tasks {
                for _ in 0..most {
                    if left == 0 {
                        break;
                    }
                    if wanted && at[stage as usize] < most {
                        left -= 1;
                        at[stage as usize] += 1;
                        if let Some(worker) = free.next() {
                            put_to(world, worker, stage);
                        }
                    }
                }
            }
            // With nothing else left to do but some of them standing
            // where the building is to stand, they all set about
            // beginning it, which starts with getting out of the way.
            if beginning + left == workers.len() && wants.workers {
                for &worker in &workers {
                    let stage = world
                        .things
                        .get(worker)
                        .and_then(|worker| worker.person)
                        .map(|person| person.stage);
                    if stage != Some(stage::BEGINNING) {
                        put_to(world, worker, stage::BEGINNING);
                    }
                }
            }
            if all_beginning {
                put_to(world, workers[0], stage::WAITING);
            }
        }
    }

    // A shape that nobody works on is given up in the end.
    let mut given_up = false;
    if workers.is_empty() && thing.age % LOOKING == 0 {
        site.deserted += 1;
        given_up = site.deserted >= DESERTED;
    }
    if given_up {
        take_away(world, id, &site);
    } else if let Some(thing) = world.things.get_mut(id) {
        thing.shape = Some(site);
    }
}

/// Gives up the shape on a cell, given in half cells, as a player may:
/// those on its list stop to look up (`0x4ba940`) and it is taken away
/// (see [`take_away_at`]). Any player may give up any tribe's shape.
pub fn give_up(world: &mut World, at: (u8, u8)) {
    let Some(id) = world.land.taken_by((at.0 >> 1) as i32, (at.1 >> 1) as i32) else {
        return;
    };
    let Some(site) = world.things.get(id).and_then(|thing| thing.shape) else {
        return;
    };
    for worker in site.workers.into_iter().flatten() {
        let Some(mut thing) = world.things.get(worker).cloned() else {
            continue;
        };
        if matches!(thing.class, ThingClass::Person(_)) {
            people::enter(world, &mut thing, State::LOOKING_UP);
            world.things.put_back(thing);
        }
    }
    take_away(world, id, &site);
}

/// Takes away the shape on a cell, given in half cells, and nothing more
/// (`0x4b9190`, way 3): those working on it find it gone.
pub(crate) fn take_away_at(world: &mut World, at: (u8, u8)) {
    let Some(id) = world.land.taken_by((at.0 >> 1) as i32, (at.1 >> 1) as i32) else {
        return;
    };
    if let Some(site) = world.things.get(id).and_then(|thing| thing.shape) {
        take_away(world, id, &site);
    }
}

/// The steepness a burnt or broken building leaves its cells held at.
const PINNED: u8 = 0x7f;

/// Holds the cells whose corners a shape levels, as it is about to go
/// with its building, steep (`0x40b230`): as the land is next set up they
/// pass for land about, even where it has sunk. They are let cool again
/// after a long while, as a spell's are.
pub(crate) fn pin(world: &mut World, site: &Shape) {
    for (cx, cz, _) in cells(world, site, cell::LEVELLED) {
        world.land.hold_steepness(cx, cz, PINNED);
    }
    // They are left to cool, much later (`0x4509d0`, kind 1).
    let Some(print) = world.shapes.footprints.get(site.footprint as usize) else {
        return;
    };
    let reach = ((print.depth as i32 + 1) / 2 + 1).max((print.width as i32 + 1) / 2 + 1);
    let held: Vec<(u8, u8)> = footprint_cells(world, site.footprint, site.origin, 0xff)
        .into_iter()
        .map(|(cx, cz, _)| ((cx * 2) as u8, (cz * 2) as u8))
        .collect();
    world.land.cool_cells_later(site.origin, held, reach);
}

/// Takes a shape away (`0x4ef180`): the search for wood at its yard is
/// dropped (`0x4ba410`) and its cells are free again.
pub(crate) fn take_away(world: &mut World, id: ThingId, site: &Shape) {
    if let Some(yard) = yard(world, site) {
        wood::end_search_for(world, Quarter::of(yard));
    }
    world.things.remove(id);
    mark_yard(world, site, false);
    for (cx, cz, _) in cells(world, site, cell::COVERED) {
        world.land.take(cx, cz, None);
    }
}

/// Counts a builder's wait down, having it stand first if the wait is
/// new. Whether it is over.
fn waited(thing: &mut Thing) -> bool {
    if thing.person.is_some_and(|person| person.fresh) {
        if let Some(person) = thing.person.as_mut() {
            person.fresh = false;
        }
        stand(thing);
    }
    let Some(person) = thing.person.as_mut() else {
        return false;
    };
    person.countdown -= 1;
    person.countdown == 0
}

/// The same, for one who looks about as it waits: every so often it
/// turns some other way. One draw then.
fn rested(world: &mut World, thing: &mut Thing) -> bool {
    if thing.person.is_some_and(|person| person.fresh) {
        if let Some(person) = thing.person.as_mut() {
            person.fresh = false;
        }
        stand(thing);
    }
    if thing.age % LOOKS_ABOUT == 0 {
        let angle = (world.random.next() & 0x7ff) as i32;
        routes::give_up(&mut world.routes, thing);
        if let Some(motion) = thing.motion.as_mut() {
            people::face(motion, angle);
        }
    }
    let Some(person) = thing.person.as_mut() else {
        return false;
    };
    person.countdown -= 1;
    person.countdown == 0
}

/// Begins the building of a shape: the building is made where the
/// shape is, to be built up as wood is brought. (The original makes it
/// as a building under way, which it then is for as long as it lacks
/// wood; here it is whole from the start.)
fn found(world: &mut World, shape: &Thing, site: &Shape) -> Option<ThingId> {
    let tribe = shape.tribe.map_or(0, Tribe::index);
    // A hut is one of a few looks.
    let look = if site.kind.is_hut() {
        (world.random.next() % pop_world::building::HUT_LOOKS) as u8
    } else {
        0
    };
    let shapes = world.shapes.clone();
    // It is put by the cell the shape was laid out on, which is not
    // always the one the shape stands in the middle of.
    let placed = shapes
        .footprints
        .get(site.footprint as usize)
        .map_or(shape.pos, |print| {
            WorldPos::new(
                (site.origin.0.wrapping_add(print.origin.0) as u16) << 8,
                (site.origin.1.wrapping_add(print.origin.1) as u16) << 8,
            )
        });
    // It faces the way the shape was laid out (the shape itself is left
    // at angle 0).
    let angle = (site.facing as i32 & 3) << 9;
    let pos = shapes
        .position(site.kind, tribe, look, placed, angle)
        .unwrap_or(placed);
    let building = world
        .things
        .make(ThingClass::Building(site.kind), shape.tribe, pos)?;
    building.look = look;
    building.angle = angle;
    building.height = shape.height;
    building.building = Some(Building::begun(
        WorldPos::new(placed.x & 0xfe00, placed.z & 0xfe00),
        Some(shape.id),
    ));
    let id = building.id;
    // From now on the cells are the building's, and only those who may
    // go into it walk there.
    let built = Built {
        building: id,
        tribe: shape.tribe,
        under_way: true,
    };
    for (cx, cz, _) in cells(world, site, cell::COVERED) {
        world.land.set_built(cx, cz, Some(built));
        world.land.mark_standing(cx, cz, true);
    }
    settle(world, id);
    Some(id)
}

/// A building made standing, out of nothing, by the debug packet
/// (`0x4ed8a0` with type 2, set up at `0x402ec0` and `0x403610` with
/// nothing handed to it): it draws its look as one a shape makes, stands
/// where a level's would by the point it is made at, facing angle 0, and
/// is finished (state 2). A medium or large hut gets an add-on as one
/// that grows into it does. Its cells and the ground under it are set on
/// its first turn (flag `0x8000000`).
pub(crate) fn made(
    world: &mut World,
    tribe: Tribe,
    kind: BuildingKind,
    at: WorldPos,
) -> Option<ThingId> {
    let look = if kind.is_hut() {
        (world.random.next() % pop_world::building::HUT_LOOKS) as u8
    } else {
        0
    };
    let corner = WorldPos::new(at.x & 0xfe00, at.z & 0xfe00);
    let pos = world
        .shapes
        .position(kind, tribe.index(), look, at, 0)
        .unwrap_or(at);
    let height = world.land.height_at(pos);
    let Some(building) = world
        .things
        .make(ThingClass::Building(kind), Some(tribe), pos)
    else {
        return None;
    };
    building.look = look;
    building.height = height;
    building.building = Some(Building {
        under_way: false,
        progress: 4,
        ground_unset: true,
        ..Building::begun(corner, None)
    });
    let id = building.id;
    if matches!(kind, BuildingKind::MediumHut | BuildingKind::LargeHut) {
        give_add_on(world, id, at);
    }
    // Finished as it goes into state 2 (`0x4049d0`), a hut gets its head
    // start, and the land about it is to be set up.
    head_start(world, id);
    to_be_set_up(world, id);
    Some(id)
}

/// A building made with a record handed to it, as the island of Atlantis
/// brings one up again (`0x4ed8a0` with type 2, `0x403610`): it draws its
/// look and stands as one made out of nothing does, then faces the way
/// given (0 to 3), sets its cells and its ground at once, and is not
/// finished; a medium or large hut may get an add-on. Then it has its
/// shape again (`0x498140`), holding all the wood it takes but some.
pub(crate) fn raised(
    world: &mut World,
    tribe: Tribe,
    kind: BuildingKind,
    at: WorldPos,
    facing: u8,
) -> Option<ThingId> {
    let look = if kind.is_hut() {
        (world.random.next() % pop_world::building::HUT_LOOKS) as u8
    } else {
        0
    };
    let corner = WorldPos::new(at.x & 0xfe00, at.z & 0xfe00);
    let angle = (facing as i32 & 3) << 9;
    let pos = world
        .shapes
        .position(kind, tribe.index(), look, at, angle)
        .unwrap_or(at);
    let height = world.land.height_at(pos);
    let building = world
        .things
        .make(ThingClass::Building(kind), Some(tribe), pos)?;
    building.look = look;
    building.angle = angle;
    building.height = height;
    building.building = Some(Building {
        under_way: false,
        progress: 1,
        ground_unset: true,
        ..Building::begun(corner, None)
    });
    let id = building.id;
    set_ground(world, id);
    if matches!(kind, BuildingKind::MediumHut | BuildingKind::LargeHut) {
        give_add_on(world, id, at);
    }
    // Its shape is short of some of its wood (`0x4ba2c0`).
    if let Some(shape) = reshape(world, id) {
        let short = world
            .rules
            .raised_short
            .get(kind.number() as usize)
            .copied()
            .unwrap_or(0);
        add_wood(world, shape, -short);
    }
    Some(id)
}

/// A building made without its ground set sets it on its first turn
/// (`0x403280`): its cells become its own (`0x403a00`), and the ground
/// under it is levelled (`0x403f00`).
pub(crate) fn set_ground(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    let tribe = thing.tribe;
    let Some(record) = thing.building.as_mut().filter(|record| record.ground_unset) else {
        return;
    };
    record.ground_unset = false;
    let (ThingClass::Building(kind), look, angle, corner) =
        (thing.class, thing.look, thing.angle, record.corner)
    else {
        return;
    };
    if let Some(site) = shape_of(world, kind, tribe, look, corner, angle) {
        let built = Built {
            building: id,
            tribe,
            under_way: false,
        };
        for (cx, cz, _) in cells(world, &site, cell::COVERED) {
            world.land.set_built(cx, cz, Some(built));
            world.land.mark_standing(cx, cz, true);
        }
    }
    level_footing(world, id);
}

/// Adds wood to a shape, and has its building, if it has one, show
/// how much of its wood is there: a quarter at a time, and finished
/// once it has all it takes (`0x4ba2c0`). Short of that, whether it
/// shows another stage now, or has no wood left.
pub(crate) fn add_wood(world: &mut World, at: ThingId, wood: i16) -> bool {
    let Some(shape) = world
        .things
        .get_mut(at)
        .and_then(|site| site.shape.as_mut())
    else {
        return false;
    };
    shape.wood += wood;
    let (kind, so_far, building) = (shape.kind, shape.wood, shape.building);
    let Some(building) = building else {
        return false;
    };
    let all = world.rules.wood_for(kind) as i32;
    let so_far = so_far as i32;
    if so_far >= all {
        finish(world, building);
        return false;
    }
    let Some(record) = world
        .things
        .get_mut(building)
        .and_then(|building| building.building.as_mut())
    else {
        return false;
    };
    let before = record.progress;
    record.progress = if so_far >= 1 {
        ((so_far * 4 - 1) / (all - 1).max(1)).clamp(0, 3) as u8
    } else {
        0
    };
    // Wood brought makes it nobody's that burned it.
    if wood >= 1 {
        record.burned_by = None;
    }
    so_far < 1 || record.progress != before
}

/// The sound of a boat hut finished.
const BOAT_HUT_FINISHED: u16 = 0xd7;

/// A building has all it takes: it is finished, and none but those who
/// may go into a finished building walk into it.
fn finish(world: &mut World, id: ThingId) {
    head_start(world, id);
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    let Some(record) = thing.building.as_mut() else {
        return;
    };
    record.under_way = false;
    record.progress = 4;
    let tribe = thing.tribe;
    // A boat hut that does not stand open to the sea digs its way out.
    let (kind, look, at, corner, angle) = (
        thing.class,
        thing.look,
        thing.pos,
        record.corner,
        thing.angle,
    );
    if kind == ThingClass::Building(BuildingKind::BoatHut) {
        if let Some(hut) = shape_of(world, BuildingKind::BoatHut, tribe, look, corner, angle)
            && !open_to_sea(world, &hut)
        {
            effects::channel(world, tribe, at);
        }
        // It is heard as it is finished (`0x4049d0`).
        crate::sounds::at(world, at, BOAT_HUT_FINISHED);
    }
    let Some(record) = world.things.get(id).and_then(|thing| thing.building) else {
        return;
    };
    let Some(shape) = record
        .shape
        .and_then(|shape| world.things.get(shape))
        .and_then(|shape| shape.shape)
    else {
        return;
    };
    let built = Built {
        building: id,
        tribe,
        under_way: false,
    };
    for (cx, cz, _) in cells(world, &shape, cell::COVERED) {
        world.land.set_built(cx, cz, Some(built));
        world.land.mark_standing(cx, cz, true);
    }
    to_be_set_up(world, id);
    // No more wood is wanted at its yard.
    let ended =
        building_yard(world, id).is_some_and(|yard| wood::end_search_for(world, Quarter::of(yard)));
    if ended
        && let Some(record) = world
            .things
            .get_mut(id)
            .and_then(|thing| thing.building.as_mut())
    {
        record.wood_search = pop_world::wood::NO_SEARCH;
    }
}

/// The way out to sea from a boat hut (`0x40b860`): from each cell of
/// its footprint that is to stand in the water, that cell's corner and
/// the next five out the way it faces, with the points either side of
/// each, in that order.
fn way_to_sea(world: &World, hut: &Shape) -> Vec<(i32, i32)> {
    let step = |way: u8| [(0, 1), (1, 0), (0, -1), (-1, 0)][way as usize & 3];
    let (out, left, right) = (
        step(hut.facing),
        step(hut.facing.wrapping_add(1)),
        step(hut.facing.wrapping_sub(1)),
    );
    let mut points = Vec::new();
    for (cx, cz, _) in cells(world, hut, cell::WATER) {
        let (mut x, mut z) = (cx, cz);
        for _ in 0..CHANNEL_LENGTH {
            points.extend([(x, z), (x + left.0, z + left.1), (x + right.0, z + right.1)]);
            (x, z) = (x + out.0, z + out.1);
        }
    }
    points
}

/// How many points out from the hut the way to sea is looked at.
const CHANNEL_LENGTH: usize = 6;
/// A channel digs out to this far beyond its reach, behind the front of
/// the hut, and lowers a point by this much a turn.
const CHANNEL_BEHIND: i32 = 0x300;
const CHANNEL_DIG: i16 = 8;
/// How much further it reaches every turn than the turn before.
const CHANNEL_GROWTH: i16 = 0x60;

/// Whether nothing on the way out to sea from a boat hut is above sea
/// level.
fn open_to_sea(world: &World, hut: &Shape) -> bool {
    way_to_sea(world, hut)
        .iter()
        .all(|&(x, z)| world.land.height(x, z) == 0)
}

/// A turn of the digging of a boat hut's way out to sea (`0x515710`).
/// It works for the finished building whose cell it is in, and goes
/// when there is none. Every turn the points on the way out that are
/// within its reach of a place behind the front of the hut are dug a
/// step nearer sea level, with none lifted for standing inland; and the
/// reach grows, by more each turn. Once the way is open the land round
/// its end is set up and the effect goes.
pub(crate) fn dig_channel(world: &mut World, id: ThingId) {
    let Some(channel) = world.things.get(id) else {
        return;
    };
    let Some(pop_world::Effect::Channel { reach, .. }) = channel.effect else {
        return;
    };
    let (cx, cz) = ((channel.pos.x >> 9) as i32, (channel.pos.z >> 9) as i32);
    let hut = world
        .land
        .taken_by(cx, cz)
        .and_then(|building| world.things.get(building))
        .filter(|thing| {
            matches!(thing.class, ThingClass::Building(_))
                && thing.building.is_some_and(|building| !building.under_way)
        });
    let Some(hut) = hut else {
        world.things.remove(id);
        return;
    };
    let (own, angle, tribe, look) = (hut.id, hut.angle, hut.tribe, hut.look);
    let ThingClass::Building(kind) = hut.class else {
        return;
    };
    let Some(record) = hut.building else {
        return;
    };
    let index = tribe.map_or(0, Tribe::index);
    let Some((front, _)) =
        world
            .shapes
            .front_and_yard(kind, index, look, record.corner, angle)
    else {
        return;
    };
    let middle = along(front, angle, -CHANNEL_BEHIND);
    let Some(shape) = shape_of(world, kind, tribe, look, record.corner, angle) else {
        return;
    };
    // Another building beside the way leaves the land as dug, not set up.
    let step = |way: u8| [(0, 1), (1, 0), (0, -1), (-1, 0)][way as usize & 3];
    let (left, right) = (
        step(shape.facing.wrapping_add(1)),
        step(shape.facing.wrapping_sub(1)),
    );
    let other = |x: i32, z: i32| world.land.taken_by(x, z).is_some_and(|by| by != own);
    let crowded = cells(world, &shape, cell::WATER).iter().any(|&(x, z, _)| {
        (1..=3).any(|n| other(x + n * left.0, z + n * left.1) || other(x + n * right.0, z + n * right.1))
    });
    let points = way_to_sea(world, &shape);
    let reach = reach as i32 + CHANNEL_BEHIND;
    for (x, z) in points {
        let apart = |to: i32, from: u16| (to as u16).wrapping_sub(from) as i16 as i32;
        let (dx, dz) = (apart(x << 9, middle.x), apart(z << 9, middle.z));
        if dx * dx + dz * dz <= reach * reach {
            world.land.hold_lifts();
            let (changed, _) = if crowded {
                world.land.dig_alone(x, z, 0, CHANNEL_DIG)
            } else {
                world.land.dig(x, z, 0, CHANNEL_DIG)
            };
            if changed && !crowded {
                effects::shake(world, x, z);
            }
        }
    }
    if let Some(pop_world::Effect::Channel { reach, widening }) =
        world.things.get_mut(id).and_then(|thing| thing.effect.as_mut())
    {
        *reach += *widening;
        *widening += CHANNEL_GROWTH;
    }
    if open_to_sea(world, &shape) {
        // About the cell the hut was placed by.
        let (x, z) = ((record.corner.x >> 9) as i32, (record.corner.z >> 9) as i32);
        let reach = world
            .shapes
            .footprints
            .get(shape.footprint as usize)
            .map_or(0, |print| print.width.max(print.depth) as i32)
            + 1;
        world.land.set_up_around(x, z, reach);
        // (With another building beside the way, that building is told
        // the land changed instead: not ported.)
        if !crowded {
            effects::shake_within(world, x, z, reach);
        }
        world.things.remove(id);
    }
}

/// How far from where it should be a point under a building may be for
/// the building to bring it back, and how much it brings it back at a go
/// (`0x46` and `0x44` of the row; the same for every building that is
/// built).
const KEPT_WITHIN: i32 = 200;
const KEEPING_STEP: i16 = 2;
/// Turns a building leaves its points at sea level be once their count
/// has changed.
const UNSETTLED_FOR: u8 = 8;

/// A building whose ground has been shaken sees to it on every fourth
/// turn of its age (`0x408080`, from its turn at `0x403280`). Its
/// height becomes the average of the points of the cells it keeps level
/// (at least 1; a boat hut keeps its own), and each of those points
/// that is not at that height (a boat hut's in the water: at sea level)
/// is brought a step nearer to it, as a builder's dig is. While the
/// count of points at sea level or below changes, those are left be for
/// a few turns. Once all are where they should be it is no longer
/// shaken; a boat hut then, or every 32nd turn while it is still at
/// work, digs its way out to sea again if that is no longer open.
/// More than 20 32nds of the points under water, or a point found more
/// than [`KEPT_WITHIN`] off before it is reached, bring the building
/// down (state 3, [`crate::downfall`]).
pub(crate) fn keep_ground(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let (ThingClass::Building(kind), Some(record)) = (thing.class, thing.building) else {
        return;
    };
    if !record.shaken || thing.age & 3 != 0 || record.coming_down.is_some() {
        return;
    }
    let (age, tribe, look, angle, at) = (thing.age, thing.tribe, thing.look, thing.angle, thing.pos);
    let Some(site) = shape_of(world, kind, tribe, look, record.corner, angle) else {
        return;
    };
    let levelled = cells(world, &site, cell::LEVELLED);
    let heights: Vec<i32> = levelled
        .iter()
        .map(|&(x, z, _)| world.land.height(x, z) as i32)
        .collect();
    let low = heights.iter().filter(|&&height| height <= 0).count() as u16;
    let boat = kind == BuildingKind::BoatHut;
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    if !boat && !heights.is_empty() {
        thing.height = (heights.iter().sum::<i32>() / heights.len() as i32).max(1) as i16;
    }
    let height = thing.height as i32;
    let Some(record) = thing.building.as_mut() else {
        return;
    };
    if record.low_points != low {
        record.unsettled = UNSETTLED_FOR;
        record.low_points = low;
    }
    if record.unsettled >= 2 {
        record.unsettled -= 1;
    }
    let unsettled = record.unsettled;
    if low as usize > (levelled.len() * 20) >> 5 {
        crate::downfall::come_down(world, id, crate::downfall::UNDER_WATER);
        return;
    }
    let mut uneven = false;
    for &(x, z, says) in &levelled {
        let target = if boat && says & cell::WATER != 0 { 0 } else { height };
        let now = world.land.height(x, z) as i32;
        if now == target {
            continue;
        }
        uneven = true;
        if (now - target).abs() > KEPT_WITHIN {
            crate::downfall::come_down(world, id, crate::downfall::OFF_ITS_GROUND);
            return;
        }
        if unsettled <= 1 || now != 0 {
            let (changed, _) = world.land.dig(x, z, target as i16, KEEPING_STEP);
            if changed {
                effects::shake(world, x, z);
            }
        }
    }
    if uneven {
        if boat && age & 0x1f == 0 {
            dig_out_if_shut(world, &site, tribe, at);
        }
        return;
    }
    for &(x, z, _) in &levelled {
        world.land.mark_moved_under(x, z, false);
    }
    let Some(record) = world.things.get_mut(id).and_then(|thing| thing.building.as_mut()) else {
        return;
    };
    record.unsettled = 0;
    record.shaken = false;
    if let Some(add_on) = record.add_on
        && let Some(add_on) = world.things.get_mut(add_on)
    {
        if let Some(motion) = add_on.motion.as_mut() {
            motion.shaken = false;
        }
        add_on.height = world.land.height_at(add_on.pos);
    }
    if boat {
        dig_out_if_shut(world, &site, tribe, at);
    }
}

/// A boat hut that is not open to the sea, and has nothing digging its
/// way out already in its cell, starts that.
fn dig_out_if_shut(world: &mut World, hut: &Shape, tribe: Option<Tribe>, at: WorldPos) {
    let digging = world
        .things
        .in_cell((at.x >> 9) as usize, (at.z >> 9) as usize)
        .filter_map(|id| world.things.get(id))
        .any(|thing| thing.class == ThingClass::Marker(7, pop_world::thing::effect::CHANNEL));
    if !digging && !open_to_sea(world, hut) {
        effects::channel(world, tribe, at);
    }
}

/// A hut is finished a little short of making its first brave.
pub(crate) fn head_start(world: &mut World, id: ThingId) {
    let heads = world
        .things
        .get(id)
        .and_then(|thing| thing.tribe)
        .map_or(0, |tribe| census::heads(world, tribe));
    head_start_by(world, id, heads);
}

/// A hut is finished a little short of making its first brave, by the
/// time for a tribe of `heads` people. One the level comes with is
/// finished as the level loads, with only those of its tribe counted
/// that the level's file lists before it.
pub(crate) fn head_start_by(world: &mut World, id: ThingId, heads: i32) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let ThingClass::Building(kind) = thing.class else {
        return;
    };
    if !kind.is_hut() || thing.tribe.is_none() {
        return;
    }
    let time = world.rules.sprog_time(kind, heads) - huts::SPROG_HEAD_START;
    if let Some(record) = world
        .things
        .get_mut(id)
        .and_then(|thing| thing.building.as_mut())
    {
        record.sprog = time as i16;
        record.growth = 0;
    }
}

/// What one beginning the building is at.
mod begin {
    /// Going to the yard.
    pub const TO_YARD: u8 = 2;
    /// Going to the front, from on a building.
    pub const TO_FRONT: u8 = 3;
    /// Resting there a moment.
    pub const RESTING: u8 = 4;
    /// Standing a moment before it is ready.
    pub const PAUSE: u8 = 5;
    /// Ready: the building can be begun.
    pub const READY: u8 = 6;
    /// Stepping off the yard.
    pub const OFF_THE_YARD: u8 = 18;
    /// Stepping off where the building is to stand.
    pub const OFF_THE_SITE: u8 = 19;
    /// Turning to look at it.
    pub const TURNING: u8 = 21;
}

/// Beginning the building: everyone gets off the ground it is to stand
/// on, turns to look at it, and stands ready. When all there is to do
/// is done and someone stands ready, the shape begins the building.
fn beginning(world: &mut World, thing: &mut Thing, site: &Shape) -> Option<u8> {
    let on_site = |world: &World, thing: &Thing| {
        let (cx, cz) = thing.pos.cell();
        world.land.taken_by(cx as i32, cz as i32)
    };
    if thing.person?.entered {
        // (The original looks for a building under it, of any kind,
        // and not for a shape.)
        let on_building = on_site(world, thing)
            .and_then(|by| world.things.get(by))
            .is_some_and(|by| matches!(by.class, ThingClass::Building(_)));
        thing.person.as_mut()?.entered = false;
        turn_to_part(
            thing,
            if on_building {
                begin::TO_FRONT
            } else {
                begin::OFF_THE_SITE
            },
        );
    }
    let fresh = thing.person?.fresh;
    let next = match thing.person?.activity {
        begin::TO_YARD => to_yard(world, thing, site, 0x38).then_some(begin::OFF_THE_YARD),
        begin::TO_FRONT => to_front(world, thing, site).then_some(begin::RESTING),
        begin::RESTING => {
            if fresh {
                thing.person.as_mut()?.countdown = (world.random.next() & 7) as i16 + 1;
            }
            rested(world, thing).then_some(begin::TO_YARD)
        }
        begin::PAUSE => {
            if fresh {
                thing.person.as_mut()?.countdown = 6;
            }
            waited(thing).then_some(begin::READY)
        }
        begin::READY => {
            if fresh {
                thing.person.as_mut()?.fresh = false;
                stand(thing);
            }
            // It may have been pushed back onto the ground.
            (thing.age % LOOKS_ABOUT == 0 && on_site(world, thing).is_some())
                .then_some(begin::TO_YARD)
        }
        begin::OFF_THE_YARD => {
            if fresh {
                // Some way more or less ahead, for a few turns.
                let swing = (world.random.next() % 0x31c) as i32;
                let heading = thing.motion?.heading;
                turn_towards(world, thing, heading + swing - 0x18e);
                set_off(world, thing);
                let person = thing.person.as_mut()?;
                person.fresh = false;
                person.countdown = 5;
            }
            let person = thing.person.as_mut()?;
            person.countdown -= 1;
            (person.countdown == 0).then_some(begin::TURNING)
        }
        begin::OFF_THE_SITE => {
            if fresh {
                thing.person.as_mut()?.fresh = false;
                // Any way at all; from the boat hut, more or less
                // towards the yard (bit 2 at `0x49` of its row).
                let towards_yard = site.kind == BuildingKind::BoatHut;
                let angle = if towards_yard {
                    let (dx, dz) = front(world, site)?.delta_to(yard(world, site)?);
                    let swing = (world.random.next() & 0x3ff) as i32;
                    (bearing(dx, dz) & 0x7ff) + swing - 0x200
                } else {
                    world.random.next() as i32
                };
                set_off(world, thing);
                turn_towards(world, thing, angle);
            }
            (thing.age & 3 == 0 && on_site(world, thing).is_none()).then_some(begin::TURNING)
        }
        begin::TURNING => {
            if fresh {
                thing.person.as_mut()?.countdown = 1;
                turn_to(thing, front(world, site)?);
            }
            waited(thing).then_some(begin::PAUSE)
        }
        _ => None,
    };
    if let Some(next) = next {
        turn_to_part(thing, next);
    }
    None
}

/// What one fetching wood is at.
mod fetch {
    /// Bringing the wood to the yard of a building that has been begun.
    pub const TO_YARD: u8 = 1;
    /// Starting out.
    pub const START: u8 = 2;
    /// Bringing the wood round to the front.
    pub const TO_FRONT: u8 = 3;
    /// At the tree, taking wood.
    pub const TAKING: u8 = 4;
    /// At the building, handing the wood over.
    pub const HANDING: u8 = 5;
    /// Asking where there is wood.
    pub const ASKING: u8 = 17;
    /// By the yard, where there may be wood lying.
    pub const AT_YARD: u8 = 22;
    /// Going to the wood.
    pub const TO_WOOD: u8 = 24;
    /// At a loss: there is no wood to go for.
    pub const AT_A_LOSS: u8 = 27;
    /// Going back to the yard with nothing.
    pub const BACK: u8 = 50;
}

/// How long one looks for wood that is going to be there, in turns.
const A_LONG_WALK: i16 = 0x400;
/// How long a brave takes to get wood off a tree.
pub(crate) const A_FELLING: i16 = 20;
/// With wood, one this near the yard goes round to the front.
const BY_THE_YARD: i32 = 0xf8;
/// One at a loss further than this from the yard turns to it.
const FAR_FROM_THE_YARD: u32 = 0x401;
/// How long one at a loss walks for.
const AT_A_LOSS_FOR: i16 = 0x10;
/// One coming back with nothing asks again this near the yard.
const BACK_AT_THE_YARD: i32 = 0x438;

/// What wood is fetched for: a shape, or a building that takes wood in
/// (a boat or balloon hut), with where its yard and front are, whether
/// the building is begun (always, for a building), and the way the yard
/// faces for the search.
pub(crate) struct WoodFor {
    pub at: ThingId,
    pub yard: WorldPos,
    pub front: WorldPos,
    pub begun: bool,
    pub angle: i32,
    /// What one bringing the wood to the front may go into on the way.
    pub entering: Entering,
}

impl WoodFor {
    /// For a shape.
    fn shape(world: &World, site: &Shape, at: ThingId, angle: i32) -> Option<Self> {
        Some(Self {
            at,
            yard: yard(world, site)?,
            front: front(world, site)?,
            begun: site.building.is_some(),
            angle,
            entering: Entering::Building,
        })
    }

    /// For a building.
    pub(crate) fn building(world: &World, at: ThingId) -> Option<Self> {
        let (front, yard) = building_front_and_yard(world, at)?;
        Some(Self {
            at,
            yard,
            front,
            begun: true,
            angle: world.things.get(at)?.angle,
            entering: Entering::Its,
        })
    }

    /// The search for wood of the shape or the building.
    fn search(&self, world: &World) -> Option<u8> {
        let thing = world.things.get(self.at)?;
        thing
            .shape
            .map(|shape| shape.wood_search)
            .or(thing.building.map(|record| record.wood_search))
    }

    fn set_search(&self, world: &mut World, search: u8) {
        let Some(thing) = world.things.get_mut(self.at) else {
            return;
        };
        if let Some(shape) = thing.shape.as_mut() {
            shape.wood_search = search;
        } else if let Some(record) = thing.building.as_mut() {
            record.wood_search = search;
        }
    }

    /// Notes whether the search found any wood (bit `0x1000` of `0x14`).
    fn set_no_wood(&self, world: &mut World, none: bool) {
        let Some(thing) = world.things.get_mut(self.at) else {
            return;
        };
        if let Some(shape) = thing.shape.as_mut() {
            shape.no_wood = none;
        } else if let Some(record) = thing.building.as_mut() {
            record.no_wood = none;
        }
    }
}

/// The search for wood that is the yard's, begun if need be.
fn wood_search(world: &mut World, thing: &Thing, wood_for: &WoodFor) {
    let Some(mut cached) = wood_for.search(world) else {
        return;
    };
    wood::search_for(
        world,
        &mut cached,
        Quarter::of(wood_for.yard),
        wood_for.angle,
        thing,
    );
    wood_for.set_search(world, cached);
}

/// Turns a person some way, as fast as it turns. Its route is given up.
fn turn_towards(world: &mut World, thing: &mut Thing, angle: i32) {
    routes::give_up(&mut world.routes, thing);
    if let Some(motion) = thing.motion.as_mut() {
        people::face(motion, angle & 0x7ff);
    }
}

/// Going to the thing it is after. Newly at that, it sets off for where
/// the thing is, or was if it has just gone. 2 if the thing is gone, 1 if it has got there, which
/// it looks at only every other turn.
fn go_for(world: &mut World, thing: &mut Thing) -> u8 {
    let sought = thing.person.and_then(|person| person.target);
    let target = sought
        .and_then(|id| world.things.get(id))
        .map(|target| target.pos);
    if thing.person.is_some_and(|person| person.fresh) {
        if let Some(person) = thing.person.as_mut() {
            person.fresh = false;
        }
        set_off(world, thing);
        if let Some(target) = sought.and_then(|id| world.things.last_pos(id)) {
            people::go_to(world, thing, target);
            turn_to(thing, target);
        }
    }
    if target.is_none() {
        return 2;
    }
    let there = thing.age & 1 == 0
        && thing
            .person
            .is_some_and(|person| near(person.goal, thing.pos, THERE));
    there as u8
}

/// Fetching wood for the shape. Then it waits for its next task.
fn fetching(
    world: &mut World,
    thing: &mut Thing,
    site: &Shape,
    at: ThingId,
    angle: i32,
) -> Option<u8> {
    let wood_for = WoodFor::shape(world, site, at, angle)?;
    fetch_wood(world, thing, &wood_for).then_some(stage::WAITING)
}

/// Fetching wood (`0x496750`): asking where there is some, going there,
/// taking what it can carry, bringing it to the front, and handing it
/// over. Whether it has handed it over.
pub(crate) fn fetch_wood(world: &mut World, thing: &mut Thing, wood_for: &WoodFor) -> bool {
    fetch_wood_turn(world, thing, wood_for).unwrap_or(false)
}

fn fetch_wood_turn(world: &mut World, thing: &mut Thing, wood_for: &WoodFor) -> Option<bool> {
    let person = thing.person?;
    if person.entered || person.fresh {
        wood_search(world, thing, wood_for);
    }
    if person.entered {
        let person = thing.person.as_mut()?;
        person.entered = false;
        person.activity = fetch::START;
        person.fresh = true;
    }
    let yard = wood_for.yard;
    let fresh = thing.person?.fresh;
    let mut next = None;
    match thing.person?.activity {
        fetch::TO_YARD => {
            if to_yard_at(world, thing, yard, 0x38) {
                next = Some(fetch::TO_FRONT);
            }
        }
        fetch::START => {
            if fresh {
                thing.person.as_mut()?.fresh = false;
                // Before the building is begun the wood is brought to
                // the front, and there is no call to go by the yard.
                if wood_for.begun {
                    set_off(world, thing);
                    people::go_to(world, thing, yard);
                    turn_to(thing, yard);
                } else {
                    next = Some(fetch::ASKING);
                }
            }
            if next.is_none() && thing.age & 1 == 0 && near(thing.person?.goal, thing.pos, THERE) {
                next = Some(fetch::AT_YARD);
            }
        }
        fetch::TO_FRONT => {
            if to_front_at(world, thing, wood_for.front, yard, wood_for.entering) {
                next = Some(fetch::HANDING);
            }
        }
        fetch::TAKING => {
            let target = thing
                .person?
                .target
                .filter(|&target| world.things.get(target).is_some());
            match target {
                None => next = Some(fetch::START),
                Some(target) => {
                    if fresh {
                        let tree = world.things.get(target).is_some_and(|target| {
                            matches!(target.class, ThingClass::Scenery(SceneryKind::Tree(_)))
                        });
                        let person = thing.person.as_mut()?;
                        person.fresh = false;
                        person.countdown = if tree { A_FELLING } else { A_BREATH };
                        stand(thing);
                        // Only a tree is heard chopped.
                        if tree {
                            crate::sounds::with_flags(
                                world,
                                thing.pos,
                                crate::sounds::CHOPPING,
                                crate::sounds::CHOPPING_FLAGS,
                            );
                        }
                    }
                    if rested(world, thing) {
                        wood::take(world, thing, target);
                        // With the building begun the wood goes to the
                        // yard, unless that is where one is.
                        next = Some(if !wood_for.begun || near(yard, thing.pos, BY_THE_YARD) {
                            fetch::TO_FRONT
                        } else {
                            fetch::TO_YARD
                        });
                    }
                }
            }
        }
        fetch::HANDING => {
            if fresh {
                thing.person.as_mut()?.countdown = A_REST;
            }
            if rested(world, thing) {
                wood::give(world, thing, wood_for.at);
                return Some(true);
            }
            return Some(false);
        }
        fetch::ASKING => {
            if fresh {
                let person = thing.person.as_mut()?;
                person.fresh = false;
                person.countdown = A_REST;
                stand(thing);
            }
            if thing.person?.wood != 0 {
                next = Some(fetch::HANDING);
            } else if thing.age & 7 == 0 {
                wood_search(world, thing, wood_for);
                let search = wood_for.search(world)? as usize;
                let found = wood::ask(world, search, thing.id, false);
                if let wood::Found::Wood(tree) = found {
                    thing.person.as_mut()?.target = Some(tree);
                    next = Some(fetch::TO_WOOD);
                } else {
                    // It looks about, and after a while walks off a
                    // little way.
                    let angle = world.random.next() as i32;
                    turn_towards(world, thing, angle);
                    if rested(world, thing) {
                        next = Some(fetch::AT_A_LOSS);
                    }
                }
                wood_for.set_no_wood(world, !matches!(found, wood::Found::Wood(_)));
            }
        }
        fetch::AT_YARD => {
            if fresh && let Some(lying) = wood::wood_in(world, Quarter::of(yard)) {
                thing.person.as_mut()?.target = Some(lying);
                turn_to_part(thing, fetch::TO_WOOD);
                return Some(false);
            }
            if fresh {
                // It steps off the yard, some way more or less ahead.
                thing.person.as_mut()?.fresh = false;
                let swing = (world.random.next() & 0x1ff) as i32;
                let heading = thing.motion?.heading;
                turn_towards(world, thing, heading + swing - 0x100);
                set_off(world, thing);
                thing.person.as_mut()?.countdown = A_BREATH;
            }
            let (cx, cz) = thing.pos.cell();
            if world.land.taken_by(cx as i32, cz as i32).is_some() {
                thing.person.as_mut()?.countdown = A_BREATH;
            } else {
                let person = thing.person.as_mut()?;
                person.countdown -= 1;
                if person.countdown == 0 {
                    next = Some(fetch::ASKING);
                }
            }
        }
        fetch::TO_WOOD => {
            if fresh {
                thing.person.as_mut()?.countdown = A_LONG_WALK;
                go_for(world, thing);
                if thing.motion?.no_way {
                    thing.motion.as_mut()?.no_way = false;
                    turn_to_part(thing, fetch::AT_A_LOSS);
                } else if let Some(target) = thing.person?.target {
                    wood::speak_for(world, target);
                }
            }
            let person = thing.person.as_mut()?;
            person.countdown -= 1;
            if person.countdown == 0 {
                next = Some(fetch::BACK);
            } else {
                match go_for(world, thing) {
                    1 => next = Some(fetch::TAKING),
                    2 => next = Some(fetch::BACK),
                    _ => {}
                }
            }
        }
        fetch::AT_A_LOSS => {
            if fresh {
                thing.person.as_mut()?.countdown = AT_A_LOSS_FOR;
                let (dx, dz) = thing.pos.delta_to(yard);
                let apart = ((dx * dx + dz * dz) as u32).isqrt();
                let angle = if apart >= FAR_FROM_THE_YARD {
                    bearing(dx, dz)
                } else {
                    world.random.next() as i32
                };
                turn_towards(world, thing, angle);
            }
            let there = arrived(world, thing);
            let person = thing.person.as_mut()?;
            person.countdown -= 1;
            if there || person.countdown == 0 {
                next = Some(fetch::ASKING);
            }
        }
        fetch::BACK => {
            if fresh {
                thing.person.as_mut()?.fresh = false;
                set_off(world, thing);
                people::go_to(world, thing, yard);
                turn_to(thing, yard);
            }
            if thing.age & 3 == 0 && near(thing.person?.goal, thing.pos, BACK_AT_THE_YARD) {
                next = Some(fetch::ASKING);
            }
        }
        _ => {}
    }
    if let Some(next) = next {
        turn_to_part(thing, next);
    }
    Some(false)
}

/// The parts of clearing the ground, by the original's numbers.
mod clear {
    /// Taking what it has got to the yard.
    pub const TO_YARD: u8 = 1;
    /// Standing a while.
    pub const STANDING: u8 = 4;
    /// Looking over the ground for what is in the way.
    pub const LOOKING: u8 = 10;
    /// Stepping back from what it set alight.
    pub const STEPPING_BACK: u8 = 13;
    /// Going to it.
    pub const TO_IT: u8 = 11;
    /// Pulling it up.
    pub const PULLING: u8 = 20;
    /// Getting ready.
    pub const BREATH: u8 = 21;
    /// Taking up a pile of wood.
    pub const TAKING: u8 = 29;
    /// Felling a tree.
    pub const FELLING: u8 = 51;
}

/// Turns one who clears the ground stands before it looks it over.
const LOOKS_OVER_AFTER: i16 = 0x10;
/// Turns one who has pulled up a plant steps back from it for.
const STEPPING_BACK: i16 = 5;
/// Turns one who clears the ground gets ready for.
const READYING: i16 = 6;
/// One who clears the ground looks it over on every so many turns.
const LOOKS_OVER_EVERY: u8 = 8;

/// How one clearing the ground gets rid of scenery, by the flags of its
/// model: pulled up, felled, or, for a pile of wood, taken up. `None` if
/// it is not in the way, or if it is but none of these says how.
fn in_the_way(rules: &pop_world::Rules, kind: SceneryKind) -> Option<u8> {
    let flags = rules.scenery_flags(kind);
    if flags & scenery::IN_THE_WAY == 0 {
        None
    } else if flags & scenery::PULLED_UP != 0 {
        Some(clear::PULLING)
    } else if flags & scenery::GROWS != 0 {
        Some(clear::FELLING)
    } else if kind == SceneryKind::WoodPile {
        Some(clear::TAKING)
    } else {
        None
    }
}

/// Whether scenery is in the way of a building.
fn clearable(rules: &pop_world::Rules, kind: SceneryKind) -> bool {
    rules.scenery_flags(kind) & scenery::IN_THE_WAY != 0
}

/// Clearing the ground (stage 3, `0x495d70`): looking over the cells the
/// building covers for scenery in the way, going to it, and getting rid
/// of it: a tree is felled and a pile taken up, and what wood that gives
/// is laid down by the yard. With nothing in the way it waits for its
/// next task.
fn clearing(world: &mut World, thing: &mut Thing, site: &Shape) -> Option<u8> {
    if thing.person?.entered {
        let person = thing.person.as_mut()?;
        person.entered = false;
        person.activity = clear::STANDING;
        person.fresh = true;
        person.settling = 0;
    }
    let fresh = thing.person?.fresh;
    let target = thing
        .person?
        .target
        .filter(|&target| world.things.get(target).is_some());
    let next = match thing.person?.activity {
        clear::TO_YARD => {
            if !to_yard(world, thing, site, 0x38) {
                return None;
            }
            wood::lay_down(world, thing);
            clear::STANDING
        }
        clear::STANDING => {
            if fresh {
                let person = thing.person.as_mut()?;
                person.countdown = LOOKS_OVER_AFTER;
                person.target = None;
            }
            if !rested(world, thing) {
                return None;
            }
            clear::LOOKING
        }
        clear::LOOKING => {
            if !thing.age.is_multiple_of(LOOKS_OVER_EVERY) {
                return None;
            }
            // (The original also passes over everything if a flag of
            // the clearer's own is set, `0x90` bit 4, which a person is
            // not seen to have.)
            let found = cells(world, site, cell::COVERED)
                .into_iter()
                .find_map(|(cx, cz, _)| {
                    world.things.in_cell(cx as usize, cz as usize).find(|&id| {
                        world.things.get(id).is_some_and(|other| {
                            matches!(other.class, ThingClass::Scenery(kind) if clearable(&world.rules, kind))
                        })
                    })
                });
            let Some(found) = found else {
                return Some(stage::WAITING);
            };
            thing.person.as_mut()?.target = Some(found);
            clear::TO_IT
        }
        clear::TO_IT => match go_for(world, thing) {
            1 => clear::BREATH,
            2 => clear::STANDING,
            _ => return None,
        },
        clear::PULLING => {
            if !close(thing, THERE) {
                clear::LOOKING
            } else if let Some(target) = target {
                // Pulled up, it is set alight.
                fire::set_alight(world, target);
                clear::STEPPING_BACK
            } else {
                clear::STANDING
            }
        }
        clear::STEPPING_BACK => {
            if fresh {
                thing.person.as_mut()?.countdown = STEPPING_BACK;
            }
            if !stepped_back(world, thing) {
                return None;
            }
            clear::STANDING
        }
        clear::BREATH => {
            if fresh {
                thing.person.as_mut()?.countdown = READYING;
            }
            let Some(target) = target else {
                turn_to_part(thing, clear::STANDING);
                return None;
            };
            if !waited(thing) {
                return None;
            }
            let kind = match world.things.get(target)?.class {
                ThingClass::Scenery(kind) => kind,
                _ => return None,
            };
            in_the_way(&world.rules, kind)?
        }
        clear::TAKING => {
            if !close(thing, THERE) {
                clear::LOOKING
            } else if let Some(target) = target {
                wood::take(world, thing, target);
                clear::TO_YARD
            } else {
                clear::STANDING
            }
        }
        clear::FELLING => {
            if fresh {
                thing.person.as_mut()?.fresh = false;
                stand(thing);
                thing.person.as_mut()?.countdown = A_FELLING;
                crate::sounds::with_flags(
                    world,
                    thing.pos,
                    crate::sounds::CHOPPING,
                    crate::sounds::CHOPPING_FLAGS,
                );
            }
            let ThingClass::Person(kind) = thing.class else {
                return None;
            };
            let load = world.rules.carries[kind as usize];
            if !close(thing, THERE) {
                clear::LOOKING
            } else if let Some(target) = target {
                if thing.person?.wood >= load {
                    clear::TO_YARD
                } else {
                    let person = thing.person.as_mut()?;
                    person.countdown -= 1;
                    if person.countdown != 0 {
                        return None;
                    }
                    wood::take(world, thing, target);
                    clear::TO_YARD
                }
            } else {
                clear::STANDING
            }
        }
        _ => return None,
    };
    turn_to_part(thing, next);
    None
}

/// The parts of sending the tribe's own people off the ground.
mod send {
    /// Standing a while.
    pub const STANDING: u8 = 4;
    /// Standing where they stood, looking about.
    pub const LOOKING_ABOUT: u8 = 5;
    /// Looking over the ground for one of its own.
    pub const LOOKING: u8 = 14;
    /// Going to where that one stands.
    pub const TO_THEM: u8 = 15;
    /// Sending off those that stand there.
    pub const SENDING: u8 = 16;
}

/// Turns one who sends people off stands before it looks the ground
/// over.
const SENDING_REST: i16 = 12;
/// Turns it stands where they stood before it sends them off.
const LOOKING_ABOUT: i16 = 16;
/// It turns to look some other way on every so many turns of that.
const LOOKS_ABOUT_THERE: u8 = 8;
/// It sends them off only if it is within this of where it went, on
/// both axes.
const BY_THEM: i32 = 0x238;
/// How many rings of cells ahead of it it looks through for a free cell
/// to send them to.
const SEND_RINGS: usize = 16;

/// Whether one of a tribe's people standing on the ground is to be sent
/// off it: anyone not under orders, a preacher under orders who stands
/// still, and one guarding or patrolling (`0x4df1c0`).
fn in_the_way_of(thing: &Thing, tribe: Option<Tribe>) -> bool {
    let ThingClass::Person(kind) = thing.class else {
        return false;
    };
    thing.tribe == tribe
        && thing.person.is_some_and(|person| {
            person.state != State::UNDER_ORDERS
                || (kind == PersonKind::Preacher && thing.motion.is_some_and(|m| m.speed == 0))
                || crate::tasks::guarding(person)
        })
}

/// Whether people may be sent to a cell (`0x4d55a0`): it is not taken by
/// a building or a shape, nor the yard of a shape, nothing fills it, it is
/// land all over, and nobody stands there under an order of kind 24 (not
/// ported).
///
/// (The original also passes over cells with flag 4, and cells with a
/// vehicle of some models; neither is kept.)
fn free_to_send_to(world: &World, (cx, cz): (i32, i32)) -> bool {
    world.land.taken_by(cx, cz).is_none()
        && !world.land.is_yard(cx, cz)
        && world.land.built(cx, cz).is_none()
        && world.land.is_all_land(cx, cz)
        && !world.filled(cx, cz)
}

/// Sending the tribe's own people off the ground (stage 4, `0x496220`):
/// it finds one of them standing where the building is to stand, goes
/// there, and sends everyone of the tribe in that cell to a free cell
/// ahead of it. With nobody left there it waits for its next task.
fn sending_off(
    world: &mut World,
    thing: &mut Thing,
    site: &Shape,
    tribe: Option<Tribe>,
) -> Option<u8> {
    if thing.person?.entered {
        let person = thing.person.as_mut()?;
        person.entered = false;
        person.activity = send::STANDING;
        person.fresh = true;
    }
    let fresh = thing.person?.fresh;
    let next = match thing.person?.activity {
        send::STANDING => {
            if fresh {
                thing.person.as_mut()?.countdown = SENDING_REST;
            }
            if !rested(world, thing) {
                return None;
            }
            send::LOOKING
        }
        send::LOOKING_ABOUT => {
            if fresh {
                thing.person.as_mut()?.countdown = LOOKING_ABOUT;
            }
            if thing.age.is_multiple_of(LOOKS_ABOUT_THERE) {
                let angle = (world.random.next() & 0x7ff) as i32;
                routes::give_up(&mut world.routes, thing);
                if let Some(motion) = thing.motion.as_mut() {
                    people::face(motion, angle);
                }
            }
            if !rested(world, thing) {
                return None;
            }
            send::SENDING
        }
        send::LOOKING => {
            if !thing.age.is_multiple_of(LOOKS_OVER_EVERY) {
                return None;
            }
            let found = cells(world, site, cell::COVERED)
                .into_iter()
                .find_map(|(cx, cz, _)| {
                    world.things.in_cell(cx as usize, cz as usize).find(|&id| {
                        world
                            .things
                            .get(id)
                            .is_some_and(|other| in_the_way_of(other, tribe))
                    })
                })
                .and_then(|id| world.things.get(id));
            let Some(found) = found else {
                return Some(stage::WAITING);
            };
            // To the middle of the cell it stands in.
            let to = WorldPos::new(
                (found.pos.x & 0xfe00) + 0x100,
                (found.pos.z & 0xfe00) + 0x100,
            );
            people::go_to(world, thing, to);
            send::TO_THEM
        }
        send::TO_THEM => {
            if !arrived(world, thing) {
                return None;
            }
            send::LOOKING_ABOUT
        }
        send::SENDING => {
            if !close(thing, BY_THEM) {
                send::LOOKING
            } else {
                send_off(world, thing, tribe);
                send::STANDING
            }
        }
        _ => return None,
    };
    turn_to_part(thing, next);
    None
}

/// Sends everyone of a tribe standing in a person's cell to the first
/// free cell in the rings ahead of it, by a walk order each. Nobody is
/// sent if there is none.
///
/// (The original also marks the person's cell with flag `0x4000`, which
/// the shape clears when it goes; not kept.)
fn send_off(world: &mut World, thing: &Thing, tribe: Option<Tribe>) {
    let (cx, cz) = ((thing.pos.x >> 9) as i32, (thing.pos.z >> 9) as i32);
    let heading = thing.motion.map_or(0, |motion| motion.heading);
    let Some(to) = rings::cells_from(heading, 0, SEND_RINGS)
        .map(|(dx, dz)| ((cx + dx).rem_euclid(128), (cz + dz).rem_euclid(128)))
        .find(|&cell| free_to_send_to(world, cell))
    else {
        return;
    };
    let to = WorldPos::cell_center(to.0 as usize, to.1 as usize);
    let there: Vec<ThingId> = world.things.in_cell(cx as usize, cz as usize).collect();
    for id in there {
        // The one who sends them is under orders, and so not sent.
        if id != thing.id
            && world
                .things
                .get(id)
                .is_some_and(|other| !other.selected && in_the_way_of(other, tribe))
        {
            people::send(world, id, Order::Walk(to));
        }
    }
}

/// Where a leveller stands to dig at a corner of the ground: a little
/// way from it, in under where the building will be.
fn by_corner(corners: &[(i32, i32, u8)], which: usize) -> WorldPos {
    let (cx, cz, says) = corners[which];
    let covered = |dx: i32, dz: i32| {
        corners
            .iter()
            .any(|&(x, z, says)| (x, z) == (cx + dx, cz + dz) && says & cell::COVERED != 0)
    };
    // The cell the corner is numbered by, if the building covers it;
    // else one of the three others that meet at the corner. (When none
    // of them is covered the original goes by what happens to be in
    // memory. No footprint in the game's files has such a corner.)
    let angle = if says & cell::COVERED != 0 {
        0x100
    } else if covered(0, -1) {
        0x300
    } else if covered(-1, -1) {
        0x500
    } else if covered(-1, 0) {
        0x700
    } else {
        0x100
    };
    along(
        WorldPos::new((cx as u16) << 9, (cz as u16) << 9),
        angle,
        BY_CORNER,
    )
}

/// Levelling the ground for the building: going from corner to corner
/// of it and digging each a bit nearer the height the shape was laid out
/// at, until none is left that is off by more than one.
fn levelling(world: &mut World, thing: &mut Thing, site: &Shape, at: ThingId) -> Option<u8> {
    let level = world.things.get(at)?.height;
    {
        let (person, motion) = (thing.person.as_mut()?, thing.motion.as_mut()?);
        motion.slows_to_stop = false;
        motion.turns_at_once = false;
        if person.entered {
            person.entered = false;
            person.activity = activity::STANDING;
            person.fresh = true;
        }
    }
    match thing.person?.activity {
        activity::STANDING => {
            if thing.person?.fresh {
                thing.person.as_mut()?.countdown = A_REST;
            }
            if rested(world, thing) {
                turn_to_part(thing, activity::TO_CORNER);
            }
        }
        activity::TO_CORNER => {
            thing.motion.as_mut()?.turns_at_once = true;
            if thing.person?.fresh {
                thing.person.as_mut()?.fresh = false;
                // The first corner that is off, looking from one drawn
                // at random. One draw.
                let corners = cells(world, site, cell::LEVELLED);
                if corners.is_empty() {
                    return Some(stage::WAITING);
                }
                let from = world.random.next() as usize % corners.len();
                let off = (0..corners.len())
                    .map(|nth| (from + nth) % corners.len())
                    .find(|&which| {
                        let (cx, cz, _) = corners[which];
                        (world.land.height(cx, cz) as i32 - level as i32).abs() >= 2
                    });
                let Some(which) = off else {
                    return Some(stage::WAITING);
                };
                thing.person.as_mut()?.settling = which as u8;
                go_straight(world, thing, by_corner(&corners, which));
                set_off(world, thing);
            }
            thing.motion.as_mut()?.slows_to_stop = true;
            if close(thing, AT_CORNER) {
                turn_to_part(thing, activity::BREATH);
            }
        }
        activity::BREATH => {
            // (One who carries wood takes longer and jumps. Nobody comes
            // to level with wood in its arms, though: it is laid down
            // on getting to the shape.)
            let laden = thing.person?.wood != 0;
            if thing.person?.fresh {
                thing.person.as_mut()?.countdown = if laden { 2 * A_BREATH } else { A_BREATH };
            }
            if waited(thing) {
                turn_to_part(
                    thing,
                    if laden {
                        activity::JUMP
                    } else {
                        activity::DIGGING
                    },
                );
            }
        }
        activity::DIGGING => {
            if thing.person?.fresh {
                thing.person.as_mut()?.fresh = false;
                stand(thing);
                thing.person.as_mut()?.countdown = A_DIG;
            }
            let person = thing.person.as_mut()?;
            person.countdown -= 1;
            if person.countdown == 0 {
                turn_to_part(thing, activity::DUG);
            }
        }
        activity::JUMP => {
            thing.height += 0x30;
            turn_to_part(thing, activity::DUG);
        }
        activity::DUG => {
            if close(thing, AT_CORNER) {
                let corners = cells(world, site, cell::LEVELLED);
                let &(cx, cz, says) = corners.get(thing.person?.settling as usize)?;
                let to = if site.kind == BuildingKind::BoatHut && says & cell::WATER != 0 {
                    0
                } else {
                    level
                };
                let (changed, done) = world.land.dig(cx, cz, to, site.kind.plan().dig);
                if changed {
                    effects::shake(world, cx, cz);
                }
                // Its own digging does not have the shape look again at
                // its ground (`0x4974c3`).
                if let Some(shape) = world.things.get_mut(at).and_then(|at| at.shape.as_mut()) {
                    shape.jolted = false;
                }
                // Level, it rests and looks for another corner; else it
                // digs here again.
                turn_to_part(
                    thing,
                    if done {
                        activity::STANDING
                    } else {
                        activity::BREATH
                    },
                );
                thing.height = world.land.height_at(thing.pos);
                // It is heard digging (`0x4974e9`).
                crate::sounds::at(world, thing.pos, DIGS);
            } else {
                turn_to_part(thing, activity::TO_CORNER);
            }
        }
        _ => {}
    }
    None
}

/// Whether a builder is within a reach of where it is going, on both
/// axes.
fn close(thing: &Thing, reach: i32) -> bool {
    thing.person.is_some_and(|person| {
        let (dx, dz) = thing.pos.delta_to(person.goal);
        dx.abs() < reach && dz.abs() < reach
    })
}

/// A building made in the game sets its ground as it is set up
/// (`0x403f00` and `0x40afd0`, from `0x403610`).
fn settle(world: &mut World, id: ThingId) {
    level_footing(world, id);
    to_be_set_up(world, id);
}

/// What a building does to the land as it is set up and as it is
/// finished (`0x40afd0`): the land round the cell it was placed by is set
/// up again at the end of the turn, as far as half the longer side of its
/// footprint, rounded up; and the marks of fire in its cells are given
/// 16 turns more at most.
fn to_be_set_up(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let (ThingClass::Building(kind), Some(record)) = (thing.class, thing.building) else {
        return;
    };
    let Some(site) = shape_of(world, kind, thing.tribe, thing.look, record.corner, thing.angle)
    else {
        return;
    };
    let Some(print) = world.shapes.footprints.get(site.footprint as usize) else {
        return;
    };
    let reach = ((print.width as i32 + 1) >> 1).max((print.depth as i32 + 1) >> 1);
    for (cx, cz, _) in cells(world, &site, 0xff) {
        let there: Vec<ThingId> = world.things.in_cell(cx as usize & 0x7f, cz as usize & 0x7f).collect();
        for mark in there {
            if let Some(thing) = world.things.get_mut(mark)
                && thing.class == ThingClass::Marker(7, pop_world::thing::effect::MARK)
                && let Some(pop_world::Effect::Passing { life }) = thing.effect.as_mut()
                && *life >= 1
            {
                *life = MARK_LEFT;
            }
        }
    }
    let (x, z) = ((record.corner.x >> 9) as i32, (record.corner.z >> 9) as i32);
    world.land.set_up_later(x, z, reach);
}

/// How long the marks of fire under a building are left at most.
const MARK_LEFT: i16 = 0x10;

/// The ground under a building made in the game, as it is set up
/// (`0x403f00`, from `0x403610`). Every corner of the cells it covers
/// comes to one height: the lowest of them, or for the vault and the
/// prison (bit `0x20000` of the flags at `0x48` of the row) their
/// average, and at least 1; those two also set the cells to be levelled
/// (bit `0x40000`). Then the ground of the cells about the cell it was
/// placed by is judged afresh, as far as half the longer side of its
/// footprint. The heights are written straight in: the cells keep their
/// folds until the land is set up at the end of the turn.
fn level_footing(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let (ThingClass::Building(kind), Some(record)) = (thing.class, thing.building) else {
        return;
    };
    let Some(site) = shape_of(world, kind, thing.tribe, thing.look, record.corner, thing.angle)
    else {
        return;
    };
    let Some(print) = world.shapes.footprints.get(site.footprint as usize) else {
        return;
    };
    let reach = (print.width.max(print.depth) >> 1) as i32;
    let corners = |cells: &[(i32, i32, u8)]| -> Vec<(i32, i32)> {
        cells
            .iter()
            .flat_map(|&(cx, cz, _)| [(cx, cz), (cx + 1, cz), (cx, cz + 1), (cx + 1, cz + 1)])
            .collect()
    };
    let covered = corners(&cells(world, &site, cell::COVERED));
    let heights: Vec<i32> = covered
        .iter()
        .map(|&(x, z)| world.land.height(x, z) as i32)
        .collect();
    let (averaged, levelled_too) = match kind {
        BuildingKind::VaultOfKnowledge | BuildingKind::Prison => (true, true),
        _ => (false, false),
    };
    let height = if averaged {
        heights.iter().sum::<i32>() / (heights.len().max(1) as i32)
    } else {
        heights.iter().copied().min().unwrap_or(0x400).min(0x400)
    }
    .max(1);
    let mask = if levelled_too {
        cell::COVERED | cell::CLEAR_OF_TREES
    } else {
        cell::COVERED
    };
    for (x, z, says) in cells(world, &site, mask) {
        let mut set = [height; 4];
        // A boat hut's cell at the water's edge is a little lower on the
        // side towards the water: the corners (x, z), (x, z + 1),
        // (x + 1, z + 1), (x + 1, z) by the way it faces.
        if kind == BuildingKind::BoatHut && says & cell::SHORE != 0 {
            let lower = match site.facing & 3 {
                0 => [false, true, true, false],
                1 => [false, false, true, true],
                2 => [true, false, false, true],
                _ => [true, true, false, false],
            };
            for (corner, lower) in set.iter_mut().zip(lower) {
                *corner -= lower as i32;
            }
        }
        for ((dx, dz), height) in [(0, 0), (0, 1), (1, 1), (1, 0)].into_iter().zip(set) {
            if world.land.height(x + dx, z + dz) as i32 != height {
                world.land.write_height(x + dx, z + dz, height as u16);
            }
        }
    }
    let (cx, cz) = record.corner.cell();
    world.land.set_up_later(cx as i32, cz as i32, reach);
}

/// The shape a building of a kind would have, standing by a corner and
/// facing a way: its footprint and first cell, as `0x498140` works them
/// out from the building.
pub(crate) fn shape_of(
    world: &World,
    kind: BuildingKind,
    tribe: Option<Tribe>,
    look: u8,
    corner: WorldPos,
    angle: i32,
) -> Option<Shape> {
    let index = tribe.map_or(0, Tribe::index);
    let facing = ((angle.rem_euclid(0x800)) >> 9) as u8;
    let model = world
        .shapes
        .models
        .game_model(kind.placing_model(index, look))?;
    let footprint = model.footprints[facing as usize & 3];
    let print = world.shapes.footprints.get(footprint as usize)?;
    let origin = (
        ((corner.x >> 8) as u8 & 0xfe).wrapping_sub(print.origin.0),
        ((corner.z >> 8) as u8 & 0xfe).wrapping_sub(print.origin.1),
    );
    Some(Shape {
        kind,
        facing,
        footprint,
        origin,
        workers: [None; MOST_WORKERS],
        worker_count: 0,
        stirred: false,
        jolted: false,
        wood: 0,
        building: None,
        deserted: 0,
        wood_search: 0,
        no_wood: false,
        smouldering: 0,
        attackers: 0,
        attacked_for: 0,
        beset: false,
        beset_by_fire: false,
    })
}

/// How much wood a hut that grows begins its next size with: a log.
const GROWN_WITH: i16 = 100;

/// Makes the shape of a building (in `0x498140`), with its yard marked,
/// at the level its ground would be brought to, and gives it to the
/// building.
fn make_shape(world: &mut World, id: ThingId) -> Option<ThingId> {
    let thing = world.things.get(id)?;
    let ThingClass::Building(kind) = thing.class else {
        return None;
    };
    let (tribe, look, angle, corner) =
        (thing.tribe, thing.look, thing.angle, thing.building?.corner);
    let mut site = shape_of(world, kind, tribe, look, corner, angle)?;
    site.building = Some(id);
    let print = world.shapes.footprints.get(site.footprint as usize)?;
    let middle = WorldPos::new(
        (((site.origin.0 & 0xfe) as u16) << 8).wrapping_add((print.width as u16) << 8),
        (((site.origin.1 & 0xfe) as u16) << 8).wrapping_add((print.depth as u16) << 8),
    );
    let height = level(world, &site);
    // The shape is made facing no way of its own: its angle stays 0,
    // whichever way the building faces.
    let shape = world.things.make(ThingClass::Shape, tribe, middle)?;
    shape.height = height;
    shape.shape = Some(site);
    let shape = shape.id;
    mark_yard(world, &site, true);
    if let Some(record) = world
        .things
        .get_mut(id)
        .and_then(|building| building.building.as_mut())
    {
        record.shape = Some(shape);
    }
    Some(shape)
}

/// The sound of a shaken building losing a stage.
const SHAKEN_APART: u16 = 0x12;

/// A building shaken (effect 14, set up at `0x50fe60`, which is gone
/// again at once but takes a slot): the building in the cell where it is
/// made, if any, loses a log (`0x4980a0`), and if that takes it down a
/// stage the faces that stage no longer shows break off, heard (sound
/// `0x12`).
pub(crate) fn shake(world: &mut World, tribe: Option<Tribe>, at: WorldPos) {
    let marker = world
        .things
        .make(
            ThingClass::Marker(7, pop_world::thing::effect::SHAKE),
            tribe,
            at,
        )
        .map(|marker| marker.id);
    let (cx, cz) = at.cell();
    if let Some(built) = world.land.built(cx as i32, cz as i32)
        && let Some(before) = world.things.get(built.building).cloned()
        && let Some(record) = before.building
    {
        lose_logs(world, built.building, 1);
        let now = world
            .things
            .get(built.building)
            .and_then(|thing| thing.building)
            .map(|record| record.progress);
        if now != Some(record.progress) {
            crate::pieces::break_off(
                world,
                &before,
                crate::pieces::Breaking::From(record.progress),
                crate::pieces::How::Flung,
            );
            crate::sounds::at(world, before.pos, SHAKEN_APART);
        }
    }
    if let Some(marker) = marker {
        world.things.remove(marker);
    }
}

/// A building under a whirlwind's funnel (`0x50f490`), but for a vault
/// or prison (bit `0x80` of `0x5a7271` in its row), is torn at on a
/// draw of 0 or 1 `& 7`: it shows a stage less, and loses a log
/// (`0x4980a0`); the whirlwind's tribe is the one that damaged it
/// (`0x408d00`), and its shape, if it has one, sends nobody for wood
/// for a while (`0x4ba590`, [`Rules::smoulders_for`]). If that leaves it
/// gone, or at another stage than it was, the faces the stage it was at
/// no longer shows break off, caught up in the whirlwind.
///
/// (Its shape is also marked as burned by that tribe, `0xa0`, and a
/// sound is played: neither is ported.)
///
/// [`Rules::smoulders_for`]: pop_world::Rules::smoulders_for
pub(crate) fn torn(world: &mut World, id: ThingId, by: Option<Tribe>, whirlwind: ThingId) {
    let Some(before) = world.things.get(id).cloned() else {
        return;
    };
    let (ThingClass::Building(kind), Some(was)) = (before.class, before.building) else {
        return;
    };
    if matches!(kind, BuildingKind::VaultOfKnowledge | BuildingKind::Prison) {
        return;
    }
    if world.random.next() & 7 > 1 {
        return;
    }
    if let Some(record) = world
        .things
        .get_mut(id)
        .and_then(|thing| thing.building.as_mut())
    {
        record.progress = record.progress.wrapping_sub(1);
    }
    lose_logs(world, id, 1);
    let mut record = world
        .things
        .get_mut(id)
        .and_then(|thing| thing.building.as_mut());
    if let Some(record) = record.as_deref_mut()
        && by.is_some()
    {
        record.burned_by = by;
    }
    let (progress, shape) = match record {
        Some(record) => (Some(record.progress), record.shape),
        None => (None, None),
    };
    let smoulders_for = world.rules.smoulders_for;
    if let Some(site) = shape
        .and_then(|shape| world.things.get_mut(shape))
        .and_then(|shape| shape.shape.as_mut())
    {
        site.smouldering = smoulders_for;
    }
    if progress != Some(was.progress) {
        crate::pieces::break_off(
            world,
            &before,
            crate::pieces::Breaking::From(was.progress),
            crate::pieces::How::Whirled(whirlwind),
        );
    }
}

/// How much wood a log is.
pub(crate) const A_LOG: i16 = 100;

/// A building loses logs (`0x4980a0`): it has a shape again, holding all
/// the wood it takes, and is under way (`0x498140`); then for each log,
/// while the shape has wood, a pile with a log is laid where the building
/// stands and the shape has a log less, which shows on the building.
/// With no wood left the shape and the building are gone (`0x40b130`),
/// its cells pinned (see [`pin`]).
///
/// (The count of buildings its tribe has lost, `0x41b550`, is not
/// ported.)
fn lose_logs(world: &mut World, id: ThingId, logs: u8) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let (ThingClass::Building(_), at) = (thing.class, thing.pos) else {
        return;
    };
    let Some(shape) = reshape(world, id) else {
        return;
    };
    // One finished is under way again; one burning or coming down is
    // left so.
    if let Some(record) = world
        .things
        .get_mut(id)
        .and_then(|thing| thing.building.as_mut())
        .filter(|record| record.burning.is_none() && record.coming_down.is_none())
    {
        record.under_way = true;
    }
    let mut wood = world
        .things
        .get(shape)
        .and_then(|shape| shape.shape)
        .map_or(0, |site| site.wood);
    for _ in 0..logs {
        if wood <= 0 {
            break;
        }
        if wood::pile(world, at).is_some() {
            wood -= A_LOG;
            add_wood(world, shape, -A_LOG);
        }
    }
    under_way_cells(world, id, shape);
    let Some(site) = world.things.get(shape).and_then(|shape| shape.shape) else {
        return;
    };
    if site.wood < 1 {
        pin(world, &site);
        take_away(world, shape, &site);
        crate::downfall::count_lost(world, id);
        crate::downfall::remove(world, id);
    }
}

/// A building's cells are those of one under way again (`0x403a00`).
pub(crate) fn under_way_cells(world: &mut World, id: ThingId, shape: ThingId) {
    let Some(site) = world.things.get(shape).and_then(|shape| shape.shape) else {
        return;
    };
    let tribe = world.things.get(id).and_then(|thing| thing.tribe);
    let built = Built {
        building: id,
        tribe,
        under_way: true,
    };
    for (cx, cz, _) in cells(world, &site, cell::COVERED) {
        world.land.set_built(cx, cz, Some(built));
        world.land.mark_standing(cx, cz, true);
    }
}

/// A building's shape, which it has again, holding all the wood it
/// takes, if it had none (`0x498140`, but for the building's state).
pub(crate) fn reshape(world: &mut World, id: ThingId) -> Option<ThingId> {
    let thing = world.things.get(id)?;
    let ThingClass::Building(kind) = thing.class else {
        return None;
    };
    if let Some(shape) = thing
        .building?
        .shape
        .filter(|&shape| world.things.get(shape).is_some())
    {
        return Some(shape);
    }
    let shape = make_shape(world, id)?;
    let all = world.rules.wood_for(kind);
    if let Some(site) = world
        .things
        .get_mut(shape)
        .and_then(|shape| shape.shape.as_mut())
    {
        site.wood = all;
    }
    Some(shape)
}

/// A building is under way again (state 1, `0x4030c0`): it has its shape
/// again. (So is its look, and its add-on's, which are only seen.)
pub(crate) fn begin_again(world: &mut World, id: ThingId) {
    if let Some(record) = world
        .things
        .get_mut(id)
        .and_then(|thing| thing.building.as_mut())
    {
        record.under_way = true;
    }
    reshape(world, id);
    show_on_cells(world, id);
}

/// Has a building's cells show whether it is under way, as it now is.
pub(crate) fn show_on_cells(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let Some(record) = thing.building else {
        return;
    };
    let built = Built {
        building: id,
        tribe: thing.tribe,
        under_way: record.under_way,
    };
    for (cx, cz) in building_cells(world, id) {
        world.land.set_built(cx, cz, Some(built));
    }
}

/// A medium or large hut gets an add-on six times in sixteen: one of
/// three kinds, and all but the third can stand in two places, by the
/// point the hut was placed at.
fn give_add_on(world: &mut World, id: ThingId, placed: WorldPos) {
    if world.random.next() & 0xf < 10 {
        return;
    }
    let kind = (world.random.next() % 3) as u8;
    let place = if kind == 2 {
        2
    } else {
        world.random.next() as usize & 1
    };
    let Some(hut) = world.things.get(id) else {
        return;
    };
    let ThingClass::Building(model) = hut.class else {
        return;
    };
    let (tribe, look, angle, height) = (hut.tribe, hut.look, hut.angle, hut.height);
    let index = tribe.map_or(0, Tribe::index);
    let Some(at) = world
        .shapes
        .add_on_position(model, index, look, placed, angle, place)
    else {
        return;
    };
    let Some(add_on) = world.things.make(
        ThingClass::Marker(6, pop_world::building::ADD_ON),
        tribe,
        at,
    ) else {
        return;
    };
    add_on.angle = angle;
    add_on.look = kind;
    add_on.height = height;
    let add_on = add_on.id;
    if let Some(record) = world
        .things
        .get_mut(id)
        .and_then(|thing| thing.building.as_mut())
    {
        record.add_on = Some(add_on);
    }
}

/// A hut grows into the next size (`0x4050c0`): a building of that size
/// is made where it stood, to be built, and the hut is gone. Those who
/// were inside come out, and the braves among them are told to build
/// it; the shape of it has a log to begin with.
pub(crate) fn grow_hut(world: &mut World, id: ThingId, next: BuildingKind) {
    let Some(old) = world.things.get(id).cloned() else {
        return;
    };
    let Some(record) = old.building else {
        return;
    };
    let ThingClass::Building(kind) = old.class else {
        return;
    };
    // The hut it was goes as any building does, counted if damaged.
    crate::downfall::count_razed(world, id);
    let (tribe, look, angle, corner) = (old.tribe, old.look, old.angle, record.corner);
    let index = tribe.map_or(0, Tribe::index);
    // The new building draws a look, but keeps the hut's (`0x40b170`).
    world.random.next();
    let pos = world
        .shapes
        .position(next, index, look, corner, angle)
        .unwrap_or(corner);
    let height = world.land.height_at(pos);
    let Some(building) = world.things.make(ThingClass::Building(next), tribe, corner) else {
        return;
    };
    building.look = look;
    building.angle = angle;
    building.height = height;
    building.building = Some(Building::begun(corner, None));
    let new = building.id;
    world.things.move_to(new, pos);
    settle(world, new);
    // It is made finished, as a hut is a little short of its first
    // brave, and no more wood is wanted at its yard; only then is it
    // made to be built.
    head_start(world, new);
    let ended = building_yard(world, new)
        .is_some_and(|yard| wood::end_search_for(world, Quarter::of(yard)));
    if ended
        && let Some(record) = world
            .things
            .get_mut(new)
            .and_then(|thing| thing.building.as_mut())
    {
        record.wood_search = pop_world::wood::NO_SEARCH;
    }
    let built = Built {
        building: new,
        tribe,
        under_way: true,
    };
    if let Some(site) = shape_of(world, next, tribe, look, corner, angle) {
        for (cx, cz, _) in cells(world, &site, cell::COVERED) {
            world.land.set_built(cx, cz, Some(built));
            world.land.mark_standing(cx, cz, true);
        }
    }
    // The new building keeps the add-on the hut had. A medium or large
    // hut without one gets one six times in sixteen.
    if let Some(add_on) = record.add_on {
        if let Some(record) = world
            .things
            .get_mut(new)
            .and_then(|thing| thing.building.as_mut())
        {
            record.add_on = Some(add_on);
        }
    } else {
        give_add_on(world, new, corner);
    }
    // The hut goes. Unless more came to it than it holds, those inside
    // come out first, and its cells are free again (`0x403860`, which
    // would take its add-on away too, had it not been handed on).
    if !record.crowded {
        if let Some(hut) = world.things.get(id).cloned() {
            crate::territory::pulled_down(world, &hut);
        }
        for person in record.inside.into_iter().flatten() {
            let Some(mut thing) = world.things.get(person).cloned() else {
                continue;
            };
            huts::leave(world, &mut thing, id);
            world.things.put_back(thing);
        }
        if let Some(site) = shape_of(world, kind, tribe, look, corner, angle) {
            for (cx, cz, _) in cells(world, &site, cell::COVERED) {
                world.land.set_built(cx, cz, None);
                world.land.mark_standing(cx, cz, false);
                world.land.take(cx, cz, None);
            }
        }
    }
    world.things.remove(id);
    let Some(shape) = make_shape(world, new) else {
        return;
    };
    // Going under way, the building has its cells again, those the hut
    // had too.
    if let Some(site) = world.things.get(shape).and_then(|shape| shape.shape) {
        for (cx, cz, _) in cells(world, &site, cell::COVERED) {
            world.land.set_built(cx, cz, Some(built));
            world.land.mark_standing(cx, cz, true);
        }
    }
    add_wood(world, shape, GROWN_WITH);
    // Those that were inside are told to build it.
    for person in record.inside.into_iter().flatten() {
        let Some(thing) = world.things.get_mut(person) else {
            continue;
        };
        if thing.class != ThingClass::Person(PersonKind::Brave) {
            continue;
        }
        if let Some(person) = thing.person.as_mut() {
            person.give(Order::Build(shape));
            person.new_order = true;
        }
    }
}
