//! Buildings set burning (building state 4).
//!
//! Lightning striking a building, or hot ground reaching it, sets it
//! burning: fires break out at the places its footprint names, and its
//! own people standing there run off burning. A few turns in, those
//! inside run out burning too; halfway through it loses a log; and once
//! its time is up it is a building under way again, for its builders to
//! put right. `docs/original-engine.md` has the details under "Burning
//! buildings".

use pop_world::{
    BuildingKind, Effect, PersonKind, State, ThingClass, ThingId, Tribe, World, WorldPos,
};

use crate::{build, downfall, huts, people};

/// The turns a building burns for (`0xa7`).
const BURNS_FOR: u8 = 0x7f;
/// The turns each of its fires burns for.
const FIRE_BURNS_FOR: i16 = 0x87;
/// With so many turns left those inside run out.
const RUN_OUT_AT: u8 = 0x77;
/// With so many turns left it loses a log.
const LOSES_A_LOG_AT: u8 = 0x4f;
/// How much wood a log is.
const A_LOG: i16 = 100;
/// How long one caught at a fire burns for, at the least and less one
/// more than a draw may add.
const CAUGHT_BURNING: u8 = 8;
const CAUGHT_SPREAD: u32 = 7;
/// How long one inside burns for once it has run out.
const RAN_OUT_BURNING: u8 = 0x18;
/// How long the mark a lost log leaves is there, at the least (the draw
/// adds up to 255).
const MARK_LIFE: i16 = 6000;

/// The vault of knowledge and the prison do not burn (flag `0x10000` of
/// their row at `0x5a7270`).
fn fireproof(kind: BuildingKind) -> bool {
    matches!(kind, BuildingKind::VaultOfKnowledge | BuildingKind::Prison)
}

/// A building is struck (`0x408cb0`, as by Lightning): unless it does not
/// burn or burns already, it is set burning, unless it is coming down,
/// and the tribe that struck it, if any, is noted as having burned it.
pub(crate) fn strike(world: &mut World, id: ThingId, tribe: Option<Tribe>) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let (ThingClass::Building(kind), Some(record)) = (thing.class, thing.building) else {
        return;
    };
    if fireproof(kind) || record.burning.is_some() {
        return;
    }
    if record.coming_down.is_none() {
        set_burning(world, id);
    }
    if tribe.is_some()
        && let Some(record) = world
            .things
            .get_mut(id)
            .and_then(|thing| thing.building.as_mut())
    {
        record.burned_by = tribe;
    }
}

/// Going into state 4 (`0x408840`, by way of `0x4030c0`): it has
/// [`BURNS_FOR`] turns to burn, and at each place its footprint says it
/// burns a fire is started that leaves a mark and sends up no smoke. Each
/// of its tribe's people standing in that fire's cell, but its shaman and
/// the angel of death, runs off as one stung, unless past saving, and
/// burns for 8 to 15 turns (a draw, made for one past saving too).
/// Neither finished nor under way, it loses what shows a vehicle being
/// made, and its smoke.
fn set_burning(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let (ThingClass::Building(kind), Some(record)) = (thing.class, thing.building) else {
        return;
    };
    let (tribe, look, angle) = (thing.tribe, thing.look, thing.angle);
    let fires = fire_places(world, kind, tribe, look, record.corner, angle);
    if let Some(record) = world
        .things
        .get_mut(id)
        .and_then(|thing| thing.building.as_mut())
    {
        record.burning = Some(BURNS_FOR);
        record.under_way = false;
    }
    build::show_on_cells(world, id);
    for at in fires.into_iter().flatten() {
        if crate::fire::start(world, at, FIRE_BURNS_FOR, false, false, true).is_none() {
            continue;
        }
        let (cx, cz) = at.cell();
        let there: Vec<ThingId> = world.things.in_cell(cx, cz).collect();
        for other in there {
            let Some(mut person) = world.things.get(other).cloned() else {
                continue;
            };
            let (ThingClass::Person(who), Some(state)) =
                (person.class, person.person.map(|person| person.state))
            else {
                continue;
            };
            if person.tribe != tribe || matches!(who, PersonKind::Shaman | PersonKind::AngelOfDeath)
            {
                continue;
            }
            if !people::past_saving(state) {
                people::enter(world, &mut person, State::STUNG);
            }
            let burns = (world.random.next() & CAUGHT_SPREAD) as u8 + CAUGHT_BURNING;
            if let Some(person) = person.person.as_mut() {
                person.burning = burns;
            }
            world.things.put_back(person);
        }
    }
    no_longer_finished(world, id);
}

/// A building leaving state 2 (the end of `0x4030c0`) loses what shows a
/// vehicle being made, and its smoke.
pub(crate) fn no_longer_finished(world: &mut World, id: ThingId) {
    let Some(record) = world
        .things
        .get_mut(id)
        .and_then(|thing| thing.building.as_mut())
    else {
        return;
    };
    let gone = [record.hull.take(), record.smoke.take()];
    for thing in gone.into_iter().flatten() {
        world.things.remove(thing);
    }
}

/// The places a building burns at, by its footprint (`0x1a` of its
/// record): from the corner of the cell it was placed by, back to the
/// footprint's first cell and on in steps of 32, on the ground there.
fn fire_places(
    world: &World,
    kind: BuildingKind,
    tribe: Option<Tribe>,
    look: u8,
    corner: WorldPos,
    angle: i32,
) -> [Option<WorldPos>; 6] {
    let mut places = [None; 6];
    let Some(print) = build::shape_of(world, kind, tribe, look, corner, angle)
        .and_then(|shape| world.shapes.footprints.get(shape.footprint as usize))
    else {
        return places;
    };
    let from = (
        corner.x.wrapping_sub((print.origin.0 as u16) << 8),
        corner.z.wrapping_sub((print.origin.1 as u16) << 8),
    );
    for (place, &(x, size, z)) in places.iter_mut().zip(&print.fires) {
        if (x, size, z) != (0, 0, 0) {
            *place = Some(WorldPos::new(
                from.0.wrapping_add(x as u16 * 32),
                from.1.wrapping_add(z as u16 * 32),
            ));
        }
    }
    places
}

