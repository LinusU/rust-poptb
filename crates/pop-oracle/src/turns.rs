//! Checks what each thing does in a turn against a recording.
//!
//! A recording holds every thing before each turn, and for each turn the
//! things that took theirs, in order, with the random seed each began
//! from. So one thing's turn can be played on its own: put our world
//! together as the original's was, give the thing its turn with that
//! seed, and compare the thing with the next row and the seed with the
//! one the next thing began from. Every thing on every turn is a case,
//! and a case does not depend on our getting anything else right.
//!
//! Given the commands the recording was made with, the players' orders
//! are played too, each before the turn it was given in.
//!
//! The things are compared when the whole turn has been played, since a
//! thing may be moved by another that comes after it. So a mistake of
//! ours can show on other things of the same turn, but no further.

use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader};
use std::path::Path;

use pop_assets::level::Level;
use pop_assets::object3d::ModelBank;
use pop_assets::{Constants, GameDir};
use pop_world::thing::{effect, unseen};
use pop_world::wood::{Place, Search};
use pop_world::{
    Aim, Aloft, Brings, Building, BuildingKind, BuildingShapes, Burning, Cast, DeadEnd, Discovery,
    Drift, Effect, Entering, Fight, Figure, Flame, Flight, GROUP_SIZE, Group, GuardPost, Head,
    MOST_WORKERS, Mark, Melee, Motion, Order, Person, Piece, Pools, Quarter, Rock, RockState,
    Route, Routes, Ruin, Rules, SceneryKind, Shape, Shot, Soul, State, Stone, Stump, Thing,
    ThingClass, ThingId, Things, Timber, Tribe, TribeState, Trigger, Vault, Vehicle, Want, Wings,
    WoodFinder, WoodWanted, WorldPos,
};
use serde_json::Value;

use crate::drydock::decode_hex;
use crate::{AnyResult, layout};

/// The flags of a person at `0x0c`.
mod flag {
    /// It may sink below the ground.
    pub const SINKS: u32 = 2;
    pub const SHAKEN: u32 = 4;
    pub const SCORCHED: u32 = 8;
    /// A new order is waiting.
    pub const NEW_ORDER: u32 = 0x10;
    pub const FACING_HELD: u32 = 0x20;
    pub const THROWN: u32 = 0x2000;
    pub const HELD: u32 = 0x4000;
    /// The aim is a direction, not a place.
    pub const AIM_IS_FACING: u32 = 0x80;
    pub const SLOWS_TO_STOP: u32 = 0x200;
    pub const GOING_ROUND: u32 = 0x800;
    pub const AMONG_BUILDING: u32 = 0x2000_0000;
    pub const RE_AIM: u32 = 0x1000;
    pub const FACES_BACKWARDS: u32 = 0x8000;
    pub const TURNS_AT_ONCE: u32 = 0x20_0000;
    pub const LOST_FOOTING: u32 = 0x8_0000;
    pub const FINDS_WAY: u32 = 0x200_0000;
    pub const ASKS_AGAIN: u32 = 0x8000_0000;
    /// The stage of its state has just begun.
    pub const ENTERED: u32 = 0x4000_0000;
}

/// A thing's record as recorded.
pub(crate) struct Raw<'a>(pub(crate) &'a [u8]);

