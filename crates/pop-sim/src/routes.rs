//! Finding ways across the land, and walking them.
//!
//! One who finds its way does not walk straight at the place it is sent
//! to. A way there is looked for over the quarters of cells that are fit
//! to walk on, and kept as a route: a few places to walk to in turn, the
//! last of them in the cell it is going to. Others going the same way
//! walk the same route. See "Routes" in `docs/original-engine.md`.
//!
//! The search is the original's, step for step: the way it finds decides
//! where everyone walks. One in a vehicle finds its way over the water,
//! and may go over onto the land and back on the way. Not here yet:
//! buildings being in the way, those on foot looking for a boat to take,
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
/// How near the place of a boat on its route one on foot comes to get
/// in.
const NEAR_BOAT: i32 = 0x240;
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
/// a way round the edge of the map is as plain as any other. Whether one
/// there is over the water goes with it; two spots are the same if they
/// are at the same place.
#[derive(Debug, Clone, Copy)]
struct Spot {
    x: i32,
    z: i32,
    afloat: bool,
}

impl PartialEq for Spot {
    fn eq(&self, other: &Self) -> bool {
        self.x == other.x && self.z == other.z
    }
}

impl Eq for Spot {}

/// The four ways a search steps: towards +z, +x, -z and -x.
const STEPS: [(i32, i32); 4] = [(0, 1), (1, 0), (0, -1), (-1, 0)];

impl Spot {
    fn of(quarter: Quarter, afloat: bool) -> Self {
        Self {
            x: quarter.x as i32,
            z: quarter.z as i32,
            afloat,
        }
    }

    fn quarter(self) -> Quarter {
        Quarter::new(self.x as u8, self.z as u8)
    }

    /// The cell it is in, wrapped.
    fn cell(self) -> (i32, i32) {
        ((self.x >> 1).rem_euclid(128), (self.z >> 1).rem_euclid(128))
    }

    fn step(self, way: i32) -> Self {
        let (dx, dz) = STEPS[(way & 3) as usize];
        Self {
            x: self.x + dx,
            z: self.z + dz,
            afloat: self.afloat,
        }
    }

    /// Within a quarter of another on both axes.
    fn near(self, other: Spot) -> bool {
        (self.x - other.x).abs() <= 1 && (self.z - other.z).abs() <= 1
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

/// What a step comes to (`0x422020`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Open,
    Shut,
    /// From the water onto the land, or from the land into a vehicle on
    /// the water: the way goes on, but the spot after is over the other.
    Over,
}

/// What one going along a way carries as it steps (`0x64f4a0` for the
/// search, and one each for those that feel their way round): the
/// vehicle it is in, and the cell it last stepped into, with whether it
/// could, which holds for the next step into that cell.
#[derive(Debug, Clone, Copy, Default)]
struct Stepping {
    vehicle: Option<ThingId>,
    last: Option<((i32, i32), bool)>,
}

impl Stepping {
    fn new(vehicle: Option<ThingId>) -> Self {
        Self {
            vehicle,
            last: None,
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
    stepping: Stepping,
}

/// How a search came out (`0x421130`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ran {
    Found,
    Failed,
    /// The two feeling their way round met head on: the place is shut in,
    /// or where it started. No more is tried for this place but over
    /// other ground.
    ShutIn,
}

struct Search<'a> {
    world: &'a World,
    land: &'a Land,
    pass: Pass,
    slope: Slope,
    /// It may go from the water onto the land and back (`0x9557c5`): one
    /// in a vehicle.
    switching: bool,
    /// Afloat, it goes onto the land only once this is 0 (`0x9557c6`);
    /// it is one less each time it starts afresh after getting round
    /// something.
    wait: u8,
    to: Spot,
    /// The way ended beside the place, and the place, last, is on land.
    landed: bool,
    /// The way so far: the spots where it turns.
    path: Vec<Spot>,
    stepping: Stepping,
}

impl Search<'_> {
    /// Whether it may go over from the water onto the land, or the other
    /// way, from a spot (`0x6513d7`).
    fn switching_from(&self, from: Spot) -> bool {
        self.switching && (self.wait == 0 || !from.afloat)
    }

    /// Whether a vehicle may be in a cell (`0x464f90`).
    fn fits(&self, vehicle: Option<ThingId>, (cx, cz): (i32, i32)) -> bool {
        let Some(id) = vehicle else {
            return false;
        };
        match self.world.things.get(id).map(|thing| thing.class) {
            Some(ThingClass::Vehicle(kind)) => crate::vehicles::fits(self.world, id, kind, cx, cz),
            _ => false,
        }
    }

    /// Whether no vehicle but one is in a cell (`0x465510`).
    fn no_other_vehicle(&self, (cx, cz): (i32, i32), but: Option<ThingId>) -> bool {
        !self
            .world
            .things
            .in_cell(cx as usize, cz as usize)
            .any(|id| {
                Some(id) != but
                    && self
                        .world
                        .things
                        .get(id)
                        .is_some_and(|thing| matches!(thing.class, ThingClass::Vehicle(_)))
            })
    }

