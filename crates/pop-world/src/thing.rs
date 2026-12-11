//! Things: every object placed in the world.

use pop_assets::level::Thing as RawThing;

use crate::WorldPos;
use crate::land::Entering;
use crate::person::Person;
use crate::wood::{Flame, Stump, Timber, WoodWanted};

/// Stable handle to a thing for the lifetime of a game.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ThingId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tribe {
    Blue,
    Red,
    Yellow,
    Green,
}

impl Tribe {
    pub const ALL: [Tribe; 4] = [Tribe::Blue, Tribe::Red, Tribe::Yellow, Tribe::Green];

    pub fn from_owner(owner: i8) -> Option<Self> {
        match owner {
            0 => Some(Self::Blue),
            1 => Some(Self::Red),
            2 => Some(Self::Yellow),
            3 => Some(Self::Green),
            _ => None,
        }
    }

    pub fn index(self) -> usize {
        self as usize
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PersonKind {
    Wild,
    Brave,
    Warrior,
    Preacher,
    Spy,
    Firewarrior,
    Shaman,
    AngelOfDeath,
}

impl PersonKind {
    /// Whether the life its people are made with varies (flag 8 at `0x2c`
    /// of the people table's row): all but wild men and the angel of
    /// death.
    pub fn life_varies(self) -> bool {
        !matches!(self, Self::Wild | Self::AngelOfDeath)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BuildingKind {
    SmallHut,
    MediumHut,
    LargeHut,
    GuardTower,
    Temple,
    SpyTrainer,
    WarriorTrainer,
    FirewarriorTrainer,
    BoatHut,
    BalloonHut,
    VaultOfKnowledge,
    Prison,
}

impl BuildingKind {
    /// The original's number for the model of building, for those a
    /// tribe can build.
    pub fn from_number(model: u8) -> Option<Self> {
        match ThingClass::from_numbers(2, model)? {
            ThingClass::Building(kind) => Some(kind),
            _ => None,
        }
    }

    pub fn number(self) -> u8 {
        match self {
            Self::SmallHut => 1,
            Self::MediumHut => 2,
            Self::LargeHut => 3,
            Self::GuardTower => 4,
            Self::Temple => 5,
            Self::SpyTrainer => 6,
            Self::WarriorTrainer => 7,
            Self::FirewarriorTrainer => 8,
            Self::BoatHut => 13,
            Self::BalloonHut => 15,
            Self::VaultOfKnowledge => 18,
            Self::Prison => 19,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SceneryKind {
    /// Tree species 0..6.
    Tree(u8),
    /// Small plant 0..2.
    Plant(u8),
    StoneHead,
    Fire,
    WoodPile,
    ReincarnationPillar,
    Rock,
    Portal,
    /// What a tree that is cut down leaves behind.
    Stump,
    /// A decorative model, by its index in the object bank.
    Decoration(u8),
    /// Anything else, by the level file's value.
    Other(u8),
}

/// The flags of each model of scenery: the `u32` at the start of its row
/// of 24 bytes in the original's table at `0x5a79c4`. The rest is taken
/// to have none.
/// What the flags of a model of scenery say.
pub mod scenery {
    /// It is a tree or a bush, which wild men go to.
    pub const TREE_OR_BUSH: u32 = 0x1;
    /// It is wood lying about.
    pub const LYING_WOOD: u32 = 0x4;
    /// It is a tree, which grows.
    pub const GROWS: u32 = 0x10;
    /// It is in the way of a building, and builders clear it.
    pub const IN_THE_WAY: u32 = 0x40;
    /// Builders pull it up.
    pub const PULLED_UP: u32 = 0x80;
    /// It fills its cell (cell flag 2).
    pub const FILLS: u32 = 0x8_0000;
    /// Nothing is built over it.
    pub const UNBUILDABLE: u32 = 0x20_0000;
    /// It catches fire where a Blast comes down.
    pub const BURNS: u32 = 0x20;
    /// It stands too low to count for what stands highest in its cell.
    pub const LOW: u32 = 0x1_0000;
    /// A shot or a Blast's wave shakes it.
    pub const SHAKES: u32 = 0x4_0000;
    /// The island of Atlantis does not bring it up again with the land,
    /// but makes it once the land is up.
    pub const MADE_ONCE_UP: u32 = 0x40_0000;
}

impl SceneryKind {
    /// The original's model number for it.
    pub fn model(self) -> u8 {
        match self {
            Self::Tree(species) => species + 1,
            Self::Plant(plant) => plant + 7,
            Self::StoneHead => 9,
            Self::Fire => 10,
            Self::WoodPile => 11,
            Self::ReincarnationPillar => 12,
            Self::Rock => 13,
            Self::Portal => 14,
            Self::Stump => 17,
            Self::Decoration(_) => 18,
            Self::Other(model) => model,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VehicleKind {
    Boat,
    Balloon,
}

/// What a thing is. Level-only bookkeeping kinds (triggers, discoveries,
/// scripted effects) are kept as `Marker` so nothing in a level is lost.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ThingClass {
    Person(PersonKind),
    Building(BuildingKind),
    Scenery(SceneryKind),
    Vehicle(VehicleKind),
    Creature(u8),
    /// A building that is being built, laid out on the ground.
    Shape,
    /// General/effect/spell/shot things: `(raw kind, model)`.
    Marker(u8, u8),
}

impl ThingClass {
    /// What the original's type and model numbers stand for. `None` for
    /// types that carry no meaning we understand at all. (Which model a
    /// decoration shows is not in these numbers.)
    pub fn from_numbers(kind: u8, model: u8) -> Option<Self> {
        Some(match kind {
            1 => Self::Person(match model {
                1 => PersonKind::Wild,
                2 => PersonKind::Brave,
                3 => PersonKind::Warrior,
                4 => PersonKind::Preacher,
                5 => PersonKind::Spy,
                6 => PersonKind::Firewarrior,
                7 => PersonKind::Shaman,
                8 => PersonKind::AngelOfDeath,
                _ => return None,
            }),
            2 => Self::Building(match model {
                1 => BuildingKind::SmallHut,
                2 => BuildingKind::MediumHut,
                3 => BuildingKind::LargeHut,
                4 => BuildingKind::GuardTower,
                5 => BuildingKind::Temple,
                6 => BuildingKind::SpyTrainer,
                7 => BuildingKind::WarriorTrainer,
                8 => BuildingKind::FirewarriorTrainer,
                13 | 14 => BuildingKind::BoatHut,
                15 | 16 => BuildingKind::BalloonHut,
                18 => BuildingKind::VaultOfKnowledge,
                19 => BuildingKind::Prison,
                _ => return None,
            }),
            3 => Self::Creature(model),
            4 => Self::Vehicle(match model {
                1 | 2 => VehicleKind::Boat,
                _ => VehicleKind::Balloon,
            }),
            5 => Self::Scenery(match model {
                m @ 1..=6 => SceneryKind::Tree(m - 1),
                m @ 7..=8 => SceneryKind::Plant(m - 7),
                9 => SceneryKind::StoneHead,
                10 => SceneryKind::Fire,
                11 => SceneryKind::WoodPile,
                12 => SceneryKind::ReincarnationPillar,
                13 => SceneryKind::Rock,
                14 => SceneryKind::Portal,
                17 => SceneryKind::Stump,
                18 | 19 => SceneryKind::Decoration(0),
                m => SceneryKind::Other(m),
            }),
            6 | 7 | 8 | 10 | 11 => Self::Marker(kind, model),
            9 if model == 1 => Self::Shape,
            _ => return None,
        })
    }

    /// Whether a thing of this class is among the things of the cell it
    /// is in. What nobody sees or meets is not, nor what a tree that is
    /// cut down leaves behind.
    pub fn lies_in_a_cell(self) -> bool {
        !matches!(
            self,
            Self::Marker(10, unseen::GROUP) | Self::Scenery(SceneryKind::Stump)
        )
    }

    /// The original's number for the type of thing this is.
    pub fn type_number(self) -> u8 {
        match self {
            Self::Person(_) => 1,
            Self::Building(_) => 2,
            Self::Creature(_) => 3,
            Self::Vehicle(_) => 4,
            Self::Scenery(_) => 5,
            Self::Shape => 9,
            Self::Marker(kind, _) => kind,
        }
    }
}

/// What a walker is steering by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Aim {
    /// A place to get to.
    Point(WorldPos),
    /// A direction to turn to, standing where it is.
    Facing(i32),
}

/// How a person is moving: what the walking step of a turn reads and
/// leaves behind. The step itself is in `pop-sim`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Motion {
    /// The direction it moves in, which [`Thing::angle`] follows unless
    /// `facing_held`.
    pub heading: i32,
    /// Units a turn over flat ground, before the slope has its say.
    pub speed: i32,
    /// The last step: along x, upwards, along z.
    pub velocity: [i32; 3],
    pub aim: Aim,
    /// The next place on the way to where it is going. That is what it
    /// steers by, until something else gives it another aim.
    pub waypoint: WorldPos,
    /// It finds its way: sent somewhere, it walks a route there rather
    /// than straight at the place.
    pub finds_way: bool,
    /// The route it is walking, as a slot of [`crate::Routes`], or 0, and
    /// which of the route's places is its waypoint.
    pub route: u16,
    pub route_at: u8,
    /// It is to ask for a route again at the start of its next turn: the
    /// one it had ended short of where it is going.
    pub asks_again: bool,
    /// No way was found to where it was last sent.
    pub no_way: bool,
    /// Where it was sent was on the shore, and it goes to the land beside
    /// it instead.
    pub goal_moved: bool,
    /// The heading is to be worked out again. Otherwise that happens every
    /// fourth turn only.
    pub re_aim: bool,
    /// Shorten the last steps so as not to overshoot the aim.
    pub slows_to_stop: bool,
    /// Turn to the wanted heading in one go rather than a bit a turn.
    pub turns_at_once: bool,
    /// Leave [`Thing::angle`] alone while the heading changes.
    pub facing_held: bool,
    /// Show the back: [`Thing::angle`] is the opposite of the heading.
    pub faces_backwards: bool,
    /// Turns walked since setting out or since last going round
    /// something, up to 100.
    pub walked: u8,
    /// Something was in the way and it is walking round it: the heading
    /// is kept as it was set then, for `detour` more turns.
    pub going_round: bool,
    pub detour: i32,
    /// How many times lately something has been in the way, up to 48. The
    /// way round is tried to the other side every other time.
    pub blocked: u8,
    /// It could not go on or round, and where it stands is no place to
    /// stand either. (What becomes of it then is not in the simulation yet.)
    pub lost_footing: bool,
    /// It is off the ground (flag `0x400` of `0x10`).
    pub airborne: bool,
    /// Knocked off its feet in a fight, it keeps to what it was doing
    /// when it finds them again (flag `0x2000` of `0x10`).
    pub knocked: bool,
    /// Knocked off its feet in a fight or a melee, it finds them again
    /// even in the air when near water (flag `0x8000000` of `0x14`).
    pub fight_knock: bool,
    /// The ground under it has just changed. Lasts until its turn is over.
    pub shaken: bool,
    /// The hot ground under it has scorched it (flag 8 at `0x0c`). A
    /// person catches fire as it next looks to its life.
    pub scorched: bool,
    /// Something has just thrown it. Lasts until its turn is over.
    pub thrown: bool,
    /// It is kept where it stands: the walking step passes it by.
    pub held: bool,
    /// It may sink below the ground: the walking step leaves it there
    /// rather than lifting it back up (flag 2 of `0x0c`).
    pub sinks: bool,
    /// Which buildings it may walk into.
    pub entering: Entering,
    /// It was found in a building's cells when something was in its way,
    /// and is getting out from among them. Meanwhile no building stops
    /// its steps.
    pub among: bool,
}

impl Motion {
    /// Whether something has just moved it or the ground under it.
    pub fn jolted(&self) -> bool {
        self.shaken || self.thrown
    }

    /// Standing still, facing a way.
    pub fn standing(heading: i32, at: WorldPos) -> Self {
        Self {
            heading,
            speed: 0,
            velocity: [0; 3],
            aim: Aim::Point(at),
            // (One that has not been sent anywhere has the corner of the
            // map for it.)
            waypoint: WorldPos::new(0, 0),
            finds_way: false,
            route: 0,
            route_at: 0,
            asks_again: false,
            no_way: false,
            goal_moved: false,
            re_aim: false,
            slows_to_stop: false,
            turns_at_once: false,
            facing_held: false,
            faces_backwards: false,
            walked: 0,
            going_round: false,
            detour: 0,
            blocked: 0,
            lost_footing: false,
            airborne: false,
            knocked: false,
            fight_knock: false,
            shaken: false,
            scorched: false,
            thrown: false,
            held: false,
            sinks: false,
            entering: Entering::No,
            among: false,
        }
    }
}

/// The models of the effects that the simulation knows how to run.
pub mod effect {
    pub const DEBRIS: u8 = 3;
    pub const PUFF: u8 = 4;
    /// What follows a shot that flies at its own speed.
    pub const FOLLOWING: u8 = 10;
    pub const RAISING: u8 = 7;
    pub const LEVELLING: u8 = 8;
    pub const BURST: u8 = 9;
    pub const DUST: u8 = 51;
    /// What sets alight what burns where a Blast comes down.
    pub const KINDLING: u8 = 5;
    /// The flash where a Blast comes down.
    pub const FLASH: u8 = 38;
    /// The wave a Blast sends out, which throws what is round it.
    pub const BLAST: u8 = 78;
    /// Lightning: the bolt, the light where it starts, the strike that
    /// comes down from there, the streaks it is drawn with, and the wave
    /// where it hits, which is a Blast's.
    pub const BOLT: u8 = 17;
    pub const GLARE: u8 = 32;
    pub const STRIKE: u8 = 30;
    pub const STREAK: u8 = 42;
    pub const LIGHTNING_WAVE: u8 = 1;
    /// What Flatten brings the land round it level with.
    pub const FLATTENING: u8 = 31;
    /// What Erosion wears the land round it away with.
    pub const EROSION: u8 = 23;
    /// Whirlwind, going about the land.
    pub const WHIRLWIND: u8 = 20;
    /// Swarm, and one of its insects.
    pub const SWARM: u8 = 21;
    pub const INSECT: u8 = 27;
    /// A piece of a whirlwind's funnel.
    pub const FUNNEL: u8 = 41;
    /// What a whirlwind stirs up at the foot of its funnel, for a few
    /// turns.
    pub const GUST: u8 = 43;
    /// What a whirlwind tears from a tree it passes, for a few turns.
    pub const LEAVES: u8 = 57;
    /// Land bridge, raising a way of land.
    pub const BRIDGE: u8 = 24;
    /// Earthquake; the cracks it leaves where it splits the land, the
    /// vents that open at their ends, and what a vent throws up besides
    /// gusts.
    pub const QUAKE: u8 = 26;
    /// What shakes a building, gone again as it is made.
    pub const SHAKE: u8 = 14;
    pub const CRACK: u8 = 40;
    pub const VENT: u8 = 34;
    pub const SHIMMER: u8 = 64;
    /// Where one goes under in the sea.
    pub const SPLASH: u8 = 65;
    /// Volcano, and the model 35 it makes as it opens, which is gone as
    /// it is made.
    pub const VOLCANO: u8 = 15;
    pub const OPENING: u8 = 35;
    /// Where what a volcano throws comes down: cinders, and a bomb; what
    /// trails a bomb, and lies where it comes down.
    pub const SCORCH: u8 = 62;
    pub const BLAZE: u8 = 63;
    pub const EMBER: u8 = 66;
    /// Firestorm, raining fireballs down round it; where one comes down,
    /// and the glow that goes along with one.
    pub const FIRESTORM: u8 = 22;
    pub const IMPACT: u8 = 28;
    pub const GLOW: u8 = 79;
    /// Invisibility, making the people round it invisible.
    pub const INVISIBILITY: u8 = 13;
    /// Shield, shielding the people round it.
    pub const SHIELD: u8 = 82;
    /// Bloodlust, sending the people round it into a bloodlust.
    pub const BLOODLUST: u8 = 87;
    /// Teleport, bringing its tribe's shaman to it; the light that comes
    /// down where it is, the motes that go round that, and the ripple it
    /// sends through the land where it comes down.
    pub const TELEPORT: u8 = 88;
    /// Ghost army, making ghosts of its tribe's people round it.
    pub const GHOST_ARMY: u8 = 12;
    /// Angel of death, making the angel.
    pub const ANGEL: u8 = 19;
    /// An Angel of death hatching out of the stone head in its cell.
    pub const HATCHING: u8 = 91;
    /// Charges every spell of its tribe's.
    pub const REFILL: u8 = 92;
    /// Blood at the angel of death's mouth as it throws its victim.
    pub const BLOOD: u8 = 39;
    /// Armageddon, raising an arena and gathering everyone to fight in
    /// it; and what has a tribe's stones sink, one after another.
    pub const ARMAGEDDON: u8 = 86;
    /// Uncovers the land about it for its player, and is gone (state 66,
    /// `0x50ae80`).
    pub const UNCOVER: u8 = 81;
    pub const SINKING: u8 = 77;
    /// The light where one goes that is taken out of the world all at
    /// once.
    pub const PASSING_LIGHT: u8 = 32;
    /// Hypnotise, turning the people round it to its tribe for a while.
    pub const HYPNOTISE: u8 = 16;
    pub const BEACON: u8 = 72;
    pub const MOTE: u8 = 70;
    pub const RIPPLE: u8 = 69;
    /// Swamp, sinking whoever comes into it.
    pub const SWAMP: u8 = 18;
    /// Convert, and the halo over one it has just converted.
    pub const CONVERT: u8 = 73;
    pub const HALO: u8 = 58;
    /// The mark a fire leaves on the ground.
    pub const MARK: u8 = 76;
    /// The charge a spy lays by a building it sabotages.
    pub const CHARGE: u8 = 29;
    pub const SPARK: u8 = 60;
    pub const TRAIL: u8 = 61;
    /// What digs a finished boat hut its way out to sea.
    pub const CHANNEL: u8 = 83;
    /// The smoke that shows the player one of their buildings is full,
    /// rising in puffs, and the one puff that shows it has people in but
    /// room for more (set up at `0x50c150`).
    pub const SMOKE_FULL: u8 = 74;
    pub const SMOKE: u8 = 75;
}

/// How a particle moves.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Drift {
    /// How it moved last turn, or how it was thrown (`0x49`).
    pub velocity: [i32; 3],
    /// It is off the ground (flag `0x400` of `0x10`).
    pub airborne: bool,
    /// Something has thrown it (flag `0x2000` of `0x0c`), which is never
    /// undone.
    pub thrown: bool,
    /// It has not landed and come to rest since (flag `0x80000` of
    /// `0x0c`).
    pub lost_footing: bool,
    /// A wave passes it by (flag `0x100` of `0x10` clear).
    pub steady: bool,
    /// It does not move of itself (flag `0x4000` of `0x0c`).
    pub held: bool,
    /// It is gone when its life runs out, without fading (flag `0x200`
    /// of `0x10`).
    pub vanishes: bool,
}

/// What an effect is in the middle of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    /// What an unseen glimmer (type 10, model 16) counts: the turns it
    /// has stood (`0x70`).
    Glimmering { turns: i16 },
    /// Atlantis rise (effect model 90): brings up again the island an
    /// Atlantis set sank (`0x478ee0`).
    Rising {
        /// Its stage (`0x2d`).
        stage: u8,
        /// How far below where they were the land and what it carries
        /// are (`0x1c`).
        offset: i16,
        /// Its turns (`0x6c`).
        turns: i16,
        /// The land has come up out of the sea, and been heard to (`0x70`).
        heard: bool,
        /// It is on the list of things that take a turn after the others,
        /// made as a turn ends: so it takes its first the turn after it
        /// is made.
        listed: bool,
        /// Whose it makes what it brings up.
        tribe: Tribe,
    },
    /// Brings the land round it to its own height, reaching further out
    /// every turn, with a ring of sparks circling it. A shaman starts one
    /// where her tribe's reincarnation site is to stand.
    Levelling {
        /// Turns it has run.
        turns: u8,
        /// How far out the land is levelled, in world units.
        reach: i16,
        /// How far out the sparks circle.
        orbit: i16,
        /// The first of its sparks; each names the next.
        sparks: Option<ThingId>,
        /// It scatters and hurts other tribes' people in reach, as one
        /// started for a shaman coming back does (`0x76` flag 2).
        hurts: bool,
        /// It turns wild men in reach to its tribe, as one a shaman
        /// starts for a site does (`0x76` flag 1).
        converts: bool,
    },
    /// One of the lights circling a levelling.
    Spark {
        /// Where on the circle it is.
        bearing: i32,
        next: Option<ThingId>,
    },
    /// What a spark leaves where it has been, for a few turns.
    Trail { life: i16, bearing: i32 },
    /// A bit of something in the air: debris thrown out from a burst, a
    /// puff of what a shot trails. It goes the way it was thrown at an
    /// even speed, never below the ground, and then fades.
    Particle {
        /// The way it goes over the land, and how steeply: an angle from
        /// straight up.
        yaw: i32,
        pitch: i32,
        speed: i32,
        /// Turns left until it fades, or fading until it is gone.
        life: i16,
        fading: bool,
        drift: Drift,
    },
    /// Sets alight what burns in its cell, and goes, on its first turn.
    Kindling,
    /// Flatten bringing the land round it to its own height, a little
    /// further out every turn, with a ring of sparks circling it.
    Flattening {
        /// It has had a turn (`0x2d`).
        begun: bool,
        /// Turns left (`0x6c`).
        turns: i16,
        /// How far out the land is brought nearer (`0x72`), and how far
        /// out the sparks circle (`0x74`).
        reach: i16,
        orbit: i16,
        /// The height it brings the land to (`0x76`): the ground's where
        /// it was made.
        height: i32,
        /// What its reach and orbit are yet to grow by, all told (`0x7a`).
        growth: i32,
        /// The first of its sparks (`0x6e`); each names the next.
        sparks: Option<ThingId>,
    },
    /// Erosion wearing the land away round it, so many turns more
    /// (`0x6c`).
    Eroding { turns: i16 },
    /// An earthquake, with so many turns left (`0x6c`) and the way it
    /// splits the land (`0x74`, 0 to 3).
    Quake { turns: i16, way: u8 },
    /// A volcano, with so many turns left (`0x6c`).
    Volcano { turns: i16 },
    /// A crack where an earthquake split the land, its cell held hot.
    Crack,
    /// A vent heating the land round it.
    Vent {
        /// It is cooling rather than heating (stage 1 at `0x2d`).
        cooling: bool,
        /// Turns left to heat, or to cool (`0x70`).
        turns: i16,
        /// How many cells round it it reaches (`0x74`).
        reach: i16,
        /// How much it has heated the land all told (`0x76`).
        heat: i32,
    },
    /// Land bridge, raising a way of land from where it was cast from to
    /// where it was cast at.
    Bridge {
        /// Turns it has had (`0x6c`).
        turns: i16,
        /// Where it was cast at (`0x57`).
        to: WorldPos,
        /// What it works out on its first turn (`0x8e` set): whether
        /// it goes along z rather than x (`0x86`); the half cells it
        /// goes by along that way each row (`0x7a`); how far it drifts
        /// along the other each row (`0x82`); how much higher each row
        /// is raised than the one before (`0x7e`); and the grid points
        /// it goes from and to, in half cells (`0x8a`, `0x8c`).
        begun: bool,
        along_z: bool,
        step: i8,
        drift: i32,
        rise: i32,
        from: (u8, u8),
        until: (u8, u8),
    },
    /// Rains fireballs down round it every fourth turn while it lasts.
    Firestorm {
        /// Turns left (`0x6c`).
        life: i16,
        /// It has had a turn (`0x2d`).
        begun: bool,
    },
    /// Goes along with a flying shot; once that has landed, it lies on
    /// the ground for so many turns (`0x6c`), and with none it stays.
    Glow { life: i16 },
    /// Works on its tribe's people round it, on its first turn, and goes.
    Charm,
    /// Turns the people of other tribes round it to its own, after a
    /// while, and goes some turns later.
    Hypnotise {
        /// Turns it has had (`0x6c`).
        turns: i16,
    },
    /// Makes ghosts of its tribe's people round it, after a while.
    GhostArmy {
        /// Turns it has had (`0x6c`).
        turns: i16,
    },
    /// Angel of death: sends down a beacon, and once that has gone,
    /// makes the angel where it is.
    Angel {
        /// Turns it has had (`0x6c`), and its beacon (`0x6e`).
        turns: i16,
        beacon: Option<ThingId>,
    },
    /// The mark a fire leaves on the ground (`0x50be00`), for so many
    /// turns; jolted (flag 4 of `0x0c`), it is put back on the ground.
    Mark { life: i16, shaken: bool },
    /// Armageddon (`0x4772e0`), in stages: see `armageddon` in `pop-sim`.
    Armageddon(Armageddon),
    /// Has one tribe's stones sink, the next every eighth turn of its own
    /// (`0x515110`): the tribe (`0x2d`) and the index of the next stone,
    /// counting down (`0x70`).
    Sinking { tribe: Tribe, next: i16 },
    /// Brings its tribe's shaman to it, after a while.
    Teleport {
        /// Turns it has had (`0x6c`).
        turns: i16,
    },
    /// A light coming down from on high to the ground.
    Beacon {
        /// Turns it has had (`0x6c`).
        turns: i16,
    },
    /// Goes round a beacon; once that has gone, flies off and falls.
    Mote {
        /// The beacon it goes round (`0x6e`).
        around: Option<ThingId>,
        /// Its angles round and up from the beacon (`0x78`, `0x7a`).
        round: i32,
        up: i32,
        /// How fast it flies, once it has flown off (`0x49`, `0x4b`,
        /// `0x4d`).
        flying: Option<[i16; 3]>,
    },
    /// A ring raised in the land, going out from a grid point.
    Ripple {
        /// Turns it has had (`0x6c`).
        turns: i16,
        /// The ring raised last (`0x75`), how high (`0x76`), and the
        /// grid point it goes out from, in half cells (`0x72`).
        ring: u8,
        rise: i16,
        from: (u8, u8),
    },
    /// Sinks whoever comes into the cells round it.
    Swamp {
        /// Turns left (`0x6c`).
        turns: i16,
        /// How many it has taken (`0x70`).
        taken: i16,
        /// Which of four ways it looks (`0x72`).
        look: u8,
    },
    /// Converts the wild men round it, while it keeps finding them.
    Converting {
        /// Turns left until it goes (`0x6c`).
        turns: i16,
    },
    /// Goes along over one just converted for a few turns.
    Halo {
        /// Turns left (`0x6c`).
        turns: i16,
        /// Whom it is over (`0x72`).
        over: Option<ThingId>,
    },
    /// A whirlwind going about the land.
    Whirlwind {
        /// How many turns it has left before it dies down, and then
        /// before it is gone (`0x72`).
        turns: i16,
        /// It is dying down (stage 1 at `0x2d`).
        dying: bool,
        /// How many turns before it turns again (`0x76`).
        until_turning: i16,
        /// How many turns more it keeps near where it was made (`0x61`).
        homing: i16,
        /// The way it goes (`0x5d`).
        heading: i32,
        /// Where it was made (`0x4f`), and where it was cast from
        /// (`0x57`), which once it no longer keeps near it goes away
        /// from.
        from: WorldPos,
        away_from: WorldPos,
        /// The top piece of its funnel left; each names the one below
        /// (`0x74`).
        funnel: Option<ThingId>,
    },
    /// A piece of a whirlwind's funnel, and the one below it (`0x74`).
    Funnel { next: Option<ThingId> },
    /// A swarm of insects going about the land, stinging the people of
    /// other tribes.
    Swarm {
        /// How many turns it has left (`0x6c`).
        turns: i16,
        /// What it is doing (`0x2d`): 0 before it has made its insects, 1
        /// going about, 2 going after a building.
        stage: u8,
        /// How many turns before it turns again, or, going after a
        /// building, to wait (`0x70`); and the way it goes (`0x57`).
        until_turning: i16,
        heading: i32,
        /// Where it was made, which it keeps near (`0x75`).
        home: WorldPos,
        /// The first of its insects; each names the next (`0x6e`).
        insects: Option<ThingId>,
        /// It goes its way (flag `0x80` of `0x0c`), not to where it is
        /// aimed (`0x4f`); it is held where it is (flag `0x4000`).
        goes_its_way: bool,
        aim: WorldPos,
        held: bool,
        /// The building it goes after (`0x73`), how far it has got with
        /// it (`0x8d`), and the last ten it went after (`0x79`).
        after: Option<ThingId>,
        step: u8,
        went_after: [Option<ThingId>; 10],
    },
    /// One of a swarm's insects.
    Insect {
        /// How far it goes each turn (`0x49`, `0x4b`, `0x4d`).
        velocity: [i16; 3],
        /// How high above the ground it keeps to, at most (`0x72`).
        lift: i16,
        /// What it is doing (`0x2d`): 0 is keeping with the swarm.
        stage: u8,
        /// Where about the building the swarm goes after it flies
        /// (`0x76`, five pairs).
        about: [i16; 10],
        /// Where it goes to and comes back from about a building the
        /// swarm goes after: its front (`0x4f`) and its yard (`0x53`);
        /// and that it has got there (flag `0x10` of `0x35`).
        front: WorldPos,
        yard: WorldPos,
        there: bool,
        /// The next insect of the swarm (`0x6e`).
        next: Option<ThingId>,
    },
    /// Lightning's bolt, high above where it is to strike: on its first
    /// turn it makes the strike, and goes. It is aimed where the spell
    /// was (`0x57`, `0x5b`).
    Bolt { aim: WorldPos, aim_height: i16 },
    /// Lightning coming down from where it is to where it was cast at
    /// (`0x57`), a different way every turn, for three turns.
    Strike {
        /// Turns it has had (`0x6c`).
        turns: i16,
        /// The game's seed when it was made (`0x72`), which it draws the
        /// first bend of each turn from, never changing it.
        seed: u32,
        aim: WorldPos,
        aim_height: i16,
    },
    /// Throws what is round it away from it, and hurts its enemies,
    /// reaching further every turn.
    Blast {
        /// Turns left, its last included (`0x68`).
        turns: i32,
        /// How many rings of cells round its own it reaches (`0x70`).
        rings: i16,
        /// It has had a turn (`0x7c`).
        begun: bool,
        /// It knocks the people it throws off their feet (bit 1 of
        /// `0x7a`).
        knocks: bool,
        /// It sets an enemy right under it burning (`0x7d`), as a
        /// Blast's, Lightning's, a Firestorm's fireball's and a
        /// volcano's shot's do.
        kindles: bool,
    },
    /// Something only to be seen, for so many turns: the burst where a
    /// stone comes out of the ground, the dust round its foot.
    /// An angel hatching out of a stone head (`0x479890`): how far it
    /// shakes (`0x6c`), the head (`0x72`), the angel (`0x74`), the stages
    /// left (`0x76`), how many faces of this stage have gone (`0x78`),
    /// and its stage and whether it has just begun (`0x2d`, flag
    /// `0x40000000`), with the turns left of it (`0x70`).
    Hatching {
        shake: i16,
        head: Option<ThingId>,
        angel: Option<ThingId>,
        stages: i16,
        piece: i16,
        stage: u8,
        entered: bool,
        wait: i16,
    },
    Passing { life: i16 },
    /// The spark that shows for a moment at the yard of a hut that makes
    /// a brave, for so many turns: as [`Effect::Passing`], but given a
    /// look of its own as it is made (41, `0x404f53`).
    Sparkle { life: i16 },
    /// A leg of Lightning's bolt (model 42), for so many turns: it is
    /// drawn as a line from it to as far again as `reach` (`0x49`,
    /// `0x4b`, `0x4d`; along x, up and along z), the next leg's start.
    Streak { life: i16, reach: [i16; 3] },
    /// Leaves a whirlwind tears from a tree (model 57, state 44): they go
    /// round in it, are thrown out, and are gone where they come down.
    Leaves {
        /// The whirlwind they are caught up in (`0x72`), and how far round
        /// in it they have gone (`0x2d`).
        whirled_by: Option<ThingId>,
        stage: u8,
        /// How far they moved in their last turn, along x, up and along z
        /// (`0x49`).
        velocity: [i32; 3],
        /// They were thrown out of the whirlwind (flag `0x2000` at
        /// `0x0c`).
        thrown: bool,
    },
    /// Thrown up by a volcano, it flies until it comes down (a shot of
    /// model 7 or 8, state 7).
    Lobbed {
        /// How fast it was thrown (`0x5f`).
        speed: i16,
        /// How far it goes in a turn, along x, up and along z (`0x49`).
        velocity: [i32; 3],
        /// It has had its first turn (stage 1 at `0x2d`), and come
        /// down (stage 2).
        stage: u8,
    },
    /// Digs the way out to sea from a finished boat hut, a little further
    /// out every turn, until the way is clear.
    Channel {
        /// How far beyond its least reach it digs, in world units.
        reach: i16,
        /// How much further it will reach next turn.
        widening: i16,
    },
}

/// The models of the shots that the simulation knows how to run.
pub mod shot {
    /// What a shaman sends to where a stone of her site is to stand.
    pub const CALL: u8 = 1;
    /// Blast's, and the fireballs Firestorm rains down.
    pub const BLAST: u8 = 4;
    /// A firewarrior's.
    pub const FIRE: u8 = 6;
    /// What a volcano throws up: a few cinders, or a bomb.
    pub const CINDER: u8 = 7;
    pub const BOMB: u8 = 8;
}

/// How many things a shot that flies at its own speed has following it.
pub const TRAIL: usize = 4;

/// What a rock (scenery model 13) is doing: rolling (state 7), lying
/// still (state 1) or sinking into the sea (state 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RockState {
    Rolling,
    Lying,
    Sinking,
}

/// A piece of a building that has broken off (type 10, model 7, state
/// 7): one of the faces of its model, flying off the way it was sent and
/// turning over as it goes, to break up or bounce where it comes down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Piece {
    /// The way it flies (`0x57`), how far from straight up (`0x59`), and
    /// how fast (`0x5f`).
    pub yaw: i16,
    pub pitch: i16,
    pub speed: i16,
    /// How far it moved in its last turn, along x, up and along z
    /// (`0x49`).
    pub velocity: [i32; 3],
    /// How fast it rises again when it bounces (`0x96`).
    pub bounce: i16,
    /// How far it turns over each turn about each axis (`0x98`), and how
    /// far it has turned about the two that are not its angle (`0x6c`).
    pub spin: [i16; 3],
    pub turned: [i16; 2],
    /// Which face of the bank it is (`0x94`).
    pub face: u16,
    /// It is off the ground (flag `0x400` at `0x10`).
    pub airborne: bool,
    /// The whirlwind it is caught up in (`0x9f`), and how far round in
    /// it it has gone (`0x2d`).
    pub whirled_by: Option<ThingId>,
    pub stage: u8,
    /// It was thrown out of a whirlwind (flag `0x2000` at `0x0c`), and
    /// slides about until it finds its footing (flag `0x80000`).
    pub thrown: bool,
    pub sliding: bool,
}

/// A building brought down with too much of its ground under water
/// (type 10, model 19, state 18): it leans and slides toward the sea,
/// turning this way and that and sinking as it goes, until it is gone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ruin {
    /// The model that shows it, the building's (`0x33`), which its
    /// footprint is that of.
    pub model: u16,
    /// The corner of the cell the building was placed by (`0x7a`), which
    /// slides with it.
    pub corner: WorldPos,
    /// Turns left (`0xa7`).
    pub left: u8,
    /// 0 before its first turn, 1 leaning, 2 sliding (`0x2d`).
    pub stage: u8,
    /// How far it leans about x and about z (`0x6c`).
    pub tilt: [u16; 2],
    /// The way it leans and slides (`0x86`), and the way the sea is
    /// (`0x88`).
    pub heading: i16,
    pub facing: i16,
    /// How fast it slides (`0x8a`) and sinks (`0x8c`).
    pub speed: i16,
    pub sinking: i16,
    /// How fast it turns (`0x8e`), and which way (`0x90`).
    pub spin: i16,
    pub spin_way: i16,
    /// The eighth of a turn most of the sea round it lies in (`0x92`),
    /// and how many of its cells voted for it (`0x94`).
    pub way: i16,
    pub votes: i16,
}

/// A rock something has thrown, such as a volcano. It rolls the way it
/// was sent until it slows to a stop, and slides off ground too steep to
/// lie on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rock {
    pub state: RockState,
    /// How fast it rolls on its way (`0x5f`), slowing every turn.
    pub speed: i16,
    /// How far it moved in its last turn, along x, up and along z
    /// (`0x49`).
    pub velocity: [i32; 3],
    /// It slides as the ground takes it (flag `0x80000` at `0x0c`).
    pub sliding: bool,
    /// It is off the ground (flag `0x400` at `0x10`).
    pub airborne: bool,
    /// The ground under it has just changed (flag 4 at `0x0c`).
    pub shaken: bool,
    /// Something has thrown it (flag `0x2000` at `0x0c`): it flies by its
    /// velocity before it rolls, until it next lies still.
    pub thrown: bool,
    /// Turns it lies before it is gone (`0x7c`), counted while it lies.
    pub left: i16,
}

/// Something sent through the air from one place to another, which does
/// what it was sent to do where it lands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shot {
    /// Where it sets off from, and how high.
    pub from: WorldPos,
    pub from_height: i16,
    /// Where it lands.
    pub to: WorldPos,
    pub to_height: i16,
    /// It has set off. Until its first turn it lies where it is to land.
    pub flying: bool,
    /// How long the puffs it trails last before they fade.
    pub trail_life: i16,
    pub brings: Option<Brings>,
    /// The thing it goes for (`0x98`), and whether it follows it there
    /// (bit 4 of `0x6e`).
    pub target: Option<ThingId>,
    pub follows: bool,
    /// For a firewarrior's, who shot it (`0x88`), and whether in a
    /// bloodlust (bit `0x80000` of `0x14`).
    pub by: Option<ThingId>,
    pub fierce: bool,
    /// For a shot that flies at a speed of its own with things following
    /// it, as Blast's does.
    pub flight: Option<Flight>,
}