impl Raw<'_> {
    fn u16_at(&self, offset: usize) -> u16 {
        u16::from_le_bytes([self.0[offset], self.0[offset + 1]])
    }

    fn i16_at(&self, offset: usize) -> i16 {
        self.u16_at(offset) as i16
    }

    fn u32_at(&self, offset: usize) -> u32 {
        u32::from_le_bytes(self.0[offset..offset + 4].try_into().unwrap())
    }

    /// The thing a slot number in the record stands for.
    fn id_at(&self, offset: usize) -> Option<ThingId> {
        Some(self.u16_at(offset))
            .filter(|&slot| slot != 0)
            .map(|slot| ThingId(slot as u32))
    }

    /// The slot of the thing a pointer in the record points to.
    fn pointer_at(&self, offset: usize) -> Option<ThingId> {
        let pointer = self.u32_at(offset);
        (pointer != 0).then(|| ThingId((pointer - layout::THINGS) / layout::THING_SIZE as u32))
    }

    fn state(&self) -> u8 {
        self.0[0x2c]
    }

    /// The thing as our simulation holds it, its orders looked up in
    /// the table of orders as it was with it.
    pub(crate) fn thing_under(
        &self,
        slot: u32,
        order: impl Fn(usize) -> Option<Vec<u8>>,
    ) -> Option<Thing> {
        let mut thing = self.thing(slot)?;
        // The angel of death keeps its flight where others keep orders.
        let Some(person) = thing
            .person
            .as_mut()
            .filter(|person| person.wings.is_none())
        else {
            return Some(thing);
        };
        // Its queue of orders, and one before it (`0x9b`).
        let decode = |slot: u16| {
            let record = Some(slot as usize)
                .filter(|&slot| slot != 0)
                .and_then(&order)?;
            let place = WorldPos::new(
                u16::from_le_bytes([record[6], record[7]]),
                u16::from_le_bytes([record[8], record[9]]),
            );
            let thing = ThingId(u16::from_le_bytes([record[6], record[7]]) as u32);
            match record[0] {
                3 => Some(Order::Walk(place)),
                25 => Some(Order::Patrol(place)),
                17 => Some(Order::Preach(place)),
                16 => Some(Order::Disguise(record[6])),
                15 => Some(Order::Sabotage(place)),
                31 => Some(Order::PreachFrom(place)),
                32 => Some(Order::PreachHere(place)),
                9 => Some(Order::LayWood(place)),
                18 => Some(Order::MakeSite(place)),
                6 => Some(Order::Build(thing)),
                8 => Some(Order::Enter(thing)),
                10 => Some(Order::Dismantle(thing)),
                0x16 => Some(Order::Board(
                    thing,
                    u16::from_le_bytes([record[8], record[9]]),
                )),
                0x17 => Some(Order::GetOut(place)),
                27 => Some(Order::Worship(thing)),
                30 => Some(Order::Escort(thing)),
                33 => Some(Order::Pray(thing)),
                29 => Some(Order::Find(thing)),
                21 => Some(Order::Fight {
                    cell: (record[6], record[7]),
                    reach: record[8],
                    buildings: record[1] & 0x10 != 0,
                    building: record[1] & 2 != 0,
                }),
                11 => Some(Order::Guard {
                    cell: (record[6], record[7]),
                    reach: (record[8], record[9]),
                    post: Some(ThingId(u16::from_le_bytes([record[4], record[5]]) as u32))
                        .filter(|post| post.0 != 0),
                }),
                19 => Some(Order::Attack {
                    cell: (record[6], record[7]),
                    reach: (record[8], record[9]),
                }),
                28 => Some(Order::AttackThing(thing)),
                4 => Some(Order::Follow(thing)),
                7 => Some(Order::Fetch(
                    place,
                    Some(ThingId(u16::from_le_bytes([record[4], record[5]]) as u32))
                        .filter(|marker| marker.0 != 0),
                )),
                _ => None,
            }
        };
        let cancelled = |slot: u16| {
            Some(slot as usize)
                .filter(|&slot| slot != 0)
                .and_then(&order)
                .is_some_and(|record| record[1] & 1 != 0)
        };
        for index in 0..pop_world::person::ORDERS {
            let slot = self.u16_at(0x8b + 2 * index);
            person.orders[index] = decode(slot);
            if cancelled(slot) {
                person.cancelled |= 1 << index;
            }
        }
        let first = self.u16_at(0x8b);
        person.heedless = Some(first as usize)
            .filter(|&slot| slot != 0)
            .and_then(&order)
            .is_some_and(|record| record[1] & 0x40 != 0);
        // Others keep other things where one following keeps its place.
        person.rank = match person.order() {
            Some(Order::Escort(_)) => self.0[0xae],
            _ => 0,
        };
        let overriding = self.u16_at(0x9b);
        if overriding != 0 {
            person.over = decode(overriding);
            person.over_cancelled = cancelled(overriding);
        }
        // A firewarrior shooting is at stage 11 of its order to fight, as
        // one working in a boat or balloon hut is of its, and leaves that
        // bit as it was.
        if matches!(
            person.order(),
            Some(
                Order::Fight { .. }
                    | Order::Attack { .. }
                    | Order::AttackThing(_)
                    | Order::Guard { .. }
            )
        ) {
            person.anew = false;
        }
        // A guard keeps how it guards where others keep other things,
        // and it keeps it through what it does meanwhile (a melee, say).
        if let Some(Order::Guard { .. }) = person.order() {
            person.guard = pop_world::Guarding {
                doing: self.0[0xa9],
                anew: self.0[0x77] & 1 != 0,
                saluted: self.0[0x76] & 0x80 != 0,
                place: self.0[0xae],
            };
            if person.state == State::UNDER_ORDERS {
                person.moving_up = 0;
            }
        }
        Some(thing)
    }

    /// The thing as our simulation holds it, but for its orders.
    fn thing(&self, slot: u32) -> Option<Thing> {
        let (kind, model) = (self.0[0x2a], self.0[0x2b]);
        let class = ThingClass::from_numbers(kind, model)?;
        let flags = self.u32_at(0x0c);
        let has = |flag: u32| flags & flag != 0;
        let pos = WorldPos::new(self.u16_at(0x3d), self.u16_at(0x3f));
        let motion = matches!(class, ThingClass::Person(_)).then(|| Motion {
            heading: self.u16_at(0x5d) as i32,
            speed: self.i16_at(0x5f) as i32,
            velocity: [
                self.i16_at(0x49) as i32,
                self.i16_at(0x4b) as i32,
                self.i16_at(0x4d) as i32,
            ],
            aim: if has(flag::AIM_IS_FACING) {
                Aim::Facing(self.u16_at(0x57) as i32)
            } else {
                Aim::Point(WorldPos::new(self.u16_at(0x57), self.u16_at(0x59)))
            },
            waypoint: WorldPos::new(self.u16_at(0x53), self.u16_at(0x55)),
            finds_way: has(flag::FINDS_WAY),
            route: self.u16_at(0x63),
            route_at: self.0[0x67],
            asks_again: has(flag::ASKS_AGAIN),
            no_way: self.u32_at(0x10) & 0x1000_0000 != 0,
            goal_moved: self.u32_at(0x10) & 0x400_0000 != 0,
            among: has(flag::AMONG_BUILDING),
            entering: match self.u32_at(0x10) & 7 {
                0 if self.u32_at(0x10) & 0x1_0000 != 0 => Entering::Target,
                0 => Entering::No,
                1 => Entering::Building,
                2 => Entering::Finished,
                _ => Entering::Its,
            },
            re_aim: has(flag::RE_AIM),
            slows_to_stop: has(flag::SLOWS_TO_STOP),
            turns_at_once: has(flag::TURNS_AT_ONCE),
            facing_held: has(flag::FACING_HELD),
            faces_backwards: has(flag::FACES_BACKWARDS),
            walked: self.0[0x65],
            going_round: has(flag::GOING_ROUND),
            detour: self.i16_at(0x61) as i32,
            blocked: self.0[0x66],
            lost_footing: has(flag::LOST_FOOTING),
            airborne: self.u32_at(0x10) & 0x400 != 0,
            knocked: self.u32_at(0x10) & 0x2000 != 0,
            fight_knock: self.u32_at(0x14) & 0x800_0000 != 0,
            shaken: has(flag::SHAKEN),
            scorched: has(flag::SCORCHED),
            thrown: has(flag::THROWN),
            held: has(flag::HELD),
            sinks: has(flag::SINKS),
        });
        let preacher = class == ThingClass::Person(pop_world::PersonKind::Preacher);
        let spy = class == ThingClass::Person(pop_world::PersonKind::Spy);
        let firewarrior = class == ThingClass::Person(pop_world::PersonKind::Firewarrior);
        let person = matches!(class, ThingClass::Person(_)).then(|| Person {
            state: State(self.state()),
            came_from: State(self.0[0x7d]),
            stage: self.0[0x2d],
            entered: has(flag::ENTERED),
            countdown: self.i16_at(0x70),
            // Held in a prison, it keeps the prison's cell there.
            target: if self.state() == 42 {
                None
            } else {
                self.id_at(0x72)
            },
            work: self.id_at(0x89),
            goal: WorldPos::new(self.u16_at(0x4f), self.u16_at(0x51)),
            orders: [None; pop_world::person::ORDERS],
            at: self.0[0xa6],
            cancelled: 0,
            new_order: has(flag::NEW_ORDER),
            go_back: self.u32_at(0x10) & 0x4_0000 != 0,
            keeps_to_foot: self.u32_at(0x10) & 8 != 0,
            shuns_vehicles: self.u32_at(0x14) & 0x2000 != 0,
            spared: model == 1 && self.0[0x7f] & 2 != 0,
            // The angel of death keeps the height it flies at there.
            came_from_cell: if model == 8 { 0 } else { self.u16_at(0x83) },
            over: None,
            over_cancelled: false,
            heedless: false,
            rank: 0,
            ghost: self.u32_at(0x10) & 0x800 != 0,
            rest: WorldPos::new(self.u16_at(0x68), self.u16_at(0x6a)),
            life: self.i16_at(0x6e),
            most_life: self.i16_at(0x6c),
            attackers: self.0[0x31],
            attacked_for: self.0[0x32],
            beset: self.u32_at(0x10) & 0x10_0000 != 0,
            beset_by_fire: self.u32_at(0x10) & 0x20_0000 != 0,
            fight: self.id_at(0x9d),
            vehicle: self.id_at(0x9f),
            out_of_vehicle: self.u32_at(0x10) & 0x100_0000 != 0,
            anim: self.u16_at(0x33),
            frame: self.0[0x39],
            frame_held: self.u16_at(0x37) != 0,
            fidgeting: self.0[0x7e],
            burning: self.0[0xa4],
            wings: (class == ThingClass::Person(pop_world::PersonKind::AngelOfDeath)).then(|| {
                Wings {
                    mode: self.0[0x67],
                    speed_to: self.i16_at(0x68),
                    height_to: self.i16_at(0x6a),
                    above: self.i16_at(0x83),
                    climb: self.i16_at(0x99),
                    breath: self.i16_at(0x95),
                    lasts: self.i16_at(0x97),
                    spent: self.0[0x93] & 1 != 0,
                    struck: self.0[0x93] & 2 != 0,
                    step: self.0[0xa8],
                    hover: self.0[0xa9],
                    count: self.0[0xaa] as i8,
                    kills: self.0[0xb2],
                }
            }),
            spot_cell: (self.0[0x80] >> 1, self.0[0x81] >> 1),
            spot_slot: self.0[0x82] & 0xf,
            spot_sharers: self.0[0x82] >> 4,
            has_spot: self.0[0x76] & 1 != 0,
            respot: self.0[0x76] & 2 != 0,
            idle: self.u16_at(0x87),
            invisible: if self.u32_at(0x10) & 0x1000 != 0 {
                self.0[0xa3]
            } else {
                0
            },
            shielded: if self.u32_at(0x14) & 0x8000 != 0 {
                self.0[0xa5]
            } else {
                0
            },
            // Not compared: see `but_for_kills`.
            killer: Tribe::from_owner(self.0[0xb0] as i8),
            bloodlust: if self.u32_at(0x14) & 0x8_0000 != 0 {
                self.0[0xb1]
            } else {
                0
            },
            hypnotised: if self.u32_at(0x10) & 0x4000 != 0 {
                self.0[0xac]
            } else {
                0
            },
            hypnotised_from: (self.u32_at(0x10) & 0x4000 != 0)
                .then(|| Tribe::from_owner(self.0[0xad] as i8))
                .flatten(),
            groups: self.0[0x76] & 8 != 0,
            to_yard: self.u32_at(0x10) & 0x8_0000 != 0,
            in_group: self.0[0x76] & 0x20 != 0,
            in_training: self.0[0x76] & 4 != 0,
            had_fetch: self.0[0x77] & 0x80 != 0,
            shooting: self.0[0x77] & 2 != 0,
            until_group: self.0[0xab],
            activity: self.0[0xa8],
            fresh: self.0[0x76] & 0x10 != 0,
            settling: self.0[0xaa],
            wood: self.i16_at(0x78),
            inside: self.0[0xe] & 0x80 != 0,
            busy: (self.u16_at(0x76) >> 12) as u8 & 7,
            kept: self.u32_at(0x14) & 1 != 0,
            sent_to_listener: self.u32_at(0x14) & 2 != 0,
            watch_now: self.u32_at(0x14) & 0x800 != 0,
            turned_on: self.u32_at(0x14) & 0x1_0000 != 0,
            // Not kept by the original, which has instead the kind of
            // order it carries out (`0xa7`): an order, before its queue
            // or in it, with that 0 and no new order is not begun. See
            // `but_for_unbegun`.
            unbegun: self.0[0xa7] == 0
                && (self.u16_at(0x9b) != 0
                    || self.u16_at(0x8b + 2 * (self.0[0xa6] as usize % 8)) != 0)
                && !has(flag::NEW_ORDER),
            held: self.0[0xaf],
            until_tree: self.0[0x7b],
            until_water: self.0[0x7c],
            perch: self.i16_at(0x1c),
            arena_place: self.i16_at(0x74),
            wander: self.0[0xaa] as i8,
            guard: pop_world::Guarding::default(),
            preach: pop_world::Preaching {
                showing: preacher && self.0[0xb2] & 1 != 0,
                few: preacher && self.0[0xb2] & 2 != 0,
                heard: self.0[0x76] & 0x40 != 0,
            },
            in_line: self.u32_at(0x14) & 0x20 != 0,
            disguise: if spy { self.0[0xb2] } else { 0 },
            reload: if firewarrior { self.0[0xb2] } else { 0 },
            sent_on: self.u32_at(0x10) & 0x40 != 0,
            stays_aboard: model != 1 && self.0[0x7f] & 1 != 0,
            behind: self.id_at(0x85),
            won_by: (self.state() == 32)
                .then(|| Tribe::from_owner(self.0[0x85] as i8))
                .flatten(),
            moving_up: self.0[0xa9],
            // The bit is the boat and balloon huts' only while one works
            // in one (stage 11; stage 10 sets it); others use it
            // otherwise, and leave it set.
            anew: self.state() == 10 && self.0[0x2d] == 11 && self.0[0x77] & 1 != 0,
        });
        // The angel of death keeps its flight where others keep these.
        let (mut motion, mut person) = (motion, person);
        if let (Some(motion), Some(person)) = (motion.as_mut(), person.as_mut())
            && person.wings.is_some()
        {
            motion.route_at = 0;
            person.rest = WorldPos::default();
            person.activity = 0;
            person.moving_up = 0;
            person.settling = 0;
        }
        let place = |offset: usize| WorldPos::new(self.u16_at(offset), self.u16_at(offset + 2));
        let effect = match (kind, model) {
            (7, effect::LEVELLING) => Some(Effect::Levelling {
                turns: self.0[0x2d],
                reach: self.i16_at(0x72),
                orbit: self.i16_at(0x74),
                sparks: self.id_at(0x6e),
                hurts: self.0[0x76] & 2 != 0,
                converts: self.0[0x76] & 1 != 0,
            }),
            (7, effect::TRAIL) => Some(Effect::Trail {
                life: self.i16_at(0x6c),
                bearing: self.u16_at(0x57) as i32,
            }),
            (7, effect::DEBRIS | effect::PUFF | effect::FOLLOWING) => Some(Effect::Particle {
                yaw: self.u16_at(0x57) as i32,
                pitch: self.u16_at(0x59) as i32,
                speed: self.i16_at(0x5f) as i32,
                life: self.i16_at(0x6c),
                fading: self.state() == 4,
                drift: Drift {
                    velocity: [
                        self.i16_at(0x49) as i32,
                        self.i16_at(0x4b) as i32,
                        self.i16_at(0x4d) as i32,
                    ],
                    airborne: self.u32_at(0x10) & 0x400 != 0,
                    thrown: self.u32_at(0x0c) & flag::THROWN != 0,
                    lost_footing: self.u32_at(0x0c) & flag::LOST_FOOTING != 0,
                    vanishes: self.u32_at(0x10) & 0x200 != 0,
                    steady: self.u32_at(0x10) & 0x100 == 0,
                    held: self.u32_at(0x0c) & 0x4000 != 0,
                },
            }),
            (7, effect::HATCHING) => Some(Effect::Hatching {
                shake: self.i16_at(0x6c),
                head: self.id_at(0x72),
                angel: self.id_at(0x74),
                stages: self.i16_at(0x76),
                piece: self.i16_at(0x78),
                stage: self.0[0x2d],
                entered: self.u32_at(0x0c) & flag::ENTERED != 0,
                wait: self.i16_at(0x70),
            }),
            (7, effect::KINDLING) => Some(Effect::Kindling),
            (7, effect::FLATTENING) => Some(Effect::Flattening {
                begun: self.0[0x2d] != 0,
                turns: self.i16_at(0x6c),
                reach: self.i16_at(0x72),
                orbit: self.i16_at(0x74),
                height: self.u32_at(0x76) as i32,
                growth: self.u32_at(0x7a) as i32,
                sparks: self.id_at(0x6e),
            }),
            (7, effect::WHIRLWIND) => Some(Effect::Whirlwind {
                turns: self.i16_at(0x72),
                dying: self.0[0x2d] != 0,
                until_turning: self.i16_at(0x76),
                homing: self.i16_at(0x61),
                heading: self.u16_at(0x5d) as i32,
                from: place(0x4f),
                away_from: place(0x57),
                funnel: self.id_at(0x74),
            }),
            (7, effect::SWARM) => Some(Effect::Swarm {
                turns: self.i16_at(0x6c),
                stage: self.0[0x2d],
                until_turning: self.i16_at(0x70),
                heading: self.u16_at(0x57) as i32,
                home: place(0x75),
                insects: self.id_at(0x6e),
                goes_its_way: self.u32_at(0x0c) & 0x80 != 0,
                aim: place(0x4f),
                held: self.u32_at(0x0c) & 0x4000 != 0,
                after: self.id_at(0x73),
                step: self.0[0x8d],
                went_after: std::array::from_fn(|index| self.id_at(0x79 + 2 * index)),
            }),
            (7, effect::INSECT) => Some(Effect::Insect {
                velocity: [self.i16_at(0x49), self.i16_at(0x4b), self.i16_at(0x4d)],
                lift: self.i16_at(0x72),
                stage: self.0[0x2d],
                about: std::array::from_fn(|index| self.i16_at(0x76 + 2 * index)),
                front: place(0x4f),
                yard: place(0x53),
                there: self.u16_at(0x35) & 0x10 != 0,
                next: self.id_at(0x6e),
            }),
            (7, effect::FUNNEL) => Some(Effect::Funnel {
                next: self.id_at(0x74),
            }),
            (7, effect::FIRESTORM) => Some(Effect::Firestorm {
                life: self.i16_at(0x6c),
                begun: self.0[0x2d] != 0,
            }),
            (7, effect::GLOW) => Some(Effect::Glow {
                life: self.i16_at(0x6c),
            }),
            (7, effect::INVISIBILITY | effect::SHIELD | effect::BLOODLUST) => Some(Effect::Charm),
            (7, effect::HYPNOTISE) => Some(Effect::Hypnotise {
                turns: self.i16_at(0x6c),
            }),
            (7, effect::ARMAGEDDON) if self.state() == 71 => {
                Some(Effect::Armageddon(pop_world::Armageddon {
                    stage: self.0[0x2d],
                    fresh: self.u32_at(0x0c) & 0x4000_0000 != 0,
                    raising: self.i16_at(0x72),
                    raises: self.0[0x84] != 0,
                    shows: self.0[0x85] != 0,
                    sinks_stones: self.0[0x86] != 0,
                    showing: self.0[0x88],
                    shares: std::array::from_fn(|index| self.0[0x7c + index]),
                    order: std::array::from_fn(|index| self.0[0x80 + index]),
                    waiting: self.i16_at(0x6c),
                    sending: self.0[0x87] != 0,
                    lingering: self.i16_at(0x74),
                    starting: self.i16_at(0x7a),
                    cheering: self.i16_at(0x78),
                    stirring: self.i16_at(0x76),
                }))
            }
            (7, effect::SINKING) => {
                Tribe::from_owner(self.0[0x2d] as i8).map(|tribe| Effect::Sinking {
                    tribe,
                    next: self.i16_at(0x70),
                })
            }
            (7, effect::ANGEL) => Some(Effect::Angel {
                turns: self.i16_at(0x6c),
                beacon: self.id_at(0x6e),
            }),
            // One put away is not set up yet.
            (7, pop_sim::atlantis::ATLANTIS_RISE) if self.state() != 0 => Some(Effect::Rising {
                stage: self.0[0x2d],
                offset: self.i16_at(0x1c),
                turns: self.i16_at(0x6c),
                heard: self.u16_at(0x70) != 0,
                // Any recorded was there as the list was made.
                listed: true,
                tribe: Tribe::from_owner(self.0[0x72] as i8).unwrap_or(Tribe::Blue),
            }),
            (7, effect::GHOST_ARMY) => Some(Effect::GhostArmy {
                turns: self.i16_at(0x6c),
            }),
            (7, effect::TELEPORT) => Some(Effect::Teleport {
                turns: self.i16_at(0x6c),
            }),
            (7, effect::BEACON) => Some(Effect::Beacon {
                turns: self.i16_at(0x6c),
            }),
            (7, effect::MOTE) => Some(Effect::Mote {
                around: self.id_at(0x6e),
                round: self.u16_at(0x78) as i32,
                up: self.u16_at(0x7a) as i32,
                flying: (self.i16_at(0x6c) != 0)
                    .then(|| [self.i16_at(0x49), self.i16_at(0x4b), self.i16_at(0x4d)]),
            }),
            (7, effect::RIPPLE) => Some(Effect::Ripple {
                turns: self.i16_at(0x6c),
                ring: self.0[0x75],
                rise: self.i16_at(0x76),
                from: (self.0[0x72], self.0[0x73]),
            }),
            (7, effect::SWAMP) => Some(Effect::Swamp {
                turns: self.i16_at(0x6c),
                taken: self.i16_at(0x70),
                look: self.0[0x72],
            }),
            (7, effect::CONVERT) => Some(Effect::Converting {
                turns: self.i16_at(0x6c),
            }),
            (7, effect::HALO) => Some(Effect::Halo {
                turns: self.i16_at(0x6c),
                over: self.id_at(0x72),
            }),
            (7, effect::EROSION) => Some(Effect::Eroding {
                turns: self.i16_at(0x6c),
            }),
            (7, effect::QUAKE) => Some(Effect::Quake {
                turns: self.i16_at(0x6c),
                way: self.0[0x74],
            }),
            (7, effect::CRACK) => Some(Effect::Crack),
            (8, pop_world::thing::shot::CINDER | pop_world::thing::shot::BOMB) => {
                Some(Effect::Lobbed {
                    speed: self.i16_at(0x5f),
                    velocity: [
                        self.i16_at(0x49) as i32,
                        self.i16_at(0x4b) as i32,
                        self.i16_at(0x4d) as i32,
                    ],
                    stage: self.0[0x2d],
                })
            }
            (7, effect::VOLCANO) => Some(Effect::Volcano {
                turns: self.i16_at(0x6c),
            }),
            (7, effect::VENT) => Some(Effect::Vent {
                cooling: self.0[0x2d] != 0,
                turns: self.i16_at(0x70),
                reach: self.i16_at(0x74),
                heat: self.u32_at(0x76) as i32,
            }),
            (7, effect::BRIDGE) => Some(Effect::Bridge {
                turns: self.i16_at(0x6c),
                to: place(0x57),
                begun: self.0[0x8e] != 0,
                along_z: self.u32_at(0x86) != 0,
                step: self.0[0x7a] as i8,
                drift: self.u32_at(0x82) as i32,
                rise: self.u32_at(0x7e) as i32,
                from: (self.0[0x8a], self.0[0x8b]),
                until: (self.0[0x8c], self.0[0x8d]),
            }),
            (7, effect::BOLT) => Some(Effect::Bolt {
                aim: WorldPos::new(self.u16_at(0x57), self.u16_at(0x59)),
                aim_height: self.i16_at(0x5b),
            }),
            (7, effect::STRIKE) => Some(Effect::Strike {
                turns: self.i16_at(0x6c),
                seed: self.u32_at(0x72),
                aim: WorldPos::new(self.u16_at(0x57), self.u16_at(0x59)),
                aim_height: self.i16_at(0x5b),
            }),
            (7, effect::BLAST | effect::LIGHTNING_WAVE) => Some(Effect::Blast {
                turns: self.u32_at(0x68) as i32,
                rings: self.i16_at(0x70),
                begun: self.0[0x7c] != 0,
                knocks: self.0[0x7a] & 1 != 0,
                kindles: self.0[0x7d] != 0,
            }),
            (7, effect::LEAVES) => Some(Effect::Leaves {
                whirled_by: self.id_at(0x72),
                stage: self.0[0x2d],
                velocity: [
                    self.i16_at(0x49) as i32,
                    self.i16_at(0x4b) as i32,
                    self.i16_at(0x4d) as i32,
                ],
                thrown: self.u32_at(0x0c) & 0x2000 != 0,
            }),
            (7, effect::SPARK) if self.state() == SPARKLING && self.0[0x3a] == SPARKLE_LOOK => {
                Some(Effect::Sparkle {
                    life: self.i16_at(0x6c),
                })
            }
            (7, effect::SPARK) if self.state() == SPARKLING => Some(Effect::Passing {
                life: self.i16_at(0x6c),
            }),
            (7, effect::SPARK) => Some(Effect::Spark {
                bearing: self.u16_at(0x57) as i32,
                next: self.id_at(0x6e),
            }),
            (7, effect::MARK | effect::CHARGE) => Some(Effect::Mark {
                life: self.i16_at(0x6c),
                shaken: self.u32_at(0x0c) & 4 != 0,
            }),
            (7, effect::CHANNEL) => Some(Effect::Channel {
                reach: self.i16_at(0x6c),
                widening: self.i16_at(0x70),
            }),
            (
                7,
                effect::BURST
                | effect::DUST
                | effect::FLASH
                | effect::GLARE
                | effect::GUST
                | effect::SHIMMER
                | effect::SCORCH
                | effect::SPLASH
                | effect::BLAZE
                | effect::EMBER
                | effect::IMPACT
                | effect::BLOOD,
            ) => Some(Effect::Passing {
                life: self.i16_at(0x6c),
            }),
            (7, effect::STREAK) => Some(Effect::Streak {
                life: self.i16_at(0x6c),
                reach: [self.i16_at(0x49), self.i16_at(0x4b), self.i16_at(0x4d)],
            }),
            _ => None,
        };
        let blast = class == ThingClass::Marker(8, pop_world::thing::shot::BLAST);
        let flight = blast.then(|| {
            let trailing = self.0[0x6a];
            Flight {
                speed: self.i16_at(0x5f),
                arrived: self.0[0x2d] == 2,
                trail: std::array::from_fn(|index| {
                    (index < trailing as usize)
                        .then(|| self.id_at(0x88 + 2 * index))
                        .flatten()
                }),
                trailing,
                spacing: self.i16_at(0x6c),
                debris: self.0[0x6e] & 1 != 0,
                glows: self.0[0x6e] & 2 != 0,
                glow: self.id_at(0x94),
            }
        });
        // A firewarrior's: at a place (`0x7c` 2) it goes for nothing
        // but the place, at its own speed.
        let fire = class == ThingClass::Marker(8, pop_world::thing::shot::FIRE);
        let fire_shot = fire.then(|| Shot {
            from: place(0x70),
            from_height: self.i16_at(0x74),
            to: place(0x76),
            to_height: self.i16_at(0x7a),
            flying: true,
            trail_life: 0,
            brings: None,
            // What it goes for, and whether it hits it as it gets there.
            target: self.id_at(0x8a),
            follows: self.0[0x7c] == 1,
            by: self.id_at(0x88),
            fierce: self.u32_at(0x14) & 0x8_0000 != 0,
            flight: Some(Flight {
                speed: self.i16_at(0x5f),
                arrived: false,
                trail: [None; pop_world::thing::TRAIL],
                trailing: 0,
                spacing: 0,
                debris: false,
                glows: false,
                glow: None,
            }),
        });
        let called = class == ThingClass::Marker(8, pop_world::thing::shot::CALL);
        let shot = fire_shot.or_else(|| {
            (called || blast).then(|| Shot {
                from: place(0x70),
                from_height: self.i16_at(0x74),
                to: place(0x76),
                to_height: self.i16_at(0x7a),
                flying: self.0[0x2d] != 0,
                trail_life: self.0[0x7f] as i16,
                // The type and model of what it makes where it lands, and
                // whether that is told anything.
                brings: match self.0[0x7c..0x7f] {
                    [7, effect::RAISING, 3] => Some(Brings::Stone {
                        index: self.0[0x80],
                        at: place(0x82),
                    }),
                    [7, model, handed] if model != 0 => Some(Brings::Effect {
                        model,
                        handing: (handed != 0)
                            .then(|| std::array::from_fn(|index| self.i16_at(0x80 + 2 * index))),
                    }),
                    _ => None,
                },
                target: self.id_at(0x98),
                follows: self.0[0x6e] & 4 != 0,
                by: None,
                fierce: false,
                flight,
            })
        });
        let stone = (class == ThingClass::Scenery(SceneryKind::ReincarnationPillar)
            && self.0[0x2d] <= 2)
            .then(|| Stone {
                fills: false,
                rising: self.0[0x2d] == 1,
                entered: has(flag::ENTERED),
                countdown: self.i16_at(0x86),
                buried: self.i16_at(0x6c),
                shaken: has(flag::SHAKEN),
                sinking: self.0[0x2d] == 2,
            });
        let group = match (class, ThingClass::from_numbers(1, self.0[0x2d])) {
            (ThingClass::Marker(10, unseen::GROUP), Some(ThingClass::Person(of))) => {
                let mut members = [None; GROUP_SIZE];
                let mut places = [(0, 0); GROUP_SIZE];
                for index in 0..GROUP_SIZE {
                    members[index] = self.id_at(0x6a + 2 * index);
                    places[index] = (
                        self.0[0x82 + 2 * index] as i8,
                        self.0[0x83 + 2 * index] as i8,
                    );
                }
                Some(Group {
                    of,
                    aim: place(0x57),
                    heading: self.u16_at(0x5d) as i32,
                    speed: self.i16_at(0x5f) as i32,
                    members,
                    places,
                    arrowhead: self.0[0x3b] == 1,
                    arrowhead_turns: self.0[0x66],
                    until_reshaping: self.i16_at(0x61),
                })
            }
            _ => None,
        };
        let shape = match class {
            ThingClass::Shape => BuildingKind::from_number(self.0[0x9e]).map(|kind| {
                let mut workers = [None; MOST_WORKERS];
                for (index, worker) in workers.iter_mut().enumerate() {
                    *worker = self.id_at(0x6a + 2 * index);
                }
                Shape {
                    kind,
                    facing: self.0[0x9f],
                    footprint: self.0[0x9b],
                    origin: (self.0[0x68], self.0[0x69]),
                    workers,
                    worker_count: self.0[0x9a],
                    stirred: self.0[0x9c] & 1 != 0,
                    jolted: has(flag::SHAKEN),
                    wood: self.i16_at(0x96),
                    building: self.id_at(0x92),
                    deserted: self.0[0x9d],
                    wood_search: self.0[0x66],
                    no_wood: self.u32_at(0x14) & 0x1000 != 0,
                    smouldering: self.u16_at(0x94),
                    attackers: self.0[0x31],
                    attacked_for: self.0[0x32],
                    beset: self.u32_at(0x10) & 0x10_0000 != 0,
                    beset_by_fire: self.u32_at(0x10) & 0x20_0000 != 0,
                }
            }),
            _ => None,
        };
        let trainer = matches!(class, ThingClass::Building(kind) if kind.trains().is_some());
        let vault = class == ThingClass::Building(BuildingKind::VaultOfKnowledge);
        let building = matches!(class, ThingClass::Building(_)).then(|| Building {
            dismantling: self.0[0x9d] & 0x80 != 0,
            under_way: self.state() == 1,
            progress: self.0[0x78],
            shape: self.id_at(0x82),
            corner: WorldPos::new(self.u16_at(0x7a), self.u16_at(0x7c)),
            inside: std::array::from_fn(|place| self.id_at(0x86 + 2 * place)),
            coming: self.0[0xad] as i8,
            coming_for: self.0[0xae],
            crowded: self.u32_at(0x14) & 0x40 != 0,
            // Riding on the island of Atlantis (state 6), it is what it
            // rides on.
            sprog: if vault || self.state() == 6 {
                0
            } else {
                self.i16_at(0xa4)
            },
            growth: self.i16_at(0xa0),
            wood_search: self.0[0x66],
            no_wood: !trainer && self.u32_at(0x14) & 0x1000 != 0,
            add_on: self.id_at(0x94),
            shaken: has(flag::SHAKEN),
            low_points: self.u16_at(0x5f),
            unsettled: self.0[0x67],
            training: self.0[0x9c] & 0x80 != 0,
            falling: self.0[0x9c] & 0x40 != 0,
            price: if trainer { self.u16_at(0x96) } else { 0 },
            paid: if trainer { self.u16_at(0x98) } else { 0 },
            nearly_paid: trainer && self.u32_at(0x14) & 0x1000 != 0,
            smoke: self.id_at(0x92),
            line: self.id_at(0xa2),
            next_in: self.0[0xab],
            line_broken: self.0[0x9c + 1] & 0x20 != 0,
            broken_at: self.0[0xac],
            hull: if matches!(class, ThingClass::Building(kind) if kind.makes().is_some()) {
                self.id_at(0x84)
            } else {
                None
            },
            ground_unset: has(0x800_0000),
            scorched: has(flag::SCORCHED),
            burned_by: Tribe::from_owner(self.0[0xaf] as i8),
            damage: self.i16_at(0x9e),
            burning: (self.state() == 4).then_some(self.0[0xa7]),
            coming_down: (self.state() == 3).then_some(self.0[0x2d]),
            vault: vault.then(|| Vault {
                model: self.u16_at(0x33),
                from: self.u16_at(0x74),
                to: self.u16_at(0x76),
                trigger: self.id_at(0xa4),
                emptied: (self.state() == 5).then_some(self.0[0xa7]),
                sinking: self.u32_at(0x14) & 0x40_0000 != 0,
            }),
            attackers: self.0[0x31],
            attacked_for: self.0[0x32],
            beset: self.u32_at(0x10) & 0x10_0000 != 0,
            beset_by_fire: self.u32_at(0x10) & 0x20_0000 != 0,
            attacked: self.0[0x9c] & 0x10 != 0,
            lets_out: self.0[0x9c] & 4 != 0,
        });
        let timber = matches!(
            class,
            ThingClass::Scenery(
                SceneryKind::Tree(_) | SceneryKind::Plant(_) | SceneryKind::WoodPile
            )
        )
        .then(|| Timber {
            wood: self.i16_at(0x84),
            takers: self.0[0x31],
            cooling: self.0[0x32],
            spoken_for: self.u32_at(0x10) & 0x10_0000 != 0,
            shaken: has(flag::SHAKEN),
            scorched: has(flag::SCORCHED),
            burning: (self.state() == 5).then(|| Burning {
                left: self.i16_at(0x7c),
                lit: self.0[0x2d] != 0,
            }),
            sinking: self.state() == 2,
            lain: if class == ThingClass::Scenery(SceneryKind::WoodPile) {
                self.u32_at(0x99) as i32
            } else {
                0
            },
            aloft: if class == ThingClass::Scenery(SceneryKind::WoodPile) {
                Aloft {
                    whirled_by: self.id_at(0x91),
                    stage: self.0[0x2d],
                    airborne: self.u32_at(0x10) & 0x400 != 0,
                    held: self.u32_at(0x0c) & 0x4000 != 0,
                    thrown: self.u32_at(0x0c) & 0x2000 != 0,
                    sliding: self.u32_at(0x0c) & 0x8_0000 != 0,
                    velocity: [
                        self.i16_at(0x49) as i32,
                        self.i16_at(0x4b) as i32,
                        self.i16_at(0x4d) as i32,
                    ],
                }
            } else {
                Aloft::default()
            },
        });
        let flame = (class == ThingClass::Scenery(SceneryKind::Fire)).then(|| Flame {
            left: self.i16_at(0x7c),
            shaken: has(flag::SHAKEN),
            marks: self.0[0x90] & 0x10 != 0,
            smokes: self.0[0x90] & 1 == 0,
        });
        let piece = (class == ThingClass::Marker(10, unseen::PIECE)).then(|| Piece {
            yaw: self.i16_at(0x57),
            pitch: self.i16_at(0x59),
            speed: self.i16_at(0x5f),
            velocity: [
                self.i16_at(0x49) as i32,
                self.i16_at(0x4b) as i32,
                self.i16_at(0x4d) as i32,
            ],
            bounce: self.i16_at(0x96),
            spin: [self.i16_at(0x98), self.i16_at(0x9a), self.i16_at(0x9c)],
            turned: [self.i16_at(0x6c), self.i16_at(0x6e)],
            face: self.u16_at(0x94),
            airborne: self.u32_at(0x10) & 0x400 != 0,
            whirled_by: Some(self.u16_at(0x9f))
                .filter(|&id| id != 0)
                .map(|id| ThingId(id as u32)),
            stage: self.0[0x2d],
            thrown: self.u32_at(0x0c) & 0x2000 != 0,
            sliding: self.u32_at(0x0c) & 0x80000 != 0,
        });
        let ruin = (class == ThingClass::Marker(10, unseen::RUIN)).then(|| Ruin {
            model: self.u16_at(0x33),
            corner: WorldPos::new(self.u16_at(0x7a), self.u16_at(0x7c)),
            left: self.0[0xa7],
            stage: self.0[0x2d],
            tilt: [self.u16_at(0x6c), self.u16_at(0x6e)],
            heading: self.i16_at(0x86),
            facing: self.i16_at(0x88),
            speed: self.i16_at(0x8a),
            sinking: self.i16_at(0x8c),
            spin: self.i16_at(0x8e),
            spin_way: self.i16_at(0x90),
            way: self.i16_at(0x92),
            votes: self.i16_at(0x94),
        });
        let rock = (class == ThingClass::Scenery(SceneryKind::Rock)).then(|| Rock {
            state: match self.state() {
                1 => RockState::Lying,
                2 => RockState::Sinking,
                _ => RockState::Rolling,
            },
            speed: self.i16_at(0x5f),
            velocity: [
                self.i16_at(0x49) as i32,
                self.i16_at(0x4b) as i32,
                self.i16_at(0x4d) as i32,
            ],
            sliding: has(0x8_0000),
            airborne: self.u32_at(0x10) & 0x400 != 0,
            shaken: has(flag::SHAKEN),
            thrown: has(0x2000),
            left: self.i16_at(0x7c),
        });
        let stump = (class == ThingClass::Scenery(SceneryKind::Stump)).then(|| Stump {
            tree: self.0[0x6a],
            left: self.u32_at(0x6c) as i32,
        });
        let soul = (class == ThingClass::Marker(10, unseen::SOUL)).then(|| Soul {
            stage: self.0[0x2d],
            begun: self.u32_at(0x0c) & 0x4000_0000 != 0,
            countdown: self.i16_at(0x6e),
            of: match ThingClass::from_numbers(1, self.0[0x74]) {
                Some(ThingClass::Person(kind)) => kind,
                _ => pop_world::PersonKind::Wild,
            },
            wood: self.0[0x77],
        });
        let wants = (class == ThingClass::Marker(10, unseen::WOOD_WANTED)).then(|| {
            let mut wanted = WoodWanted {
                look_again: self.0[0x66] != 0,
                count: self.i16_at(0x61),
                ..WoodWanted::default()
            };
            for (index, want) in wanted.wants.iter_mut().enumerate() {
                let at = 0x68 + 4 * index;
                *want = Want {
                    thing: self.id_at(at),
                    loads: self.0[at + 2] as i8,
                    sent: self.0[at + 3] as i8,
                };
            }
            wanted
        });
        let fight = (class == ThingClass::Marker(10, unseen::FIGHT)).then(|| Fight {
            building: self.id_at(0x68),
            attacker: self.id_at(0x6a),
            defender: self.id_at(0x6c),
            tribes: [
                Tribe::from_owner(self.0[0x6e] as i8),
                Tribe::from_owner(self.0[0x6f] as i8),
            ],
        });
        let melee = (class == ThingClass::Marker(10, unseen::MELEE)).then(|| Melee {
            fighters: std::array::from_fn(|place| self.id_at(0x70 + 2 * place)),
            count: self.0[0x68],
            tribes: [
                Tribe::from_owner(self.0[0x69] as i8),
                Tribe::from_owner(self.0[0x6a] as i8),
            ],
            winner: Tribe::from_owner(self.0[0x6b] as i8),
            middle: self.id_at(0x6c),
            attackers: self.0[0x31],
            attacked_for: self.0[0x32],
            beset: self.u32_at(0x10) & 0x10_0000 != 0,
        });
        let post = (class == ThingClass::Marker(10, unseen::GUARD_POST)).then(|| GuardPost {
            cell: (self.0[0x72], self.0[0x73]),
            reach: (self.0[0x76], self.0[0x77]),
            radius: self.i16_at(0x74),
            seen: self.0[0x78],
            stage: self.0[0x2d],
            fresh: has(flag::ENTERED),
            step: self.0[0x79] as i8,
            wait: self.0[0x7a] as i8,
            counted: self.u32_at(0x68),
            count: self.i16_at(0x6c),
            had: self.i16_at(0x6e),
            all: self.i16_at(0x70),
        });
        // While it waits the count is where its shot is kept after.
        let cast = (kind == 11).then(|| {
            let stage = self.0[0x2d];
            let sent = stage == 2;
            Cast {
                stage,
                entered: has(flag::ENTERED),
                wait: if sent { 0 } else { self.i16_at(0x68) },
                shot: if sent { self.id_at(0x68) } else { None },
                target: self.id_at(0x6a),
                to: place(0x6c),
                to_height: self.i16_at(0x70),
                from: place(0x72),
                from_height: self.i16_at(0x76),
                aim: place(0x57),
                aim_height: self.i16_at(0x5b),
            }
        });
        Some(but_for_show(Thing {
            id: ThingId(slot),
            class,
            tribe: Tribe::from_owner(self.0[0x2f] as i8),
            pos,
            height: self.i16_at(0x41),
            angle: self.u16_at(0x26) as i32,
            // A hut's look is in which of its models shows it.
            look: match class {
                ThingClass::Building(kind) if kind.is_hut() => {
                    (self.i16_at(0x33) - 107).max(0) as u8 / 12
                }
                // An add-on's kind, in which of model records 51 to 53
                // shows it.
                ThingClass::Marker(6, pop_world::building::ADD_ON) => {
                    (self.i16_at(0x33) - 51).clamp(0, 2) as u8
                }
                _ => 0,
            },
            dormant: self.state() == 0,
            age: self.0[0x2e],
            motion,
            person,
            // Picked by its player to take orders.
            selected: person.is_some() && self.0[0x7a] & 0x80 != 0,
            groups: if person.is_some() {
                self.0[0x7a] & 0x7e
            } else {
                0
            },
            effect,
            shot,
            stone,
            // A building in state 6, its add-on in state 10 and scenery in
            // state 13 ride on what the island of Atlantis comes up with.
            riding: match (kind, self.state()) {
                (2, 6) => self.id_at(0xa4),
                (6, 10) if model == pop_world::building::ADD_ON => self.id_at(0xa4),
                (5, 13) => self.id_at(0x95),
                _ => None,
            }
            .map(|on| pop_world::Riding {
                on,
                lift: self.i16_at(0x1c),
            }),
            group,
            shape,
            building,
            timber,
            stump,
            soul,
            flame,
            rock,
            piece,
            ruin,
            wants,
            fight,
            melee,
            post,
            cast,
            figure: (class == ThingClass::Marker(6, pop_world::thing::ANGEL_FIGURE)).then(|| {
                Figure {
                    model: self.i16_at(0x33),
                    wanted: self.i16_at(0x7a),
                    morph: self.0[0x7c] as i8,
                    tilt: self.i16_at(0x6c) as i32,
                    roll: self.i16_at(0x6e) as i32,
                    view: place(0x4f),
                    view_angle: self.u16_at(0x5f) as i32,
                }
            }),
            head: (class == ThingClass::Scenery(SceneryKind::StoneHead)).then(|| Head {
                jolted: self.u32_at(0x0c) & 4 != 0,
                broken: self.0[0x78],
                kind: self.0[0x97],
                next_spot: self.0[0x31],
                spot_kept: self.0[0x32],
                sinking: self.0[0x2c] == 12,
                rising: self.0[0x2c] == 11,
                begun: matches!(self.0[0x2c], 11 | 12) && self.0[0x2d] != 0,
                wait: if matches!(self.0[0x2c], 11 | 12) {
                    self.i16_at(0x7c)
                } else {
                    0
                },
                by: if matches!(self.0[0x2c], 11 | 12) {
                    self.i16_at(0x86)
                } else {
                    0
                },
                sunk: if matches!(self.0[0x2c], 11 | 12) {
                    self.i16_at(0x93)
                } else {
                    0
                },
                look: if self.0[0x3a] == 4 {
                    self.u16_at(0x33)
                } else {
                    0
                },
                held: (self.u16_at(0x35) & 0x400 != 0).then_some(self.0[0x70]),
                // Its drawing takes the flag off as it gets to the frame:
                // a head of kind 1 held at 49 got there so.
                once: self.u16_at(0x35) & 0x800 != 0
                    || (self.u16_at(0x35) & 0x400 != 0 && self.0[0x70] == 49 && self.0[0x97] == 1),
            }),
            trigger: (class == ThingClass::Marker(6, 6)).then(|| Trigger {
                kind: self.0[0x68],
                rings: self.0[0x69],
                chance: self.0[0x6a],
                times: self.0[0x6b],
                flags: self.0[0x6d],
                show_head: self.0[0x6e],
                contested: self.0[0x6f],
                for_setter: self.0[0x71] != 0,
                links: std::array::from_fn(|link| self.id_at(0x72 + 2 * link)),
                counts: std::array::from_fn(|tribe| self.i16_at(0x86 + 2 * tribe)),
                most: self.i16_at(0x8e),
                until_armed: self.i16_at(0x90),
                head: self.id_at(0x92),
                rest: self.i16_at(0x94),
                tally: self.u32_at(0x96) as i32,
                needed: self.u32_at(0x9a) as i32,
                until_off: self.i16_at(0x9e),
                top: Tribe::from_owner(self.0[0xa0] as i8),
                more_needed: self.i16_at(0xa2),
            }),
            discovery: (class == ThingClass::Marker(6, 2)).then(|| Discovery {
                what: self.0[0x7c],
                which: self.u32_at(0x74),
                how: self.0[0x80],
                mana: self.u32_at(0x70),
                at_once: self.0[0x7d] != 0,
                begun: self.0[0x2c] == 4 && self.0[0x2d] != 0,
                until_given: self.i16_at(0x7a),
                finder: self.0[0x7e],
                glow_left: self.0[0x7f],
                glow: self.id_at(0x78),
            }),
            mark: (class == ThingClass::Marker(6, pop_world::DISCOVERY_MARKER)).then(|| Mark {
                what: self.0[0x7a],
                which: self.u32_at(0x74),
                begun: self.0[0x2c] == 8 && self.0[0x2d] != 0,
                glow: self.id_at(0x78),
            }),
            // `0x65` and `0x61`, never set at the end of a turn (see
            // `but_for_show`).
            shaken_from: None,
            sinking: matches!(class, ThingClass::Scenery(SceneryKind::Decoration(_)))
                && self.state() == 2,
            vehicle: matches!(class, ThingClass::Vehicle(_)).then(|| Vehicle {
                state: self.state(),
                aboard: std::array::from_fn(|seat| self.id_at(0x7a + 2 * seat)),
                got_in: self.0[0x9e],
                flags: self.u32_at(0x92),
                life: self.i16_at(0x98),
                until_off: self.i16_at(0x9a),
                last_in: Tribe::from_owner(self.0[0xa1] as i8),
                bob: self.0[0xa0],
                task: self.0[0xa2],
                kept: self.0[0xa3],
                heading: self.u16_at(0x5d) as i32,
                speed: self.i16_at(0x5f),
                swing: self.i16_at(0x9c),
                lean: self.u16_at(0x6e),
                tipped: self.u16_at(0x6c),
                landing: WorldPos::new(self.u16_at(0x57), self.u16_at(0x59)),
                holding_back: self.0[0x9f],
                swung: self.0[0xa4],
                asked_lately: self.i16_at(0xa6),
                velocity: [self.i16_at(0x49), self.i16_at(0x4b), self.i16_at(0x4d)],
                spin: self.i16_at(0x61),
                drifting: self.0[0x2d] != 0,
                drift_to: WorldPos::new(self.u16_at(0x4f), self.u16_at(0x51)),
                drifts_anew: flags & 0x4000_0000 != 0,
                thrown: flags & 0x2000 != 0,
                shaken: flags & 4 != 0,
                thrown_anew: self.u32_at(0x14) & 8 != 0,
            }),
        }))
    }
}

