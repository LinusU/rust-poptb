//! Deterministic simulation of a [`World`].
//!
//! The contract the rest of the project is built around:
//!
//! * The simulation advances in fixed ticks ([`TICKS_PER_SECOND`]) and is a
//!   pure function of the previous state and the [`Command`]s issued for that
//!   tick. No floats, no wall-clock time, no iteration over hash maps. That
//!   is what makes lockstep multiplayer and replays possible.
//! * It only knows `pop-world`. It never touches rendering; the renderer
//!   observes the world (for example through `Land::revision`) and
//!   interpolates between ticks on its own.
//! * Players (local input, AI, network peers) influence the world only
//!   through commands.

pub mod angel;
pub mod armageddon;
pub mod atlantis;
mod attacked;
pub mod blaze;
mod boat_sea;
pub mod bridge;
pub mod build;
pub mod busy;
pub mod celebrate;
pub mod census;
pub mod charms;
mod escort;
pub mod convert;
pub mod defeat;
mod defend;
mod dismantle;
pub mod discoveries;
pub mod downfall;
pub mod drive;
pub mod effects;
pub mod fetch;
pub mod glimmer;
pub mod fights;
mod follow;
pub mod fire;
pub mod followers;
pub mod ghosts;
mod hatch;
pub mod groups;
pub mod guard;
pub mod heads;
pub mod huts;
pub mod hypnotise;
mod ideas;
pub mod last_stand;
mod listeners;
pub mod mana;
pub mod melee;
pub mod motion;
pub mod opening;
pub mod people;
pub mod prison;
pub mod pieces;
pub mod players;
mod preach;
pub mod quake;
pub mod queue;
pub mod rings;
pub mod rocks;
pub mod routes;
mod sabotage;
pub mod scripts;
mod shaman_spells;
mod shore_blast;
pub mod sculpt;
pub mod shots;
mod siege;
pub mod site;
pub mod souls;
pub mod spells;
mod sounds;
mod stuck;
pub mod swamp;
pub mod swarm;
mod tasks;
pub mod teleport;
mod territory;
mod to_attack;
mod to_build;
mod to_cast;
mod to_crew;
mod to_escort;
mod to_fetch;
mod to_guard;
mod to_haunt;
mod to_home;
mod to_hut;
mod to_marker;
mod to_patrol;
mod to_preach;
mod to_raid;
mod to_sail;
mod to_take;
mod to_tower;
mod to_train;
mod to_war;
mod to_war_aboard;
mod to_wild;
mod to_wood;
mod to_worship;
pub mod train;
pub mod triggers;
pub mod vaults;
pub mod vehicles;
pub mod volcano;
mod watch;
pub mod whirlwind;
pub mod wild;
pub mod lookout;
pub mod wood;

use pop_world::thing::unseen;
use pop_world::{
    BuildingKind, Order, PersonKind, SceneryKind, ThingClass, ThingId, Tribe, World, WorldPos,
};

/// Simulation rate. The original game logic ran at 12 turns per second.
pub const TICKS_PER_SECOND: u32 = 12;

/// The types of the original's command packets that are understood. See
/// "Command packets" in `docs/original-engine.md`.
pub mod packet {
    /// Begins the opening phase, or ends it early (`0x441fc0`).
    pub const OPENING: u8 = 0x83;
    pub const BUILD: u8 = 0x0e;
    pub const GIVE_UP: u8 = 0x11;
    pub const DESELECT: u8 = 0x1e;
    pub const SELECT_ALL: u8 = 0x48;
    pub const ORDER: u8 = 0x57;
    /// The same, adding the order to the queue: `0x58` to `0x5e`, by the
    /// place in it the player meant (the order goes into the first empty
    /// one all the same).
    pub const QUEUE_FIRST: u8 = 0x58;
    pub const QUEUE_LAST: u8 = 0x5e;
    /// The same eight, `0x37` to `0x3e`, leaving those picked picked
    /// whatever the flag in the packet says.
    pub const KEEP_FIRST: u8 = 0x37;
    pub const KEEP_LAST: u8 = 0x3e;
    pub const SELECT: u8 = 0x7b;
    /// Ours alone: the sender has left a game of several players, which
    /// the original learns from its network library instead.
    pub const LEAVE: u8 = 0xff;
    /// A cheat the original still handles: charges every spell full.
    pub const FILL_SPELLS: u8 = 0x76;
    /// Those aboard a vehicle get out (`0x440514`).
    pub const UNLOAD: u8 = 0x60;
    /// The first inside a building comes out (`0x43f1a6`).
    pub const LET_OUT: u8 = 0x2b;
    /// A building is set to be dismantled, or kept (`0x40a0c0`).
    pub const DISMANTLE: u8 = 0x40;
    /// The tribe's guard towers call their people to arms (`0x44191c`).
    pub const CALL_TO_ARMS: u8 = 0x7c;
    /// The land round a grid point raised or lowered (`0x442140`).
    pub const SHAPE_LAND: u8 = 0x85;
    /// A spell's effects made at once, without the shaman (`0x441fdd`).
    pub const CAST_AT_ONCE: u8 = 0x84;
    /// The sender's swamp by a place dries up (`0x4415cf`).
    pub const DRAIN: u8 = 0x78;
    /// The picked are stored as a group (`0x43f525`).
    pub const STORE_GROUP: u8 = 0x46;
    /// A group is picked (`0x43f572`).
    pub const RECALL_GROUP: u8 = 0x47;
    /// One person is picked, or let go if picked (`0x43ef7c`).
    pub const TOGGLE: u8 = 0x2a;
    /// Those in a building or vehicle, or working on a shape, are picked
    /// or let go (`0x4405ca`).
    pub const PICK_IN: u8 = 0x67;
    /// Another: gives the tribe every spell that charges.
    pub const ALL_SPELLS: u8 = 0x44;
    pub const CAST: u8 = 0x6e;
    /// A debug packet the original still handles: makes a thing.
    pub const MAKE: u8 = 0x86;
    /// The kind of order that a click on the ground gives.
    pub const WALK: u32 = 3;
    /// The kind of order to go into a building, whose slot is in the
    /// high half of the packet's first argument.
    pub const ENTER: u32 = 8;
    /// The kind of order to go into a vehicle, whose slot is in the high
    /// half of the packet's first argument and whose cell, in half cells,
    /// is in the low half of its second.
    pub const BOARD: u32 = 0x16;
    /// The kind of order to get out of a vehicle towards a place, given
    /// as for a walk.
    pub const GET_OUT: u32 = 0x17;
    /// The kind of order to worship a stone head, whose slot is in the
    /// high half of the packet's first argument.
    pub const WORSHIP: u32 = 27;
    /// The kind of order for a shaman to pray at a vault of knowledge,
    /// whose slot is in the high half of the packet's first argument.
    pub const PRAY: u32 = 33;
    /// The kind of order for a spy to disguise itself, as the tribe in
    /// the high half of the packet's first argument.
    pub const DISGUISE: u32 = 16;
    /// The kind of order for a spy to sabotage a building, whose slot is
    /// in the high half of the packet's first argument (the order goes by
    /// the cell, given as for a walk).
    pub const SABOTAGE: u32 = 15;
    /// The kind of order to go and fight about a cell, given as for a
    /// walk; the reach is 0.
    pub const ATTACK: u32 = 19;
    /// The kind of order to go for a thing, whose slot is in the high
    /// half of the packet's first argument.
    pub const ATTACK_THING: u32 = 28;
    /// The kind of order to follow a thing, whose slot is in the high
    /// half of the packet's first argument.
    pub const FOLLOW: u32 = 4;
}

