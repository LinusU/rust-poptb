//! Finding ways across the land, and walking them.
//!
//! One who finds its way does not walk straight at the place it is sent
//! to. A way there is looked for over the quarters of cells that are fit
//! to walk on, and kept as a route: a few places to walk to in turn, the
//! last of them in the cell it is going to. Others going the same way
//! walk the same route. See "Routes" in `docs/original-engine.md`.
//!
//! The search is the original's, step for step: the way it finds decides
//! where everyone walks. Not here yet: buildings being in the way, boats,
//! and what one does who finds no way.

use pop_world::route::{DEAD_ENDS, LONGEST_ROUTE};
use pop_world::{
    Aim, DeadEnd, FULL_TURN, Land, Pass, Quarter, Route, Routes, Slope, Thing, ThingClass, ThingId,
    VehicleKind, World, WorldPos,
};

use crate::motion::{cosine, sine};
use crate::{build, people};

/// Within this of a place on its route on both axes, a walker goes on to
/// the next.
const NEAR_ENOUGH: i32 = 0xe0;
/// A search gives up after this many steps.
const MOST_STEPS: u32 = 1500;
/// And when the way it is putting together has this many turns in it.
const MOST_TURNS: usize = 200;
/// How many turns a search that found no way is remembered for.
const REMEMBERED: u16 = 16;
/// A route is shared by one who starts within this many quarters of
/// where it starts.
const SHARED_WITHIN: i32 = 2;
/// A stretch of a route longer than this, in quarters along either
/// axis, gets a place in the middle.
const LONGEST_STRETCH: i32 = 0x80;
/// The search tries to cut a corner to up to this many places ahead.
const LOOKS_AHEAD: usize = 4;
/// How far the map is across, in quarters.
const ACROSS: i32 = 0x100;

/// A quarter of a cell, as the search counts them: not wrapped, so that
/// a way round the edge of the map is as plain as any other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Spot {
    x: i32,
    z: i32,
}

/// The four ways a search steps: towards +z, +x, -z and -x.
const STEPS: [(i32, i32); 4] = [(0, 1), (1, 0), (0, -1), (-1, 0)];

impl Spot {
    fn of(quarter: Quarter) -> Self {
        Self {
            x: quarter.x as i32,
            z: quarter.z as i32,
        }
    }

    fn quarter(self) -> Quarter {
        Quarter::new(self.x as u8, self.z as u8)
    }

    fn step(self, way: i32) -> Self {
        let (dx, dz) = STEPS[(way & 3) as usize];
        Self {
            x: self.x + dx,
            z: self.z + dz,
        }
    }
}

/// A straight line from one spot to another, as the steps along x and z
/// that come nearest to it.
#[derive(Debug, Clone, Copy)]
struct Line {
    along_x: i32,
    along_z: i32,
    across: i32,
    down: i32,
    balance: i32,
}

impl Line {
    fn between(from: Spot, to: Spot) -> Self {
        let (dx, dz) = (to.x - from.x, to.z - from.z);
        let mut along_x = if dx > 0 { 1 } else { 3 };
        let mut along_z = if dz > 0 { 0 } else { 2 };
        if from.x == to.x {
            along_x = along_z;
        }
        if from.z == to.z {
            along_z = along_x;
        }
        Self {
            along_x,
            along_z,
            across: dx.abs(),
            down: dz.abs(),
            balance: dz.abs() / 2 + dx.abs() / 2,
        }
    }

