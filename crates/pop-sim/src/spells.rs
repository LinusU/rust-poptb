//! Spells: a shaman told to cast one goes until she is near enough, and
//! casts it, which makes a thing of the spell's own where it is cast; that
//! thing sends a shot from her to there. See "Spells" in
//! `docs/original-engine.md`.

use pop_world::{
    Aim, BuildingKind, Cast, PersonKind, State, Thing, ThingClass, ThingId, Tribe, World, WorldPos,
};

use crate::build::go_straight;
use crate::effects;
use crate::fights::distance;
use crate::motion::{bearing, cosine, sine};
use crate::people::{self, cell_middle, default_state, settle};

/// A tribe's player is a computer, or a person (`0xc1f`).
const COMPUTER: u8 = 1;
const HUMAN: u8 = 2;

/// The flag of the packet's spell that has the shaman cast it once near
/// enough. Without it she only goes there.
const AND_CAST: u8 = 0x80;
/// The spell that is cast at land only.
const LAND_BRIDGE: u8 = 12;

/// The stages of a shaman's going to cast (`0x2d`, state 38).
mod going {
    /// On her way until she is near enough.
    pub const ON_HER_WAY: u8 = 0;
    /// Done: she stands a while and is then herself again.
    pub const DONE: u8 = 1;
    /// Near enough: she casts.
    pub const CASTING: u8 = 2;
}

/// How long she stands with her arms up as she casts (`0x70`), before
/// the turn's count.
const ARMS_UP: i16 = 8;
/// The same as the state of casting begins, which the cast cuts short.
const CASTING: i16 = 10;
/// How long she stands, done, before she is herself again: with an order
/// to go on with, and without.
const STANDS_WITH_ORDER: i16 = 8;
const STANDS: i16 = 2;

/// Turns before a person who plays a tribe may have its shaman cast
/// again.
const CAST_WAIT: u8 = 12;

/// The stages of a spell (`0x2d`).
pub(crate) mod stage {
    /// Its shot is on its way.
    pub const SENT: u8 = 2;
    /// It waits a while before it sends its shot.
    pub const WAITING: u8 = 3;
    /// Its tribe has no shaman: nothing more happens.
    pub const NO_SHAMAN: u8 = 4;
}

/// How long a spell waits before it sends its shot.
const BEFORE_SENDING: i16 = 6;

/// A tribe's shaman (the tribe's `0x89d`), if she is in the world: the
/// one the level put down or the last come back, or else the first of
/// them. (That there is none once she is gone, even with another about,
/// is not ported.)
pub(crate) fn shaman(world: &World, tribe: Tribe) -> Option<ThingId> {
    let hers = |thing: &Thing| {
        thing.class == ThingClass::Person(PersonKind::Shaman)
            && thing.tribe == Some(tribe)
            && !thing.dormant
    };
    if let Some(id) = world.tribes[tribe.index()].shaman
        && world.things.get(id).is_some_and(hers)
    {
        return Some(id);
    }
    world
        .things
        .iter()
        .find(|thing| hers(thing))
        .map(|thing| thing.id)
}

/// The command to cast a spell at a place (packet `0x6e`, `0x43e8e0`):
/// the tribe's shaman is told where and what, and goes to cast it.
pub fn cast(world: &mut World, tribe: Tribe, spell: u8, at: WorldPos) {
    let Some(id) = shaman(world, tribe) else {
        return;
    };
    let Some(mut thing) = world.things.get(id).cloned() else {
        return;
    };
    if let Some(person) = thing.person.as_mut() {
        person.goal = at;
        person.activity = spell;
    }
    people::enter(world, &mut thing, State::TO_CAST);
    world.things.put_back(thing);
}