/// The routes of a row of a recording, if it has them.
pub(crate) fn routes_of(row: &Value) -> AnyResult<Option<Routes>> {
    let numbers = |value: &Value| -> Vec<u64> {
        value
            .as_array()
            .map(|list| list.iter().filter_map(Value::as_u64).collect())
            .unwrap_or_default()
    };
    let recorded = &row["routes"];
    if recorded.is_null() {
        return Ok(None);
    }
    let quarter = |raw: &[u8]| Quarter::new(raw[0], raw[1]);
    let mut routes = Routes::new();
    for route in recorded["walked"].as_array().into_iter().flatten() {
        let slot = route["slot"].as_u64().ok_or("route without a slot")? as u16;
        let raw = decode_hex(route["raw"].as_str().unwrap_or(""))?;
        let count = raw[layout::ROUTE_SIZE - 1] as usize;
        routes.set(
            slot,
            Route {
                walkers: i16::from_le_bytes([raw[0], raw[1]]),
                from: quarter(&raw[4..]),
                to: quarter(&raw[8..]),
                places: raw[12..].chunks(4).take(count).map(quarter).collect(),
                afloat: raw[12..]
                    .chunks(4)
                    .take(count)
                    .enumerate()
                    .filter(|(_, place)| place[2] != 0)
                    .fold(0, |afloat, (at, _)| afloat | 1 << at),
                to_vehicle: raw[2] & 2 != 0,
                kept: raw[2] & 4 != 0,
            },
        );
    }
    let count = |name: &str| recorded[name].as_u64().unwrap_or(0) as u16;
    routes.last_made = count("last_made");
    routes.last_taken = count("last_taken");
    routes.in_use = count("in_use");
    for (ours, theirs) in routes
        .searches
        .iter_mut()
        .zip(numbers(&recorded["searches"]))
    {
        *ours = theirs as u16;
    }
    let dead_ends = decode_hex(recorded["dead_ends"].as_str().unwrap_or(""))?;
    for (ours, raw) in routes
        .dead_ends
        .iter_mut()
        .zip(dead_ends.chunks_exact(layout::DEAD_END_SIZE))
    {
        *ours = DeadEnd {
            turns_left: u16::from_le_bytes([raw[0], raw[1]]),
            from: quarter(&raw[2..]),
            to: quarter(&raw[6..]),
        };
    }
    Ok(Some(routes))
}