/// An order from a player, applied at the start of a tick.
#[derive(Debug, Clone)]
pub enum Command {
    /// Picks one of the tribe's people to take orders, instead of or as
    /// well as those already picked.
    Select {
        tribe: Tribe,
        thing: ThingId,
        add: bool,
    },
    SelectAll {
        tribe: Tribe,
    },
    /// Begins the opening phase if it is not running, else ends it.
    ToggleOpening {
        tribe: Tribe,
    },
    Deselect {
        tribe: Tribe,
    },
    /// Sends the picked people somewhere. Picked after as with
    /// [`Command::Enter`].
    Walk {
        tribe: Tribe,
        to: WorldPos,
        keep_picked: bool,
    },
    /// Has the picked people do what a command tells them once they are
    /// done with what they were told before: the order is added to their
    /// queues (packets `0x58` to `0x5e`). The place is that of the
    /// packet's type; the command is one [`Command::order`] knows.
    Queue { place: u8, command: Box<Command> },
    /// Sends the picked people into a building. Unless they are to stay
    /// picked (flag `0x20000` of the packet's second argument, which a
    /// click on the ground sends with a walk), nobody is picked after.
    Enter {
        tribe: Tribe,
        building: ThingId,
        keep_picked: bool,
    },
    /// Sends the picked people into a vehicle, in the cell it is in;
    /// picked after as with [`Command::Enter`].
    Board {
        tribe: Tribe,
        vehicle: ThingId,
        cell: u16,
        keep_picked: bool,
    },
    /// Has the picked people get out of the vehicles they are in towards
    /// a place, the middle of a cell; picked after as with
    /// [`Command::Enter`].
    GetOut {
        tribe: Tribe,
        to: WorldPos,
        keep_picked: bool,
    },
    /// Sends the picked people to worship a stone head; picked after as
    /// with [`Command::Enter`].
    Worship {
        tribe: Tribe,
        head: ThingId,
        keep_picked: bool,
    },
    /// Sends the picked people to fight about a cell, in half cells
    /// (kind 19); picked after as with [`Command::Enter`].
    Attack {
        tribe: Tribe,
        cell: (u8, u8),
        keep_picked: bool,
    },
    /// Sends the picked to go for a thing: a person or a building
    /// (kind 28); picked after as with [`Command::Enter`].
    AttackThing {
        tribe: Tribe,
        target: ThingId,
        keep_picked: bool,
    },
    /// Sends the picked to follow a thing (kind 4); picked after as with
    /// [`Command::Enter`].
    Follow {
        tribe: Tribe,
        target: ThingId,
        keep_picked: bool,
    },
    /// Sends the picked shaman to pray at a vault of knowledge; picked
    /// after as with [`Command::Enter`].
    Pray {
        tribe: Tribe,
        vault: ThingId,
        keep_picked: bool,
    },
    /// Has the picked spies disguise themselves as one of a tribe, where
    /// they stand; picked after as with [`Command::Enter`].
    Disguise {
        tribe: Tribe,
        looks: Tribe,
        keep_picked: bool,
    },
    /// Sends the picked spies to sabotage the building that has taken
    /// the cell of a place, the middle of a half cell (the building is
    /// named too, as the original's packet does); picked after as with
    /// [`Command::Enter`].
    Sabotage {
        tribe: Tribe,
        building: ThingId,
        at: WorldPos,
        keep_picked: bool,
    },
    /// Lays out a building for the picked people to build, on a cell
    /// given in half cells, facing one of four ways.
    Build {
        tribe: Tribe,
        kind: BuildingKind,
        facing: u8,
        at: (u8, u8),
    },
    /// Gives up the shape of a building on a cell, given in half cells.
    GiveUp {
        tribe: Tribe,
        at: (u8, u8),
    },
    /// Makes a thing at a place, as the original's debug packet does. Only
    /// people, trees, plants and piles of wood are understood.
    Make {
        tribe: Tribe,
        class: ThingClass,
        at: WorldPos,
    },
    /// Has the tribe's shaman cast a spell at a place: the spell's model,
    /// with bit `0x80` set for her to cast it once near enough rather
    /// than only go there.
    Cast {
        tribe: Tribe,
        spell: u8,
        at: WorldPos,
    },
    /// Has the first aboard a vehicle get out by it, or as many as it
    /// seats (`0x440514`), as the panel's button for it does.
    Unload {
        tribe: Tribe,
        vehicle: ThingId,
        all: bool,
    },
    /// Has each of the tribe's guard towers with a warrior inside that sees
    /// an enemy send the tribe's people round it to fight there
    /// (`0x44191c`).
    CallToArms { tribe: Tribe },
    /// Raises or lowers the land round a grid point, given in half cells
    /// (`0x442140`, effect model 44 or 45).
    ShapeLand {
        tribe: Tribe,
        raise: bool,
        at: (u8, u8),
    },
    /// Makes a spell's effects at once, without the shaman
    /// (`0x441fdd`): at `to`, and from the two-cell square `from`.
    CastAtOnce {
        tribe: Tribe,
        spell: u8,
        from: (u8, u8),
        to: WorldPos,
    },
    /// Dries up the tribe's swamp within three of a place, given by the
    /// high bytes of its x and z (`0x4415cf`, finding it by `0x49a220`).
    Drain { tribe: Tribe, at: (u8, u8) },
    /// Stores the tribe's picked people as a group (`0x43f525`), and takes
    /// the rest out of it.
    StoreGroup { tribe: Tribe, group: u8 },
    /// Picks those in a group (`0x43f572`), letting go of the others first
    /// unless `add`.
    RecallGroup { tribe: Tribe, group: u8, add: bool },
    /// Picks one person, or lets go of it if picked (`0x43ef7c`), keeping
    /// the others picked; those aboard its vehicle with it unless
    /// `alone`.
    Toggle {
        tribe: Tribe,
        thing: ThingId,
        alone: bool,
    },
    /// Picks, or lets go of, those inside a building, aboard a vehicle or
    /// working on a shape (`0x4405ca`), adding to those picked; one aboard
    /// a vehicle brings those aboard with it.
    PickIn {
        tribe: Tribe,
        thing: ThingId,
        pick: bool,
    },
    /// Has the first inside a building come out (`0x43f1a6`, with
    /// `0x407490`), as the panel's button for it does.
    LetOut {
        tribe: Tribe,
        building: ThingId,
    },
    /// Sets a building to be dismantled, or keeps it (`0x40a0c0`), as
    /// the panel's button for it does.
    Dismantle {
        tribe: Tribe,
        building: ThingId,
        on: bool,
    },
    /// Charges all the tribe's spells full at once, as the original's
    /// cheat does.
    FillSpells {
        tribe: Tribe,
    },
    /// Gives a tribe every spell of sort 1 (`0x4c2c40` for each).
    AllSpells {
        tribe: Tribe,
    },
    /// The tribe's player has left a game of several players.
    Leave {
        tribe: Tribe,
    },
    /// Raise or lower the land around a point. Placeholder for the land
    /// altering spells; lets the renderer's reaction to deformation be
    /// exercised before any spell exists.
    AdjustLand {
        tribe: Option<Tribe>,
        at: WorldPos,
        radius_cells: u8,
        delta: i16,
    },
}

