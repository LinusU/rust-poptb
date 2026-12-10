//! Checks our walking step against a recording of the original.
//!
//! A recording holds every thing as it was after each turn. That is enough
//! to check a step on its own: take a person as recorded after one turn,
//! move it one turn with our code, and compare with the next. Every person
//! on every turn is a case, and no case depends on our getting anything
//! else right.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::path::Path;

use pop_assets::GameDir;
use pop_assets::level::Level;
use pop_sim::motion;
use pop_world::{Aim, Land, Motion, PersonKind, Thing, ThingClass, ThingId, WorldPos};
use serde_json::Value;

use crate::AnyResult;
use crate::layout;

const PERSON: u8 = 1;

/// The flags of a person at `0x0c`.
mod flag {
    /// A new order is waiting; the state changes before the next step.
    pub const NEW_ORDER: u32 = 0x10;
    pub const FACING_HELD: u32 = 0x20;
    /// The aim is a direction, not a place.
    pub const AIM_IS_FACING: u32 = 0x80;
    pub const SLOWS_TO_STOP: u32 = 0x200;
    pub const GOING_ROUND: u32 = 0x800;
    pub const RE_AIM: u32 = 0x1000;
    pub const PUSHED: u32 = 0x2000;
    pub const HELD: u32 = 0x4000;
    pub const FACES_BACKWARDS: u32 = 0x8000;
    pub const FALLING: u32 = 0x8_0000;
    pub const TURNS_AT_ONCE: u32 = 0x20_0000;
    /// Getting out from among the cells of a building.
    pub const AMONG_BUILDING: u32 = 0x2000_0000;
    /// With any of these the step is not plain walking.
    pub const NOT_WALKING: u32 = NEW_ORDER | PUSHED | HELD | FALLING | AMONG_BUILDING;
}

struct Recorded {
    raw: Vec<u8>,
}

impl Recorded {
    fn u16_at(&self, offset: usize) -> u16 {
        u16::from_le_bytes([self.raw[offset], self.raw[offset + 1]])
    }

    fn i16_at(&self, offset: usize) -> i32 {
        self.u16_at(offset) as i16 as i32
    }

    fn flags(&self) -> u32 {
        u32::from_le_bytes(self.raw[0x0c..0x10].try_into().unwrap())
    }

    fn state(&self) -> u8 {
        self.raw[0x2c]
    }

    fn pos(&self) -> WorldPos {
        WorldPos::new(self.u16_at(0x3d), self.u16_at(0x3f))
    }

    fn kind(&self) -> Option<PersonKind> {
        Some(match self.raw[0x2b] {
            1 => PersonKind::Wild,
            2 => PersonKind::Brave,
            3 => PersonKind::Warrior,
            4 => PersonKind::Preacher,
            5 => PersonKind::Spy,
            6 => PersonKind::Firewarrior,
            7 => PersonKind::Shaman,
            8 => PersonKind::AngelOfDeath,
            _ => return None,
        })
    }

    /// What our step leaves behind that the original keeps too: place,
    /// height, heading, facing, the step along x and z, and what it knows
    /// of going round things.
    fn outcome(&self) -> [i32; 11] {
        [
            self.u16_at(0x3d) as i32,
            self.u16_at(0x3f) as i32,
            self.i16_at(0x41),
            self.u16_at(0x5d) as i32,
            self.u16_at(0x26) as i32,
            self.i16_at(0x49),
            self.i16_at(0x4d),
            (self.flags() & flag::GOING_ROUND != 0) as i32,
            self.i16_at(0x61),
            self.raw[0x65] as i32,
            self.raw[0x66] as i32,
        ]
    }