/// How a shot that flies at a speed of its own goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Flight {
    /// How far it goes in a turn (`0x5f`).
    pub speed: i16,
    /// It has got where it was going, and goes on its next turn (stage
    /// 2 of `0x2d`).
    pub arrived: bool,
    /// What follows it (`0x88`), as many as `0x6a`, and how far apart
    /// (`0x6c`).
    pub trail: [Option<ThingId>; TRAIL],
    pub trailing: u8,
    pub spacing: i16,
    /// It leaves debris behind it as it goes (bit 1 of `0x6e`).
    pub debris: bool,
    /// It has a glow going along with it (bit 2 of `0x6e`), and that
    /// glow (`0x94`).
    pub glows: bool,
    pub glow: Option<ThingId>,
}

/// What a shot does where it lands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Brings {
    /// Raises one of the stones of its tribe's reincarnation site: which
    /// of them, and where.
    Stone { index: u8, at: WorldPos },
    /// Makes an effect of this model where it lands, handing its set-up
    /// four numbers if it has them (`0x80` to `0x86`).
    Effect {
        model: u8,
        handing: Option<[i16; 4]>,
    },
}

/// A spell being cast (type 11; its model is the spell's): what it is in
/// the middle of, and where it is cast from and at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cast {
    /// How far it has come (`0x2d`), the numbers being the original's.
    pub stage: u8,
    /// The stage has just begun.
    pub entered: bool,
    /// Turns left of the stage's wait (`0x68`), while it waits.
    pub wait: i16,
    /// The shot it has sent (`0x68` too), once it has.
    pub shot: Option<ThingId>,
    /// What it is cast at (`0x6a`), if a thing, which it follows.
    pub target: Option<ThingId>,
    /// Where it is cast at, and how high (`0x6c`, `0x70`).
    pub to: WorldPos,
    pub to_height: i16,
    /// Where its shot sets off from, and how high (`0x72`, `0x76`).
    pub from: WorldPos,
    pub from_height: i16,
    /// Where it was aimed when its shot was sent, and how high (`0x57`,
    /// `0x5b`): where it is cast at but for Lightning, whose shot is
    /// sent to a little short of there.
    pub aim: WorldPos,
    pub aim_height: i16,
}