impl Command {
    /// Reads one of the original's command packets, so that what drives
    /// the original can drive this simulation too. `None` for the ones not
    /// understood yet.
    pub fn from_packet(tribe: Tribe, kind: u8, a: u32, b: u32) -> Option<Self> {
        match kind {
            packet::SELECT => Some(Self::Select {
                tribe,
                thing: ThingId(b),
                add: a != 0,
            }),
            packet::SELECT_ALL => Some(Self::SelectAll { tribe }),
            packet::OPENING => Some(Self::ToggleOpening { tribe }),
            packet::LEAVE => Some(Self::Leave { tribe }),
            packet::DESELECT => Some(Self::Deselect { tribe }),
            packet::BUILD => Some(Self::Build {
                tribe,
                kind: BuildingKind::from_number(a as u8)?,
                facing: (a >> 8) as u8 & 3,
                at: (b as u8, (b >> 8) as u8),
            }),
            packet::GIVE_UP => Some(Self::GiveUp {
                tribe,
                at: (b as u8, (b >> 8) as u8),
            }),
            // The place is a cell of half the usual size, x in the low
            // byte and z in the next, and the walk ends in its middle.
            packet::ORDER if a == packet::WALK => Some(Self::Walk {
                tribe,
                to: WorldPos::new(
                    ((b & 0xff) << 8 | 0x80) as u16,
                    ((b >> 8 & 0xff) << 8 | 0x80) as u16,
                ),
                keep_picked: b & 0x20000 != 0,
            }),
            // Read as the packet `0x20` on with the flag to keep those
            // picked set, which is all it does differently.
            packet::KEEP_FIRST..=packet::KEEP_LAST => {
                Self::from_packet(tribe, kind + 0x20, a, b | 0x20000)
            }
            packet::QUEUE_FIRST..=packet::QUEUE_LAST => {
                let command = Self::from_packet(tribe, packet::ORDER, a, b)?;
                command.order()?;
                Some(Self::Queue {
                    place: kind - packet::ORDER,
                    command: Box::new(command),
                })
            }
            packet::ORDER if a & 0xffff == packet::ENTER => Some(Self::Enter {
                tribe,
                building: ThingId(a >> 16),
                keep_picked: b & 0x20000 != 0,
            }),
            packet::ORDER if a & 0xffff == packet::BOARD => Some(Self::Board {
                tribe,
                vehicle: ThingId(a >> 16),
                cell: b as u16,
                keep_picked: b & 0x20000 != 0,
            }),
            // The place is given as for a walk, but taken to the middle
            // of the whole cell (`0x435780`).
            packet::ORDER if a & 0xffff == packet::GET_OUT => Some(Self::GetOut {
                tribe,
                to: WorldPos::new(
                    ((b & 0xfe) + 1 << 8) as u16,
                    ((b >> 8 & 0xfe) + 1 << 8) as u16,
                ),
                keep_picked: b & 0x20000 != 0,
            }),
            packet::ORDER if a & 0xffff == packet::WORSHIP => Some(Self::Worship {
                tribe,
                head: ThingId(a >> 16),
                keep_picked: b & 0x20000 != 0,
            }),
            packet::ORDER if a & 0xffff == packet::ATTACK => Some(Self::Attack {
                tribe,
                cell: (b as u8, (b >> 8) as u8),
                keep_picked: b & 0x20000 != 0,
            }),
            packet::ORDER if a & 0xffff == packet::ATTACK_THING => Some(Self::AttackThing {
                tribe,
                target: ThingId(a >> 16),
                keep_picked: b & 0x20000 != 0,
            }),
            packet::ORDER if a & 0xffff == packet::FOLLOW => Some(Self::Follow {
                tribe,
                target: ThingId(a >> 16),
                keep_picked: b & 0x20000 != 0,
            }),
            packet::ORDER if a & 0xffff == packet::PRAY => Some(Self::Pray {
                tribe,
                vault: ThingId(a >> 16),
                keep_picked: b & 0x20000 != 0,
            }),
            // The place is given as for a walk (flag 1 of the kind,
            // `0x435780`).
            packet::ORDER if a & 0xffff == packet::DISGUISE => Some(Self::Disguise {
                tribe,
                looks: *Tribe::ALL.get((a >> 16) as usize)?,
                keep_picked: b & 0x20000 != 0,
            }),
            packet::ORDER if a & 0xffff == packet::SABOTAGE => Some(Self::Sabotage {
                tribe,
                building: ThingId(a >> 16),
                at: WorldPos::new(
                    ((b & 0xff) << 8 | 0x80) as u16,
                    ((b >> 8 & 0xff) << 8 | 0x80) as u16,
                ),
                keep_picked: b & 0x20000 != 0,
            }),
            packet::MAKE => Some(Self::Make {
                tribe,
                class: ThingClass::from_numbers((a >> 16) as u8, a as u8)?,
                at: WorldPos::new(b as u16, (b >> 16) as u16),
            }),
            packet::FILL_SPELLS => Some(Self::FillSpells { tribe }),
            packet::CALL_TO_ARMS => Some(Self::CallToArms { tribe }),
            packet::SHAPE_LAND => Some(Self::ShapeLand {
                tribe,
                raise: a != 0,
                at: (b as u8, (b >> 8) as u8),
            }),
            packet::CAST_AT_ONCE => Some(Self::CastAtOnce {
                tribe,
                spell: (a >> 27) as u8,
                from: (a as u8, (a >> 8) as u8),
                to: WorldPos::new(b as u16, (b >> 16) as u16),
            }),
            packet::DRAIN => Some(Self::Drain {
                tribe,
                at: (b as u8, (b >> 8) as u8),
            }),
            packet::STORE_GROUP => Some(Self::StoreGroup {
                tribe,
                group: a as u8,
            }),
            packet::RECALL_GROUP => Some(Self::RecallGroup {
                tribe,
                group: a as u8,
                add: b != 0,
            }),
            packet::TOGGLE => Some(Self::Toggle {
                tribe,
                thing: ThingId(b & 0xffff),
                alone: a & 2 != 0,
            }),
            packet::PICK_IN => Some(Self::PickIn {
                tribe,
                thing: ThingId(b & 0xffff),
                pick: a != 0,
            }),
            packet::DISMANTLE => Some(Self::Dismantle {
                tribe,
                building: ThingId(b & 0xffff),
                on: a != 0,
            }),
            packet::LET_OUT => Some(Self::LetOut {
                tribe,
                building: ThingId(a),
            }),
            packet::UNLOAD => Some(Self::Unload {
                tribe,
                vehicle: ThingId(a & 0xffff),
                all: b != 0,
            }),
            packet::ALL_SPELLS => Some(Self::AllSpells { tribe }),
            packet::CAST => Some(Self::Cast {
                tribe,
                spell: a as u8,
                at: WorldPos::new(b as u16, (b >> 16) as u16),
            }),
            _ => None,
        }
    }
}