/// What a tribe's shaman can do with a spell cast at a place
/// (`0x4c24f0`): whether she is near enough to cast it. She cannot while
/// she casts, dies or is in the air, nor before the tribe's wait is
/// over, nor Land bridge at sea. (Nor with bit 1 or 2 of her `0x0c`: not
/// understood.)
fn near_enough(world: &World, tribe: Tribe, spell: u8, at: WorldPos, me: &Thing) -> bool {
    let state = &world.tribes[tribe.index()];
    let Some(person) = me.person else {
        return false;
    };
    if matches!(person.state, State::CASTING | State::DYING) || state.cast_wait != 0 {
        return false;
    }
    if me.motion.is_some_and(|motion| motion.airborne) {
        return false;
    }
    // (A computer player's shaman may also be kept from it by the
    // tribe's `0x5bd`: not ported.)
    if reach(world, spell, me) < distance(me.pos, at) as i32 {
        return false;
    }
    // Land bridge is cast at land, not sea. (Nor with her `0x9f` set:
    // not understood, not ported.)
    let (cx, cz) = at.cell();
    spell != LAND_BRIDGE || !world.land.is_sea(cx as i32, cz as i32)
}

/// Whether a tribe's shaman may cast now (`0x4c2d80`): not while she
/// casts or dies, nor before the tribe's wait is over, nor in the air,
/// nor for a computer player before its own wait is. (Always with bit 8
/// of the tribe's `0x93f`, and never with bit 1 or 2 of her `0x0c`: not
/// ported.)
pub(crate) fn may_cast(world: &World, tribe: Tribe, me: &Thing) -> bool {
    let state = &world.tribes[tribe.index()];
    let Some(person) = me.person else {
        return false;
    };
    !matches!(person.state, State::CASTING | State::DYING)
        && state.cast_wait == 0
        && !me.motion.is_some_and(|motion| motion.airborne)
        && (state.player != COMPUTER || state.computer.wait == 0)
}

/// How many cells from her a shaman can cast a spell (`0x4c2e00`).
pub(crate) fn reach_in_cells(world: &World, spell: u8, me: &Thing) -> i32 {
    reach(world, spell, me) / 0x200
}

/// Whether a computer player's tribe may cast a spell more for its
/// buckets (`0x4f2100`): using them, not once it has cast it as many
/// times as it can hold charges of it.
pub(crate) fn may_cast_more(world: &World, tribe: Tribe, spell: u8) -> bool {
    let computer = &world.tribes[tribe.index()].computer;
    let most = world.rules.spells[spell as usize].most;
    computer.flags & pop_world::computer::flags::BUCKETS == 0
        || computer
            .buckets
            .get(spell as usize)
            .is_none_or(|bucket| bucket.times < most)
}

/// A computer player's shaman casts a spell at a half cell from where
/// she stands (`0x4f4de0`): the tribe keeps where she cast it from, a
/// spell is made in the middle of that cell, a charge of it is spent if
/// it has one and otherwise its cost is taken from the tribe's mana
/// (as the spell is set up, `0x4c14c0`), and the player waits as its
/// attribute `0x2b` says. (With bit 8 of the tribe's `0x93d`, or bit
/// `0x20` of `0x89d17c`, it would be otherwise: not ported.)
pub(crate) fn computer_cast(world: &mut World, tribe: Tribe, spell: u8, cell: u16) {
    let Some(mut me) = shaman(world, tribe).and_then(|id| world.things.get(id).cloned()) else {
        return;
    };
    let (x, z) = me.pos.cell();
    world.tribes[tribe.index()].cast_from = ((x as u8) << 1, (z as u8) << 1);
    let at = WorldPos::new(((cell & 0xfe) + 1) << 8, ((cell >> 8 & 0xfe) + 1) << 8);
    let charges = world.tribes[tribe.index()].charges[spell as usize];
    let cost = if charges & 0xf != 0 {
        0
    } else {
        world.rules.spells[spell as usize].cost
    };
    make(world, &mut me, tribe, spell, at);
    world.things.put_back(me);
    let state = &mut world.tribes[tribe.index()];
    if charges & 0xf != 0 {
        state.charges[spell as usize] = charges & 0xf0 | ((charges & 0xf) - 1);
    }
    state.mana_in -= cost;
    state.computer.wait = state.computer.attributes[WAIT_ATTRIBUTE];
}