/// The models of the things nobody sees that the simulation knows how to
/// run.
pub mod unseen {
    /// People walking together.
    pub const GROUP: u8 = 1;
    /// What rises from one who has died.
    pub const SOUL: u8 = 12;
    /// Where wood fetched from about a place is wanted.
    pub const WOOD_WANTED: u8 = 18;
    /// Two people fighting.
    pub const FIGHT: u8 = 9;
    /// People of two tribes fighting hand to hand.
    pub const MELEE: u8 = 8;
    /// Where people guard.
    pub const GUARD_POST: u8 = 10;
    /// A piece broken off a building.
    pub const PIECE: u8 = 7;
    /// A building brought down by the sea, sinking as it topples.
    pub const RUIN: u8 = 19;
    /// Something that sparkles and is heard where it stands; nothing in
    /// the original makes one.
    pub const GLIMMER: u8 = 16;
}

/// Where a tribe's people guard (type 10, model 10, state 10): the middle
/// of a cell, round which they stand in a ring.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GuardPost {
    /// Its cell, in half cells (`0x72`), and how far about it it looks
    /// for enemies, along each axis (`0x76`, `0x77`).
    pub cell: (u8, u8),
    pub reach: (u8, u8),
    /// How far out the ring is (`0x74`).
    pub radius: i16,
    /// What it last saw about it (`0x78`): 1 a melee, 2 an enemy, 3 an
    /// enemy's building, 0 nothing.
    pub seen: u8,
    /// What the ring does (`0x2d`): 0 stands, 1 turns, 2 closes in, 3
    /// opens out, 4 has each salute in turn; newly begun by flag
    /// `0x40000000` of `0x0c`.
    pub stage: u8,
    pub fresh: bool,
    /// Counts for its stages (`0x79`, `0x7a`).
    pub step: i8,
    pub wait: i8,
    /// The world turn its guards were last counted on (`0x68`), and how
    /// many it had in its area then (`0x6c`), and before (`0x6e`); and
    /// how many the posts in its cell had in all (`0x70`).
    pub counted: u32,
    pub count: i16,
    pub had: i16,
    pub all: i16,
}