    /// The boat in a cell one on the land may get into (`0x4663c0`): the
    /// first in it, not full, at rest by the shore, empty or with one of
    /// one's own tribe driving, and not held to a computer player's task.
    fn boat_to_board(&self, cell: (i32, i32)) -> Option<ThingId> {
        boat_to_board(self.world, self.pass.tribe, cell)
    }

    /// What one step from a spot comes to (`0x422020`). The ground there
    /// must be fit to walk on. On the land, the cell stepped into must be
    /// land all over; or along the shore, when it may go over, with a
    /// boat in it to get into other than its own. Over the water, the
    /// cell must be open sea, or along a shore with no more than two
    /// corners near land, with no other vehicle in it; or land all over,
    /// when it may go over and its vehicle may be in the cell it leaves.
    fn step(&self, from: Spot, way: i32, stepping: &mut Stepping) -> Step {
        let at = from.step(way);
        if !self.land.footing_for(at.quarter(), self.slope, self.pass) {
            return Step::Shut;
        }
        let cell = at.cell();
        if let Some((last, open)) = stepping.last
            && last == cell
        {
            return if open { Step::Open } else { Step::Shut };
        }
        let (cx, cz) = cell;
        let all_land = self.land.is_all_land(cx, cz);
        let shore = !all_land && !self.land.is_set_up_sea(cx, cz);
        let mut over = false;
        let open = if !from.afloat {
            // (A building on the cell, flag 2, is not looked at.)
            if all_land {
                true
            } else if shore && self.switching_from(from) {
                match self.boat_to_board(cell) {
                    Some(boat) if Some(boat) != stepping.vehicle => {
                        stepping.vehicle = Some(boat);
                        over = true;
                        true
                    }
                    _ => false,
                }
            } else {
                false
            }
        } else if all_land {
            over = self.switching_from(from) && self.fits(stepping.vehicle, from.cell());
            over
        } else {
            (!shore || self.land.land_corners(cx, cz) <= 2)
                && self.no_other_vehicle(cell, stepping.vehicle)
        };
        if over {
            stepping.last = None;
            return Step::Over;
        }
        stepping.last = Some((cell, open));
        if open { Step::Open } else { Step::Shut }
    }

    /// Whether a spot is where the search is going: afloat, within a
    /// quarter of it is near enough.
    fn there(&self, at: Spot) -> bool {
        if at.afloat {
            at.near(self.to)
        } else {
            at == self.to
        }
    }

    /// Whether a spot afloat is in one of the cells round the place's, on
    /// the land, and the vehicle may be in that cell: there the way may
    /// end (`0x651370`, set up by `0x420f80`).
    fn beside(&self, at: Spot, vehicle: Option<ThingId>) -> bool {
        if !at.afloat || self.to.afloat {
            return false;
        }
        let (dx, dz) = (
            (at.x & !1) - (self.to.x & !1),
            (at.z & !1) - (self.to.z & !1),
        );
        dx.abs() <= 2 && dz.abs() <= 2 && (dx, dz) != (0, 0) && self.fits(vehicle, at.cell())
    }

    /// Whether one can go the straight line between two spots, over what
    /// the first is over, not going over to the other (`0x421cb0`).
    fn clear(&self, from: Spot, to: Spot) -> bool {
        let mut line = Line::between(from, to);
        let mut at = from;
        let mut stepping = Stepping::new(self.stepping.vehicle);
        let search = Search {
            switching: false,
            ..self.borrowed()
        };
        while at != to {
            let way = line.next();
            if search.step(at, way, &mut stepping) == Step::Shut {
                return false;
            }
            at = at.step(way);
        }
        true
    }