impl Command {
    /// For a command that tells the picked people to do something: the
    /// tribe, what they are told, and whether they stay picked after.
    pub fn order(&self) -> Option<(Tribe, Order, bool)> {
        Some(match *self {
            Self::Walk {
                tribe,
                to,
                keep_picked,
            } => (tribe, Order::Walk(to), keep_picked),
            Self::Enter {
                tribe,
                building,
                keep_picked,
            } => (tribe, Order::Enter(building), keep_picked),
            Self::Board {
                tribe,
                vehicle,
                cell,
                keep_picked,
            } => (tribe, Order::Board(vehicle, cell), keep_picked),
            Self::GetOut {
                tribe,
                to,
                keep_picked,
            } => (tribe, Order::GetOut(to), keep_picked),
            Self::Worship {
                tribe,
                head,
                keep_picked,
            } => (tribe, Order::Worship(head), keep_picked),
            Self::Attack {
                tribe,
                cell,
                keep_picked,
            } => (tribe, Order::Attack { cell, reach: (0, 0) }, keep_picked),
            Self::AttackThing {
                tribe,
                target,
                keep_picked,
            } => (tribe, Order::AttackThing(target), keep_picked),
            Self::Follow {
                tribe,
                target,
                keep_picked,
            } => (tribe, Order::Follow(target), keep_picked),
            Self::Pray {
                tribe,
                vault,
                keep_picked,
            } => (tribe, Order::Pray(vault), keep_picked),
            Self::Sabotage {
                tribe,
                at,
                keep_picked,
                ..
            } => (tribe, Order::Sabotage(at), keep_picked),
            Self::Disguise {
                tribe,
                looks,
                keep_picked,
            } => (tribe, Order::Disguise(looks.index() as u8), keep_picked),
            _ => return None,
        })
    }

    /// The tribe that gives the command and the original's packet that
    /// stands for it (its type and two arguments), as
    /// [`Command::from_packet`] reads them. `None` for what no packet
    /// stands for here: changing the land, and making things.
    pub fn to_packet(&self) -> Option<(Tribe, u8, u32, u32)> {
        let half_cells = |at: (u8, u8)| at.0 as u32 | (at.1 as u32) << 8;
        let place = |at: WorldPos| at.x as u32 | (at.z as u32) << 16;
        let keep = |keep_picked: bool| if keep_picked { 0x20000 } else { 0 };
        Some(match *self {
            Self::Select { tribe, thing, add } => (tribe, packet::SELECT, add as u32, thing.0),
            Self::SelectAll { tribe } => (tribe, packet::SELECT_ALL, 0, 0),
            Self::Leave { tribe } => (tribe, packet::LEAVE, 0, 0),
            Self::ToggleOpening { tribe } => (tribe, packet::OPENING, 0, 0),
            Self::Deselect { tribe } => (tribe, packet::DESELECT, 0, 0),
            Self::Walk {
                tribe,
                to,
                keep_picked,
            } => (
                tribe,
                packet::ORDER,
                packet::WALK,
                (to.x >> 8) as u32 | ((to.z >> 8) as u32) << 8 | keep(keep_picked),
            ),
            Self::Queue { place, ref command } => {
                let (tribe, kind, a, b) = command.to_packet()?;
                (tribe, kind + place, a, b)
            }
            Self::Enter {
                tribe,
                building,
                keep_picked,
            } => (
                tribe,
                packet::ORDER,
                building.0 << 16 | packet::ENTER,
                keep(keep_picked),
            ),
            Self::Board {
                tribe,
                vehicle,
                cell,
                keep_picked,
            } => (
                tribe,
                packet::ORDER,
                vehicle.0 << 16 | packet::BOARD,
                cell as u32 | keep(keep_picked),
            ),
            Self::GetOut {
                tribe,
                to,
                keep_picked,
            } => (
                tribe,
                packet::ORDER,
                packet::GET_OUT,
                (to.x >> 8) as u32 | ((to.z >> 8) as u32) << 8 | keep(keep_picked),
            ),
            Self::Attack {
                tribe,
                cell,
                keep_picked,
            } => (
                tribe,
                packet::ORDER,
                packet::ATTACK,
                cell.0 as u32 | (cell.1 as u32) << 8 | keep(keep_picked),
            ),
            Self::AttackThing {
                tribe,
                target,
                keep_picked,
            } => (
                tribe,
                packet::ORDER,
                target.0 << 16 | packet::ATTACK_THING,
                keep(keep_picked),
            ),
            Self::Follow {
                tribe,
                target,
                keep_picked,
            } => (
                tribe,
                packet::ORDER,
                target.0 << 16 | packet::FOLLOW,
                keep(keep_picked),
            ),
            Self::Worship {
                tribe,
                head,
                keep_picked,
            } => (
                tribe,
                packet::ORDER,
                head.0 << 16 | packet::WORSHIP,
                keep(keep_picked),
            ),
            Self::Pray {
                tribe,
                vault,
                keep_picked,
            } => (
                tribe,
                packet::ORDER,
                vault.0 << 16 | packet::PRAY,
                keep(keep_picked),
            ),
            Self::Disguise {
                tribe,
                looks,
                keep_picked,
            } => (
                tribe,
                packet::ORDER,
                (looks.index() as u32) << 16 | packet::DISGUISE,
                keep(keep_picked),
            ),
            Self::Sabotage {
                tribe,
                building,
                at,
                keep_picked,
            } => (
                tribe,
                packet::ORDER,
                building.0 << 16 | packet::SABOTAGE,
                (at.x >> 8) as u32 | ((at.z >> 8) as u32) << 8 | keep(keep_picked),
            ),
            Self::Build {
                tribe,
                kind,
                facing,
                at,
            } => (
                tribe,
                packet::BUILD,
                kind.number() as u32 | (facing as u32 & 3) << 8,
                half_cells(at),
            ),
            Self::GiveUp { tribe, at } => (tribe, packet::GIVE_UP, 0, half_cells(at)),
            Self::Cast { tribe, spell, at } => (tribe, packet::CAST, spell as u32, place(at)),
            Self::FillSpells { tribe } => (tribe, packet::FILL_SPELLS, 0, 0),
            Self::Unload {
                tribe,
                vehicle,
                all,
            } => (tribe, packet::UNLOAD, vehicle.0, all as u32),
            Self::LetOut { tribe, building } => (tribe, packet::LET_OUT, building.0, 0),
            Self::Dismantle {
                tribe,
                building,
                on,
            } => (tribe, packet::DISMANTLE, on as u32, building.0),
            Self::CallToArms { tribe } => (tribe, packet::CALL_TO_ARMS, 0, 0),
            Self::ShapeLand { tribe, raise, at } => (
                tribe,
                packet::SHAPE_LAND,
                raise as u32,
                u32::from(at.0) | u32::from(at.1) << 8,
            ),
            Self::CastAtOnce {
                tribe,
                spell,
                from,
                to,
            } => (
                tribe,
                packet::CAST_AT_ONCE,
                u32::from(spell) << 27 | u32::from(from.1) << 8 | u32::from(from.0),
                u32::from(to.x) | u32::from(to.z) << 16,
            ),
            Self::Drain { tribe, at } => (tribe, packet::DRAIN, 0, u32::from(at.0) | u32::from(at.1) << 8),
            Self::StoreGroup { tribe, group } => (tribe, packet::STORE_GROUP, group as u32, 0),
            Self::RecallGroup { tribe, group, add } => {
                (tribe, packet::RECALL_GROUP, group as u32, add as u32)
            }
            Self::Toggle {
                tribe,
                thing,
                alone,
            } => (tribe, packet::TOGGLE, if alone { 2 } else { 0 }, thing.0),
            Self::PickIn { tribe, thing, pick } => (tribe, packet::PICK_IN, pick as u32, thing.0),
            Self::AllSpells { tribe } => (tribe, packet::ALL_SPELLS, 0, 0),
            Self::Make { .. } | Self::AdjustLand { .. } => return None,
        })
    }
}