/// The attribute a computer player waits by after it has cast.
const WAIT_ATTRIBUTE: usize = 0x2b;

/// How far a shaman can cast a spell (`0x4c2e30`): its reach, more the
/// higher she stands, and a third more inside a guard tower that is
/// finished (the building her cell is taken by).
fn reach(world: &World, spell: u8, me: &Thing) -> i32 {
    let range = world.rules.spells[spell as usize].range;
    let bands = &world.rules.reach_by_height;
    let band = (me.height as i32 / 128).clamp(0, 7) as usize;
    let by_height = if band >= 7 {
        bands[band]
    } else {
        let into = ((me.height as i32 - band as i32 * 0x80) * 0x100) / 0x80;
        bands[band] + (into * (bands[band + 1] - bands[band])) / 0x100
    };
    let reach = (by_height * range) / 0x100;
    let (cx, cz) = me.pos.cell();
    let in_tower = me.person.is_some_and(|person| person.inside)
        && world
            .land
            .taken_by(cx as i32, cz as i32)
            .and_then(|id| world.things.get(id))
            .is_some_and(|tower| {
                tower.class == ThingClass::Building(BuildingKind::GuardTower)
                    && tower.building.is_some_and(|record| record.finished())
            });
    if in_tower { reach + reach / 3 } else { reach }
}

/// A turn of a shaman going to cast (state 38, `0x4df670`).
pub(crate) fn going_to_cast(world: &mut World, thing: &mut Thing) -> Option<State> {
    let ThingClass::Person(kind) = thing.class else {
        return None;
    };
    let tribe = thing.tribe?;
    let person = thing.person?;
    let spell = person.activity & !AND_CAST;
    let and_cast = person.activity & AND_CAST != 0;
    match person.stage {
        going::ON_HER_WAY => {
            if person.entered {
                thing.person.as_mut()?.entered = false;
                let speed = world.rules.roll_speed_for(
                    kind,
                    thing.person.is_some_and(|person| person.bloodlust != 0),
                    &mut world.random,
                );
                thing.motion.as_mut()?.speed = speed;
                go_straight(world, thing, person.goal);
            }
            // She looks every fourth turn of hers.
            if thing.age & 3 == 0 && near_enough(world, tribe, spell, person.goal, thing) {
                let person = thing.person.as_mut()?;
                person.stage = if and_cast {
                    going::CASTING
                } else {
                    going::DONE
                };
                person.entered = true;
            }
            None
        }
        going::CASTING => {
            if person.entered {
                thing.person.as_mut()?.entered = false;
                let charges = world.tribes[tribe.index()].charges[spell as usize];
                if charges & 0xf != 0 {
                    let at = WorldPos::new(
                        ((person.goal.x >> 8 & 0xfe) + 1) << 8,
                        ((person.goal.z >> 8 & 0xfe) + 1) << 8,
                    );
                    let (x, z) = thing.pos.cell();
                    world.tribes[tribe.index()].cast_from = ((x as u8) << 1, (z as u8) << 1);
                    make(world, thing, tribe, spell, at);
                    take_charge(world, tribe, spell);
                }
                thing.person.as_mut()?.countdown = ARMS_UP;
            }
            let person = thing.person.as_mut()?;
            person.countdown -= 1;
            if person.countdown == 0 {
                person.stage = going::DONE;
                person.entered = true;
            }
            None
        }
        going::DONE => {
            if person.entered {
                thing.person.as_mut()?.entered = false;
                if person.order().is_some() {
                    thing.person.as_mut()?.countdown = STANDS_WITH_ORDER;
                    thing.motion.as_mut()?.speed = 0;
                } else {
                    // With nothing to go on with she is herself again
                    // there and then, resting where she stands and facing
                    // as she faces. (The count goes on, in that state.)
                    thing.person.as_mut()?.countdown = STANDS;
                    let here = thing.pos;
                    rest_here(thing, here);
                    people::enter(world, thing, default_state(world, kind));
                    thing.motion.as_mut()?.speed = 0;
                    go_straight(world, thing, here);
                    let heading = thing.motion?.heading;
                    face(world, thing, heading);
                }
            }
            let person = thing.person.as_mut()?;
            person.countdown -= 1;
            (person.countdown == 0).then(|| default_state(world, kind))
        }
        _ => None,
    }
}

