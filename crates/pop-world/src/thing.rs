//! Things: every object placed in the world.

use pop_assets::level::{Thing as RawThing, ThingKind};

use crate::WorldPos;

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
    /// A decorative model, by its index in the object bank.
    Decoration(u8),
    /// Anything else, by the level file's value.
    Other(u8),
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
    /// General/effect/spell/shot things: `(raw kind, model)`.
    Marker(u8, u8),
}

#[derive(Debug, Clone)]
pub struct Thing {
    pub id: ThingId,
    pub class: ThingClass,
    pub tribe: Option<Tribe>,
    pub pos: WorldPos,
    /// Facing in game angle units ([`crate::FULL_TURN`] to a full turn).
    pub angle: i32,
    /// Which of its looks a hut or a hut's add-on has; 0 for everything else.
    pub look: u8,
    /// Out of the world until the trigger linked to it goes off.
    pub dormant: bool,
}

impl Thing {
    /// Converts a thing as stored in a level file. Returns `None` for kinds
    /// that carry no meaning we understand at all.
    pub fn from_level(raw: &RawThing, id: ThingId) -> Option<Self> {
        let class = match raw.kind {
            ThingKind::Person => ThingClass::Person(match raw.model {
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
            ThingKind::Building => ThingClass::Building(match raw.model {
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
            ThingKind::Scenery => ThingClass::Scenery(match raw.model {
                m @ 1..=6 => SceneryKind::Tree(m - 1),
                m @ 7..=8 => SceneryKind::Plant(m - 7),
                9 => SceneryKind::StoneHead,
                10 => SceneryKind::Fire,
                11 => SceneryKind::WoodPile,
                12 => SceneryKind::ReincarnationPillar,
                13 => SceneryKind::Rock,
                14 => SceneryKind::Portal,
                18 | 19 => SceneryKind::Decoration(raw.decoration_model().unwrap_or(0)),
                m => SceneryKind::Other(m),
            }),
            ThingKind::Vehicle => ThingClass::Vehicle(match raw.model {
                1 | 2 => VehicleKind::Boat,
                _ => VehicleKind::Balloon,
            }),
            ThingKind::Creature => ThingClass::Creature(raw.model),
            ThingKind::General => ThingClass::Marker(6, raw.model),
            ThingKind::Effect => ThingClass::Marker(7, raw.model),
            ThingKind::Shot => ThingClass::Marker(8, raw.model),
            ThingKind::Spell => ThingClass::Marker(11, raw.model),
            ThingKind::Shape | ThingKind::Internal | ThingKind::Unknown(_) => return None,
        };
        Some(Self {
            id,
            class,
            tribe: Tribe::from_owner(raw.owner),
            pos: WorldPos::new(raw.pos_x, raw.pos_z),
            angle: raw.angle().unwrap_or(0),
            look: 0,
            dormant: false,
        })
    }
}