/// Makes a thing for the debug packet. A tree or a plant (`0x4a67d0`) is
/// in the middle of its cell, on the ground, owned by nobody and full
/// grown.
fn make(world: &mut World, tribe: Tribe, class: ThingClass, at: WorldPos) {
    // A person is made as a hut makes one, facing north.
    if let ThingClass::Person(kind) = class {
        people::make(world, kind, tribe, at, 0);
        return;
    }
    // An effect is set up as a spell's is where it comes down, on the
    // ground, and aimed there.
    if let ThingClass::Marker(7, model) = class {
        let height = world.land.height_at(at);
        effects::spell_effect(world, model, tribe, at, height, (at, height));
        return;
    }
    // A building is made standing.
    if let ThingClass::Building(kind) = class {
        build::made(world, tribe, kind, at);
        return;
    }
    // A vehicle is set up as a hut's is, but not marked as made by one.
    if let ThingClass::Vehicle(kind) = class {
        vehicles::set_up(world, kind, Some(tribe), at, false);
        return;
    }
    // A pile of wood is laid down as a person lays one (`0x4a6cc0`).
    if class == ThingClass::Scenery(SceneryKind::WoodPile) {
        wood::pile(world, at);
        return;
    }
    // A portal is set up as scenery is (`0x4a67d0`), as a tree is but
    // with no wood; and nobody walks through its cell (`0x403c10`).
    if class == ThingClass::Scenery(SceneryKind::Portal) {
        let at = WorldPos::new((at.x & 0xfe00) + 0x100, (at.z & 0xfe00) + 0x100);
        let height = world.land.height_at(at);
        if let Some(thing) = world.things.make(class, None, at) {
            thing.height = height;
            let (cx, cz) = at.cell();
            world.land.set_blocked(cx as i32, cz as i32, true);
        }
        return;
    }
    if !matches!(
        class,
        ThingClass::Scenery(SceneryKind::Tree(_) | SceneryKind::Plant(_))
    ) {
        return;
    }
    let at = WorldPos::new((at.x & 0xfe00) + 0x100, (at.z & 0xfe00) + 0x100);
    let height = world.land.height_at(at);
    let timber = world.rules.timber(class);
    if let Some(thing) = world.things.make(class, None, at) {
        thing.height = height;
        thing.timber = timber;
    }
}

/// What the original does as a level begins, before the first turn: its
/// buildings stand on their cells, the tribes are counted, and their
/// people bring their mana.
pub fn begin(world: &mut World) {
    // An Atlantis set sinks its island.
    atlantis::sink_loaded(world);
    // A level's way out to sea digs as one a boat hut makes does.
    effects::channels_loaded(world);
    // Blood a level puts down is there only a while.
    angel::blood_loaded(world);
    // The level's buildings set their ground as it is loaded.
    let buildings: Vec<ThingId> = world
        .things
        .iter()
        .filter(|thing| thing.building.is_some_and(|record| record.ground_unset))
        .map(|thing| thing.id)
        .collect();
    for &id in &buildings {
        build::set_ground(world, id);
    }
    world.land.judge_all_footing();
    build::stand_all(world);
    // A shaman standing on a prison's cell is held in it.
    prison::hold_loaded(world);
    census::count(world);
    census::count_zones(world);
    // Its huts get their head start, as one finished does, but with
    // only those counted whom the level lists before them.
    for id in buildings {
        let heads = world
            .huts_loaded
            .iter()
            .find(|&&(hut, _)| hut == id)
            .map_or(0, |(_, people)| {
                people
                    .iter()
                    .zip(world.rules.head_count)
                    .map(|(&people, count)| people as i32 * count as i32)
                    .sum()
            });
        build::head_start_by(world, id, heads);
    }
    mana::start(world);
    vehicles::set_up_loaded(world);
}