/// The most who fight hand to hand in one place.
pub const MELEE_PLACES: usize = 6;

/// People of two tribes fighting hand to hand (type 10, model 8), round
/// the first of them. When one tribe is left it is over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Melee {
    /// Who fights, in their places (`0x70`).
    pub fighters: [Option<ThingId>; MELEE_PLACES],
    /// How many of them there are (`0x68`).
    pub count: u8,
    /// The tribes fighting (`0x69`, `0x6a`).
    pub tribes: [Option<Tribe>; 2],
    /// The tribe left when it is over (`0x6b`).
    pub winner: Option<Tribe>,
    /// The one the others stand round (`0x6c`).
    pub middle: Option<ThingId>,
    /// How many people are coming to join it, and for how long it counts
    /// them (`0x31`, `0x32`), as for a person set upon.
    pub attackers: u8,
    pub attacked_for: u8,
    /// As many are coming to join it as it takes (flag `0x100000`). It
    /// is not forgotten: what has a person forget those who set on it
    /// passes melees by.
    pub beset: bool,
}

/// Two people fighting (type 10, model 9): the one who set on the other
/// (`0x6a`) and the other (`0x6c`), and their tribes (`0x6e`, `0x6f`).
/// When the other stands in a building's cell, the building (`0x68`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fight {
    pub attacker: Option<ThingId>,
    pub defender: Option<ThingId>,
    pub building: Option<ThingId>,
    pub tribes: [Option<Tribe>; 2],
}