/// A spell's charge is spent (`0x4c2b60`), and one of those given it
/// for once (`0x4c2a50`, the high four bits).
fn take_charge(world: &mut World, tribe: Tribe, spell: u8) {
    let charges = &mut world.tribes[tribe.index()].charges[spell as usize];
    let left = (*charges & 0xf).saturating_sub(1);
    *charges = *charges & 0xf0 | left;
    let given = *charges >> 4;
    if given != 0 {
        *charges = (given - 1) << 4 | *charges & 0xf;
    }
}

/// A turn of a shaman casting (state 22, in `0x4d32b0`): she stands with
/// her arms up, and is then herself again, resting where she stands and
/// facing as she faced.
pub(crate) fn casting(world: &mut World, thing: &mut Thing) -> Option<State> {
    let ThingClass::Person(kind) = thing.class else {
        return None;
    };
    let person = thing.person.as_mut()?;
    person.countdown -= 1;
    if person.countdown > 0 {
        return None;
    }
    let motion = thing.motion.as_mut()?;
    motion.velocity[0] = 0;
    motion.velocity[2] = 0;
    motion.velocity[1] = motion.velocity[1].max(0);
    motion.speed = 0;
    let here = thing.pos;
    go_straight(world, thing, here);
    if thing.person?.activity != 0 {
        rest_here(thing, here);
        let heading = thing.motion?.heading;
        face(world, thing, heading);
    }
    // Herself again (`0x4d3e30`), with what she knew of going round
    // things forgotten (`0x4e9b40`).
    let motion = thing.motion.as_mut()?;
    settle(motion);
    motion.among = false;
    Some(default_state(world, kind))
}

/// What a person in the state of casting starts with (`0x4d2740`): she
/// stops where she is.
pub(crate) fn begin_casting(thing: &mut Thing) {
    if let Some(motion) = thing.motion.as_mut() {
        motion.speed = 0;
        motion.velocity[0] = 0;
        motion.velocity[2] = 0;
        motion.velocity[1] = motion.velocity[1].max(0);
    }
    if let Some(person) = thing.person.as_mut() {
        person.countdown = CASTING;
    }
}

/// She is to rest in the cell she stands in (`0x402e70`), on no spot of
/// it yet.
pub(crate) fn rest_here(thing: &mut Thing, here: WorldPos) {
    if let Some(person) = thing.person.as_mut() {
        person.rest = cell_middle(here);
        person.spot_slot = 0;
        person.spot_sharers = 0;
    }
}

/// Has a person face a way where it stands (`0x4d3e00`), its route given
/// up.
fn face(world: &mut World, thing: &mut Thing, angle: i32) {
    crate::routes::give_up(&mut world.routes, thing);
    if let Some(motion) = thing.motion.as_mut() {
        motion.aim = Aim::Facing(angle);
        motion.re_aim = true;
    }
}