/// Advances the world by exactly one tick.
pub fn step(world: &mut World, commands: &[Command]) {
    world.shake = 0;
    for command in commands {
        apply(world, command);
    }
    spells::count_down(world);
    scripts::turn(world);
    // The original counts at the end of every turn; the count at the start
    // is for the first.
    census::count(world);
    defeat::check(world);
    routes::begin_turn(&mut world.routes);
    followers::cancel_orders(world);
    // Where vehicles were sent is forgotten (`0x4ec3b0`).
    world.vehicles_sent_to.clear();
    groups::turns(world);
    wood::turn(world);
    fights::turns(world);
    let late = shots::late(world);
    // What is made during a turn waits for the next to take its own.
    let mut order = world.things.turn_order();
    let mut index = 0;
    while let Some(&id) = order.get(index) {
        index += 1;
        // The original takes the next in its list before the turn. If the
        // turn removes that one, the walk goes on along the list of those
        // that went, and the rest in use get no turn.
        let next = order
            .get(index)
            .copied()
            .filter(|&next| world.things.get(next).is_some());
        let relisted = world.things.relisted();
        if let Some(&(_, seed)) = world.sound_seeds.iter().find(|(given, _)| *given == id) {
            world.sound.seed = seed;
        }
        take_turn(world, id);
        if let Some(next) = next
            && world.things.get(next).is_none()
            && world.things.walk_leaving_from(next)
        {
            break;
        }
        // Lists made anew in the turn: the walk goes on from the next
        // along the new list; one that is gone is free, and so are those
        // after it in its list.
        if world.things.relisted() != relisted {
            let Some(next) = next.filter(|&next| world.things.get(next).is_some()) else {
                break;
            };
            order = world.things.turn_order();
            let Some(at) = order.iter().position(|&id| id == next) else {
                break;
            };
            index = at;
        }
    }
    guard::after_things(world, &late);
    // Then those only shown, among them any made in the turn.
    for id in world.things.shown_order() {
        take_turn(world, id);
    }
    groups::muster(world);
    census::count(world);
    census::count_zones(world);
    lookout::mark(world);
    lookout::alarm(world);
    mana::end_turn(world);
    busy::reckon(world);
    opening::turn(world);
    world.land.set_up_changed();
    world.land.cool_held(world.tick as u32);
    world.things.end_turn();
    followers::cancel_orders(world);
    last_stand::turn(world);
    routes::end_turn(&mut world.routes);
    sounds::effects_set_up(world);
    celebrate::cheer(world);
    world.tick += 1;
}

/// Gives one thing its turn.
pub fn take_turn(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    if thing.dormant {
        return;
    }
    thing.age = thing.age.wrapping_add(1);
    update(world, id);
}

/// Updates a thing by its type (`0x4ed700`), without counting its age up
/// as its turn does.
pub(crate) fn update(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    // Scenery riding on an island coming up does nothing else (state 13;
    // a building rides in its turn, `huts::turn`).
    if thing.riding.is_some() && !matches!(thing.class, ThingClass::Building(_)) {
        atlantis::ride(world, id);
        return;
    }
    match thing.class {
        ThingClass::Person(_) => people::update(world, id),
        ThingClass::Marker(7, atlantis::ATLANTIS_RISE) => atlantis::set_up(world, id),
        ThingClass::Marker(7, _) => effects::update(world, id),
        ThingClass::Marker(8, _) => shots::update(world, id),
        ThingClass::Marker(11, _) => spells::update(world, id),
        ThingClass::Scenery(SceneryKind::ReincarnationPillar) => site::stone_turn(world, id),
        ThingClass::Shape => build::shape_turn(world, id),
        // A vault of knowledge takes its turn after the others' (see
        // `guard::after_things`).
        ThingClass::Building(BuildingKind::VaultOfKnowledge) => {}
        ThingClass::Building(_) => huts::turn(world, id),
        ThingClass::Scenery(_) if fire::burning(thing) => fire::burn(world, id),
        ThingClass::Scenery(SceneryKind::StoneHead) => heads::sink_turn(world, id),
        ThingClass::Scenery(
            SceneryKind::Tree(_) | SceneryKind::Plant(_) | SceneryKind::WoodPile,
        ) => wood::tree_turn(world, id),
        ThingClass::Scenery(SceneryKind::Fire) => fire::flame_turn(world, id),
        ThingClass::Scenery(SceneryKind::Stump) => wood::stump_turn(world, id),
        ThingClass::Scenery(SceneryKind::Rock) => rocks::turn(world, id),
        ThingClass::Scenery(SceneryKind::Portal | SceneryKind::Decoration(_)) => {
            stand_on_ground(world, id)
        }
        ThingClass::Marker(10, unseen::SOUL) => souls::turn(world, id),
        ThingClass::Marker(10, unseen::PIECE) => pieces::turn(world, id),
        ThingClass::Marker(10, unseen::RUIN) => downfall::ruin_turn(world, id),
        ThingClass::Marker(10, unseen::GLIMMER) => glimmer::turn(world, id),
        ThingClass::Marker(10, unseen::WOOD_WANTED) => fetch::marker_turn(world, id),
        ThingClass::Vehicle(_) => drive::turn(world, id),
        // (No trigger is looked at in the opening phase, `0x4fb285`.)
        ThingClass::Marker(6, 6) if world.opening.is_none() => triggers::turn(world, id),
        ThingClass::Marker(6, 2) => discoveries::turn(world, id),
        ThingClass::Marker(6, pop_world::DISCOVERY_MARKER) => discoveries::mark_turn(world, id),
        _ => {}
    }
}

/// A turn of scenery that only stands (state 1, `0x4a6f40`, for what does
/// not grow, as a portal; and state 10, `0x4a8b00`, as a decoration):
/// jolted, it is put back on the ground (`0x4a80b0`). The land never
/// moves without jolting what stands about it, so putting it there every
/// turn comes to the same. A decoration then where there is no land
/// sinks (state 2, `0x4a6fd0`): [`DECORATION_SINKS_BY`] a turn, gone once
/// [`DECORATION_SUNK`] under the ground, and stands again if the land
/// comes back under it. (Bit `0x80` of its row's flags, `0x5a79c6`,
/// which would keep it up, is set on neither decoration.)
fn stand_on_ground(world: &mut World, id: ThingId) {
    let decoration = world
        .things
        .get(id)
        .is_some_and(|thing| matches!(thing.class, ThingClass::Scenery(SceneryKind::Decoration(_))));
    let on_land = world
        .things
        .get(id)
        .is_some_and(|thing| world.land.is_set_up_ground(thing.pos));
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    if thing.sinking {
        if on_land {
            thing.sinking = false;
            return;
        }
        thing.height -= DECORATION_SINKS_BY;
        if (thing.height as i32) <= world.land.height_at(thing.pos) as i32 - DECORATION_SUNK {
            world.things.remove(id);
        }
        return;
    }
    let ground = world.land.height_at(thing.pos);
    if thing.height != ground {
        thing.height = ground;
        thing.sinking = decoration && !on_land;
    }
}

