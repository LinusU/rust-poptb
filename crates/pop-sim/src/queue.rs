//! The line at the door of a building that takes one at a time (the rows
//! with `0x800` at `0x48`: the temple and the trainers). Those sent in
//! while it is busy, or while others wait, line up from its yard along
//! its wall and go in one at a time, the first of the line first.

use pop_world::person::{ORDERS, Person};
use pop_world::{Order, Thing, ThingClass, ThingId, Tribe, World, WorldPos};

use crate::motion::{bearing, cosine, sine};

/// The stage of going in (`0x2d`) of one waiting in the line.
pub(crate) const IN_LINE: u8 = 3;

/// How far apart those in the line stand.
const STEP: i32 = 0x80;

/// Moves a place a distance the way an angle points (`0x4e6a70`).
pub(crate) fn moved(at: WorldPos, angle: i32, distance: i32) -> WorldPos {
    at.offset(
        (sine(angle) * distance) >> 16,
        (cosine(angle) * distance) >> 16,
    )
}

/// How far apart two places are along one axis, the short way round the
/// map, in whole cells.
fn cells_apart(a: u16, b: u16) -> usize {
    let mut apart = (a as i32 - b as i32).abs();
    if apart & 0x8000 != 0 {
        apart = 0x10000 - apart;
    }
    (apart >> 9) as usize
}

/// The nearest odd multiple of 64 below a place along one axis, as the
/// original works it out on a signed 16-bit number.
fn odd_step_below(at: u16) -> u16 {
    let at = at as i16 as i32;
    let steps = (at + ((at >> 31) & 0x3f)) >> 6;
    ((((steps as i16 as i32) - 1) | 1) << 6) as u16
}

/// Where the one at a place in the line stands (`0x409710`): the first,
/// at place 0, stands at the yard. The line starts beside the yard, the
/// way from the yard to the front a quarter turn back, and every next
/// place is a step on along the building's wall: it turns towards the
/// building where that way is not covered by it, and away from it where
/// the way on is not ground kept clear for it. The footprint's cells are
/// looked up as the original does, by how far off its first cell a place
/// is either way, so that a line that goes past its first cell is
/// mirrored, and one that goes beyond it reads the cells after it.
pub(crate) fn spot(world: &World, building: ThingId, place: usize) -> Option<WorldPos> {
    let thing = world.things.get(building)?;
    let ThingClass::Building(kind) = thing.class else {
        return None;
    };
    let tribe = thing.tribe.map_or(0, Tribe::index);
    let corner = thing.building?.corner;
    let shapes = &world.shapes;
    let print = shapes.footprint(kind, tribe, thing.look, thing.angle)?;
    let (front, yard) = shapes.front_and_yard(kind, tribe, thing.look, corner, thing.angle)?;
    if place == 0 {
        return Some(yard);
    }
    let first = corner.offset(
        -(print.origin.0 as i32) * 0x100,
        -(print.origin.1 as i32) * 0x100,
    );
    let (dx, dz) = yard.delta_to(front);
    let towards_front = (((bearing(dx, dz) & 0x7ff) + 0x100) >> 9) & 3;
    let mut heading = ((towards_front - 1) & 3) << 9;
    let mut at = match towards_front {
        0 => WorldPos::new(odd_step_below(yard.x), (yard.z & 0xfe00) + 0x1c0),
        1 => WorldPos::new((yard.x & 0xfe00) + 0x1c0, odd_step_below(yard.z)),
        2 => WorldPos::new(odd_step_below(yard.x), (yard.z & 0xfe00) + 0x40),
        _ => WorldPos::new((yard.x & 0xfe00) + 0x40, odd_step_below(yard.z)),
    };
    let cell = |at: WorldPos| {
        let offset = print.width as usize * cells_apart(first.z, at.z) + cells_apart(first.x, at.x);
        shapes.footprints.byte(print, offset)
    };
    for _ in 0..place {
        let turned = (heading + 0x200) & 0x7ff;
        if cell(moved(at, turned, STEP)) & 1 == 0 {
            heading = turned;
        }
        if cell(moved(at, heading, STEP)) & 4 == 0 {
            heading = (heading - 0x200) & 0x7ff;
        }
        at = moved(at, heading, STEP);
    }
    Some(at)
}

/// The people of the line, in order, the one whose turn it is read from
/// `me` rather than the table, where it is out for its turn.
struct Line<'a> {
    world: &'a World,
    me: &'a Thing,
}