    /// The way of the next step.
    fn next(&mut self) -> i32 {
        if self.across <= self.balance {
            self.balance -= self.across;
            self.along_z
        } else {
            self.balance += self.down;
            self.along_x
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tracing {
    Going,
    Done,
    Stuck,
}

/// One of the two that feel their way round what is in the way, one
/// keeping it on either hand.
#[derive(Debug, Clone)]
struct Tracer {
    origin: Spot,
    at: Spot,
    /// Which hand: it turns this way when it can.
    turn: i32,
    way: i32,
    state: Tracing,
    /// It may be clear of what was in the way.
    away: bool,
    corners: Vec<Spot>,
}

struct Search<'a> {
    land: &'a Land,
    pass: Pass,
    /// For a way over the water, the cells of the other vehicles, which
    /// a boat does not go into.
    afloat: Option<&'a [(i32, i32)]>,
    slope: Slope,
    to: Spot,
    /// The way so far: the spots where it turns.
    path: Vec<Spot>,
}

impl Search<'_> {
    /// Whether one can step from a spot (`0x422020`): the ground there is
    /// fit to walk on, and all land. Afloat, the water there is open sea
    /// or along a shore with no more than two corners near land, and no
    /// other vehicle is in it.
    fn open(&self, from: Spot, way: i32) -> bool {
        let at = from.step(way).quarter();
        let (cx, cz) = at.cell();
        if !self.land.footing_for(at, self.slope, self.pass) {
            return false;
        }
        match self.afloat {
            None => self.land.is_all_land(cx, cz),
            Some(others) => {
                let cell = (cx.rem_euclid(128), cz.rem_euclid(128));
                self.land.land_corners(cx, cz) <= 2 && !others.contains(&cell)
            }
        }
    }

    /// Whether a spot is where the search is going: afloat, within a
    /// quarter of it is near enough.
    fn there(&self, at: Spot) -> bool {
        match self.afloat {
            None => at == self.to,
            Some(_) => (at.x - self.to.x).abs() <= 1 && (at.z - self.to.z).abs() <= 1,
        }
    }

    /// Whether one can walk the straight line between two spots.
    fn clear(&self, from: Spot, to: Spot) -> bool {
        let mut line = Line::between(from, to);
        let mut at = from;
        while at != to {
            let way = line.next();
            if !self.open(at, way) {
                return false;
            }
            at = at.step(way);
        }
        true
    }

    /// Leaves out the corners that can be cut: from each place on, the
    /// furthest of the next few that can be walked straight to comes
    /// next. Again and again until nothing more can be left out.
    fn straighten(&self, from: Spot, corners: &mut Vec<Spot>) {
        loop {
            let mut changed = false;
            let mut last = from;
            let (mut kept, mut at) = (0, 0);
            'corners: while at < corners.len() {
                for ahead in (1..=LOOKS_AHEAD).rev() {
                    if at + ahead < corners.len() && self.clear(last, corners[at + ahead]) {
                        at += ahead;
                        changed = true;
                        continue 'corners;
                    }
                }
                corners[kept] = corners[at];
                last = corners[kept];
                kept += 1;
                at += 1;
            }
            corners.truncate(kept);
            if !changed {
                break;
            }
        }
    }