/// What rises from a person who has died (type 10, model 12, state 12):
/// it goes up from where the person fell, then waits there, unseen,
/// until the person may be made again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Soul {
    /// How far it is: 3 rising, 4 waiting, 5 done (`0x2d`).
    pub stage: u8,
    /// The stage has just begun and has yet to set itself up (flag
    /// `0x40000000` of `0x0c`).
    pub begun: bool,
    /// Turns left of the stage (`0x6e`).
    pub countdown: i16,
    /// The kind of person it was (`0x74`).
    pub of: PersonKind,
    /// The wood the person carried, kept as a byte (`0x77`, from the
    /// low byte of the person's `0x78`), left as piles as it rises.
    pub wood: u8,
}

/// How many can walk in one group.
pub const GROUP_SIZE: usize = 12;

/// People of one kind walking the same way together. It is a thing of
/// its own, which goes ahead in a straight line while those in it keep
/// to their places about it. It lies in no cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Group {
    /// The kind of person it is made up of.
    pub of: PersonKind,
    /// Where it was going when it set out, and the way that was. It keeps
    /// to that heading.
    pub aim: WorldPos,
    pub heading: i32,
    pub speed: i32,
    /// Who is in it, by place in the formation. The first leads.
    pub members: [Option<ThingId>; GROUP_SIZE],
    /// Where each place is from where the group is, in steps of 16.
    pub places: [(i8, i8); GROUP_SIZE],
    /// It is drawn up as an arrowhead and not in rows of three, and for
    /// how many more turns.
    pub arrowhead: bool,
    pub arrowhead_turns: u8,
    /// Turns until it may next draw up as an arrowhead; 0 when it no
    /// longer thinks of it.
    pub until_reshaping: i16,
}