    /// The person as our simulation would hold it.
    fn thing(&self, kind: PersonKind) -> Thing {
        let flags = self.flags();
        let has = |flag: u32| flags & flag != 0;
        Thing {
            id: ThingId(0),
            class: ThingClass::Person(kind),
            tribe: None,
            pos: self.pos(),
            height: self.i16_at(0x41) as i16,
            angle: self.u16_at(0x26) as i32,
            look: 0,
            dormant: false,
            age: self.raw[0x2e],
            selected: false,
            groups: 0,
            effect: None,
            shot: None,
            stone: None,
            riding: None,
            group: None,
            shape: None,
            building: None,
            timber: None,
            stump: None,
            soul: None,
            flame: None,
            rock: None,
            piece: None,
            ruin: None,
            wants: None,
            fight: None,
            melee: None,
            post: None,
            cast: None,
            figure: None,
            head: None,
            trigger: None,
            discovery: None,
            mark: None,
            shaken_from: None,
            sinking: false,
            vehicle: None,
            person: None,
            motion: Some(Motion {
                heading: self.u16_at(0x5d) as i32,
                speed: self.i16_at(0x5f),
                velocity: [self.i16_at(0x49), self.i16_at(0x4b), self.i16_at(0x4d)],
                aim: if has(flag::AIM_IS_FACING) {
                    Aim::Facing(self.u16_at(0x57) as i32)
                } else {
                    Aim::Point(WorldPos::new(self.u16_at(0x57), self.u16_at(0x59)))
                },
                waypoint: self.pos(),
                finds_way: false,
                route: 0,
                route_at: 0,
                asks_again: false,
                no_way: false,
                goal_moved: false,
                re_aim: has(flag::RE_AIM),
                slows_to_stop: has(flag::SLOWS_TO_STOP),
                turns_at_once: has(flag::TURNS_AT_ONCE),
                facing_held: has(flag::FACING_HELD),
                faces_backwards: has(flag::FACES_BACKWARDS),
                walked: self.raw[0x65],
                going_round: has(flag::GOING_ROUND),
                detour: self.i16_at(0x61),
                blocked: self.raw[0x66],
                lost_footing: false,
                airborne: false,
                knocked: false,
                fight_knock: false,
                shaken: false,
                scorched: false,
                thrown: false,
                held: false,
                sinks: false,
                entering: pop_world::Entering::No,
                among: false,
            }),
        }
    }
}

fn outcome_of(thing: &Thing) -> [i32; 11] {
    let motion = thing.motion.expect("a person has motion");
    [
        thing.pos.x as i32,
        thing.pos.z as i32,
        thing.height as i32,
        motion.heading,
        thing.angle,
        motion.velocity[0],
        motion.velocity[2],
        motion.going_round as i32,
        motion.detour,
        motion.walked as i32,
        motion.blocked as i32,
    ]
}

/// The land of a line of a recording, if the line has it.
fn land_of(row: &Value) -> AnyResult<Option<Land>> {
    let (Some(heights), Some(folds)) = (
        row["land"]["heights"].as_str(),
        row["land"]["folds"].as_str(),
    ) else {
        return Ok(None);
    };
    let heights = crate::drydock::decode_hex(heights)?
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect();
    let folds = crate::drydock::decode_hex(folds)?
        .iter()
        .map(|&fold| fold != 0)
        .collect();
    Ok(Some(Land::from_parts(heights, folds)))
}

/// How many cells our rule folds another way than the original has them.
fn folds_astray(theirs: &Land) -> usize {
    let ours = Land::from_heights(theirs.heights().to_vec());
    let cells = || (0..128).flat_map(|z| (0..128).map(move |x| (x, z)));
    cells()
        .filter(|&(x, z)| ours.fold(x, z) != theirs.fold(x, z))
        .count()
}