    /// Looks for a way from a spot: straight for the place as far as that
    /// goes, and where something is in the way, round it by whichever
    /// hand gets clear of it first. Whether it got there.
    fn run(&mut self, from: Spot) -> bool {
        let mut at = from;
        let mut steps = 0;
        self.path.clear();
        'line: loop {
            let mut line = Line::between(at, self.to);
            loop {
                let way = line.next();
                if self.open(at, way) {
                    steps += 1;
                    at = at.step(way);
                } else {
                    self.path.push(at);
                    if self.path.len() >= MOST_TURNS {
                        return false;
                    }
                    let tracer = |turn: i32| Tracer {
                        origin: at,
                        at,
                        turn,
                        way: (way - turn) & 3,
                        state: Tracing::Going,
                        away: true,
                        corners: Vec::new(),
                    };
                    let mut tracers = [tracer(1), tracer(-1)];
                    let mut apart = false;
                    let first = loop {
                        self.trace(&mut tracers, 0, &mut apart);
                        self.trace(&mut tracers, 1, &mut apart);
                        if tracers[0].at != tracers[1].at {
                            apart = true;
                        }
                        steps += 2;
                        let states = [tracers[0].state, tracers[1].state];
                        if states == [Tracing::Stuck; 2] {
                            return false;
                        }
                        if let Some(done) = states.iter().position(|&state| state == Tracing::Done)
                        {
                            break done;
                        }
                        if steps > MOST_STEPS {
                            return false;
                        }
                    };
                    let mut corners = std::mem::take(&mut tracers[first].corners);
                    corners.dedup();
                    self.straighten(at, &mut corners);
                    let mut last = None;
                    for corner in corners {
                        if self.path.len() >= MOST_TURNS {
                            return false;
                        }
                        if last != Some(corner) {
                            self.path.push(corner);
                        }
                        last = Some(corner);
                    }
                    at = *self.path.last().expect("just added to");
                    if self.there(at) {
                        self.path.push(at);
                        return true;
                    }
                    continue 'line;
                }
                if at == self.to {
                    self.path.push(at);
                    return true;
                }
                if steps > MOST_STEPS {
                    return false;
                }
            }
        }
    }

    /// One step of a tracer: on along what is in the way, turning to keep
    /// it on its hand. It is done when it is past it: when the place is
    /// neither behind it nor on the far side of what it follows, it is
    /// back between where it started and the place, and the way it came
    /// is open before it.
    fn trace(&self, tracers: &mut [Tracer; 2], which: usize, apart: &mut bool) {
        let to = self.to;
        let tracer = &mut tracers[which];
        if tracer.state != Tracing::Going {
            return;
        }
        let mut turned = false;
        let mut noted = false;
        let mut open = false;
        for _ in 0..4 {
            if self.open(tracer.at, tracer.way) {
                open = true;
                break;
            }
            turned = true;
            tracer.way = (tracer.way - tracer.turn) & 3;
        }
        if !open {
            tracer.state = Tracing::Stuck;
            return;
        }
        let went = tracer.way;
        tracer.at = tracer.at.step(went);
        let at = tracer.at;
        let side = (tracer.turn + tracer.way) & 3;
        if self.open(at, side) {
            turned = true;
            tracer.way = side;
        }
        // Whether the place lies behind one going a way from a spot.
        let behind = |way: i32, at: Spot| match way & 3 {
            0 => to.z < at.z,
            1 => to.x < at.x,
            2 => at.z < to.z,
            _ => at.x < to.x,
        };
        if turned {
            tracer.corners.push(at);
            noted = true;
            tracer.away = !behind(went, at);
        }
        // Whether a spot is between where the tracer started and the
        // place, give or take one, along an axis.
        let between = |origin: i32, to: i32, at: i32| {
            if to <= origin {
                origin <= to || (at <= origin + 1 && to - 1 <= at)
            } else {
                origin - 1 <= at && at <= to + 1
            }
        };
        let mut done = at == to;
        if !done
            && tracer.away
            && !behind(tracer.way, at)
            && !behind(tracer.turn + tracer.way + 2, at)
            && between(tracer.origin.x, to.x, at.x)
            && between(tracer.origin.z, to.z, at.z)
            && at != tracer.origin
            && self.open(at, went)
        {
            let next = at.step(tracer.way);
            done = next.x == to.x || next.z == to.z || self.open(next, went);
        }
        if done {
            tracer.state = Tracing::Done;
            if !turned {
                tracer.corners.push(at);
                noted = true;
            }
        } else if *apart && tracers[0].at == tracers[1].at {
            // The two have met again. Head on, they have been all the
            // way round: what was in the way has the place shut in, or
            // where they started.
            if (tracers[1].way + 2) & 3 != tracers[0].way {
                *apart = false;
            } else {
                tracers[0].state = Tracing::Stuck;
                tracers[1].state = Tracing::Stuck;
            }
        }
        let tracer = &mut tracers[which];
        if noted && tracer.corners.len() + self.path.len() >= MOST_TURNS {
            tracer.state = Tracing::Stuck;
        }
    }
}

/// The place to look for a way to, and the same place counted the other
/// way round the map along either axis or both: if there is no way to
/// the first, the others are tried.
fn ways_round(from: Spot, to: Spot) -> Vec<Spot> {
    // What brings the place nearest along an axis, and the other way.
    let shifts = |from: i32, to: i32| {
        if to > from + ACROSS / 2 {
            (-ACROSS, 0)
        } else if from > to + ACROSS / 2 {
            (ACROSS, 0)
        } else {
            (0, (from - to).signum() * ACROSS)
        }
    };
    let (near_x, far_x) = shifts(from.x, to.x);
    let (near_z, far_z) = shifts(from.z, to.z);
    let shifted = |dx: i32, dz: i32| Spot {
        x: to.x + dx,
        z: to.z + dz,
    };
    let mut ways = vec![shifted(near_x, near_z)];
    if far_x != near_x && far_z != near_z {
        ways.push(shifted(far_x, near_z));
        ways.push(shifted(near_x, far_z));
        ways.push(shifted(far_x, far_z));
    } else if far_x != near_x {
        ways.push(shifted(far_x, near_z));
    } else {
        ways.push(shifted(near_x, far_z));
    }
    ways
}