/// Makes a spell where a shaman casts it (`0x4ed8a0` with type 11, set up
/// by `0x4c14c0` and `0x4c1b80`). She casts it: she speaks its name (the
/// sound `0x74` on from the spell's model), stops and turns to it. It
/// waits a while before it sends its shot.
fn make(
    world: &mut World,
    me: &mut Thing,
    tribe: Tribe,
    spell: u8,
    at: WorldPos,
) -> Option<ThingId> {
    let height = world.land.height_at(at);
    let class = ThingClass::Marker(11, spell);
    let made = world.things.make(class, Some(tribe), at)?;
    let id = made.id;
    made.height = height;
    made.cast = Some(Cast {
        stage: stage::WAITING,
        entered: true,
        wait: 0,
        shot: None,
        target: None,
        to: at,
        to_height: height,
        from: WorldPos::default(),
        from_height: 0,
        aim: WorldPos::default(),
        aim_height: 0,
    });
    // A person who plays the tribe waits before the shaman casts again.
    let state = &mut world.tribes[tribe.index()];
    if state.player != COMPUTER {
        state.cast_wait = CAST_WAIT;
    }
    // A tribe a person does not play, using its buckets, counts the
    // casts of the spell, up to as many as it can hold charges, and the
    // bucket begins to empty if it was not. (The other tribes' players
    // take note of it too, `0x4f3ef0`: not ported.)
    if state.player != HUMAN && state.computer.flags & pop_world::computer::flags::BUCKETS != 0 {
        let most = world.rules.spells[spell as usize].most;
        if let Some(bucket) = state.computer.buckets.get_mut(spell as usize) {
            if bucket.times < most {
                bucket.times += 1;
            }
            if bucket.left == 0 {
                bucket.left = (bucket.size as u16) << 6;
            }
        }
    }
    // Its count of casts of the spell goes up.
    if let Some(casts) = world.tribes[tribe.index()].casts.get_mut(spell as usize) {
        *casts = casts.wrapping_add(1);
    }
    let spoken = SPOKEN + spell as u16;
    crate::sounds::voice(world, me.pos, tribe, (spoken, spoken + SPOKEN_BY_OTHERS));
    people::enter(world, me, State::CASTING);
    let (dx, dz) = me.pos.delta_to(at);
    let angle = bearing(dx, dz) & 0x7ff;
    if let Some(motion) = me.motion.as_mut() {
        if let Aim::Facing(_) = motion.aim {
            motion.aim = Aim::Facing(angle);
        }
        motion.heading = angle;
        me.angle = if motion.faces_backwards {
            (angle + 0x400) & 0x7ff
        } else {
            angle
        };
    }
    Some(id)
}

/// The sound of the first spell's name spoken; the others' follow it.
/// Another tribe's shaman speaks them as these further on do.
const SPOKEN: u16 = 0x74;
const SPOKEN_BY_OTHERS: u16 = 0x16;

/// How far a shield sends a shot off.
const SENT_BACK: i32 = 0x1000;

/// The tribe of the first person in the cell of a place (in the cell's
/// order) who is of another tribe than a spell's and shielded.
fn shielded_enemy(world: &World, at: WorldPos, tribe: Tribe) -> Option<Tribe> {
    let (cx, cz) = at.cell();
    world
        .things
        .in_cell(cx, cz)
        .filter_map(|id| world.things.get(id))
        .find(|thing| {
            matches!(thing.class, ThingClass::Person(_))
                && thing.tribe != Some(tribe)
                && thing.person.is_some_and(|person| person.shielded != 0)
        })
        .and_then(|thing| thing.tribe)
}

/// A shield where a spell's shot came down sends it off again
/// (`0x4c1fe4`): a new shot of the spell's, the shielded one's, from
/// there to `0x1000` away the way drawn, at the same height, at no one.
/// The spell waits for that one in turn. Whether a shot was made.
fn send_back(world: &mut World, cast: &mut Cast, tribe: Tribe, spell: u8) -> bool {
    let way = (world.random.next() & 0x7ff) as i32;
    let (from, height) = (cast.to, cast.to_height);
    let to = from.offset(
        (sine(way) * SENT_BACK) >> 16,
        (cosine(way) * SENT_BACK) >> 16,
    );
    let from_height = height + ABOVE_CASTER;
    let rules = world.rules.spells[spell as usize];
    let Some(shot) = crate::shots::send(
        world,
        rules.shot,
        tribe,
        (from, height),
        from_height,
        to,
        height,
        None,
        rules.follows,
    ) else {
        return false;
    };
    (cast.aim, cast.aim_height) = (to, height);
    (cast.to, cast.to_height) = (to, height);
    cast.from = from;
    cast.from_height = from_height;
    cast.stage = stage::SENT;
    cast.entered = true;
    cast.shot = Some(shot);
    cast.target = None;
    true
}