impl Group {
    /// How many are in it.
    pub fn count(&self) -> usize {
        self.members.iter().flatten().count()
    }

    /// The first place nobody has.
    pub fn free_place(&self) -> Option<usize> {
        self.members.iter().position(Option::is_none)
    }
}

/// What one of the standing stones of a reincarnation site is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stone {
    /// It is still coming out of the ground.
    pub rising: bool,
    /// Rising has just begun and has yet to set itself up.
    pub entered: bool,
    /// Turns left of rising.
    pub countdown: i16,
    /// How much of it is still in the ground, for showing it.
    pub buried: i16,
    /// The ground under it has just changed.
    pub shaken: bool,
    /// It is sinking back into the ground, to be gone (stage 2).
    pub sinking: bool,
    /// Its cell's flags have been set again since it was made, and now it
    /// fills the cell (see [`crate::World::filled`]).
    pub fills: bool,
}

/// What Armageddon keeps (from `0x6c` of it on), and its stage (`0x2d`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Armageddon {
    pub stage: u8,
    /// Its stage has just begun (flag `0x40000000` of `0x0c`).
    pub fresh: bool,
    /// Turns until the arena is raised all the way (`0x72`).
    pub raising: i16,
    /// The arena is being raised (`0x84`), and the stones are yet to be
    /// set sinking (`0x86`).
    pub raises: bool,
    pub sinks_stones: bool,
    /// What it has to show (`0x85`, `0x88`).
    pub shows: bool,
    pub showing: u8,
    /// For each tribe, its people in all by 180 (at least 1; `0x7c`), and
    /// the order of the tribes in play (`0x80`).
    pub shares: [u8; 4],
    pub order: [u8; 4],
    /// Stage 1: turns until the people are sent into the arena (`0x6c`;
    /// -1 before), they are being sent (`0x87`), and turns to linger once
    /// all are there (`0x74`).
    pub waiting: i16,
    pub sending: bool,
    pub lingering: i16,
    /// Stage 2: turns until the fight starts (`0x7a`), and how long the
    /// crowd goes on cheering (`0x78`).
    pub starting: i16,
    pub cheering: i16,
    /// Stage 2: turns until the shamans are stirred up again (`0x76`).
    pub stirring: i16,
}

/// How many can work on one building.
pub const MOST_WORKERS: usize = 20;

/// A building that is being built: where it is to stand, who works on
/// it, and how far they have come.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shape {
    pub kind: BuildingKind,
    /// Which of the four ways it faces.
    pub facing: u8,
    /// Its footprint, by its index in the game's file.
    pub footprint: u8,
    /// The first cell of its footprint, in half cells.
    pub origin: (u8, u8),
    /// Those who work on it, each in the place it took.
    pub workers: [Option<ThingId>; MOST_WORKERS],
    pub worker_count: u8,
    /// One of them has gone from one task to another since the work was
    /// last shared out.
    pub stirred: bool,
    /// The wood brought for it, a hundred to the log.
    /// The ground under it has changed, and it is to see whether it may
    /// still stand (flag 4 at `0x0c`).
    pub jolted: bool,
    pub wood: i16,
    /// The building, once it has been begun.
    pub building: Option<ThingId>,
    /// How many times it has been found with nobody working on it.
    pub deserted: u8,
    /// Which search for wood is its yard's; see [`crate::WoodFinder`].
    pub wood_search: u8,
    /// One sent for wood found none to go for.
    pub no_wood: bool,
    /// Turns, once its building has burned, before its workers are sent
    /// for wood again (`0x94`).
    pub smouldering: u16,
    /// How many have lately come to trample it (`0x31`), and the turns
    /// until that is forgotten (`0x32`), as for a building.
    pub attackers: u8,
    pub attacked_for: u8,
    pub beset: bool,
    pub beset_by_fire: bool,
}