/// Looks for a way between two quarters of cells: over gentle ground
/// first, then over any that can be walked on. Where it starts and the
/// spots where it turns, the last of them the one to get to; none if the
/// two are the same. `None` if there is no way. `searches` counts the
/// tries.
fn way(
    land: &Land,
    pass: Pass,
    afloat: Option<&[(i32, i32)]>,
    from: Quarter,
    to: Quarter,
    searches: &mut u16,
) -> Option<(Spot, Vec<Spot>)> {
    let from_spot = Spot::of(from);
    if from == to {
        return Some((from_spot, Vec::new()));
    }
    let (cx, cz) = to.cell();
    if afloat.is_none() && land.is_sea(cx, cz) {
        return None;
    }
    let from = from_spot;
    for to in ways_round(from, Spot::of(to)) {
        for slope in [Slope::Gentle, Slope::Any] {
            let mut search = Search {
                land,
                pass,
                afloat,
                slope,
                to,
                path: Vec::new(),
            };
            *searches = searches.wrapping_add(1);
            if !search.run(from) {
                continue;
            }
            let mut path = std::mem::take(&mut search.path);
            path.dedup();
            search.straighten(from, &mut path);
            return Some((from, path));
        }
    }
    None
}

/// Looks for a way between two quarters of cells, and gives the places
/// to walk to in turn.
fn find(
    land: &Land,
    pass: Pass,
    afloat: Option<&[(i32, i32)]>,
    from: Quarter,
    to: Quarter,
    searches: &mut u16,
) -> Option<Vec<Quarter>> {
    let (from, path) = way(land, pass, afloat, from, to, searches)?;
    // A long stretch gets a place in its middle.
    let mut places = Vec::new();
    let mut last = from;
    for spot in path {
        if (spot.x - last.x).abs() >= LONGEST_STRETCH || (spot.z - last.z).abs() >= LONGEST_STRETCH
        {
            let middle = Spot {
                x: (spot.x + last.x) >> 1,
                z: (spot.z + last.z) >> 1,
            };
            places.push(middle.quarter());
        }
        places.push(spot.quarter());
        last = spot;
    }
    places.truncate(LONGEST_ROUTE);
    Some(places)
}

/// How long the way between two quarters of cells is, as a search for
/// one of a tribe's people, who may go into some buildings, finds it: in steps from quarter to quarter
/// along x or z. `None` if there is no way. No route is made of it, but
/// the search counts as one of the tribe's.
pub(crate) fn measure(
    world: &mut World,
    tribe: Option<pop_world::Tribe>,
    pass: Pass,
    from: Quarter,
    to: Quarter,
) -> Option<i32> {
    let mut unowned = 0;
    let searches = tribe.map_or(&mut unowned, |tribe| {
        &mut world.routes.searches[tribe.index()]
    });
    let (from, path) = way(&world.land, pass, None, from, to, searches)?;
    let mut last = from;
    let mut steps = 0;
    for spot in path {
        steps += (spot.x - last.x).abs() + (spot.z - last.z).abs();
        last = spot;
    }
    Some(steps)
}

/// The place one walks to for a place of a route: the middle of its cell.
/// A route with no places has the middle of the cell it starts in.
fn waypoint(route: &Route, at: usize) -> WorldPos {
    route.places.get(at).unwrap_or(&route.from).cell_middle()
}

/// A route that others are walking and that will do for one going
/// between two places: one to the same place, from the same place or
/// near it.
fn shared(routes: &Routes, held: u16, from: Quarter, to: Quarter) -> Option<u16> {
    let near = |a: u8, b: u8| {
        let apart = (a as i32 - b as i32).abs();
        let apart = if apart > ACROSS / 2 {
            ACROSS - apart
        } else {
            apart
        };
        apart <= SHARED_WITHIN
    };
    routes.lately_taken().find(|&slot| {
        routes.get(slot).is_some_and(|route| {
            route.walkers != 0
                && slot != held
                && route.to == to
                && near(route.from.x, from.x)
                && near(route.from.z, from.z)
        })
    })
}