/// Hot ground has reached a building (flag 8, in `0x403280`): unless it
/// does not burn or burns already, it is set burning, unless it is coming
/// down.
pub(crate) fn catch_fire(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    let (ThingClass::Building(kind), Some(record)) = (thing.class, thing.building.as_mut()) else {
        return;
    };
    if !std::mem::take(&mut record.scorched) {
        return;
    }
    if fireproof(kind) || record.burning.is_some() || record.coming_down.is_some() {
        return;
    }
    set_burning(world, id);
}

/// The sound of a building burning, and its flags.
const BURNING: u16 = 0x53;
const BURNING_FLAGS: u16 = 0x40;

/// A turn of a burning building (`0x408ab0`). It counts down, and when
/// its time is up it is a building under way again (state 1). With
/// [`RUN_OUT_AT`] turns left those inside come out, each as one stung
/// that burns for [`RAN_OUT_BURNING`] turns. With [`LOSES_A_LOG_AT`] left
/// it has a shape again (as it had when it was being built, holding all
/// the wood it takes), which loses a log; if that takes it down a stage
/// it is scorched at one of its places to burn. The shape then sends
/// nobody for wood for a while (`Rules::smoulders_for`). With no wood left, the
/// building and its shape are gone.
///
/// Until [`LOSES_A_LOG_AT`] it is heard burning every turn (sound `0x53`,
/// unless flag `0x10` of `0x10`, which is not ported). (The shape is
/// marked as burned by the tribe that burned the building, `0xa0`: not
/// ported. Nor is the count of buildings burned down, `0x41b550`.)
pub(crate) fn turn(world: &mut World, id: ThingId) {
    let Some(record) = world
        .things
        .get_mut(id)
        .and_then(|thing| thing.building.as_mut())
    else {
        return;
    };
    let Some(left) = record.burning else {
        return;
    };
    let left = left.wrapping_sub(1);
    if left as i8 <= 0 {
        record.burning = None;
        build::begin_again(world, id);
        return;
    }
    record.burning = Some(left);
    if left == RUN_OUT_AT {
        run_out(world, id);
    }
    if left > LOSES_A_LOG_AT {
        if let Some(at) = world.things.get(id).map(|thing| thing.pos) {
            crate::sounds::with_flags(world, at, BURNING, BURNING_FLAGS);
        }
        return;
    }
    if left != LOSES_A_LOG_AT {
        return;
    }
    let Some(shape) = build::reshape(world, id) else {
        return;
    };
    if build::add_wood(world, shape, -A_LOG) {
        scorch(world, id);
    }
    let smoulders_for = world.rules.smoulders_for;
    let Some(site) = world
        .things
        .get_mut(shape)
        .and_then(|shape| shape.shape.as_mut())
    else {
        return;
    };
    site.smouldering = smoulders_for;
    let site = *site;
    if site.wood < 1 {
        build::take_away(world, shape, &site);
        downfall::remove(world, id);
    }
}

/// Those inside a burning building run out of it, burning.
fn run_out(world: &mut World, id: ThingId) {
    let Some(record) = world.things.get(id).and_then(|thing| thing.building) else {
        return;
    };
    for person in record.inside.into_iter().flatten() {
        let Some(mut thing) = world.things.get(person).cloned() else {
            continue;
        };
        huts::leave(world, &mut thing, id);
        // It comes out with no new order to see to (flag `0x10` of
        // `0x0c`, which coming out sets).
        if let Some(person) = thing.person.as_mut() {
            person.new_order = false;
            person.burning = RAN_OUT_BURNING;
        }
        let state = thing.person.map(|person| person.state);
        if state.is_some_and(|state| !people::past_saving(state)) {
            people::enter(world, &mut thing, State::STUNG);
        }
        world.things.put_back(thing);
    }
}

/// A burning building that has lost a stage is scorched at one of its
/// places to burn (`0x40b320`): one drawn from those up to the first
/// with no z, where a mark is left for a long while, its time drawn
/// anew.
pub(crate) fn scorch(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let (ThingClass::Building(kind), Some(record)) = (thing.class, thing.building) else {
        return;
    };
    let (tribe, look, angle) = (thing.tribe, thing.look, thing.angle);
    let Some(print) = build::shape_of(world, kind, tribe, look, record.corner, angle)
        .and_then(|shape| world.shapes.footprints.get(shape.footprint as usize))
    else {
        return;
    };
    let count = print.fires.iter().take_while(|&&(_, _, z)| z != 0).count() as u32;
    if count == 0 {
        return;
    }
    let pick = (world.random.next() % count) as usize;
    let Some(at) = fire_places(world, kind, tribe, look, record.corner, angle)[pick] else {
        return;
    };
    let ground = world.land.height_at(at);
    let Some(mark) = crate::fire::mark(world, tribe, at, ground) else {
        return;
    };
    let life = (world.random.next() & 0xff) as i16 + MARK_LIFE;
    if let Some(Effect::Mark { life: left, .. }) = world
        .things
        .get_mut(mark)
        .and_then(|mark| mark.effect.as_mut())
    {
        *left = life;
    }
}