    /// The same search, without its way so far.
    fn borrowed(&self) -> Search<'_> {
        Search {
            world: self.world,
            land: self.land,
            pass: self.pass,
            slope: self.slope,
            switching: self.switching,
            wait: self.wait,
            to: self.to,
            landed: false,
            path: Vec::new(),
            stepping: self.stepping,
        }
    }

    /// Leaves out the corners that can be cut: from each place on, the
    /// furthest of the next few over the same as it, land or water, that
    /// can be gone to straight comes next. Again and again until nothing
    /// more can be left out (`0x421b70`).
    fn straighten(&self, from: Spot, corners: &mut Vec<Spot>) {
        loop {
            let mut changed = false;
            let mut last = from;
            let (mut kept, mut at) = (0, 0);
            'corners: while at < corners.len() {
                for ahead in (1..=LOOKS_AHEAD).rev() {
                    if at + ahead < corners.len()
                        && corners[at + ahead].afloat == last.afloat
                        && self.clear(last, corners[at + ahead])
                    {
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
    /// hand gets clear of it first; going over from the water to the land
    /// or back on the way where it may.
    fn run(&mut self, from: Spot) -> Ran {
        let mut at = from;
        let mut steps = 0;
        self.path.clear();
        'line: loop {
            self.stepping.last = None;
            let mut line = Line::between(at, self.to);
            loop {
                let way = line.next();
                let mut stepping = self.stepping;
                let step = self.step(at, way, &mut stepping);
                self.stepping = stepping;
                match step {
                    Step::Open => {
                        steps += 1;
                        at = at.step(way);
                    }
                    Step::Over => {
                        steps += 1;
                        self.path.push(at);
                        at = at.step(way);
                        at.afloat = !at.afloat;
                        self.path.push(at);
                        if self.path.len() >= MOST_TURNS {
                            return Ran::Failed;
                        }
                    }
                    Step::Shut => {
                        self.path.push(at);
                        if self.path.len() >= MOST_TURNS {
                            return Ran::Failed;
                        }
                        if self.beside(at, self.stepping.vehicle) {
                            self.path.push(at);
                            self.path.push(self.to);
                            self.landed = true;
                            return Ran::Found;
                        }
                        let tracer = |turn: i32| Tracer {
                            origin: at,
                            at,
                            turn,
                            way: (way - turn) & 3,
                            state: Tracing::Going,
                            away: true,
                            corners: Vec::new(),
                            stepping: Stepping::new(self.stepping.vehicle),
                        };
                        let mut tracers = [tracer(1), tracer(-1)];
                        let mut apart = false;
                        let mut shut_in = false;
                        let first = loop {
                            self.trace(&mut tracers, 0, &mut apart, &mut shut_in);
                            self.trace(&mut tracers, 1, &mut apart, &mut shut_in);
                            if tracers[0].at != tracers[1].at {
                                apart = true;
                            }
                            steps += 2;
                            let states = [tracers[0].state, tracers[1].state];
                            if states == [Tracing::Stuck; 2] {
                                return if shut_in { Ran::ShutIn } else { Ran::Failed };
                            }
                            if let Some(done) =
                                states.iter().position(|&state| state == Tracing::Done)
                            {
                                break done;
                            }
                            if steps > MOST_STEPS {
                                return Ran::Failed;
                            }
                        };
                        let mut corners = std::mem::take(&mut tracers[first].corners);
                        corners.dedup();
                        self.straighten(at, &mut corners);
                        let mut last = None;
                        for corner in corners {
                            if self.path.len() >= MOST_TURNS {
                                return Ran::Failed;
                            }
                            if last != Some(corner) {
                                self.path.push(corner);
                            }
                            last = Some(corner);
                        }
                        self.stepping.vehicle = tracers[first].stepping.vehicle;
                        at = *self.path.last().expect("just added to");
                        if self.there(at) {
                            self.path.push(at);
                            return Ran::Found;
                        }
                        self.wait = self.wait.saturating_sub(1);
                        continue 'line;
                    }
                }
                if at == self.to {
                    self.path.push(at);
                    return Ran::Found;
                }
                if steps > MOST_STEPS {
                    return Ran::Failed;
                }
            }
        }
    }

    /// One step of a tracer (`0x4222d0`): on along what is in the way,
    /// turning to keep it on its hand. It is done when it is past it: when
    /// the place is neither behind it nor on the far side of what it
    /// follows, it is back between where it started and the place, and
    /// the way it came is open before it; or when it goes over from the
    /// water to the land or back, or comes beside the place to land.
    fn trace(&self, tracers: &mut [Tracer; 2], which: usize, apart: &mut bool, shut_in: &mut bool) {
        let to = self.to;
        let tracer = &mut tracers[which];
        if tracer.state != Tracing::Going {
            return;
        }
        let mut turned = false;
        let mut noted = false;
        let mut step = Step::Shut;
        for _ in 0..4 {
            step = self.step(tracer.at, tracer.way, &mut tracer.stepping);
            if step != Step::Shut {
                break;
            }
            turned = true;
            tracer.way = (tracer.way - tracer.turn) & 3;
        }
        if step == Step::Shut {
            tracer.state = Tracing::Stuck;
            return;
        }
        if step == Step::Over {
            tracer.corners.push(tracer.at);
            tracer.at = tracer.at.step(tracer.way);
            tracer.at.afloat = !tracer.at.afloat;
            tracer.corners.push(tracer.at);
            tracer.state = Tracing::Done;
            if !turned {
                tracer.corners.push(tracer.at);
            }
            if tracer.corners.len() + self.path.len() >= MOST_TURNS {
                tracer.state = Tracing::Stuck;
            }
            return;
        }
        let went = tracer.way;
        tracer.at = tracer.at.step(went);
        let at = tracer.at;
        let side = (tracer.turn + tracer.way) & 3;
        let sideways = self.step(at, side, &mut tracer.stepping);
        if sideways != Step::Shut {
            turned = true;
            tracer.way = side;
            if sideways == Step::Over {
                if self.beside(at, tracer.stepping.vehicle) {
                    tracer.corners.push(at);
                    tracer.at = to;
                    tracer.state = Tracing::Done;
                    if tracer.corners.len() + self.path.len() >= MOST_TURNS {
                        tracer.state = Tracing::Stuck;
                    }
                    return;
                }
                if !at.afloat {
                    tracer.stepping.vehicle = None;
                }
            }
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
        let mut done = at == to || (at.afloat && at.near(to));
        if !done
            && tracer.away
            && !behind(tracer.way, at)
            && !behind(tracer.turn + tracer.way + 2, at)
            && between(tracer.origin.x, to.x, at.x)
            && between(tracer.origin.z, to.z, at.z)
            && at != tracer.origin
            && self.step(at, went, &mut tracer.stepping) != Step::Shut
        {
            let next = at.step(tracer.way);
            done = next.x == to.x
                || next.z == to.z
                || self.step(next, went, &mut tracer.stepping) != Step::Shut;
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
                *shut_in = true;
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
        afloat: to.afloat,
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

/// The boat in a cell one of a tribe on the land may get into
/// (`0x4663c0`, `0x4664c0`): the first in it, not full, at rest by the
/// shore, empty or with one of the tribe driving, and not held to a
/// computer player's task. (Held to a person's tribe's task, as never
/// happens, it would do.)
pub(crate) fn boat_to_board(
    world: &World,
    tribe: Option<pop_world::Tribe>,
    (cx, cz): (i32, i32),
) -> Option<ThingId> {
    let things = &world.things;
    let boat = things.in_cell(cx as usize, cz as usize).find(|&id| {
        things
            .get(id)
            .is_some_and(|thing| thing.class == ThingClass::Vehicle(VehicleKind::Boat))
    })?;
    let record = things.get(boat)?.vehicle?;
    let driver_tribe = record.aboard[0]
        .and_then(|driver| things.get(driver))
        .and_then(|driver| driver.tribe);
    (record.flags & 0x1_0000 == 0
        && record.task == 0
        && (record.got_in as usize) < pop_world::vehicle::seats(VehicleKind::Boat)
        && crate::drive::at_rest(world, boat)
        && (record.got_in == 0 || driver_tribe == tribe))
        .then_some(boat)
}

/// Whether a person may get into a vehicle, and for a computer player's
/// it is held for no task (`0x4f2490`).
fn may_take(world: &World, id: ThingId, person: &Thing) -> bool {
    let computer = person
        .tribe
        .is_some_and(|tribe| world.tribes[tribe.index()].player == crate::build::COMPUTER);
    let held = world
        .things
        .get(id)
        .and_then(|vehicle| vehicle.vehicle)
        .is_some_and(|record| record.task != 0);
    crate::vehicles::may_board(world, id, person) && !(computer && held)
}

/// A balloon in a cell that a person may get into (`0x4664c0`): the
/// first there, if it may.
fn balloon_to_board(world: &World, person: &Thing, (cx, cz): (i32, i32)) -> Option<ThingId> {
    let things = &world.things;
    let balloon = things.in_cell(cx as usize, cz as usize).find(|&id| {
        things
            .get(id)
            .is_some_and(|thing| thing.class == ThingClass::Vehicle(VehicleKind::Balloon))
    })?;
    may_take(world, balloon, person).then_some(balloon)
}

/// Looks for a way between two quarters of cells (`0x420840`): over
/// gentle ground first, then over any that can be walked on. Where it
/// starts and the spots where it turns, the last of them the one to get
/// to; none if the two are the same; and whether it ended beside the
/// place to land. `None` if there is no way. `searches` counts the tries.
///
/// It starts over the water in a cell part sea with a boat in it
/// (`0x4665c0`), `boat`. One that may, `switching`, goes over from the
/// water onto the land and back; going to a cell part sea it first
/// looks for a way going onto the land only where it ends, then for one
/// going over anywhere. One not in a vehicle finds no way to the open
/// sea. (Shut in, one not in a vehicle that may go over, having carried
/// a boat, would look once more without going over: not ported.)
#[allow(clippy::too_many_arguments)]
fn way(
    world: &World,
    pass: Pass,
    boat: Option<ThingId>,
    in_vehicle: bool,
    switching: bool,
    from: Quarter,
    to: Quarter,
    searches: &mut u16,
) -> Option<(Spot, Vec<Spot>, bool)> {
    let land = &world.land;
    let from_spot = Spot::of(from, boat.is_some());
    if from == to {
        return Some((from_spot, Vec::new(), false));
    }
    let (cx, cz) = to.cell();
    if !in_vehicle && land.is_sea(cx, cz) {
        return None;
    }
    let to_land = land.is_all_land(cx, cz);
    let to = Spot::of(to, !to_land);
    let from = from_spot;
    // How long it waits to go onto the land, each time it tries.
    let waits: &[u8] = if switching && !to_land {
        &[0xff, 0]
    } else {
        &[0]
    };
    for to in ways_round(from, to) {
        'waits: for &wait in waits {
            let mut shut_in = false;
            for slope in [Slope::Gentle, Slope::Any] {
                let mut search = Search {
                    world,
                    land,
                    pass,
                    slope,
                    switching,
                    wait,
                    to,
                    landed: false,
                    path: Vec::new(),
                    stepping: Stepping::new(boat),
                };
                *searches = searches.wrapping_add(1);
                match search.run(from) {
                    Ran::Found => {
                        let mut path = std::mem::take(&mut search.path);
                        // Of the same place twice, the second is kept.
                        path.dedup_by(|later, earlier| {
                            let same = later == earlier;
                            if same {
                                earlier.afloat = later.afloat;
                            }
                            same
                        });
                        search.stepping.last = None;
                        search.straighten(from, &mut path);
                        return Some((from, path, search.landed));
                    }
                    Ran::ShutIn => shut_in = true,
                    Ran::Failed => {}
                }
            }
            if shut_in {
                break 'waits;
            }
        }
    }
    None
}

/// Looks for a way between two quarters of cells, and gives the places
/// to go to in turn, and which of them are over water, a bit each
/// (`0x421960`). The place a way over water ends on, on land, beside the
/// last over the water, is left out for one walking there (order kinds 3
/// and 22, flag `0x40` at 7 of the kind's row); so are the last two, both
/// on land, when the first of them is where the vehicle lands and the
/// place is beside the last over the water. Whether any were left out.
#[allow(clippy::too_many_arguments)]
fn find(
    world: &World,
    pass: Pass,
    boat: Option<ThingId>,
    in_vehicle: bool,
    switching: bool,
    walking: bool,
    from: Quarter,
    to: Quarter,
    searches: &mut u16,
) -> Option<(Vec<Quarter>, u32, bool)> {
    let (from, path, _) = way(world, pass, boat, in_vehicle, switching, from, to, searches)?;
    // A long stretch gets a place in its middle, over water as the end of
    // it is.
    let mut places = Vec::new();
    let mut flags = Vec::new();
    let mut last = from;
    for spot in path {
        if (spot.x - last.x).abs() >= LONGEST_STRETCH || (spot.z - last.z).abs() >= LONGEST_STRETCH
        {
            let middle = Spot {
                x: (spot.x + last.x) >> 1,
                z: (spot.z + last.z) >> 1,
                afloat: spot.afloat,
            };
            places.push(middle.quarter());
            flags.push(middle.afloat);
        }
        places.push(spot.quarter());
        flags.push(spot.afloat);
        last = spot;
    }
    places.truncate(LONGEST_ROUTE);
    flags.truncate(LONGEST_ROUTE);
    let mut left_out = false;
    let count = places.len();
    if walking && count >= 2 && places[count - 1] == to {
        let near = |a: Quarter, b: Quarter| {
            (a.x as i32 - b.x as i32).abs() <= 2 && (a.z as i32 - b.z as i32).abs() <= 2
        };
        let end = places[count - 1];
        let leave = if !flags[count - 1] && flags[count - 2] {
            near(end, places[count - 2]).then_some(1)
        } else if count >= 3 && !flags[count - 1] && !flags[count - 2] && flags[count - 3] {
            near(end, places[count - 3]).then_some(2)
        } else {
            None
        };
        if let Some(leave) = leave {
            places.truncate(count - leave);
            flags.truncate(count - leave);
            left_out = true;
        }
    }
    let afloat = flags
        .iter()
        .enumerate()
        .filter(|(_, afloat)| **afloat)
        .fold(0, |bits, (at, _)| bits | 1 << at);
    Some((places, afloat, left_out))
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
    let mut searches = tribe.map_or(0, |tribe| world.routes.searches[tribe.index()]);
    let found = way(world, pass, None, false, false, from, to, &mut searches);
    if let Some(tribe) = tribe {
        world.routes.searches[tribe.index()] = searches;
    }
    let (from, path, _) = found?;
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

/// A route that will do for one going between two places: the one it
/// holds, if it is to keep to that one; else one that others are walking
/// to the same place, from the same place or near it.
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
    if routes.get(held).is_some_and(|route| route.kept) {
        return Some(held);
    }
    routes.lately_taken().find(|&slot| {
        routes.get(slot).is_some_and(|route| {
            route.walkers != 0
                && !route.kept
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

/// Further apart than this, in half cells squared (`0x450590`), one
/// looks first for a vehicle to get into.
const FAR: i32 = 0x64;
/// Within this of the middle of its cell a vehicle is near by, and
/// within the other, further off.
const NEAR_VEHICLE: i32 = 0x800;
const FAR_VEHICLE: i32 = 0x2800;

/// A quarter as the original packs it, x low.
fn packed(quarter: Quarter) -> u16 {
    (quarter.z as u16) << 8 | quarter.x as u16
}

/// The nearest vehicle by the list of vehicles a person may get into,
/// at least `near` and less than `far` from the middle of the cell of
/// a quarter (`0x466920`): for a computer player's, one not held for a
/// task.
fn nearest_vehicle(
    world: &World,
    thing: &Thing,
    from: Quarter,
    near: i32,
    far: i32,
) -> Option<ThingId> {
    let middle = WorldPos::new(
        (((from.x & 0xfe) as u16) + 1) << 8,
        (((from.z & 0xfe) as u16) + 1) << 8,
    );
    let mut nearest = None;
    let mut within = far * far;
    for id in world.things.turn_order() {
        let Some(vehicle) = world.things.get(id) else {
            continue;
        };
        if !matches!(vehicle.class, ThingClass::Vehicle(_)) {
            continue;
        }
        let apart = crate::melee::distance_squared(middle, vehicle.pos);
        if near * near <= apart && apart < within && may_take(world, id, thing) {
            within = apart;
            nearest = Some(id);
        }
    }
    nearest
}

/// Makes a route between two places, if there is a way. A search that
/// finds none is remembered for a while, and not made again meanwhile.
fn make(world: &mut World, thing: &mut Thing, from: Quarter, to: Quarter) -> Option<u16> {
    let cells = |quarter: Quarter| Quarter::new(quarter.x & 0xfe, quarter.z & 0xfe);
    let pass = people::pass(world, thing);
    let boat = boat_at(world, from);
    // One in a vehicle may go over from the water to the land and back
    // (unless with flag `0x2000000` of `0x10`, not kept), and so may one
    // of a tribe with flag `0x20` at `0x93d`, a computer player's (unless
    // with flag 8 of `0x10`, or `0x2000` of `0x14`), taking a
    // boat on the way (`0x4ea970`).
    let in_vehicle = thing.person.is_some_and(|person| person.vehicle.is_some());
    let over_water = thing
        .tribe
        .is_some_and(|tribe| world.tribes[tribe.index()].player == crate::build::COMPUTER)
        && !thing
            .person
            .is_some_and(|person| person.keeps_to_foot || person.shuns_vehicles);
    let switching = in_vehicle || over_water;
    let walking = matches!(
        thing.person.and_then(|person| person.order()),
        Some(pop_world::Order::Walk(_))
    );
    let person = thing.clone();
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
    // (The finder returns before it takes note of whom it is for when
    // there is nowhere to go, `0x420840`.)
    if from != to {
        world.walker = Some(thing.id);
    }
    motion.goal_moved = false;
    let mut searches = thing
        .tribe
        .map_or(0, |tribe| routes.searches[tribe.index()]);
    let search = |to: Quarter, switching: bool, searches: &mut u16| {
        find(
            world, pass, boat, in_vehicle, switching, walking, from, to, searches,
        )
    };
    // One of such a tribe on foot going further first looks for a way to
    // the nearest vehicle it may get into near by; with none, for its
    // own way; with none, for a way to one further off. Such a way is to
    // the vehicle's quarter, and marked as one to a vehicle. The search
    // to one does not go over the water, so only a balloon, which may be
    // at rest on the land, is ever got to.
    let vehicle_way = |near: i32, far: i32, searches: &mut u16| {
        let vehicle = nearest_vehicle(world, &person, from, near, far)?;
        let at = Quarter::of(world.things.get(vehicle)?.pos);
        Some((at, search(at, false, searches)?))
    };
    let mut found = None;
    if over_water
        && !in_vehicle
        && crate::vehicles::half_cells_apart(packed(from), packed(to)) > FAR
    {
        found = vehicle_way(0, NEAR_VEHICLE, &mut searches).map(|(at, way)| (at, way, true));
    }
    if found.is_none() {
        found = search(to, switching, &mut searches).map(|way| (to, way, false));
    }
    if found.is_none() && over_water {
        found =
            vehicle_way(NEAR_VEHICLE, FAR_VEHICLE, &mut searches).map(|(at, way)| (at, way, true));
    }
    let routes = &mut world.routes;
    if let Some(tribe) = thing.tribe {
        routes.searches[tribe.index()] = searches;
    }
    match found {
        Some((to, (places, afloat, left_out), to_vehicle)) => {
            if left_out {
                motion.goal_moved = true;
            }
            routes.set(
                slot,
                Route {
                    walkers: 0,
                    from,
                    to,
                    places,
                    afloat,
                    to_vehicle,
                    kept: false,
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
        // From the vehicle, to the corner of the cell (`0x4ea6b0`).
        Some(at) => (at, WorldPos::new(to.x & 0xfe00, to.z & 0xfe00)),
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

/// The vehicle a person is aboard (`0x9f`), whoever's seat it has: given
/// a route, it follows it with the vehicle (`0x4eadc0`, unless bit 2 of
/// `0x13`, which is not kept).
fn aboard(thing: &Thing) -> Option<ThingId> {
    thing.person?.vehicle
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
    // One aboard a balloon (flag `0x200_0000` of `0x10`, set as it gets
    // in) finds no way: it goes straight there (`0x4e9e80`).
    let ballooning = thing
        .person
        .and_then(|person| person.vehicle)
        .and_then(|vehicle| world.things.get(vehicle))
        .is_some_and(|vehicle| vehicle.class == ThingClass::Vehicle(VehicleKind::Balloon));
    let (Some(person), Some(motion)) = (thing.person.as_mut(), thing.motion.as_mut()) else {
        return;
    };
    person.goal = to;
    motion.no_way = false;
    if motion.finds_way && !within && !routes_off && !ballooning {
        // Asking whether one bound for a building's cell may go there
        // is the path routines' work too.
        if world.land.built(gx as i32, gz as i32).is_some() {
            world.walker = Some(thing.id);
        }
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
            world.routes.keep(slot, false);
            if let (Some(motion), Some(route)) = (thing.motion.as_mut(), world.routes.get(slot)) {
                motion.asks_again = false;
                motion.route = slot;
                motion.route_at = 0;
                motion.waypoint = waypoint(route, 0);
            }
            // One aboard a vehicle follows it as the vehicle does.
            match aboard(thing) {
                Some(vehicle) => crate::drive::follow_with(world, thing, vehicle),
                None => follow(world, thing),
            }
            return;
        }
    }
    give_up(&mut world.routes, thing);
    if let (Some(person), Some(motion)) = (thing.person, thing.motion.as_mut()) {
        motion.waypoint = person.goal;
    }
}

/// Every 16 turns of its age, one still on its way to a place of a route
/// that goes over the water, or to a vehicle, looks whether there is a
/// boat for it (`0x4ebab0`): in the first place over the water that it
/// has yet to leave, or else in the last place of a route to a vehicle.
/// With none it asks the way again. (So one walking to a balloon, which
/// the search for a boat never finds, asks every time.)
fn look_for_boat(world: &World, thing: &mut Thing) {
    if thing.age & 0xf != 0 {
        return;
    }
    let Some(motion) = thing.motion.as_mut() else {
        return;
    };
    let Some(route) = world.routes.get(motion.route) else {
        return;
    };
    let place = if route.afloat != 0 {
        (motion.route_at as usize..route.places.len())
            .find(|&at| route.afloat >> at & 1 != 0)
            .map(|at| waypoint(route, at))
    } else if route.to_vehicle {
        Some(waypoint(route, route.places.len().saturating_sub(1)))
    } else {
        None
    };
    let Some(place) = place else {
        return;
    };
    let (cx, cz) = place.cell();
    if boat_to_board(world, thing.tribe, (cx as i32, cz as i32)).is_none() {
        motion.asks_again = true;
    }
}

/// Near enough to the place on its route that it is walking to, a person
/// goes on to the next, and steers by that then, whatever it steered by
/// before. After the last comes the place it is going to itself, and the
/// route is given up. But a route may end short of there, a long way
/// being found a stretch at a time: then the person asks for another.
///
/// With the next place over the water (or this one), it goes for that
/// one, and within [`NEAR_BOAT`] of it gets into the boat there
/// (`0x4664c0`, `0x4657d0`) and goes on to the place after it; with no
/// boat to get into it asks the way again. At the end of a route to a
/// vehicle (flag 2) it gets into the balloon there likewise.
pub(crate) fn follow(world: &mut World, thing: &mut Thing) {
    let (Some(person), Some(motion)) = (thing.person, thing.motion) else {
        return;
    };
    // One in a vehicle goes on as the vehicle does (see
    // [`crate::drive`]).
    if motion.route == 0 || motion.lost_footing || person.vehicle.is_some() {
        return;
    }
    let Some(route) = world.routes.get(motion.route) else {
        return;
    };
    let at = motion.route_at as usize;
    // At the end of a way to a vehicle, near enough, it gets into the
    // balloon there and goes on to where it is going.
    if route.to_vehicle && at + 1 >= route.places.len() {
        let place = waypoint(route, at);
        let (dx, dz) = thing.pos.delta_to(place);
        if dx.abs() > NEAR_BOAT || dz.abs() > NEAR_BOAT {
            look_for_boat(world, thing);
            return;
        }
        let (cx, cz) = place.cell();
        let balloon = balloon_to_board(world, thing, (cx as i32, cz as i32));
        let boarded = balloon.is_some_and(|balloon| crate::vehicles::board(world, thing, balloon));
        let Some(motion) = thing.motion.as_mut() else {
            return;
        };
        if !boarded {
            motion.asks_again = true;
            return;
        }
        world.routes.leave(motion.route);
        motion.route = 0;
        motion.route_at = 0;
        motion.waypoint = person.goal;
        return;
    }
    let afloat = |at: usize| at < route.places.len() && route.afloat >> at & 1 != 0;
    let skip = usize::from(!afloat(at) && afloat(at + 1));
    if afloat(at) || skip != 0 {
        let place = waypoint(route, at + skip);
        let (dx, dz) = thing.pos.delta_to(place);
        if dx.abs() > NEAR_BOAT || dz.abs() > NEAR_BOAT {
            look_for_boat(world, thing);
            return;
        }
        let last = at + skip + 1 >= route.places.len();
        let next = waypoint(route, at + skip + 1);
        let (cx, cz) = place.cell();
        let boat = boat_to_board(world, thing.tribe, (cx as i32, cz as i32));
        let boarded = boat.is_some_and(|boat| crate::vehicles::board(world, thing, boat));
        let Some(motion) = thing.motion.as_mut() else {
            return;
        };
        if !boarded {
            motion.asks_again = true;
            return;
        }
        if !last {
            // Its place on its route as it is now: getting in behind the
            // driver may have given it the driver's.
            motion.route_at += 1 + skip as u8;
            let next = world
                .routes
                .get(motion.route)
                .map_or(next, |route| waypoint(route, motion.route_at as usize));
            motion.waypoint = next;
            motion.aim = Aim::Point(next);
            motion.re_aim = true;
        } else if !Quarter::of(person.goal).shares_cell(Quarter::of(place)) {
            motion.asks_again = true;
        } else {
            world.routes.leave(motion.route);
            motion.route = 0;
            motion.route_at = 0;
            motion.waypoint = person.goal;
        }
        return;
    }
    let place = waypoint(route, at);
    let (dx, dz) = thing.pos.delta_to(place);
    if dx.abs() > NEAR_ENOUGH || dz.abs() > NEAR_ENOUGH {
        look_for_boat(world, thing);
        return;
    }
    let Some(motion) = thing.motion.as_mut() else {
        return;
    };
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

/// What lies on the straight line from one half cell to another for a
/// person, as `0x421da0` finds it, a half cell at a time: nothing (0), a
/// building that bars it (1), ground it cannot walk on (3), or the first
/// cell not land all over (4). (Starting from a boat in a cell not land
/// all over it looks as from the water, `0x422020` with 1: not ported;
/// it looks as from the land.)
pub(crate) fn what_lies_between(world: &World, thing: &Thing, from: u16, to: u16) -> u8 {
    let spot = |at: u16| Spot {
        x: (at & 0xfe) as i32,
        z: (at >> 8 & 0xfe) as i32,
        afloat: false,
    };
    let (mut at, to) = (spot(from), spot(to));
    let pass = people::pass(world, thing);
    let mut line = Line::between(at, to);
    let mut last: Option<((i32, i32), u8)> = None;
    while at != to {
        let way = line.next();
        let next = at.step(way);
        if !world.land.footing_for(next.quarter(), Slope::Any, pass) {
            return 3;
        }
        let cell = next.cell();
        let found = match last {
            Some((last, found)) if last == cell => found,
            _ => {
                let (cx, cz) = cell;
                let found = if !world.land.is_all_land(cx, cz) {
                    4
                } else if world
                    .land
                    .built(cx, cz)
                    .is_some_and(|built| !pass.lets_in(built))
                {
                    1
                } else {
                    0
                };
                last = Some((cell, found));
                found
            }
        };
        if found != 0 {
            return found;
        }
        at = next;
    }
    0
}

/// Looks again for a way from where a person stands to where it is going
/// (`0x4ea920`), its asking again forgotten; found, it gives up the route
/// it had and takes the new one, from its first place, and the search
/// that found none between the same cells is forgotten (`0x4ea460`,
/// `0x4ec680`, `0x4ea400`). Whether a way was found.
pub(crate) fn look_again(world: &mut World, thing: &mut Thing) -> bool {
    let Some(goal) = thing.person.map(|person| person.goal) else {
        return false;
    };
    let from = WorldPos::new(thing.pos.x & 0xff00, thing.pos.z & 0xff00);
    let to = WorldPos::new(goal.x & 0xff00, goal.z & 0xff00);
    let found = try_way_from(world, thing, from, to);
    // With none it is still taken to have found there is none.
    // (Unless there was no slot free for a route: not kept.)
    if let Some(motion) = thing.motion.as_mut() {
        motion.asks_again = false;
        motion.no_way = !found;
    }
    let slot = world.routes.last_made;
    if !found {
        return false;
    }
    give_up(&mut world.routes, thing);
    if let Some(route) = world.routes.get(slot) {
        let cells = |at: Quarter| Quarter::new(at.x & 0xfe, at.z & 0xfe);
        let (from, to) = (cells(route.from), cells(route.to));
        for dead_end in &mut world.routes.dead_ends {
            if dead_end.turns_left != 0 && dead_end.from == from && dead_end.to == to {
                dead_end.turns_left = 0;
            }
        }
    }
    world.routes.join(slot);
    world.routes.keep(slot, true);
    if let Some(motion) = thing.motion.as_mut() {
        motion.route = slot;
        motion.route_at = 0;
    }
    true
}