/// How far a building has come.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Building {
    /// It is still being built (state 1); else it is finished (state 2).
    pub under_way: bool,
    /// It is to be dismantled (bit `0x80` of `0x9d`).
    pub dismantling: bool,
    /// How much of it stands, 0 to 3 while it is being built and 4 once
    /// it is finished (`0x78`).
    pub progress: u8,
    /// The shape of it that its builders work on (`0x82`).
    pub shape: Option<ThingId>,
    /// The corner of the cell it was placed by (`0x7a`).
    pub corner: WorldPos,
    /// Those inside it, each in the first free place (`0x86`).
    pub inside: [Option<ThingId>; 6],
    /// How many have lately come up to its door to go in (`0xad`).
    pub coming: i8,
    /// Turns until those coming are forgotten (`0xae`).
    pub coming_for: u8,
    /// More came than it holds (bit `0x40` of `0x14`).
    pub crowded: bool,
    /// How far a hut has come towards making a brave (`0xa4`). In a boat
    /// or balloon hut, the wood brought in for the next vehicle.
    pub sprog: i16,
    /// How far a hut has come towards growing (`0xa0`).
    pub growth: i16,
    /// The search for wood it asked last, `0xff` for none (`0x66`).
    pub wood_search: u8,
    /// It found no wood to grow with when it last looked (bit `0x1000`
    /// of `0x14`).
    pub no_wood: bool,
    /// The add-on that stands with it, if it has one (`0x94`).
    pub add_on: Option<ThingId>,
    /// The ground under it changed, and it has yet to see to it (flag 4
    /// of `0x0c`).
    pub shaken: bool,
    /// How many of the points it keeps level were at sea level or below
    /// when it last looked (`0x5f`).
    pub low_points: u16,
    /// Turns it leaves the points at sea level be, once that count has
    /// changed (`0x67`).
    pub unsettled: u8,
    /// A trainer is training those inside (bit `0x80` of `0x9c`).
    pub training: bool,
    /// Its tribe is beaten, and it is falling (bit `0x40` of `0x9c`).
    pub falling: bool,
    /// The mana a trainer asks for training them (`0x96`), and what it
    /// has been given towards it (`0x98`).
    pub price: u16,
    pub paid: u16,
    /// A trainer's last share of mana was no more than 32 and less than
    /// it still wanted (bit `0x1000` of `0x14`).
    pub nearly_paid: bool,
    /// The smoke that shows the player how full it is (`0x92`), one of
    /// [`effect::SMOKE_FULL`] and [`effect::SMOKE`].
    pub smoke: Option<ThingId>,
    /// The first in the line at its door (`0xa2`).
    pub line: Option<ThingId>,
    /// Turns until the next in the line may go in (`0xab`).
    pub next_in: u8,
    /// The line has lost some who left it (bit `0x2000` of `0x9c`), the
    /// first of them from this place (`0xac`).
    pub line_broken: bool,
    pub broken_at: u8,
    /// In a boat or balloon hut, what shows the vehicle being made
    /// (`0x84`).
    pub hull: Option<ThingId>,
    /// Made without the ground under it set: that is done on its next
    /// turn (flag `0x8000000` of `0x0c`).
    pub ground_unset: bool,
    /// Hot ground has reached it, and it has yet to catch fire (flag 8 of
    /// `0x0c`).
    pub scorched: bool,
    /// The tribe that last struck it, as Lightning does, or whose hot
    /// ground last reached it (`0xaf`).
    pub burned_by: Option<Tribe>,
    /// How much it has been damaged (`0x9e`). It mends by one every
    /// fourth turn of its own.
    pub damage: i16,
    /// Burning (state 4): the turns it has left (`0xa7`).
    pub burning: Option<u8>,
    /// Coming down (state 3), and why (`0x2d`): 1, a point of its ground
    /// too far off; 2, too many of them under water. The turns it stands
    /// are counted at [`Building::unsettled`].
    pub coming_down: Option<u8>,
    /// For a vault of knowledge.
    pub vault: Option<Vault>,
    /// How many have lately come to fight at it (`0x31`), and the turns
    /// until that is forgotten (`0x32`). Enough have (flag `0x100000` of
    /// `0x10`; `0x200000` when a firewarrior came) and others look for
    /// something else, as for a person.
    pub attackers: u8,
    pub attacked_for: u8,
    pub beset: bool,
    pub beset_by_fire: bool,
    /// Someone has lately been fighting at it (bit `0x10` of `0x9c`):
    /// its own people who see it go to fight there.
    pub attacked: bool,
    /// It may let one out to fight one waiting at its door (bit 4 of
    /// `0x9c`), as it may again every 32 turns of its age; letting
    /// anyone out takes that away.
    pub lets_out: bool,
}

/// The models a vault of knowledge shows (`0x33`).
pub mod vault {
    /// Turning from one of the others to another.
    pub const TURNING: u16 = 0x98;
    /// Open.
    pub const OPEN: u16 = 0x99;
    /// Shut, as it stands at first.
    pub const SHUT: u16 = 0x9a;
    /// Shut again, once emptied.
    pub const EMPTIED: u16 = 0x9b;
}

/// What a vault of knowledge keeps besides.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Vault {
    /// The model it shows (`0x33`), one of those in [`vault`].
    pub model: u16,
    /// The models it turns from and to (`0x74`, `0x76`), 0 before it
    /// has turned.
    pub from: u16,
    pub to: u16,
    /// The trigger in its cell, once a shaman has come to pray there
    /// (`0xa4`).
    pub trigger: Option<ThingId>,
    /// Emptied (state 5): the turns before it shows itself emptied, and
    /// then before it sinks (`0xa7`).
    pub emptied: Option<u8>,
    /// It sinks (bit `0x400000` of `0x14`).
    pub sinking: bool,
}

impl Building {
    /// It is finished (state 2): neither being built, burning, coming
    /// down nor, a vault of knowledge, emptied.
    pub fn finished(&self) -> bool {
        !self.under_way
            && self.burning.is_none()
            && self.coming_down.is_none()
            && self.vault.is_none_or(|vault| vault.emptied.is_none())
    }
}

impl Building {
    /// A building just made, to be built (state 1), placed by a corner,
    /// with the shape its builders work on, if any.
    pub fn begun(corner: WorldPos, shape: Option<ThingId>) -> Self {
        Self {
            under_way: true,
            dismantling: false,
            progress: 0,
            shape,
            corner,
            inside: [None; 6],
            coming: 0,
            coming_for: 0,
            crowded: false,
            sprog: 0,
            growth: 0,
            wood_search: 0,
            no_wood: false,
            add_on: None,
            shaken: false,
            low_points: 0,
            unsettled: 0,
            training: false,
            falling: false,
            price: 0,
            paid: 0,
            nearly_paid: false,
            smoke: None,
            line: None,
            next_in: 0,
            line_broken: false,
            broken_at: 0,
            hull: None,
            ground_unset: false,
            scorched: false,
            burned_by: None,
            damage: 0,
            burning: None,
            coming_down: None,
            vault: None,
            attackers: 0,
            attacked_for: 0,
            beset: false,
            beset_by_fire: false,
            attacked: false,
            lets_out: false,
        }
    }

    /// How many are inside it.
    pub fn people_inside(&self) -> usize {
        self.inside.iter().flatten().count()
    }
}

/// What a building or scenery rises with (state 6 of a building, 13 of
/// scenery: `0x4f1530`): it stands as high above the sea as it stood,
/// less what the thing it rides on is down by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Riding {
    /// The thing it rides on (`0xa4` of a building, `0x95` of scenery).
    pub on: ThingId,
    /// How high it stood (`0x1c`).
    pub lift: i16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Thing {
    pub id: ThingId,
    pub class: ThingClass,
    pub tribe: Option<Tribe>,
    pub pos: WorldPos,
    /// Height above the sea. For what stands on the ground, the ground's.
    pub height: i16,
    /// Facing in game angle units ([`crate::FULL_TURN`] to a full turn).
    pub angle: i32,
    /// Which of its looks a hut or a hut's add-on has; 0 for everything else.
    pub look: u8,
    /// Out of the world until the trigger linked to it goes off.
    pub dormant: bool,
    /// Turns it has been through, wrapping. Things do what they do every
    /// so many turns by this count, not by the game's, so they do not all
    /// do it on the same turn.
    pub age: u8,
    /// How it is moving, for people.
    pub motion: Option<Motion>,
    /// What it is doing, for people.
    pub person: Option<Person>,
    /// Picked by its tribe's player to take the next order.
    pub selected: bool,
    /// The groups the player stored it in, one bit each (bits 1 to 6 of
    /// a person's `0x7a`; bit 0, set with any of them, is not kept here, as
    /// it is set otherwise too).
    pub groups: u8,
    /// What it is in the middle of, for effects.
    pub effect: Option<Effect>,
    /// Where it is going and why, for shots.
    pub shot: Option<Shot>,
    /// How far out of the ground it is, for the stones of a site.
    pub stone: Option<Stone>,
    /// What it rises with, for a building or scenery the island of
    /// Atlantis brings up again.
    pub riding: Option<Riding>,
    /// Who walks in it, for groups.
    pub group: Option<Group>,
    /// What is being built, for shapes.
    pub shape: Option<Shape>,
    /// How far it has come, for buildings.
    pub building: Option<Building>,
    /// For a tree or a pile of wood: the wood in it.
    pub timber: Option<Timber>,
    /// For what a tree leaves when it is cut down.
    pub stump: Option<Stump>,
    /// For what rises from one who has died.
    pub soul: Option<Soul>,
    /// For a fire.
    pub flame: Option<Flame>,
    /// For a rock something has thrown.
    pub rock: Option<Rock>,
    /// For a piece broken off a building.
    pub piece: Option<Piece>,
    /// For a building brought down by the sea.
    pub ruin: Option<Ruin>,
    /// For what knows where wood fetched from about it is wanted.
    pub wants: Option<WoodWanted>,
    pub fight: Option<Fight>,
    pub melee: Option<Melee>,
    pub post: Option<GuardPost>,
    /// For a spell being cast.
    pub cast: Option<Cast>,
    /// For what shows the angel of death.
    pub figure: Option<Figure>,
    /// For a stone head.
    pub head: Option<Head>,
    /// For a boat or balloon.
    pub vehicle: Option<crate::Vehicle>,
    /// For a trigger.
    pub trigger: Option<crate::Trigger>,
    /// For a discovery.
    pub discovery: Option<Discovery>,
    /// For the mark that shows a discovery.
    pub mark: Option<Mark>,
    /// For a building or a tree: the cell of the shot or Blast's wave that
    /// shook it (`0x65` set, the cell at `0x61`), to be drawn shaken. The
    /// drawing clears it.
    pub shaken_from: Option<(u8, u8)>,
    /// A decoration sinking off land (state 2 of scenery, `0x4a6fd0`).
    pub sinking: bool,
}