/// Has a tribe's shaman cast a spell at someone, wherever she is (as
/// Armageddon has them do: `0x4ed8a0` with type 11, the one cast at
/// handed over on `0x892443` and kept at `0x6a`). Nothing is paid for it.
pub(crate) fn cast_at(world: &mut World, tribe: Tribe, spell: u8, target: ThingId) {
    let Some(at) = world.things.get(target).map(|thing| thing.pos) else {
        return;
    };
    let Some(mut me) = shaman(world, tribe).and_then(|id| world.things.get(id).cloned()) else {
        return;
    };
    let made = make(world, &mut me, tribe, spell, at);
    world.things.put_back(me);
    if let Some(cast) = made
        .and_then(|id| world.things.get_mut(id))
        .and_then(|made| made.cast.as_mut())
    {
        cast.target = Some(target);
    }
}

/// How much higher than its caster a spell's shot sets off, and how far
/// sending it lifts her.
const ABOVE_CASTER: i16 = 0x60;
const LIFTED: i16 = 0x30;
/// The sound of Blast's shot as it is sent.
const BLAST_SENT: u16 = 0xa1;

/// Lightning's model, how far above where it is cast its shot is sent,
/// and how far short of it towards the caster.
const LIGHTNING: u8 = 3;
const LIGHTNING_ABOVE: i16 = 0x400;
const LIGHTNING_SHORT: i32 = 0x600;

/// A spell sends its shot from its caster to where it is cast
/// (`0x4c21e0`), and the shot lifts her off her feet, unless she stands
/// in a building's cell. Blast's is heard where the spell is (sound
/// `0xa1`). Whether a shot was made.
fn send(world: &mut World, cast: &mut Cast, tribe: Tribe, spell: u8, caster: ThingId) -> bool {
    let Some(me) = world.things.get(caster) else {
        return false;
    };
    let (from, height) = (me.pos, me.height);
    let from_height = height + ABOVE_CASTER + me.person.map_or(0, |person| person.perch);
    let rules = world.rules.spells[spell as usize];
    let (mut to, mut to_height) = (cast.to, cast.to_height);
    // Lightning comes down from high above a place a little short of
    // where it is cast, on the caster's side.
    if spell == LIGHTNING {
        to_height += LIGHTNING_ABOVE;
        let (dx, dz) = to.delta_to(from);
        let angle = bearing(dx, dz);
        to = to.offset(
            (sine(angle) * LIGHTNING_SHORT) >> 16,
            (cosine(angle) * LIGHTNING_SHORT) >> 16,
        );
    }
    let Some(shot) = crate::shots::send(
        world,
        rules.shot,
        tribe,
        (from, height),
        from_height,
        to,
        to_height,
        cast.target,
        rules.follows,
    ) else {
        return false;
    };
    if rules.shot == pop_world::thing::shot::BLAST {
        crate::sounds::at(world, cast.to, BLAST_SENT);
    }
    (cast.aim, cast.aim_height) = (cast.to, to_height);
    (cast.to, cast.to_height) = (to, to_height);
    cast.from = from;
    cast.from_height = from_height;
    cast.stage = stage::SENT;
    cast.entered = true;
    cast.shot = Some(shot);
    let (cx, cz) = from.cell();
    if world.land.built(cx as i32, cz as i32).is_none()
        && let Some(me) = world.things.get_mut(caster)
    {
        me.height += LIFTED;
    }
    true
}

/// At the start of every turn the tribes' waits to cast go down.
pub fn count_down(world: &mut World) {
    for state in world.tribes.iter_mut() {
        if state.in_play && state.cast_wait != 0 {
            state.cast_wait -= 1;
        }
    }
}

/// The effect that is made where the spell was cast from rather than at,
/// and the one made where it was cast at but aimed back at where it was
/// cast from.
const MADE_AT_CASTER: u8 = 24;
const AIMED_BACK: u8 = 20;