/// The searches for wood of a row of a recording, if it has them.
fn wood_of(row: &Value) -> AnyResult<Option<WoodFinder>> {
    let recorded = &row["wood"];
    if recorded.is_null() {
        return Ok(None);
    }
    let counts: Vec<i32> = recorded["counts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_i64)
        .map(|count| count as i32)
        .collect();
    let count = |at: usize| counts.get(at).copied().unwrap_or(0);
    let mut finder = WoodFinder {
        live: count(0),
        searching: count(1),
        unchecked: count(2),
        search_every: count(3),
        check_every: count(4),
        goes: count(5),
        checks: count(6),
        until_search: count(7),
        until_check: count(8),
        next_search: count(9),
        next_check: count(10),
        ..WoodFinder::default()
    };
    for search in recorded["searches"].as_array().into_iter().flatten() {
        let slot = search["slot"].as_u64().ok_or("search without a slot")? as usize;
        let raw = decode_hex(search["raw"].as_str().unwrap_or(""))?;
        let raw = Raw(&raw);
        let places = decode_hex(search["places"].as_str().unwrap_or(""))?
            .chunks_exact(5)
            .map(|place| Place {
                block: Quarter::new(place[0], place[1]),
                distance: i16::from_le_bytes([place[2], place[3]]),
                checked: place[4] & 2 != 0,
                unreachable: place[4] & 4 != 0,
            })
            .collect();
        let flags = raw.0[3];
        finder.searches[slot] = Search {
            used: true,
            searching: flags & 2 != 0,
            step: raw.0[0],
            steps: raw.0[1],
            tribe: Tribe::from_owner(raw.0[2] as i8),
            cell: Quarter::new(raw.0[4], raw.0[5]),
            angle: raw.u16_at(6) as i32,
            unchecked: raw.i16_at(0xa),
            age: raw.i16_at(0xc),
            idle: raw.i16_at(0xe),
            asker: raw.id_at(0x10),
            reachable: flags & 0x10 != 0,
            elsewhere: flags & 0x20 != 0,
            places,
        };
    }
    Ok(Some(finder))
}

/// The searches for wood without what is left in those out of use,
/// which nothing reads.
fn in_use(mut finder: WoodFinder) -> WoodFinder {
    for search in finder.searches.iter_mut().filter(|search| !search.used) {
        *search = Search::default();
    }
    finder
}

/// What of the routes two games have to agree on: those that are walked,
/// and what decides the slot of the next and who shares which. Slot 0,
/// no route, is walked by one that takes up a driver's route when the
/// driver has none, but a recording does not hold it.
pub(crate) fn routes_agree(ours: &Routes, theirs: &Routes) -> bool {
    let walked = |routes: &Routes| -> Vec<(u16, Route)> {
        routes
            .walked()
            .filter(|&(slot, _)| slot != 0)
            .map(|(slot, route)| (slot, route.clone()))
            .collect()
    };
    let counts = |routes: &Routes| {
        (
            routes.last_made,
            routes.last_taken,
            routes.in_use,
            routes.searches,
            routes.dead_ends,
        )
    };
    walked(ours) == walked(theirs) && counts(ours) == counts(theirs)
}

/// One row of a recording.
/// Whether a discovery's spell icon reached the panel as the turn was
/// drawn: its turns until given are cut to 1, not counted down.
pub fn revealed(before: &[u8], after: &[u8]) -> bool {
    let until = |raw: &[u8]| i16::from_le_bytes([raw[0x7a], raw[0x7b]]);
    after[0x2a] == 6 && after[0x2b] == 2 && until(after) == 1 && until(before) > 2
}

/// A thing as our simulation holds it, from the original's record of it,
/// but for its orders.
pub(crate) fn thing_of(slot: u32, raw: &[u8]) -> Option<Thing> {
    Raw(raw).thing(slot)
}

struct Row {
    things: BTreeMap<u32, Vec<u8>>,
    /// The orders in use, by their place in the original's table.
    orders: BTreeMap<usize, Vec<u8>>,
    /// Each thing that took a turn, with the seed and the sound seed as
    /// it did (the sound seed only in newer recordings).
    turns_taken: Vec<(u32, u32, Option<u32>)>,
    /// The random seed before the turn.
    seed: u32,
    tribes: Vec<Vec<u8>>,
    /// What spells and buildings each tribe has, if it was recorded.
    spells: Vec<Vec<u8>>,
    /// Each tribe's computer player's attributes and its script's own
    /// variables, if they were recorded.
    computers: Vec<(Vec<u8>, Vec<u8>)>,
    pools: Pools,
    /// The heights and folds of the land, if it had changed.
    land: Option<(Vec<u16>, Vec<bool>)>,
    /// Which tribes may build on each cell, if the land had changed and
    /// the recording has it.
    builders: Option<Vec<u8>>,
    routes: Option<Routes>,
    wood: Option<WoodFinder>,
    /// How many wild men were in each square at the last count, if the
    /// recording has it.
    wild_zones: Option<[u8; 64]>,
    /// Whom the path routines last worked for, if the recording says.
    walker: Option<ThingId>,
}

impl Row {
    fn read(line: &str) -> AnyResult<Self> {
        let row: Value = serde_json::from_str(line)?;
        let numbers = |value: &Value| -> Vec<u64> {
            value
                .as_array()
                .map(|list| list.iter().filter_map(Value::as_u64).collect())
                .unwrap_or_default()
        };
        let mut things = BTreeMap::new();
        for thing in row["things"].as_array().into_iter().flatten() {
            let slot = thing["slot"].as_u64().ok_or("thing without a slot")? as u32;
            things.insert(slot, decode_hex(thing["raw"].as_str().unwrap_or(""))?);
        }
        let mut orders = BTreeMap::new();
        for order in row["orders"].as_array().into_iter().flatten() {
            let slot = order["slot"].as_u64().ok_or("order without a slot")? as usize;
            orders.insert(slot, decode_hex(order["raw"].as_str().unwrap_or(""))?);
        }
        let turns_taken = row["turns_taken"]
            .as_array()
            .ok_or("the recording is from before turns were recorded; record it again")?
            .iter()
            .map(|entry| {
                let entry = numbers(entry);
                (
                    entry[0] as u32,
                    entry[1] as u32,
                    entry.get(2).map(|&sound| sound as u32),
                )
            })
            .collect();
        let tribes = row["tribes"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|tribe| decode_hex(tribe.as_str().unwrap_or("")))
            .collect::<Result<_, _>>()?;
        let spells = row["spells"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|tribe| decode_hex(tribe.as_str().unwrap_or("")))
            .collect::<Result<_, _>>()?;
        let mut computers = Vec::new();
        for computer in row["computers"].as_array().into_iter().flatten() {
            computers.push((
                decode_hex(computer["attributes"].as_str().unwrap_or(""))?,
                decode_hex(computer["variables"].as_str().unwrap_or(""))?,
            ));
        }
        let slots = |value: &Value| numbers(value).into_iter().map(|slot| slot as u16).collect();
        let pools = &row["pools"];
        let mut made = [0; 12];
        for (count, value) in made.iter_mut().zip(numbers(&pools["made"])) {
            *count = value as u8;
        }
        let pools = Pools {
            free_high: slots(&pools["free_high"]),
            free_low: slots(&pools["free_low"]),
            leaving: pools["leaving"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|entry| {
                    let entry = numbers(entry);
                    (entry[0] as u16, entry[1] as u8)
                })
                .collect(),
            made,
            trees: pools["trees"].as_u64().unwrap_or(0) as u8,
        };
        let builders = match row["land"]["builders"].as_str() {
            Some(builders) => Some(decode_hex(builders)?),
            None => None,
        };
        let land = match (
            row["land"]["heights"].as_str(),
            row["land"]["folds"].as_str(),
        ) {
            (Some(heights), Some(folds)) => {
                let heights = decode_hex(heights)?
                    .chunks_exact(2)
                    .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
                    .collect();
                let folds = decode_hex(folds)?.iter().map(|&fold| fold != 0).collect();
                Some((heights, folds))
            }
            _ => None,
        };
        let routes = routes_of(&row)?;
        let wood = wood_of(&row)?;
        // (Recordings from before it was kept have none.)
        let walker = row["walker"].as_u64().map(|slot| ThingId(slot as u32));
        let wild_zones = match row["wild_zones"].as_str() {
            Some(hex) => decode_hex(hex)?.try_into().ok(),
            None => None,
        };
        Ok(Self {
            things,
            orders,
            turns_taken,
            seed: row["seed"].as_u64().unwrap_or(0) as u32,
            tribes,
            spells,
            computers,
            pools,
            land,
            builders,
            routes,
            wood,
            wild_zones,
            walker,
        })
    }

    fn thing(&self, slot: u32) -> Option<Thing> {
        Raw(self.things.get(&slot)?).thing_under(slot, |order| self.orders.get(&order).cloned())
    }

    /// Our table of things as the original's was at this row.
    fn table(&self) -> Things {
        let things: Vec<Thing> = self
            .things
            .keys()
            .filter_map(|&slot| self.thing(slot))
            .collect();
        let known: HashMap<ThingId, &Thing> =
            things.iter().map(|thing| (thing.id, thing)).collect();
        // The original's list of things in use, from the thing nothing
        // points to on through the pointer each has to the next.
        let next_in_use: HashMap<ThingId, Option<ThingId>> = self
            .things
            .iter()
            .filter(|&(&slot, _)| slot < 1840)
            .map(|(&slot, raw)| (ThingId(slot), Raw(raw).pointer_at(4)))
            .collect();
        let mut turn_order = Vec::new();
        let mut at = next_in_use
            .keys()
            .copied()
            .find(|id| !next_in_use.values().any(|next| *next == Some(*id)));
        while let Some(id) = at {
            if known.contains_key(&id) {
                turn_order.push(id);
            }
            at = next_in_use.get(&id).copied().flatten();
        }
        // And of the things in each cell, from the one with none before
        // it.
        let mut cells = Vec::new();
        for (&slot, raw) in &self.things {
            let raw = Raw(raw);
            // (Some things lie in no cell: one that has nothing before
            // it there and is not flagged as in a cell, `0x20000` at
            // `0x0c`, is in none, unless what it says is after it says it
            // is before that. One that went into a building keeps what was
            // after it.)
            let heads = || {
                let next = raw.u16_at(0x20) as u32;
                next != 0
                    && self
                        .things
                        .get(&next)
                        .is_some_and(|after| Raw(after).u16_at(0x22) as u32 == slot)
            };
            if raw.u16_at(0x22) != 0
                || raw.state() == 0
                || (raw.u32_at(0x0c) & 0x2_0000 == 0 && !heads())
                || !known
                    .get(&ThingId(slot))
                    .is_some_and(|thing| thing.class.lies_in_a_cell())
            {
                continue;
            }
            let mut cell = vec![ThingId(slot)];
            let mut next = raw.id_at(0x20);
            while let Some(id) = next {
                cell.push(id);
                next = self.things.get(&id.0).and_then(|raw| Raw(raw).id_at(0x20));
            }
            cell.retain(|id| known.contains_key(id));
            cells.push(cell);
        }
        Things::restored(things, &turn_order, &cells, self.pools.clone())
    }

    fn tribes(&self) -> [TribeState; 4] {
        let mut tribes = [TribeState::default(); 4];
        for (state, raw) in tribes.iter_mut().zip(&self.tribes) {
            let raw = Raw(raw);
            state.levelling = raw.u32_at(0x93d) & 1 != 0;
            state.site = WorldPos::new(raw.u16_at(0x911), raw.u16_at(0x913));
            state.site_height = raw.i16_at(0x915);
            state.site_made = raw.u32_at(0x93d) & 2 != 0;
            state.no_site = raw.u32_at(0x93d) & 0x10000 != 0;
            state.told_lost = raw.u32_at(0x93d) & 0x20000 != 0;
            state.told_won = raw.u32_at(0x93d) & 0x40000 != 0;
            state.lie_of_land = raw.i16_at(0xa0b);
            for (index, stone) in state.stones.iter_mut().enumerate() {
                *stone = raw.id_at(0xa0d + 2 * index);
            }
            state.laid_out = raw.0[0xc5c];
            state
                .casts
                .copy_from_slice(&raw.0[0xc26..0xc26 + pop_world::CASTS_COUNTED]);
            state.view = WorldPos::new(raw.u16_at(0x24), raw.u16_at(0x26));
            state.view_angle = raw.i16_at(0x32) as i32;
            for (kind, people) in state.people.iter_mut().enumerate() {
                *people = raw.i16_at(0xa29 + 2 * kind);
            }
            for (number, finished) in state.finished.iter_mut().enumerate() {
                *finished = raw.i16_at(0xb7d + 2 * number);
            }
            for (number, standing) in state.standing.iter_mut().enumerate() {
                *standing = raw.i16_at(0xbaf + 2 * number);
            }
            state.room = raw.u32_at(0x921) as i32;
            state.in_play = raw.0[0xc20] != 0;
            state.last_stand = raw.u32_at(0x941) & 0x40 != 0;
            state.escort_ring = raw.u16_at(0x919);
            // Kept with the shaman.
            let shaman = raw.pointer_at(0x89d);
            state.escort_marks = shaman
                .and_then(|id| self.things.get(&id.0))
                .map_or(0, |thing| thing[0xb2] & 7);
            state.stand_again = raw.u32_at(0x941) & 0x400 != 0;
            state.stand_after_shaman = raw.u32_at(0x941) & 0x80 != 0;
            state.out = raw.u32_at(0x949) as i32;
            state.player = raw.0[0xc1f];
            state.shaman = raw.pointer_at(0x89d);
            state.followers = raw.i16_at(0x917);
            state.followers_changed = raw.0[0x91b] != 0;
            state.mana_pool = raw.u32_at(0x94d) as i32;
            state.mana_owed = raw.u32_at(0x951) as i32;
            state.mana_in = raw.u32_at(0x955) as i32;
            state.mana = raw.u32_at(0x959) as i32;
            state.mana_brought = raw.u32_at(0x95d) as i32;
            state.kept_charges[1..31].copy_from_slice(&raw.0[0xc3d..0xc5b]);
            state.advice = raw.u32_at(0x961) as i32;
            for (model, mana) in state.spell_mana.iter_mut().enumerate() {
                *mana = raw.u32_at(0x969 + 4 * model) as i32;
            }
            state.owed_wait = raw.i16_at(0xa05);
            state.owed_a_turn = raw.i16_at(0xa07);
            state.cast_wait = raw.0[0xc5e];
            state.cast_from = (raw.0[0xa09], raw.0[0xa0a]);
            state.ghosts = raw.u32_at(0x9ed) as i32;
            state.in_arena = raw.i16_at(0xa99);
            state.all_in_arena = raw.u16_at(0x93d) & 0x100 != 0;
            let computer = &mut state.computer;
            computer.states = raw.u32_at(0x59a);
            computer.flags = raw.u32_at(0x596);
            for (index, bucket) in computer.buckets.iter_mut().enumerate() {
                bucket.times = raw.0[0x53e + 4 * index];
                bucket.size = raw.0[0x53f + 4 * index];
                bucket.left = raw.u16_at(0x540 + 4 * index);
            }
            computer.wait = raw.0[0x5bd];
            computer.watch_marker = raw.0[0x5b7];
            computer.watch_reach = raw.0[0x5b8];
            computer.place = raw.u16_at(0x5a4);
            computer.marker = raw.u16_at(0x5a6);
            computer.number = raw.u16_at(0x5a8);
            computer.target = (raw.0[0x5b0] != 0).then(|| (raw.u16_at(0x5aa), raw.u16_at(0x5ac)));
            computer.choice = raw.0[0x5ba];
            computer.limit = raw.0[0x5be];
            computer.defend_at = raw.u16_at(0x46e);
            for (index, entry) in computer.entries.iter_mut().enumerate() {
                let at = 0x476 + 8 * index;
                entry.markers = [raw.0[at] as i8, raw.0[at + 1] as i8];
                entry.people.copy_from_slice(&raw.0[at + 2..at + 6]);
            }
            for (index, task) in computer.tasks.iter_mut().enumerate() {
                let at = 0x36 + 0x52 * index;
                task.flags = raw.u32_at(at + 0x3e);
                task.kind = raw.0[at + 0x4f];
                task.stage = raw.u16_at(at + 0x42);
                task.then = raw.u16_at(at + 0x44);
                task.data
                    .copy_from_slice(&raw.0[at..at + pop_world::computer::TASK_DATA]);
                task.more
                    .copy_from_slice(&raw.0[at + 0x46..at + 0x46 + pop_world::computer::TASK_MORE]);
                for (number, made_with) in task.made_with.iter_mut().enumerate() {
                    *made_with = raw.u32_at(at + 0x32 + 4 * number);
                }
            }
            computer.next_task = raw.0[0x5b5];
            computer.gathering = raw.0[0x5b3];
            computer.gathered_wait = raw.0[0x5b1];
            for (index, idea) in computer.ideas.iter_mut().enumerate() {
                let at = 0x36e + 0x14 * index;
                idea.which = raw.0[at];
                idea.tried = raw.u32_at(at + 8) as i32;
                idea.weight = raw.u32_at(at + 0xc) as i32;
                idea.group = raw.u32_at(at + 0x10) as i32;
            }
            computer.wood_at = raw.u16_at(0x5ae);
            computer.wood_rings = (raw.0[0x5bb], raw.0[0x5bc]);
            computer.shaman_start = raw.u16_at(0x5a2);
            computer.middle = (raw.0[0x5b4] != 0).then(|| raw.u16_at(0x36a));
            computer.reach = raw.0[0x36c];
            computer.side = raw.0[0x5b2];
            computer.attacked = (raw.u16_at(0x5bf), raw.u16_at(0x5c1));
            computer.defence = pop_world::computer::Defence {
                stage: raw.0[0x474],
                about: raw.u16_at(0x45e),
                last: raw.u16_at(0x462),
                next: raw.u16_at(0x464),
                each_turn: raw.u16_at(0x468),
                found: raw.u16_at(0x470),
                tower: raw.u16_at(0x472),
            };
            for (index, entry) in computer.spells.iter_mut().enumerate() {
                let at = 0x4c6 + 0xc * index;
                *entry = pop_world::computer::SpellEntry {
                    keep: raw.u32_at(at) as i32,
                    unread: raw.u16_at(at + 4),
                    spell: raw.0[at + 8],
                    reach: raw.0[at + 9],
                    least: raw.0[at + 0xa],
                    at_home: raw.0[at + 0xb],
                };
            }
            computer.look_at = raw.u16_at(0x52e);
            computer.look_to = raw.u16_at(0x530);
            for (index, found) in computer.found.iter_mut().enumerate() {
                *found = raw.u16_at(0x532 + 2 * index);
            }
        }
        // (The first tribe's script is never run, and what was recorded as
        // its variables is other things of the game's.)
        for (state, (attributes, variables)) in tribes.iter_mut().zip(&self.computers).skip(1) {
            let computer = &mut state.computer;
            if attributes.len() == computer.attributes.len() {
                computer.attributes.copy_from_slice(attributes);
            }
            for (variable, raw) in computer.variables.iter_mut().zip(variables.chunks_exact(4)) {
                *variable = i32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]);
            }
        }
        for (state, raw) in tribes.iter_mut().zip(&self.spells) {
            let raw = Raw(raw);
            state.spells = raw.u32_at(0);
            state.not_charging = raw.u32_at(0x10);
            state.buildings = raw.u32_at(0x04);
            state.buildings_once = raw.u32_at(0x0c);
            state.charges.copy_from_slice(&raw.0[0x14..0x34]);
        }
        tribes
    }
}