impl Line<'_> {
    fn person(&self, id: ThingId) -> Option<Person> {
        if id == self.me.id {
            return self.me.person;
        }
        self.world.things.get(id).and_then(|thing| thing.person)
    }

    fn head(&self, building: ThingId) -> Option<ThingId> {
        let head = self.world.things.get(building)?.building?.line?;
        self.person(head).map(|_| head)
    }

    fn behind(&self, id: ThingId) -> Option<ThingId> {
        let behind = self.person(id)?.behind?;
        self.person(behind).map(|_| behind)
    }

    /// Those in the line, the first first.
    fn members(&self, building: ThingId) -> Vec<ThingId> {
        let mut members = Vec::new();
        let mut at = self.head(building);
        while let Some(id) = at {
            if members.contains(&id) {
                break;
            }
            members.push(id);
            at = self.behind(id);
        }
        members
    }
}

fn members(world: &World, me: &Thing, building: ThingId) -> Vec<ThingId> {
    Line { world, me }.members(building)
}

/// The one at a place of the line (`0x409c50`).
pub(crate) fn nth(world: &World, me: &Thing, building: ThingId, place: usize) -> Option<ThingId> {
    members(world, me, building).get(place).copied()
}

/// The last of the line (`0x409c50` with -1).
pub(crate) fn last(world: &World, me: &Thing, building: ThingId) -> Option<ThingId> {
    members(world, me, building).last().copied()
}

/// Where in the line `me` is.
pub(crate) fn place_of(world: &World, me: &Thing, building: ThingId) -> Option<usize> {
    members(world, me, building)
        .iter()
        .position(|&id| id == me.id)
}

/// The one ahead of `me` (`0x409bd0`): none for the first, and the last
/// if `me` is not in the line.
pub(crate) fn ahead_of(world: &World, me: &Thing, building: ThingId) -> Option<ThingId> {
    let members = members(world, me, building);
    match members.iter().position(|&id| id == me.id) {
        Some(0) => None,
        Some(place) => Some(members[place - 1]),
        None => members.last().copied(),
    }
}

/// Changes a person of the line, `me` in its copy.
pub(crate) fn change(world: &mut World, me: &mut Thing, id: ThingId, f: impl FnOnce(&mut Person)) {
    let person = if id == me.id {
        me.person.as_mut()
    } else {
        world
            .things
            .get_mut(id)
            .and_then(|thing| thing.person.as_mut())
    };
    if let Some(person) = person {
        f(person);
    }
}

fn set_head(world: &mut World, building: ThingId, head: Option<ThingId>) {
    if let Some(record) = world
        .things
        .get_mut(building)
        .and_then(|thing| thing.building.as_mut())
    {
        record.line = head;
    }
}

/// Puts `me` at the end of the line (`0x409b10`).
pub(crate) fn join(world: &mut World, me: &mut Thing, building: ThingId) {
    let me_id = me.id;
    match last(world, me, building) {
        Some(last) => change(world, me, last, |person| person.behind = Some(me_id)),
        None => set_head(world, building, Some(me_id)),
    }
    if let Some(person) = me.person.as_mut() {
        person.in_line = true;
        person.behind = None;
    }
}

/// Whether one in the line still belongs there (`0x409500`): under
/// orders, going into the building and waiting in the line.
fn belongs(person: &Person, building: ThingId) -> bool {
    matches!(person.state.0, 10 | 14)
        && person.order() == Some(Order::Enter(building))
        && person.cancelled & (1 << (person.at as usize % ORDERS)) == 0
        && person.stage == IN_LINE
}

/// Whether anyone in the line no longer belongs there.
pub(crate) fn any_strayed(world: &World, me: &Thing, building: ThingId) -> bool {
    let line = Line { world, me };
    line.members(building).into_iter().any(|id| {
        line.person(id)
            .is_none_or(|person| !belongs(&person, building))
    })
}

/// Takes out of the line those who no longer belong there (`0x409580`),
/// and marks the line as having changed from the first of them, or from
/// its first place if none: those behind move up.
pub(crate) fn tidy(world: &mut World, me: &mut Thing, building: ThingId) {
    let members = members(world, me, building);
    let mut kept: Vec<ThingId> = Vec::new();
    let mut first_gone = None;
    for (place, &id) in members.iter().enumerate() {
        let stays = Line { world, me }
            .person(id)
            .is_some_and(|person| belongs(&person, building));
        if stays {
            kept.push(id);
            continue;
        }
        first_gone.get_or_insert(place);
        change(world, me, id, |person| {
            person.behind = None;
            person.in_line = false;
        });
    }
    for pair in kept.windows(2) {
        let next = pair[1];
        change(world, me, pair[0], |person| person.behind = Some(next));
    }
    if let Some(&end) = kept.last() {
        change(world, me, end, |person| person.behind = None);
    }
    set_head(world, building, kept.first().copied());
    if let Some(record) = world
        .things
        .get_mut(building)
        .and_then(|thing| thing.building.as_mut())
    {
        record.line_broken = true;
        record.broken_at = first_gone.unwrap_or(0).min(0xff) as u8;
    }
}