/// The boat in the cell of a quarter, if it is not land all over
/// (`0x4665c0`): a way from there is looked for over the water.
fn boat_at(world: &World, at: Quarter) -> Option<ThingId> {
    let (cx, cz) = at.cell();
    if world.land.is_all_land(cx, cz) {
        return None;
    }
    world
        .things
        .in_cell(cx.rem_euclid(128) as usize, cz.rem_euclid(128) as usize)
        .find(|&id| {
            world
                .things
                .get(id)
                .is_some_and(|thing| thing.class == ThingClass::Vehicle(VehicleKind::Boat))
        })
}

/// The cells of the vehicles but one.
fn others(world: &World, but: ThingId) -> Vec<(i32, i32)> {
    world
        .things
        .iter()
        .filter(|thing| matches!(thing.class, ThingClass::Vehicle(_)) && thing.id != but)
        .map(|thing| {
            let (cx, cz) = thing.pos.cell();
            (cx as i32, cz as i32)
        })
        .collect()
}

/// Makes a route between two places, if there is a way. A search that
/// finds none is remembered for a while, and not made again meanwhile.
fn make(world: &mut World, thing: &mut Thing, from: Quarter, to: Quarter) -> Option<u16> {
    let cells = |quarter: Quarter| Quarter::new(quarter.x & 0xfe, quarter.z & 0xfe);
    let pass = people::pass(world, thing);
    let afloat = boat_at(world, from).map(|boat| others(world, boat));
    let motion = thing.motion.as_mut()?;
    let routes = &mut world.routes;
    motion.no_way = false;
    let known = routes.dead_ends.iter().any(|dead_end| {
        dead_end.turns_left != 0 && dead_end.from == cells(from) && dead_end.to == cells(to)
    });
    if known {
        motion.no_way = true;
        return None;
    }
    let slot = routes.free_slot()?;
    motion.goal_moved = false;
    let mut unowned = 0;
    let searches = thing
        .tribe
        .map_or(&mut unowned, |tribe| &mut routes.searches[tribe.index()]);
    match find(&world.land, pass, afloat.as_deref(), from, to, searches) {
        Some(places) => {
            routes.set(
                slot,
                Route {
                    walkers: 0,
                    from,
                    to,
                    places,
                },
            );
            Some(slot)
        }
        None => {
            // It takes the place of the one soonest forgotten.
            let mut oldest = 0;
            for index in 1..DEAD_ENDS {
                if routes.dead_ends[index].turns_left < routes.dead_ends[oldest].turns_left {
                    oldest = index;
                }
            }
            routes.dead_ends[oldest] = DeadEnd {
                turns_left: REMEMBERED,
                from: cells(from),
                to: cells(to),
            };
            motion.no_way = true;
            None
        }
    }
}

/// Has a route made for a person from where it is to a place, if there
/// is a way, as though it were to go there, but does not send it
/// (`0x4ea6b0`, `0x4ea970`). From a building's cell the way is looked
/// for from its yard, and to one it may not go into, to its yard; from
/// and to the shore, the land beside it. One in a vehicle looks for its
/// way from where the vehicle is, and to the place itself. With no way
/// found it is not marked as having none.
pub(crate) fn try_way(world: &mut World, thing: &mut Thing, to: WorldPos) {
    let from = thing.pos;
    try_way_from(world, thing, from, to);
}

/// The same from somewhere else than where the person is. Whether a way
/// was found.
pub(crate) fn try_way_from(
    world: &mut World,
    thing: &mut Thing,
    from: WorldPos,
    to: WorldPos,
) -> bool {
    let (cx, cz) = from.cell();
    let (gx, gz) = to.cell();
    let pass = people::pass(world, thing);
    let yard_of = |built: Option<pop_world::Built>| {
        built.and_then(|built| build::building_yard(world, built.building))
    };
    let from = yard_of(world.land.built(cx as i32, cz as i32)).unwrap_or(from);
    let barred = world
        .land
        .built(gx as i32, gz as i32)
        .filter(|&built| !pass.lets_in(built));
    let to = yard_of(barred).unwrap_or(to);
    let (from, to) = match vehicle_at(world, thing) {
        Some(at) => (at, to),
        None => (
            inland(&world.land, from).unwrap_or(from),
            inland(&world.land, to).unwrap_or(to),
        ),
    };
    let found = make(world, thing, Quarter::of(from), Quarter::of(to)).is_some();
    if !found && let Some(motion) = thing.motion.as_mut() {
        motion.no_way = false;
    }
    found
}