/// A thing without what only shows: out of orders, how far a person is
/// into what it does goes by how it is drawn, and by random numbers of
/// their own. A shaman casting keeps the spell there instead, the angel
/// of death keeps its flight there, one celebrating what it does, one
/// in a fight between two how it fights at a building, one listening
/// to a preacher its place about him and how long it cheers, one that
/// found no way its tries at finding one, and a firewarrior where it is
/// in shooting, which it keeps into what it does next.
fn but_for_show(mut thing: Thing) -> Thing {
    let firewarrior = thing.class == ThingClass::Person(pop_world::PersonKind::Firewarrior);
    if let Some(person) = thing.person.as_mut()
        && !matches!(
            person.state,
            State::UNDER_ORDERS | State::CELEBRATING | State::FIGHTING | State(23) | State(33)
        )
        && person.wings.is_none()
    {
        if !matches!(person.state, State::TO_CAST | State::CASTING) && !firewarrior {
            person.activity = 0;
        }
        person.fresh = false;
        person.settling = 0;
    }
    // A shaken tree or building is drawn shaken over the frames of a turn,
    // and the drawing clears the mark before the turn is recorded.
    thing.shaken_from = None;
    thing
}

/// Whether an order is not begun is told by the original from its `0xa7`
/// and kept by ours as a flag of its own, for counting the people with
/// nothing to do: the count is compared, not the flag.
fn but_for_unbegun(mut thing: Thing) -> Thing {
    if let Some(person) = thing.person.as_mut() {
        person.unbegun = false;
    }
    thing
}