/// Makes what a spell does where its shot has landed: each of its
/// effects, in turn, aimed at where it was cast at.
fn come_down(world: &mut World, cast: &Cast, tribe: Tribe, spell: u8) {
    for model in world.rules.spells[spell as usize].effects {
        let (at, height, aim) = match model {
            0 => continue,
            MADE_AT_CASTER => (cast.from, cast.from_height, (cast.aim, cast.aim_height)),
            AIMED_BACK => (cast.to, cast.to_height, (cast.from, cast.from_height)),
            _ => (cast.to, cast.to_height, (cast.aim, cast.aim_height)),
        };
        effects::spell_effect(world, model, tribe, at, height, aim);
    }
}

/// A spell made at once, without the shaman (packet `0x84`, `0x441fdd`):
/// with the tribe's wait to cast (`0xc5e`) over, and for a human
/// player's tribe a charge of it, its effects are made where it is cast
/// at, on the ground (`0x4c2100`), the one made where it is cast from on
/// the middle of the two-cell square `from`; and a charge is taken, if
/// there is one (`0x4c2b60`; not one of those given it), and the wait
/// begins again. (The notice to the other players, `0x4c3230`, is not
/// ported.)
pub fn cast_at_once(world: &mut World, tribe: Tribe, spell: u8, from: (u8, u8), to: WorldPos) {
    let Some(rules) = world.rules.spells.get(spell as usize) else {
        return;
    };
    let effects = rules.effects;
    let state = &world.tribes[tribe.index()];
    let charges = state.charges[spell as usize] & 0xf;
    if state.cast_wait != 0 || (state.player == 2 && charges == 0) {
        return;
    }
    let middle = |cell: u8| (u16::from(cell & 0xfe) + 1) << 8;
    let from = WorldPos::new(middle(from.0), middle(from.1));
    let from = (from, world.land.height_at(from));
    let to = (to, world.land.height_at(to));
    for model in effects {
        let (at, aim) = match model {
            0 => continue,
            MADE_AT_CASTER => (from, to),
            AIMED_BACK => (to, from),
            _ => (to, to),
        };
        effects::spell_effect(world, model, tribe, at.0, at.1, aim);
    }
    if charges != 0 {
        let byte = &mut world.tribes[tribe.index()].charges[spell as usize];
        *byte = *byte & 0xf0 | (charges - 1);
    }
    // A person's tribe then waits to cast again, as after any cast.
    let state = &mut world.tribes[tribe.index()];
    if state.player == 2 {
        state.cast_wait = CAST_WAIT;
    }
}

/// A spell's turn (`0x4c1940`, `0x4c1d10`). A spell that follows what it
/// is cast at goes where that is.
pub fn update(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let (Some(mut cast), Some(tribe), ThingClass::Marker(_, spell)) =
        (thing.cast, thing.tribe, thing.class)
    else {
        return;
    };
    let Some(caster) = shaman(world, tribe) else {
        // (Unless the tribe's `0x93f` has bit 8: not ported.)
        world.things.remove(id);
        return;
    };
    if world.rules.spells[spell as usize].follows
        && let Some(target) = cast.target.and_then(|target| world.things.get(target))
    {
        cast.to = target.pos;
        cast.to_height = target.height;
    }
    let done = match cast.stage {
        stage::WAITING => {
            if cast.entered {
                cast.wait = BEFORE_SENDING;
                cast.entered = false;
            }
            cast.wait -= 1;
            // With no shot made it is gone.
            cast.wait <= 0 && !send(world, &mut cast, tribe, spell, caster)
        }
        // It waits for its shot to land, and then makes its effects;
        // unless a shield there sends the shot off again.
        stage::SENT => {
            let landed = cast
                .shot
                .is_none_or(|shot| world.things.get(shot).is_none());
            if !landed {
                false
            } else if world.rules.spells[spell as usize].sent_back
                && let Some(shield) = shielded_enemy(world, cast.to, tribe)
            {
                !send_back(world, &mut cast, shield, spell)
            } else {
                come_down(world, &cast, tribe, spell);
                true
            }
        }
        stage::NO_SHAMAN => true,
        _ => false,
    };
    if done {
        world.things.remove(id);
    } else if let Some(thing) = world.things.get_mut(id) {
        thing.cast = Some(cast);
    }
}