/// How far a sinking decoration goes down a turn, and how far under the
/// ground it is gone (its row of the scenery table, `0x5a79bc` and
/// `0x5a79be`).
const DECORATION_SINKS_BY: i16 = 16;
const DECORATION_SUNK: i32 = 500;

/// The people of a tribe that its player can give orders to.
fn followers(world: &mut World, tribe: Tribe) -> impl Iterator<Item = &mut pop_world::Thing> {
    world.things.iter_mut().filter(move |thing| {
        thing.tribe == Some(tribe)
            && !thing.dormant
            && matches!(thing.class, ThingClass::Person(kind) if people::takes_orders(kind))
    })
}

/// Stores the picked as a group (`0x43f525`): each of the tribe's people
/// picked is put in it, and each not picked is taken out of it. (Bit 0 it
/// sets with it is not ported.)
fn store_group(world: &mut World, tribe: Tribe, group: u8) {
    let bit = 1u8.checked_shl(group.into()).unwrap_or(0) & 0x7e;
    for thing in world.things.iter_mut() {
        if thing.tribe != Some(tribe) || thing.person.is_none() {
            continue;
        }
        if thing.selected {
            thing.groups |= bit;
        } else {
            thing.groups &= !bit;
        }
    }
}

/// Picks a group (`0x43f572`): on the first in it that may be picked, all
/// the others are let go of unless `add`; each in it is picked, with those
/// aboard its vehicle.
fn recall_group(world: &mut World, tribe: Tribe, group: u8, add: bool) {
    let bit = 1u8.checked_shl(group.into()).unwrap_or(0) & 0x7e;
    let members: Vec<ThingId> = followers(world, tribe)
        .filter(|thing| thing.groups & bit != 0)
        .map(|thing| thing.id)
        .collect();
    if members.is_empty() {
        return;
    }
    if !add {
        for thing in world.things.iter_mut() {
            if thing.tribe == Some(tribe) {
                thing.selected = false;
            }
        }
    }
    for id in members {
        let aboard: Vec<ThingId> = world
            .things
            .get(id)
            .and_then(|thing| thing.person?.vehicle)
            .and_then(|vehicle| world.things.get(vehicle)?.vehicle)
            .map(|record| record.aboard.iter().flatten().copied().collect())
            .unwrap_or_default();
        for follower in followers(world, tribe) {
            if follower.id == id || aboard.contains(&follower.id) {
                follower.selected = true;
            }
        }
    }
}

/// Picks one person, or lets go of it if picked (`0x43ef7c`). One not
/// picked is picked if it may be (`0x4e3430`), and those aboard its
/// vehicle too unless `alone`; one picked is let go of, with those aboard
/// always. (The flag `0x10000000` set by `a`'s bit 4 is not ported.)
fn toggle(world: &mut World, tribe: Tribe, id: ThingId, alone: bool) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let picked = thing.selected;
    let aboard: Vec<ThingId> = thing
        .person
        .and_then(|person| person.vehicle)
        .and_then(|vehicle| world.things.get(vehicle)?.vehicle)
        .map(|record| record.aboard.iter().flatten().copied().collect())
        .unwrap_or_default();
    if !picked && !followers(world, tribe).any(|follower| follower.id == id) {
        return;
    }
    for follower in followers(world, tribe) {
        if follower.id == id || (aboard.contains(&follower.id) && (picked || !alone)) {
            follower.selected = !picked;
        }
    }
}

/// Picks, or lets go of, those in a thing (`0x4405ca`): the places of a
/// building, the seats of a vehicle, the workers of a shape. Only the
/// tribe's own followers may be picked (`0x4e3430`); one aboard a vehicle
/// brings those aboard with it (`0x4458d0`).
fn pick_in(world: &mut World, tribe: Tribe, id: ThingId, pick: bool) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let inside: Vec<ThingId> = if let Some(record) = thing.building {
        record.inside.iter().flatten().copied().collect()
    } else if let Some(record) = thing.vehicle {
        record.aboard.iter().flatten().copied().collect()
    } else if let Some(shape) = thing.shape {
        shape.workers.iter().flatten().copied().collect()
    } else {
        return;
    };
    for one in inside {
        let aboard: Vec<ThingId> = world
            .things
            .get(one)
            .and_then(|thing| thing.person?.vehicle)
            .and_then(|vehicle| world.things.get(vehicle)?.vehicle)
            .map(|record| record.aboard.iter().flatten().copied().collect())
            .unwrap_or_default();
        for follower in followers(world, tribe) {
            if follower.id == one || aboard.contains(&follower.id) {
                follower.selected = pick;
            }
        }
    }
}

/// Gives the tribe's picked people an order, replacing what they were
/// doing (`0x444f60`); a shaman's order only the shaman.
fn tell(world: &mut World, tribe: Tribe, order: Order) {
    let told = told(world, tribe, order);
    answer(world, &told);
    // First each has the order it had taken away, which takes it
    // out of the group it walked in.
    for &id in &told {
        if let Some(thing) = world.things.get_mut(id) {
            groups::leave(thing, &world.rules, &mut world.random);
        }
    }
    for id in told {
        people::give_order(world, id, order);
    }
}

/// Those told an order answer (`0x436330`, as `0x435cb0` gives it):
/// at the first of them, any braves, warriors or firewarriors as one, the
/// spies and the preachers each by how many (one, two, three or more);
/// and the shaman, where she is.
fn answer(world: &mut World, told: &[ThingId]) {
    let Some(first) = told.first().and_then(|&id| world.things.get(id)) else {
        return;
    };
    let (at, tribe) = (first.pos, first.tribe);
    let mut by_kind = [0usize; 8];
    for thing in told.iter().filter_map(|&id| world.things.get(id)) {
        if let ThingClass::Person(kind) = thing.class {
            by_kind[kind as usize] += 1;
        }
    }
    let count = |kind: PersonKind| by_kind[kind as usize];
    let by_count = |count: usize, voices: [u16; 4]| (count > 0).then(|| voices[count.min(4) - 1]);
    if count(PersonKind::Shaman) > 0
        && let Some(shaman) = tribe
            .and_then(|tribe| world.tribes[tribe.index()].shaman)
            .and_then(|id| world.things.get(id))
    {
        let pos = shaman.pos;
        sounds::at(world, pos, SHAMAN_ANSWERS);
    }
    let fighters =
        count(PersonKind::Brave) + count(PersonKind::Warrior) + count(PersonKind::Firewarrior);
    let voices = [
        (fighters > 0).then_some(OTHERS_ANSWER),
        by_count(count(PersonKind::Spy), SPIES_ANSWER),
        by_count(count(PersonKind::Preacher), PREACHERS_ANSWER),
    ];
    for voice in voices.into_iter().flatten() {
        sounds::at(world, at, voice);
    }
}