/// The same for one in the default state with no order to carry out (as
/// one is that has stopped to look up and is done): it goes to rest on
/// its next turn, and taking up an order sets them afresh, so what it
/// has there is left over from when it was at ease.
fn but_for_leftovers(mut thing: Thing) -> Thing {
    if let Some(person) = thing.person.as_mut()
        && person.state == State::UNDER_ORDERS
        && person.order().is_none()
    {
        person.activity = 0;
        person.fresh = false;
        person.settling = 0;
    }
    thing
}

/// The same for what a person is shown doing, which only a fight and
/// worshipping a stone head go by: out of them it is left as it was. Its
/// frame only counts while it prays or rests from praying, from the turn
/// after it began to.
fn but_for_peace(mut thing: Thing) -> Thing {
    if let Some(person) = thing.person.as_mut() {
        let under = |order: fn(&Order) -> bool| {
            person.state == State::UNDER_ORDERS && person.order().as_ref().is_some_and(order)
        };
        let fighting = matches!(person.state, State::MELEE | State::FIGHTING)
            || under(|order| {
                matches!(
                    order,
                    Order::Fight { .. } | Order::Attack { .. } | Order::AttackThing(_)
                )
            });
        let praying = under(|order| matches!(order, Order::Worship(_)))
            && matches!(person.stage, 2 | 3)
            && !person.entered;
        if !fighting && !praying {
            person.anim = 0;
            person.fidgeting = 0;
        }
        if !praying {
            person.frame = 0;
            person.frame_held = false;
        }
    }
    thing
}