/// The mark that shows a discovery found at the start (general model 10,
/// state 8), hanging where it would.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Mark {
    /// What the discovery it shows is (`0x7a`) and which (`0x74`), as
    /// [`Discovery::what`] and [`Discovery::which`].
    pub what: u8,
    pub which: u32,
    /// It has been put where it hangs (stage 1 of state 8).
    pub begun: bool,
    /// Its glow (`0x78`).
    pub glow: Option<ThingId>,
}

/// A discovery (type 6, model 2): a spell, a building or mana to be
/// found, hanging over a stone head or in a vault of knowledge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Discovery {
    /// What it is (`0x7c`): [`discovery::BUILDING`], [`discovery::MANA`]
    /// or [`discovery::SPELL`], and which (`0x74`).
    pub what: u8,
    pub which: u32,
    /// How it is given (`0x80`): 3 for a spell is a charge to use once.
    pub how: u8,
    /// How much mana, for a discovery of mana (`0x70`).
    pub mana: u32,
    /// Given straight to the tribe that sets its trigger off (`0x7d`).
    pub at_once: bool,
    /// It has been set up (stage 1 of state 4).
    pub begun: bool,
    /// Turns until it is given (`0x7a`), to which tribe (`0x7e`), the
    /// turns its glow has left (`0x7f`), and the glow (`0x78`).
    pub until_given: i16,
    pub finder: u8,
    pub glow_left: u8,
    pub glow: Option<ThingId>,
}

/// What a discovery can be.
pub mod discovery {
    pub const BUILDING: u8 = 2;
    pub const MANA: u8 = 6;
    pub const SPELL: u8 = 11;
}

/// A stone head (scenery model 9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Head {
    /// How much of it is left as an angel hatches out of it (`0x78`):
    /// the stage its faces break off from, 4 whole.
    pub broken: u8,
    /// What the trigger in its cell makes of it as the level is loaded
    /// (`0x97`, `0x4fbd20`): 0 with none, 2 if the trigger is linked to a
    /// discovery with 3 at `0x80`, 3 if to one with 1 there, else 4 (1
    /// and 5 for triggers of kinds 3 and 5 at `0x68`, not read). How
    /// deep it sinks goes by it.
    pub kind: u8,
    /// The ground under it has changed, and it is to level it again (flag
    /// 4 at `0x0c`).
    pub jolted: bool,
    /// The first of the places about it that the next to come to worship
    /// it tries (`0x31`), and the turns until that is forgotten and they
    /// try from the first again (`0x32`).
    pub next_spot: u8,
    pub spot_kept: u8,
    /// It is sinking (state 12) or rising out of the ground (state 11),
    /// has begun to (stage 1), waits so many turns first (`0x7c`), then
    /// goes so much a turn (`0x86`), and is so far down (`0x93`).
    pub sinking: bool,
    pub rising: bool,
    pub begun: bool,
    pub wait: i16,
    pub by: i16,
    pub sunk: i16,
    /// The look it is shown with when that is one that moves (`0x33`,
    /// with 4 at `0x3a`; 0 else), the frame of it the head is held at
    /// (`0x70`, with flag `0x400` of `0x35`), and whether it is to move
    /// on to that frame first (flag `0x800`, which the original's drawing
    /// takes off as it gets there).
    pub look: u16,
    pub held: Option<u8>,
    pub once: bool,
}

impl Head {
    /// How a trigger shows the head in its cell (`0x4fbd20`), with the
    /// trigger's flags (`0x6d`): of kind 1 (look 8) it is held at frame 1,
    /// or moves on to frame 49 if `once`; of kind 2 (look `0x2d`) it moves
    /// while the trigger is armed; of kind 3 it shows look `0x92` while
    /// the trigger is armed and counting, and else one that does not
    /// move (`0x93`); of kind 4 (look `0x95`) it is held at frame 1 while
    /// the trigger is not armed, moves while it counts, and else is held
    /// at 7; of kind 5 its look does not move (`0x9d`). The looks of kinds
    /// 1, 2 and 4 are set only with `set_look`; a head held already is
    /// not held anew (`0x40cb90`).
    pub fn show(&mut self, kind: u8, flags: u8, once: bool, set_look: bool) {
        use crate::trigger::{ARMED, COUNTING};
        self.kind = kind;
        let hold = |head: &mut Self, frame: u8| {
            if head.held.is_none() {
                head.held = Some(frame);
                head.once = false;
            }
        };
        match kind {
            1 => {
                if set_look {
                    self.look = 8;
                }
                if once {
                    self.held = Some(49);
                    self.once = true;
                } else {
                    hold(self, 1);
                }
            }
            5 => self.look = 0,
            2 => {
                if set_look {
                    self.look = 0x2d;
                }
                if flags & ARMED != 0 {
                    self.held = None;
                } else {
                    hold(self, 1);
                }
            }
            3 => {
                self.look = if flags & ARMED != 0 && flags & COUNTING != 0 {
                    0x92
                } else {
                    0
                };
            }
            _ => {
                if set_look {
                    self.look = 0x95;
                }
                if flags & ARMED == 0 {
                    hold(self, 1);
                } else if flags & COUNTING != 0 {
                    self.held = None;
                } else {
                    hold(self, 7);
                }
            }
        }
    }
}

/// The model of the thing of type 6 that shows the angel of death.
pub const ANGEL_FIGURE: u8 = 8;

/// What shows the angel of death (type 6, model 8): it keeps it with it,
/// tilted and rolled as it flies, and has it keep what it went by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Figure {
    /// The model shown (`0x33`), and the one it is to change to
    /// (`0x7a`) after `morph` turns (`0x7c`).
    pub model: i16,
    pub wanted: i16,
    pub morph: i8,
    /// How far it is tilted forward (`0x6c`) and rolled (`0x6e`).
    pub tilt: i32,
    pub roll: i32,
    /// Where the player at this machine looked from (`0x4f`) and which
    /// way (`0x5f`), when the angel flew to show itself.
    pub view: WorldPos,
    pub view_angle: i32,
}

impl Thing {
    /// Shakes it from a cell, unless it is shaking already.
    pub fn shake(&mut self, (x, z): (i32, i32)) {
        if self.shaken_from.is_none() {
            self.shaken_from = Some((x as u8, z as u8));
        }
    }

    /// Whether a shot or a Blast's wave shakes it: a building, or scenery
    /// with flag `0x4_0000` (a tree, or model 10).
    pub fn shakes(&self, rules: &crate::Rules) -> bool {
        match self.class {
            ThingClass::Building(_) => true,
            ThingClass::Scenery(kind) => rules.scenery_flags(kind) & scenery::SHAKES != 0,
            _ => false,
        }
    }

    /// Converts a thing as stored in a level file. Returns `None` for kinds
    /// that carry no meaning we understand at all.
    pub fn from_level(raw: &RawThing, id: ThingId) -> Option<Self> {
        let class = match ThingClass::from_numbers(u8::from(raw.kind), raw.model)? {
            ThingClass::Scenery(SceneryKind::Decoration(_)) => {
                ThingClass::Scenery(SceneryKind::Decoration(raw.decoration_model().unwrap_or(0)))
            }
            class => class,
        };
        Some(Self {
            id,
            class,
            tribe: Tribe::from_owner(raw.owner),
            pos: WorldPos::new(raw.pos_x, raw.pos_z),
            height: 0,
            angle: raw.angle().unwrap_or(0),
            look: 0,
            dormant: false,
            age: 0,
            motion: None,
            person: None,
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
            vehicle: None,
            trigger: None,
            discovery: None,
            mark: None,
            shaken_from: None,
            sinking: false,
        })
    }
}