/// The people of one line of a recording, by slot.
fn people(row: &Value) -> AnyResult<(u64, BTreeMap<u64, Recorded>)> {
    let turn = row["turn"].as_u64().ok_or("row without a turn")?;
    let mut found = BTreeMap::new();
    for thing in row["things"].as_array().ok_or("row without things")? {
        if thing["type"].as_u64() != Some(PERSON as u64) {
            continue;
        }
        let slot = thing["slot"].as_u64().ok_or("thing without a slot")?;
        let raw = crate::drydock::decode_hex(thing["raw"].as_str().ok_or("thing without bytes")?)?;
        if raw.len() == layout::THING_SIZE {
            found.insert(slot, Recorded { raw });
        }
    }
    Ok((turn, found))
}

/// How our step did for the people in one state.
#[derive(Default)]
struct Tally {
    same: u32,
    /// The step was the same but the person ended up elsewhere: what the
    /// state does after the step has moved it again.
    moved_after: u32,
    differ: u32,
    /// Cases in which the original moved the person at all.
    moved: u32,
}

/// Replays every person's every turn of a recording through our step.
pub fn steps(game: &GameDir, recording: &Path, show: usize) -> AnyResult<()> {
    let mut lines = BufReader::new(std::fs::File::open(recording)?).lines();
    let header: Value = serde_json::from_str(&lines.next().ok_or("empty recording")??)?;
    let number = u16::try_from(
        header["level"]
            .as_u64()
            .ok_or("recording without a level")?,
    )?;
    // The land as it was after the turn before: what a step walks on. A
    // recording made before the land was recorded can only be held up to
    // the land of the level, which the original changes as it starts.
    let mut land = Land::from_heights(Level::load(game, number)?.heights);

    let mut by_state: BTreeMap<u8, Tally> = BTreeMap::new();
    let mut skipped = 0u32;
    let mut shown = 0;
    let mut before: Option<BTreeMap<u64, Recorded>> = None;
    for line in lines {
        let row: Value = serde_json::from_str(&line?)?;
        let (turn, now) = people(&row)?;
        for (slot, was) in before.iter().flatten() {
            let (Some(is), Some(kind)) = (now.get(slot), was.kind()) else {
                continue;
            };
            let in_the_air = was.i16_at(0x41) > land.height_at(was.pos()) as i32;
            // The flags at 0x10 that mark someone going in or out of a building.
            let at_a_door = was.raw[0x10] & 7 != 0 || was.raw[0x12] & 1 != 0;
            if was.flags() & flag::NOT_WALKING != 0 || was.raw[0x7e] != 0 || in_the_air || at_a_door
            {
                skipped += 1;
                continue;
            }
            let mut thing = was.thing(kind);
            thing.age = is.raw[0x2e];
            // No one counted here is off its feet, so the pace is not needed.
            motion::advance(&mut thing, &land, 0, pop_world::Pass::NONE, None);
            let (ours, theirs) = (outcome_of(&thing), is.outcome());
            let tally = by_state.entry(was.state()).or_default();
            if was.pos() != is.pos() {
                tally.moved += 1;
            }
            if ours == theirs {
                tally.same += 1;
                continue;
            }
            // Heading and step are only written by the step itself.
            if ours[3] == theirs[3] && ours[5..7] == theirs[5..7] {
                tally.moved_after += 1;
                continue;
            }
            tally.differ += 1;
            if shown < show {
                shown += 1;
                println!(
                    "turn {turn} slot {slot} state {}→{} flags {:08x} from {:?}\n  ours   {ours:?}\n  theirs {theirs:?}",
                    was.state(),
                    is.state(),
                    was.flags(),
                    was.outcome(),
                );
            }
        }
        if let Some(new) = land_of(&row)? {
            println!(
                "turn {turn}: new land, {} cells folded another way by our rule",
                folds_astray(&new)
            );
            land = new;
        }
        before = Some(now);
    }
    println!("each person after each turn, by the state it was in:");
    for (state, tally) in &by_state {
        println!(
            "  state {state:2}  same {:6}  same step, moved after {:5}  differ {:5}  (cases with movement: {})",
            tally.same, tally.moved_after, tally.differ, tally.moved
        );
    }
    println!("  left out as not plainly walking: {skipped}");
    Ok(())
}