/// The same for a person's place in Armageddon's arena and its wandering
/// there, kept where other states keep something else: they are only
/// compared in the arena; and how one guards or preaches, only while it
/// does.
fn but_for_arena(mut thing: Thing) -> Thing {
    if let Some(person) = thing.person.as_mut() {
        if person.state != State::ARMAGEDDON {
            person.arena_place = 0;
            person.wander = 0;
        }
        // How one preaches is only kept while he preaches.
        if !matches!(
            person.order(),
            Some(Order::Preach(_) | Order::PreachFrom(_) | Order::PreachHere(_))
        ) || person.state != State::UNDER_ORDERS
        {
            person.preach = pop_world::Preaching::default();
        }
        // How one guards is only kept while it guards, under orders.
        if !matches!(person.order(), Some(Order::Guard { .. }))
            || person.state != State::UNDER_ORDERS
        {
            person.guard = pop_world::Guarding::default();
        }
    }
    thing
}

/// The same for who killed a person, which is not noted for all the
/// ways there are to die (and people made with the level have tribe 0
/// there): it is seen in the mana a shaman's death brings its killer.
fn but_for_kills(mut thing: Thing) -> Thing {
    if let Some(person) = thing.person.as_mut() {
        person.killer = None;
    }
    thing
}

/// The lines of two things' descriptions that are not the same.
/// A thing without what a recording cannot give back: whether a site's
/// stone has come to fill its cell, which the original keeps with the
/// cell.
fn but_for_fills(mut thing: Thing) -> Thing {
    if let Some(stone) = thing.stone.as_mut() {
        stone.fills = false;
    }
    thing
}

fn differences(ours: &Thing, theirs: &Thing) -> Vec<String> {
    let (ours, theirs) = (format!("{ours:#?}"), format!("{theirs:#?}"));
    let lines: Vec<(&str, &str)> = ours.lines().zip(theirs.lines()).collect();
    lines
        .iter()
        .enumerate()
        .filter(|(_, (ours, theirs))| ours != theirs)
        .map(|(at, (ours, theirs))| {
            // A line without a name of its own is named by those above it.
            let named = lines[..at]
                .iter()
                .rev()
                .map(|(line, _)| line.trim())
                .find(|line| line.contains(": "))
                .filter(|_| !ours.contains(": "))
                .map_or(String::new(), |line| format!("(in {line}) "));
            format!("{named}ours {} | original {}", ours.trim(), theirs.trim())
        })
        .collect()
}

/// The state of a spark that only shows for a while.
const SPARKLING: u8 = 47;
/// The look a hut's sparkle is given as it is made (`0x404f53`).
const SPARKLE_LOOK: u8 = 41;

/// In place of a state, for the things made during a turn.
const MADE: u8 = 255;

#[derive(Default)]
struct Tally {
    same: usize,
    differ: usize,
    seed_differs: usize,
}