/// Where the vehicle is that a person is in, if it is in one.
fn vehicle_at(world: &World, thing: &Thing) -> Option<WorldPos> {
    let vehicle = thing.person?.vehicle?;
    world.things.get(vehicle).map(|vehicle| vehicle.pos)
}

/// Has a person give up the route it is walking.
pub(crate) fn give_up(routes: &mut Routes, thing: &mut Thing) {
    if let Some(motion) = thing.motion.as_mut()
        && motion.route != 0
    {
        routes.leave(motion.route);
        motion.route = 0;
        motion.route_at = 0;
    }
}

/// Most cells sent to that are kept.
const SENT_TO_KEPT: usize = 16;

/// Where one in a vehicle is sent instead of a place (`0x4ec3f0`): for a
/// balloon, or a boat sent to a cell that was sea all over when last set
/// up, the middle of the nearest cell, in rings 0 to 31 about the place's
/// (mode 2 of `0x49a2f0`), that no other vehicle is in, that for a boat
/// is sea all over, and that no other has been sent to since the last
/// count; that cell is kept, while fewer than 16 are. With none, the
/// place itself.
fn for_vehicle(world: &mut World, thing: &Thing, to: WorldPos) -> WorldPos {
    let Some(vehicle) = thing.person.and_then(|person| person.vehicle) else {
        return to;
    };
    let Some(ThingClass::Vehicle(kind)) = world.things.get(vehicle).map(|vehicle| vehicle.class)
    else {
        return to;
    };
    let boat = kind == VehicleKind::Boat;
    let (x, z) = ((to.x >> 8) as u8 & 0xfe, (to.z >> 8) as u8 & 0xfe);
    let sea = |(x, z): (u8, u8)| world.land.is_set_up_sea((x >> 1) as i32, (z >> 1) as i32);
    if boat && !sea((x, z)) {
        return to;
    }
    let free = |(x, z): (u8, u8)| {
        !world
            .things
            .in_cell((x >> 1) as usize, (z >> 1) as usize)
            .any(|other| {
                other != vehicle
                    && world
                        .things
                        .get(other)
                        .is_some_and(|other| matches!(other.class, ThingClass::Vehicle(_)))
            })
    };
    let Some(cell) = crate::rings::cells_from(0, 0, 31)
        .map(|(dx, dz)| {
            (
                x.wrapping_add((dx * 2) as u8),
                z.wrapping_add((dz * 2) as u8),
            )
        })
        .find(|&cell| {
            (!boat || sea(cell)) && free(cell) && !world.vehicles_sent_to.contains(&cell)
        })
    else {
        return to;
    };
    if world.vehicles_sent_to.len() < SENT_TO_KEPT {
        world.vehicles_sent_to.push(cell);
    }
    WorldPos::new(((cell.0 as u16) + 1) << 8, ((cell.1 as u16) + 1) << 8)
}

/// The land beside a place on the shore: a cell's width from it, away
/// from the water. `None` for a place that is not on the shore.
fn inland(land: &Land, at: WorldPos) -> Option<WorldPos> {
    let (cx, cz) = at.cell();
    let shore = land.shore(cx as i32, cz as i32)?;
    let away = shore.towards_water + FULL_TURN / 2;
    Some(at.offset((sine(away) << 9) >> 16, (cosine(away) << 9) >> 16))
}