/// The voices of people told an order: the shaman's, the others', and
/// one, two, three and more spies' and preachers'.
const SHAMAN_ANSWERS: u16 = 0x19;
const OTHERS_ANSWER: u16 = 0x37;
const SPIES_ANSWER: [u16; 4] = [0x3b, 0x3c, 0x3d, 0x3e];
const PREACHERS_ANSWER: [u16; 4] = [0x3f, 0x40, 0x41, 0x42];

/// Who of a tribe is told an order: those picked who take it, one after
/// another, the oldest first.
fn told(world: &World, tribe: Tribe, order: Order) -> Vec<ThingId> {
    let mut told = world.things.turn_order();
    told.reverse();
    told.retain(|&id| {
        world.things.get(id).is_some_and(|thing| {
            thing.selected
                && thing.tribe == Some(tribe)
                && !thing.dormant
                && matches!(thing.class, ThingClass::Person(kind) if people::takes_orders(kind)
                    && (kind == PersonKind::Shaman || !order.shaman_only()))
        })
    });
    told
}

/// Does what a player asked for. In a turn this comes before any thing
/// takes its own.
pub fn apply(world: &mut World, command: &Command) {
    match *command {
        // One in a vehicle is picked with the others aboard
        // (`0x4458d0`); picked already, it and they are let go when added
        // to those picked, and kept as they are otherwise.
        Command::Select { tribe, thing, add } => {
            let aboard = world
                .things
                .get(thing)
                .and_then(|thing| thing.person?.vehicle)
                .and_then(|vehicle| world.things.get(vehicle)?.vehicle)
                .map(|record| record.aboard)
                .unwrap_or_default();
            let together = |id: ThingId| id == thing || aboard.contains(&Some(id));
            let picked = world
                .things
                .get(thing)
                .is_some_and(|thing| thing.selected);
            for follower in followers(world, tribe) {
                follower.selected = match (picked, add) {
                    (true, true) => follower.selected && !together(follower.id),
                    (true, false) => follower.selected,
                    (false, _) => together(follower.id) || (add && follower.selected),
                };
            }
        }
        Command::ToggleOpening { .. } => opening::toggle(world),
        // Everyone but the shaman.
        Command::SelectAll { tribe } => {
            followers(world, tribe)
                .filter(|follower| follower.class != ThingClass::Person(PersonKind::Shaman))
                .for_each(|follower| follower.selected = true);
        }
        Command::Leave { tribe } => players::leave(world, tribe),
        Command::Deselect { tribe } => {
            followers(world, tribe).for_each(|follower| follower.selected = false);
        }
        Command::Queue { ref command, .. } => {
            let Some((tribe, order, keep_picked)) = command.order() else {
                return;
            };
            let told = told(world, tribe, order);
            for &id in &told {
                people::queue_order(world, id, order);
            }
            answer(world, &told);
            if !keep_picked {
                followers(world, tribe).for_each(|follower| follower.selected = false);
            }
        }
        Command::Walk { .. }
        | Command::Enter { .. }
        | Command::Board { .. }
        | Command::GetOut { .. }
        | Command::Worship { .. }
        | Command::Attack { .. }
        | Command::AttackThing { .. }
        | Command::Follow { .. }
        | Command::Pray { .. }
        | Command::Sabotage { .. }
        | Command::Disguise { .. } => {
            let Some((tribe, order, keep_picked)) = command.order() else {
                return;
            };
            if matches!(command, Command::Walk { .. }) {
                world.walked_at[tribe.index()] = Some(world.tick);
            }
            tell(world, tribe, order);
            if !keep_picked {
                followers(world, tribe).for_each(|follower| follower.selected = false);
            }
        }
        Command::Build {
            tribe,
            kind,
            facing,
            at,
        } => build::lay_out(world, tribe, kind, facing, at),
        Command::GiveUp { at, .. } => build::give_up(world, at),
        Command::Make { tribe, class, at } => make(world, tribe, class, at),
        Command::FillSpells { tribe } => mana::fill(world, tribe),
        Command::Unload { vehicle, all, .. } => vehicles::unload(world, vehicle, all),
        Command::LetOut { building, .. } => huts::let_out(world, building),
        Command::Dismantle { building, on, .. } => dismantle::set(world, building, on),
        Command::PickIn { tribe, thing, pick } => pick_in(world, tribe, thing, pick),
        Command::Toggle {
            tribe,
            thing,
            alone,
        } => toggle(world, tribe, thing, alone),
        Command::Drain { tribe, at } => swamp::drain(world, tribe, at),
        Command::CallToArms { tribe } => lookout::call_to_arms(world, tribe),
        Command::ShapeLand { tribe, raise, at } => sculpt::shape(world, tribe, raise, at),
        Command::CastAtOnce {
            tribe,
            spell,
            from,
            to,
        } => spells::cast_at_once(world, tribe, spell, from, to),
        Command::StoreGroup { tribe, group } => store_group(world, tribe, group),
        Command::RecallGroup { tribe, group, add } => recall_group(world, tribe, group, add),
        Command::AllSpells { tribe } => {
            for (model, spell) in world.rules.spells.iter().enumerate().skip(1) {
                if spell.sort == 1 {
                    world.tribes[tribe.index()].spells |= 1 << model;
                }
            }
        }
        Command::Cast { tribe, spell, at } => spells::cast(world, tribe, spell, at),
        Command::AdjustLand {
            at,
            radius_cells,
            delta,
            ..
        } => {
            let (cx, cz) = at.cell();
            let r = radius_cells as i32;
            for dz in -r..=r {
                for dx in -r..=r {
                    let d2 = dx * dx + dz * dz;
                    if d2 > r * r {
                        continue;
                    }
                    // Integer falloff: full strength in the middle, zero at the rim.
                    let falloff = (r * r - d2) * 256 / (r * r).max(1);
                    let change = delta as i32 * falloff / 256;
                    let (x, z) = (cx as i32 + dx, cz as i32 + dz);
                    let h = (world.land.height(x, z) as i32 + change).clamp(0, 1024);
                    world.land.set_height(x, z, h as u16);
                }
            }
        }
    }
}