pub fn turns(
    game: &GameDir,
    recording: &Path,
    commands: &[crate::Command],
    show: usize,
    only: Option<u32>,
) -> AnyResult<()> {
    let mut lines = BufReader::new(std::fs::File::open(recording)?).lines();
    let header: Value = serde_json::from_str(&lines.next().ok_or("empty recording")??)?;
    let number = u16::try_from(
        header["level"]
            .as_u64()
            .ok_or("recording without a level")?,
    )?;
    let level = Level::load(game, number)?;
    let exe = pop_assets::executable::Executable::load(game)?;
    let mut constants = Constants::load(game)?;
    constants.fill_in(&exe);
    let mut rules = Rules::from_constants(&constants);
    rules.take_models(&ModelBank::load_for_level(game, level.header.object_bank)?);
    rules.take_executable(&exe);
    rules.take_animations(&pop_assets::anim::Animations::load(game)?);
    let mut world = crate::open_level(&level, &BuildingShapes::load(game)?, rules, &header);
    if header["opening"] == true {
        world.opening = Some(world.rules.opening_turns);
    }
    crate::use_script(&mut world, &header)?;
    // What an Atlantis set sinks, it keeps a record of before the first turn.
    pop_sim::atlantis::keep_records(&mut world);
    pop_sim::build::stand_all(&mut world);
    let mut land = world.land.clone();

    // By the thing's type, model and state before its turn.
    let mut tally: BTreeMap<(u8, u8, u8), Tally> = BTreeMap::new();
    let mut shown = 0;
    let mut lands = (0, 0);
    let mut builders = (0, 0);
    // The original's, as last recorded.
    let mut their_builders: Option<Vec<u8>> = None;
    let mut tribes = (0, 0);
    let mut seeds = (0, 0);
    let mut routes = (0, 0);
    let mut woods = (0, 0);
    let mut before: Option<Row> = None;
    for (turn, line) in lines.enumerate() {
        let row = Row::read(&line?)?;
        let Some(was) = before.replace(row) else {
            continue;
        };
        let turn = turn - 1;
        let now = before.as_ref().expect("just put there");
        if let Some((heights, folds)) = &was.land {
            land = land.reshaped(heights.clone(), folds.clone());
            // The first is of the ground the level's buildings set, which
            // the original judged as the level was loaded.
            if turn == 0 {
                land.judge_all_footing();
            }
        }
        if let Some(theirs) = &was.builders {
            land.set_builders(theirs);
            their_builders = Some(theirs.clone());
        }
        world.land = land.clone();
        if let Some(routes) = &was.routes {
            world.routes = routes.clone();
        }
        if let Some(wood) = &was.wood {
            world.wood = wood.clone();
        }
        world.things = was.table();
        world.walker = was.walker;
        world.tribes = was.tribes();
        world.tick = turn as u64;
        // Without the count recorded, the wild men are counted as they
        // stand.
        match was.wild_zones {
            Some(zones) => world.wild_zones = zones,
            None => pop_sim::census::zones_now(&mut world),
        }
        pop_sim::build::take_cells(&mut world);
        pop_sim::site::mark_all(&mut world);
        pop_sim::groups::muster(&mut world);

        // What the players asked for in the turn comes before it.
        world.random.seed = was.seed;
        for command in commands
            .iter()
            .filter(|command| command.turn as usize == turn)
        {
            if let Some(command) = Tribe::ALL.get(command.player as usize).and_then(|&tribe| {
                pop_sim::Command::from_packet(tribe, command.kind, command.a, command.b)
            }) {
                pop_sim::apply(&mut world, &command);
            }
        }
        pop_sim::spells::count_down(&mut world);
        pop_sim::scripts::turn(&mut world);
        // What a tribe being beaten makes takes its turn with the things.
        pop_sim::defeat::check(&mut world);

        let mut all_ported = true;
        let made_before: Vec<ThingId> = world.things().map(|thing| thing.id).collect();
        // The groups come before the things, and the seed the first
        // thing began from tells whether ours drew as the original's did.
        let groups: Vec<(ThingId, (u8, u8, u8))> = world
            .things()
            .filter(|thing| thing.group.is_some())
            .map(|thing| (thing.id, (10, unseen::GROUP, 1)))
            .collect();
        pop_sim::census::count(&mut world);
        pop_sim::routes::begin_turn(&mut world.routes);
        pop_sim::followers::cancel_orders(&mut world);
        world.vehicles_sent_to.clear();
        pop_sim::groups::turns(&mut world);
        pop_sim::wood::turn(&mut world);
        pop_sim::fights::turns(&mut world);
        let late = pop_sim::shots::late(&world);
        if let Some(&(_, seed, _)) = was.turns_taken.first() {
            seeds.0 += 1;
            seeds.1 += (seed != world.random.seed) as usize;
        }
        let mut took_turn = groups;
        for (index, &(slot, seed, sound)) in was.turns_taken.iter().enumerate() {
            let id = ThingId(slot);
            if let Some(sound) = sound {
                world.sound.seed = sound;
            }
            let Some(raw) = was.things.get(&slot) else {
                // Made this turn before the things took theirs, as a melee
                // is in the fights', or by what a player asked for, it
                // takes its turn with them.
                let melee = world
                    .things
                    .get(id)
                    .is_some_and(|thing| thing.melee.is_some());
                let asked_for = made_before.contains(&id);
                if (!made_before.contains(&id) && melee) || asked_for {
                    world.random.seed = seed;
                    pop_sim::take_turn(&mut world, id);
                }
                // Otherwise only for show.
                continue;
            };
            let key = (raw[0x2a], raw[0x2b], raw[0x2c]);
            let Some(thing) = world.things.get(id) else {
                all_ported = false;
                continue;
            };
            let ported = thing.motion.is_some()
                || thing.group.is_some()
                || thing.effect.is_some()
                || thing.shot.is_some()
                || thing.stone.is_some()
                || thing.shape.is_some()
                || thing.building.is_some()
                || thing.timber.is_some()
                || thing.stump.is_some()
                || thing.soul.is_some()
                || thing.flame.is_some()
                || thing.rock.is_some()
                || thing.piece.is_some()
                || thing.ruin.is_some()
                || thing.wants.is_some()
                || thing.fight.is_some()
                || thing.melee.is_some()
                || thing.post.is_some()
                || thing.cast.is_some()
                || thing.figure.is_some()
                || thing.vehicle.is_some()
                || thing.trigger.is_some()
                || thing.discovery.is_some()
                || thing.mark.is_some()
                || thing.head.is_some();
            all_ported &= ported;
            if !ported {
                continue;
            }
            world.random.seed = seed;
            pop_sim::take_turn(&mut world, id);
            let seed_after = was.turns_taken.get(index + 1).map(|&(_, seed, _)| seed);
            let seed_same = seed_after.is_none_or(|seed| seed == world.random.seed);
            tally.entry(key).or_default().seed_differs += !seed_same as usize;
            if !took_turn.iter().any(|&(taken, _)| taken == id) {
                took_turn.push((id, key));
            }
        }
        pop_sim::guard::after_things(&mut world, &late);
        // Then what is only shown takes its turn, what was made in this
        // one too; the recording lists none of those that were there.
        for id in world.things.shown_order() {
            if !made_before.contains(&id) {
                pop_sim::take_turn(&mut world, id);
            }
        }
        // The end of the turn: the tribes are counted and their mana
        // shared out, the trainers' first, and the land is set up.
        pop_sim::census::count(&mut world);
        pop_sim::mana::end_turn(&mut world);
        pop_sim::busy::reckon(&mut world);
        pop_sim::opening::turn(&mut world);
        world.land.set_up_changed();
        pop_sim::last_stand::turn(&mut world);
        // Then the game is drawn, and a spell's icon may reach the panel.
        for (&slot, after) in &now.things {
            if was
                .things
                .get(&slot)
                .is_some_and(|before| revealed(before, after))
            {
                pop_sim::discoveries::reveal(&mut world, ThingId(slot));
            }
        }
        // A thing is compared once the turn is over, since those after it
        // may have moved it. So are the things ours made.
        let made = world
            .things()
            .map(|thing| thing.id)
            .filter(|id| !made_before.contains(id))
            .map(|id| {
                let thing = world.things.get(id).expect("just listed");
                let model = match thing.class {
                    ThingClass::Marker(_, model) => model,
                    _ => 0,
                };
                (id, (thing.class.type_number(), model, MADE))
            });
        let compared: Vec<_> = took_turn.iter().copied().chain(made).collect();
        for (id, key) in compared {
            let theirs = now
                .thing(id.0)
                .map(but_for_leftovers)
                .map(but_for_peace)
                .map(but_for_arena)
                .map(but_for_kills)
                .map(but_for_unbegun)
                .map(but_for_fills);
            let ours = world
                .things
                .get(id)
                .cloned()
                .map(but_for_show)
                .map(but_for_leftovers)
                .map(but_for_peace)
                .map(but_for_arena)
                .map(but_for_kills)
                .map(but_for_unbegun)
                .map(but_for_fills);
            let entry = tally.entry(key).or_default();
            if ours == theirs {
                entry.same += 1;
                continue;
            }
            entry.differ += 1;
            if shown < show && only.is_none_or(|only| only == id.0) {
                shown += 1;
                println!(
                    "turn {turn} slot {} (type {} model {} state {}):",
                    id.0, key.0, key.1, key.2
                );
                match (&ours, &theirs) {
                    (Some(ours), Some(theirs)) => {
                        for line in differences(ours, theirs) {
                            println!("    {line}");
                        }
                    }
                    (None, Some(_)) => println!("    gone in ours only"),
                    (Some(_), None) => println!("    gone in the original only"),
                    (None, None) => {}
                }
            }
        }
        // So are the routes, which only people make and give up.
        pop_sim::routes::end_turn(&mut world.routes);
        if let Some(theirs) = &now.routes {
            let same = routes_agree(&world.routes, theirs);
            routes.0 += 1;
            routes.1 += !same as usize;
            if !same && shown < show {
                shown += 1;
                println!("turn {turn}: the routes differ afterwards:");
                for (whose, routes) in [("ours", &world.routes), ("original", theirs)] {
                    println!(
                        "    {whose} last made {}, last taken {}, in use {}, searches {:?}, walked {:?}, dead ends {:?}",
                        routes.last_made,
                        routes.last_taken,
                        routes.in_use,
                        routes.searches,
                        routes.walked().collect::<Vec<_>>(),
                        routes.dead_ends
                    );
                }
            }
        }
        // So are the searches for wood.
        if let Some(theirs) = &now.wood {
            let ours = in_use(world.wood.clone());
            let same = ours == *theirs;
            woods.0 += 1;
            woods.1 += !same as usize;
            if !same && shown < show {
                shown += 1;
                println!("turn {turn}: the searches for wood differ afterwards:");
                for (whose, finder) in [("ours", &ours), ("original", theirs)] {
                    let used: Vec<_> = finder
                        .searches
                        .iter()
                        .enumerate()
                        .filter(|(_, search)| search.used)
                        .collect();
                    println!(
                        "    {whose} live {} searching {} unchecked {} every {}/{} goes {} checks {} until {}/{} next {}/{} {used:?}",
                        finder.live,
                        finder.searching,
                        finder.unchecked,
                        finder.search_every,
                        finder.check_every,
                        finder.goes,
                        finder.checks,
                        finder.until_search,
                        finder.until_check,
                        finder.next_search,
                        finder.next_check,
                    );
                }
            }
        }
        // So is what is known of the tribes, all of which is changed
        // only by things that are ported. Where the players look is not
        // the game's doing.
        {
            let theirs = now.tribes();
            for (ours, theirs) in world.tribes.iter_mut().zip(&theirs) {
                ours.view = theirs.view;
                ours.view_angle = theirs.view_angle;
                // A shaman's marks about her followers are of no account
                // with none, and ours are not kept in step with hers.
                if theirs.followers == 0 {
                    ours.escort_marks = theirs.escort_marks;
                }
            }
            tribes.0 += 1;
            tribes.1 += (world.tribes != theirs) as usize;
            if world.tribes != theirs && shown < show {
                shown += 1;
                println!("turn {turn}: the tribes differ afterwards:");
                for (index, (ours, theirs)) in world.tribes.iter().zip(&theirs).enumerate() {
                    if ours != theirs {
                        println!("    tribe {index}");
                        println!("    ours {ours:?}\n    original {theirs:?}");
                    }
                }
            }
        }
        // What the turn put right of the gentle ground, and what it
        // judged of the shallows and the slopes, is kept: the recording
        // does not have it. Nor does it have the cells nobody walks
        // through, which a portal made or a head gone changes.
        land.footing_as(&world.land);
        land.blocked_as(&world.land);
        land.shallows_as(&world.land);
        land.slopes_as(&world.land);
        land.standing_as(&world.land);
        land.set_builders(world.land.all_builders());
        if let Some(theirs) = &now.builders {
            their_builders = Some(theirs.clone());
        }
        if let Some(theirs) = &their_builders {
            let apart: Vec<usize> = world
                .land
                .all_builders()
                .iter()
                .zip(theirs)
                .enumerate()
                .filter(|(_, (ours, theirs))| ours != theirs)
                .map(|(at, _)| at)
                .collect();
            builders.0 += 1;
            builders.1 += !apart.is_empty() as usize;
            if !apart.is_empty() && shown < show {
                shown += 1;
                println!(
                    "turn {turn}: who may build differs on {} cells afterwards",
                    apart.len()
                );
                for &at in apart.iter().take(4) {
                    println!(
                        "    cell {} {}: ours {:#x}, original {:#x}",
                        at % 128,
                        at / 128,
                        world.land.all_builders()[at],
                        theirs[at]
                    );
                }
            }
        }
        // With everything that changes the land ported, ours is the
        // original's at the end of the turn.
        if all_ported || now.land.is_some() {
            let theirs = match &now.land {
                Some((heights, _)) => heights.as_slice(),
                None => land.heights(),
            };
            let apart = world
                .land
                .heights()
                .iter()
                .zip(theirs)
                .filter(|(ours, theirs)| ours != theirs)
                .count();
            lands.0 += 1;
            lands.1 += (apart != 0) as usize;
            if apart != 0 && shown < show {
                shown += 1;
                println!("turn {turn}: the land differs at {apart} points afterwards");
                // The first few of them, as (x, z) grid points.
                let points = world.land.heights().iter().zip(theirs).enumerate();
                for (at, (ours, theirs)) in points.filter(|(_, (a, b))| a != b).take(4) {
                    println!(
                        "    point {} {}: ours {}, original {}",
                        at % 128,
                        at / 128,
                        *ours as i16,
                        *theirs as i16
                    );
                }
            }
        }
    }

    println!("each thing's turn, by its type, model and the state it was in:");
    for ((kind, model, state), tally) in &tally {
        let state = if *state == MADE {
            "made in the turn".to_string()
        } else {
            format!("state {state:2}")
        };
        println!(
            "  type {kind:2} model {model:3} {state:16}  same {:6}  differ {:6}  seed differs after {:6}",
            tally.same, tally.differ, tally.seed_differs
        );
    }
    println!(
        "the land after a turn: compared on {} turns, different on {}",
        lands.0, lands.1
    );
    println!(
        "who may build on the land after a turn: compared on {} turns, different on {}",
        builders.0, builders.1
    );
    println!(
        "the seed before the things' turns: compared on {} turns, different on {}",
        seeds.0, seeds.1
    );
    println!(
        "the routes after a turn: compared on {} turns, different on {}",
        routes.0, routes.1
    );
    println!(
        "the searches for wood after a turn: compared on {} turns, different on {}",
        woods.0, woods.1
    );
    println!(
        "the tribes after a turn: compared on {} turns, different on {}",
        tribes.0, tribes.1
    );
    Ok(())
}