/// Sends a person to a place. One who finds its way gets a route there,
/// its own or one that others walk already, and its waypoint is the
/// first place of it. Anyone else, and one for whom no way is found, has
/// the place itself for waypoint.
///
/// A place on the shore is not walked to but the land beside it, and if
/// that is where the person was sent, there is where it goes. So is the
/// yard of a building that the person may not go into. One in a vehicle
/// looks for its way from where the vehicle is, and not from or to the
/// land beside the shore. One in a building
/// looks for its way from the building's yard, and one going from a cell
/// of a building or shape to another of the same looks for none. During
/// Armageddon nobody looks for a way (flag `0x400000` of `0x895da4`).
pub(crate) fn send(world: &mut World, thing: &mut Thing, to: WorldPos) {
    let to = for_vehicle(world, thing, to);
    let routes_off = world.armageddon.is_some();
    let (cx, cz) = thing.pos.cell();
    let (gx, gz) = to.cell();
    let here = world.land.taken_by(cx as i32, cz as i32);
    let within = here.is_some() && here == world.land.taken_by(gx as i32, gz as i32);
    let pass = people::pass(world, thing);
    let yard_of = |built: Option<pop_world::Built>| {
        built.and_then(|built| build::building_yard(world, built.building))
    };
    let start = yard_of(world.land.built(cx as i32, cz as i32)).unwrap_or(thing.pos);
    let barred = world
        .land
        .built(gx as i32, gz as i32)
        .filter(|&built| !pass.lets_in(built));
    let barred = yard_of(barred);
    let vehicle = vehicle_at(world, thing);
    let (Some(person), Some(motion)) = (thing.person.as_mut(), thing.motion.as_mut()) else {
        return;
    };
    person.goal = to;
    motion.no_way = false;
    if motion.finds_way && !within && !routes_off {
        let goal = barred.unwrap_or(to);
        let (from, moved) = match vehicle {
            Some(at) => (at, barred),
            None => (
                inland(&world.land, start).unwrap_or(start),
                inland(&world.land, goal).or(barred),
            ),
        };
        if let Some(moved) = moved {
            person.goal = moved;
        }
        let (from, to) = (Quarter::of(from), Quarter::of(person.goal));
        let slot =
            shared(&world.routes, motion.route, from, to).or_else(|| make(world, thing, from, to));
        if let Some(motion) = thing.motion.as_mut() {
            motion.walked = 0;
            motion.goal_moved |= moved.is_some();
        }
        if let Some(slot) = slot {
            give_up(&mut world.routes, thing);
            world.routes.join(slot);
            if let (Some(motion), Some(route)) = (thing.motion.as_mut(), world.routes.get(slot)) {
                motion.asks_again = false;
                motion.route = slot;
                motion.route_at = 0;
                motion.waypoint = waypoint(route, 0);
            }
            follow(world, thing);
            return;
        }
    }
    give_up(&mut world.routes, thing);
    if let (Some(person), Some(motion)) = (thing.person, thing.motion.as_mut()) {
        motion.waypoint = person.goal;
    }
}

/// Near enough to the place on its route that it is walking to, a person
/// goes on to the next, and steers by that then, whatever it steered by
/// before. After the last comes the place it is going to itself, and the
/// route is given up. But a route may end short of there, a long way
/// being found a stretch at a time: then the person asks for another.
pub(crate) fn follow(world: &mut World, thing: &mut Thing) {
    let (Some(person), Some(motion)) = (thing.person, thing.motion.as_mut()) else {
        return;
    };
    if motion.route == 0 || motion.lost_footing {
        return;
    }
    let Some(route) = world.routes.get(motion.route) else {
        return;
    };
    let at = motion.route_at as usize;
    let place = waypoint(route, at);
    let (dx, dz) = thing.pos.delta_to(place);
    if dx.abs() > NEAR_ENOUGH || dz.abs() > NEAR_ENOUGH {
        return;
    }
    if at + 1 < route.places.len() {
        motion.route_at += 1;
        motion.waypoint = waypoint(route, at + 1);
    } else if !Quarter::of(person.goal).shares_cell(Quarter::of(place)) {
        motion.asks_again = true;
        return;
    } else {
        world.routes.leave(motion.route);
        motion.route = 0;
        motion.route_at = 0;
        motion.waypoint = person.goal;
    }
    motion.aim = Aim::Point(motion.waypoint);
    motion.re_aim = true;
}

/// What the start of a turn does to the routes: the tribes' searches are
/// counted anew.
pub fn begin_turn(routes: &mut Routes) {
    routes.searches = [0; 4];
}

/// What the end of a turn does to the routes: the searches that found no
/// way are a turn nearer to being forgotten.
pub fn end_turn(routes: &mut Routes) {
    for dead_end in &mut routes.dead_ends {
        dead_end.turns_left = dead_end.turns_left.saturating_sub(1);
    }
}
